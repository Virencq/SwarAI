//! HTTP and WebSocket route handlers for SwarAI's native and ElevenLabs-compatible APIs.

use crate::{
    cache::{AudioCache, CacheStatus, FlightPermit},
    metrics::Metrics,
    store::PlatformStore,
};
use axum::{
    Json,
    body::{Body, Bytes},
    extract::{
        Multipart, Path, Query, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Response},
};
use base64::Engine as _;
use futures_util::stream;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use swarai_core::{
    LanguageMode, ModelInfo, ModelLanguageInfo, PronunciationDictionary, PronunciationRule,
    RecognitionOptions, SpeechRecognizer, SwarError, SynthesisOptions, VoiceProfile, VoiceSettings,
    audio::{self, AudioOutputFormat},
    text as swar_text, validate_pcm_wav,
};
use swarai_models::{MithiTiny, ModelError, VoiceCloneEngine};
use tokio::sync::{Semaphore, mpsc};

pub const MAX_AUDIO_BYTES: usize = 25 * 1024 * 1024;
pub const MAX_AUDIO_DURATION_MS: u64 = 10 * 60 * 1000;
const MAX_TTS_CHARS: usize = 4_000;
const STREAM_CHUNK_MAX_CHARS: usize = 140;

/// Narrow backend trait so the API layer can wrap `MithiTiny` in production and
/// fast deterministic backends in integration tests.
pub trait TtsBackend: Send + Sync {
    fn synthesize(
        &self,
        text: &str,
        options: &SynthesisOptions,
        code_switch_hinglish: bool,
    ) -> Result<Vec<u8>, ModelError>;

    fn concurrency(&self) -> usize;
}

impl TtsBackend for MithiTiny {
    fn synthesize(
        &self,
        text: &str,
        options: &SynthesisOptions,
        code_switch_hinglish: bool,
    ) -> Result<Vec<u8>, ModelError> {
        self.synthesize_with_options(text, options, code_switch_hinglish)
    }

    fn concurrency(&self) -> usize {
        self.concurrency()
    }
}

#[derive(Clone)]
pub struct AppState {
    pub tts: Option<Arc<dyn TtsBackend>>,
    pub clone_engine: Option<Arc<VoiceCloneEngine>>,
    pub recognizer: Option<Arc<dyn SpeechRecognizer>>,
    pub tts_slots: Arc<Semaphore>,
    pub stt_slots: Arc<Semaphore>,
    pub tts_queue_wait: Duration,
    pub cache: AudioCache,
    pub metrics: Metrics,
    pub store: PlatformStore,
    pub auth_enabled: bool,
    pub next_request_id: Arc<AtomicU64>,
}

#[derive(Serialize)]
pub struct HealthResponse {
    status: &'static str,
    service: &'static str,
    version: &'static str,
    tts_configured: bool,
    stt_configured: bool,
    voice_cloning_configured: bool,
    streaming_enabled: bool,
    websocket_enabled: bool,
    auth_enabled: bool,
    tts_concurrency: usize,
    cache_max_mb: usize,
    cache_entries: usize,
    voices_count: usize,
    dictionaries_count: usize,
}

#[derive(Serialize)]
struct ErrorResponse {
    error: &'static str,
    message: String,
}

fn error_response(status: StatusCode, error: &'static str, message: impl Into<String>) -> Response {
    (
        status,
        Json(ErrorResponse {
            error,
            message: message.into(),
        }),
    )
        .into_response()
}

fn next_req_id(state: &AppState) -> String {
    let n = state.next_request_id.fetch_add(1, Ordering::Relaxed);
    format!("swr_{n}")
}

fn parse_stt_language(value: Option<&str>) -> Result<LanguageMode, Response> {
    match value.unwrap_or("auto").trim().to_ascii_lowercase().as_str() {
        "" | "auto" => Ok(LanguageMode::Auto),
        "hi" | "hi-in" | "hindi" | "hindi_in" => Ok(LanguageMode::HindiIn),
        "en" | "en-in" | "en-us" | "english" | "english_in" => Ok(LanguageMode::EnglishIn),
        "hinglish" | "hi-en" | "hi-en-in" | "hinglish_in" => Ok(LanguageMode::HinglishIn),
        _ => Err(error_response(
            StatusCode::BAD_REQUEST,
            "invalid_language",
            "X-SwarAI-Language must be auto, hindi_in, english_in, or hinglish_in.",
        )),
    }
}

pub async fn studio() -> Html<&'static str> {
    Html(include_str!("../../../web/index.html"))
}

pub async fn favicon() -> StatusCode {
    StatusCode::NO_CONTENT
}

pub async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    let tts_concurrency = state.tts.as_ref().map(|t| t.concurrency()).unwrap_or(0);
    Json(HealthResponse {
        status: "ok",
        service: "swarai-api",
        version: env!("CARGO_PKG_VERSION"),
        tts_configured: state.tts.is_some(),
        stt_configured: state.recognizer.is_some(),
        voice_cloning_configured: state.clone_engine.is_some(),
        streaming_enabled: true,
        websocket_enabled: true,
        auth_enabled: state.auth_enabled,
        tts_concurrency,
        cache_max_mb: state.cache.max_bytes() / (1024 * 1024),
        cache_entries: state.cache.entry_count(),
        voices_count: state.store.voice_count(),
        dictionaries_count: state.store.dictionary_count(),
    })
}

pub async fn metrics(State(state): State<AppState>) -> Response {
    let body = state.metrics.render_prometheus(
        state.cache.entry_count(),
        state.cache.used_bytes(),
        state.cache.max_bytes(),
    );
    (
        StatusCode::OK,
        [(
            header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        body,
    )
        .into_response()
}

pub async fn usage(State(state): State<AppState>) -> Json<crate::metrics::UsageSnapshot> {
    Json(state.metrics.snapshot(
        state.cache.entry_count(),
        state.cache.used_bytes(),
        state.cache.max_bytes(),
    ))
}

#[derive(Serialize)]
pub struct SubscriptionResponse {
    tier: &'static str,
    character_count: u64,
    character_limit: u64,
    voice_limit: usize,
    voice_slots_used: usize,
    can_use_instant_voice_cloning: bool,
    status: &'static str,
    currency: &'static str,
    self_hosted: bool,
}

pub async fn subscription(State(state): State<AppState>) -> Json<SubscriptionResponse> {
    let snap = state.metrics.snapshot(
        state.cache.entry_count(),
        state.cache.used_bytes(),
        state.cache.max_bytes(),
    );
    Json(SubscriptionResponse {
        tier: "self_hosted",
        character_count: snap.tts_characters_total,
        character_limit: 100_000_000,
        voice_limit: 128,
        voice_slots_used: state.store.voice_count(),
        can_use_instant_voice_cloning: true,
        status: "active",
        currency: "inr",
        self_hosted: true,
    })
}

pub async fn models(State(state): State<AppState>) -> Json<Vec<ModelInfo>> {
    let indian_langs = vec![
        ModelLanguageInfo {
            language_id: "hi".into(),
            name: "Hindi".into(),
        },
        ModelLanguageInfo {
            language_id: "en".into(),
            name: "Indian English".into(),
        },
        ModelLanguageInfo {
            language_id: "hi-en".into(),
            name: "Hinglish (Auto Code-Switch Router)".into(),
        },
    ];

    Json(vec![
        ModelInfo {
            model_id: "swarai_mithi_tiny_v1".into(),
            name: "SwarAI Mithi Tiny v1".into(),
            description:
                "Experimental compact CPU-first Hindi/English TTS model (Apache-2.0) with sentence streaming, LRU cache, and DSP voice controls.".into(),
            can_do_text_to_speech: true,
            can_do_speech_to_text: false,
            can_do_voice_conversion: false,
            can_use_style: true,
            can_use_speaker_boost: true,
            serves_pro_voices: false,
            max_characters_request_free_user: MAX_TTS_CHARS,
            max_characters_request_subscribed_user: MAX_TTS_CHARS,
            configured: state.tts.is_some(),
            experimental: true,
            languages: indian_langs.clone(),
            license: "Apache-2.0".into(),
        },
        ModelInfo {
            model_id: "swarai_whisper_local_v1".into(),
            name: "SwarAI Whisper Local v1".into(),
            description:
                "Optional supervised loopback whisper.cpp multilingual STT backend with segment timestamps.".into(),
            can_do_text_to_speech: false,
            can_do_speech_to_text: true,
            can_do_voice_conversion: false,
            can_use_style: false,
            can_use_speaker_boost: false,
            serves_pro_voices: false,
            max_characters_request_free_user: 0,
            max_characters_request_subscribed_user: 0,
            configured: state.recognizer.is_some(),
            experimental: true,
            languages: indian_langs.clone(),
            license: "MIT".into(),
        },
        ModelInfo {
            model_id: "swarai_zero_shot_clone_v1".into(),
            name: "SwarAI Zero-Shot Voice Clone Adapter v1".into(),
            description:
                "Optional persistent Python worker (SWARAI_CLONE_DIR) for consent-verified zero-shot voice cloning from stored WAV reference samples.".into(),
            can_do_text_to_speech: true,
            can_do_speech_to_text: false,
            can_do_voice_conversion: true,
            can_use_style: false,
            can_use_speaker_boost: false,
            serves_pro_voices: false,
            max_characters_request_free_user: MAX_TTS_CHARS,
            max_characters_request_subscribed_user: MAX_TTS_CHARS,
            configured: state.clone_engine.is_some(),
            experimental: true,
            languages: indian_langs,
            license: "Operator-selected model".into(),
        },
    ])
}

#[derive(Deserialize)]
pub struct VoicesQuery {
    category: Option<String>,
    search: Option<String>,
}

#[derive(Serialize)]
pub struct VoicesListResponse {
    voices: Vec<VoiceProfile>,
}

pub async fn list_voices(
    State(state): State<AppState>,
    Query(query): Query<VoicesQuery>,
) -> Json<VoicesListResponse> {
    Json(VoicesListResponse {
        voices: state
            .store
            .list_voices(query.category.as_deref(), query.search.as_deref()),
    })
}

pub async fn get_voice(State(state): State<AppState>, Path(voice_id): Path<String>) -> Response {
    match state.store.get_voice(&voice_id) {
        Some(voice) => (StatusCode::OK, Json(voice)).into_response(),
        None => error_response(StatusCode::NOT_FOUND, "voice_not_found", "Voice not found."),
    }
}

pub async fn get_voice_settings(
    State(state): State<AppState>,
    Path(voice_id): Path<String>,
) -> Response {
    match state.store.get_voice(&voice_id) {
        Some(voice) => (StatusCode::OK, Json(voice.settings)).into_response(),
        None => error_response(StatusCode::NOT_FOUND, "voice_not_found", "Voice not found."),
    }
}

pub async fn update_voice_settings(
    State(state): State<AppState>,
    Path(voice_id): Path<String>,
    Json(settings): Json<VoiceSettings>,
) -> Response {
    match state.store.update_voice_settings(&voice_id, settings) {
        Some(updated) => (StatusCode::OK, Json(updated)).into_response(),
        None => error_response(StatusCode::NOT_FOUND, "voice_not_found", "Voice not found."),
    }
}

#[derive(Deserialize)]
struct CreateVoiceJson {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default = "default_base_voice")]
    base_voice: String,
    #[serde(default)]
    labels: BTreeMap<String, String>,
    #[serde(default)]
    settings: VoiceSettings,
    speaker_name: String,
    #[serde(default)]
    consent_confirmed: bool,
    #[serde(default)]
    consent_reference: Option<String>,
    #[serde(default)]
    sample_base64: Option<String>,
}

fn default_base_voice() -> String {
    "charvi".to_owned()
}

pub async fn create_voice_any(
    State(state): State<AppState>,
    headers: HeaderMap,
    req: axum::extract::Request,
) -> Response {
    let ct = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    if ct.starts_with("multipart/form-data") {
        let Ok(mut mp) =
            <Multipart as axum::extract::FromRequest<AppState>>::from_request(req, &state).await
        else {
            return error_response(
                StatusCode::BAD_REQUEST,
                "invalid_multipart",
                "Could not parse multipart voice creation request.",
            );
        };
        let mut name = String::new();
        let mut description = String::new();
        let mut base_voice = "charvi".to_owned();
        let mut labels = BTreeMap::new();
        let mut settings = VoiceSettings::default();
        let mut speaker_name = String::new();
        let mut consent_confirmed = false;
        let mut consent_reference = None;
        let mut sample_bytes: Option<Vec<u8>> = None;

        while let Ok(Some(field)) = mp.next_field().await {
            let field_name = field.name().unwrap_or("").to_owned();
            if field_name == "files" || field_name == "sample" {
                match field.bytes().await {
                    Ok(b) if b.len() <= MAX_AUDIO_BYTES => {
                        if !b.is_empty() {
                            sample_bytes = Some(b.to_vec());
                        }
                    }
                    _ => {
                        return error_response(
                            StatusCode::BAD_REQUEST,
                            "invalid_audio",
                            "Reference sample exceeds 25 MiB or could not be read.",
                        );
                    }
                }
            } else if let Ok(val) = field.text().await {
                match field_name.as_str() {
                    "name" => name = val,
                    "description" => description = val,
                    "base_voice" => base_voice = val,
                    "speaker_name" => speaker_name = val,
                    "consent_confirmed" => {
                        consent_confirmed = matches!(
                            val.trim().to_ascii_lowercase().as_str(),
                            "true" | "1" | "yes" | "on"
                        );
                    }
                    "consent_reference" => consent_reference = Some(val),
                    "labels" => {
                        if let Ok(parsed) = serde_json::from_str::<BTreeMap<String, String>>(&val) {
                            labels = parsed;
                        }
                    }
                    "settings" | "voice_settings" => {
                        if let Ok(parsed) = serde_json::from_str::<VoiceSettings>(&val) {
                            settings = parsed;
                        }
                    }
                    "pitch_semitones" => {
                        if let Ok(p) = val.parse::<f32>() {
                            settings.pitch_semitones = p;
                        }
                    }
                    "speed" => {
                        if let Ok(s) = val.parse::<f32>() {
                            settings.speed = s;
                        }
                    }
                    _ => {}
                }
            }
        }

        if let Some(ref sample) = sample_bytes {
            if validate_pcm_wav(sample, MAX_AUDIO_BYTES, MAX_AUDIO_DURATION_MS).is_err() {
                return error_response(
                    StatusCode::BAD_REQUEST,
                    "invalid_audio",
                    "Uploaded reference sample must be a valid 16-bit PCM WAV file.",
                );
            }
        }

        return match state.store.create_voice(
            name,
            description,
            base_voice,
            labels,
            settings,
            speaker_name,
            consent_confirmed,
            consent_reference,
            sample_bytes.as_deref(),
            state.clone_engine.is_some(),
        ) {
            Ok(profile) => (StatusCode::CREATED, Json(profile)).into_response(),
            Err(msg) => error_response(StatusCode::BAD_REQUEST, "invalid_voice_request", msg),
        };
    }

    let Ok(bytes) = axum::body::to_bytes(req.into_body(), 4 * 1024 * 1024).await else {
        return error_response(
            StatusCode::PAYLOAD_TOO_LARGE,
            "payload_too_large",
            "Voice creation payload exceeds 4 MiB.",
        );
    };
    let Ok(payload) = serde_json::from_slice::<CreateVoiceJson>(&bytes) else {
        return error_response(
            StatusCode::BAD_REQUEST,
            "invalid_json",
            "Invalid JSON payload for voice creation.",
        );
    };
    let sample_bytes = if let Some(ref b64) = payload.sample_base64 {
        match base64::engine::general_purpose::STANDARD.decode(b64.trim()) {
            Ok(decoded) => {
                if validate_pcm_wav(&decoded, MAX_AUDIO_BYTES, MAX_AUDIO_DURATION_MS).is_err() {
                    return error_response(
                        StatusCode::BAD_REQUEST,
                        "invalid_audio",
                        "sample_base64 must decode to a valid 16-bit PCM WAV.",
                    );
                }
                Some(decoded)
            }
            Err(_) => {
                return error_response(
                    StatusCode::BAD_REQUEST,
                    "invalid_audio",
                    "sample_base64 is not valid base64.",
                );
            }
        }
    } else {
        None
    };

    match state.store.create_voice(
        payload.name,
        payload.description,
        payload.base_voice,
        payload.labels,
        payload.settings,
        payload.speaker_name,
        payload.consent_confirmed,
        payload.consent_reference,
        sample_bytes.as_deref(),
        state.clone_engine.is_some(),
    ) {
        Ok(profile) => (StatusCode::CREATED, Json(profile)).into_response(),
        Err(msg) => error_response(StatusCode::BAD_REQUEST, "invalid_voice_request", msg),
    }
}

pub async fn delete_voice(State(state): State<AppState>, Path(voice_id): Path<String>) -> Response {
    match state.store.delete_voice(&voice_id) {
        Ok(true) => (
            StatusCode::OK,
            Json(serde_json::json!({ "status": "ok", "deleted": voice_id })),
        )
            .into_response(),
        Ok(false) => error_response(StatusCode::NOT_FOUND, "voice_not_found", "Voice not found."),
        Err(msg) => error_response(StatusCode::BAD_REQUEST, "cannot_delete_voice", msg),
    }
}

#[derive(Serialize)]
pub struct DictionariesListResponse {
    pronunciation_dictionaries: Vec<PronunciationDictionary>,
}

pub async fn list_dictionaries(State(state): State<AppState>) -> Json<DictionariesListResponse> {
    Json(DictionariesListResponse {
        pronunciation_dictionaries: state.store.list_dictionaries(),
    })
}

#[derive(Deserialize)]
pub struct CreateDictionaryRequest {
    name: String,
    #[serde(default)]
    description: String,
    rules: Vec<PronunciationRule>,
}

pub async fn create_dictionary(
    State(state): State<AppState>,
    Json(payload): Json<CreateDictionaryRequest>,
) -> Response {
    match state
        .store
        .create_dictionary(payload.name, payload.description, payload.rules)
    {
        Ok(dict) => (StatusCode::CREATED, Json(dict)).into_response(),
        Err(msg) => error_response(StatusCode::BAD_REQUEST, "invalid_dictionary", msg),
    }
}

pub async fn delete_dictionary(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if state.store.delete_dictionary(&id) {
        (
            StatusCode::OK,
            Json(serde_json::json!({ "status": "ok", "deleted": id })),
        )
            .into_response()
    } else {
        error_response(
            StatusCode::NOT_FOUND,
            "dictionary_not_found",
            "Pronunciation dictionary not found.",
        )
    }
}

#[derive(Debug, Deserialize)]
pub struct SpeechRequest {
    text: String,
    #[serde(default = "default_tts_language")]
    language: String,
    #[serde(default = "default_voice_id")]
    voice: String,
    #[serde(default)]
    output_format: Option<String>,
    #[serde(default)]
    voice_settings: Option<VoiceSettings>,
    #[serde(default)]
    speed: Option<f32>,
    #[serde(default)]
    pitch_semitones: Option<f32>,
    #[serde(default)]
    pronunciation_dictionary_id: Option<String>,
}

fn default_tts_language() -> String {
    "hi".to_owned()
}

fn default_voice_id() -> String {
    "charvi".to_owned()
}

#[derive(Debug, Deserialize, Default)]
pub struct OutputFormatQuery {
    pub output_format: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PronunciationDictionaryLocator {
    pub pronunciation_dictionary_id: String,
}

#[derive(Debug, Deserialize)]
pub struct ElevenLabsTtsRequest {
    text: String,
    #[serde(default)]
    #[allow(dead_code)]
    model_id: Option<String>,
    #[serde(default)]
    language_code: Option<String>,
    #[serde(default)]
    voice_settings: Option<VoiceSettings>,
    #[serde(default)]
    pronunciation_dictionary_locators: Vec<PronunciationDictionaryLocator>,
}

struct ResolvedTtsRequest {
    text: String,
    engine_lang: &'static str,
    detected_lang: String,
    base_voice: String,
    voice_id: String,
    settings: VoiceSettings,
    output_format: AudioOutputFormat,
    dict_version: String,
    code_switch_hinglish: bool,
}

#[allow(clippy::too_many_arguments)]
fn prepare_tts_request(
    state: &AppState,
    raw_text: &str,
    requested_language: &str,
    voice_id: &str,
    explicit_settings: Option<VoiceSettings>,
    speed_override: Option<f32>,
    pitch_override: Option<f32>,
    format_str: Option<&str>,
    dictionary_ids: &[String],
) -> Result<ResolvedTtsRequest, Response> {
    if raw_text.trim().is_empty() || raw_text.chars().count() > MAX_TTS_CHARS {
        return Err(error_response(
            StatusCode::BAD_REQUEST,
            "invalid_text",
            "Text must contain between 1 and 4000 characters.",
        ));
    }

    let (engine_lang, detected_lang) =
        swar_text::resolve_tts_language(requested_language, raw_text).map_err(|_| {
            error_response(
                StatusCode::BAD_REQUEST,
                "invalid_language",
                "language must be hi, en, auto, or hinglish.",
            )
        })?;

    let Some(profile) = state.store.get_voice(voice_id) else {
        return Err(error_response(
            StatusCode::BAD_REQUEST,
            "invalid_voice",
            "voice must match an available voice_id from /v1/voices.",
        ));
    };

    let output_format = match format_str {
        Some(f) => AudioOutputFormat::parse(f).ok_or_else(|| {
            error_response(
                StatusCode::BAD_REQUEST,
                "invalid_output_format",
                "Supported output formats: wav_24000, wav_16000, wav_22050, pcm_24000, pcm_16000, pcm_8000, ulaw_8000.",
            )
        })?,
        None => AudioOutputFormat::Wav24000,
    };

    let mut settings = explicit_settings.unwrap_or(profile.settings).clamped();
    if let Some(s) = speed_override {
        settings.speed = s;
    }
    if let Some(p) = pitch_override {
        settings.pitch_semitones = p;
    }
    settings = settings.clamped();

    let mut text = raw_text.to_owned();
    let mut dict_version = String::new();
    for id in dictionary_ids {
        if let Some(dict) = state.store.get_dictionary(id) {
            text = swar_text::apply_pronunciation_dictionary(&text, &dict.rules);
            dict_version.push_str(&dict.id);
            dict_version.push(':');
            dict_version.push_str(&dict.version_id);
            dict_version.push(';');
        }
    }

    let code_switch_hinglish = detected_lang == "hi-en"
        && text.chars().any(swar_text::is_devanagari)
        && text.chars().any(|c| c.is_ascii_alphabetic());

    Ok(ResolvedTtsRequest {
        text,
        engine_lang,
        detected_lang,
        base_voice: profile.base_voice,
        voice_id: profile.voice_id,
        settings,
        output_format,
        dict_version,
        code_switch_hinglish,
    })
}

async fn acquire_tts_permit(
    state: &AppState,
) -> Result<tokio::sync::OwnedSemaphorePermit, Response> {
    if state.tts_queue_wait.is_zero() {
        return state.tts_slots.clone().try_acquire_owned().map_err(|_| {
            error_response(
                StatusCode::TOO_MANY_REQUESTS,
                "tts_busy",
                "The local CPU speech engine is busy. Retry shortly.",
            )
        });
    }
    match tokio::time::timeout(
        state.tts_queue_wait,
        state.tts_slots.clone().acquire_owned(),
    )
    .await
    {
        Ok(Ok(permit)) => Ok(permit),
        _ => Err(error_response(
            StatusCode::TOO_MANY_REQUESTS,
            "tts_busy",
            "The local CPU speech engine queue is full. Retry shortly.",
        )),
    }
}

async fn synthesize_cached_chunk(
    state: &AppState,
    engine: Arc<dyn TtsBackend>,
    chunk_text: &str,
    req: &ResolvedTtsRequest,
    output_format: AudioOutputFormat,
) -> Result<(Bytes, CacheStatus, u64), Response> {
    let started = Instant::now();
    let cache_lang = if req.code_switch_hinglish {
        "hi-en:cs"
    } else {
        req.engine_lang
    };
    let key = AudioCache::key_for(
        chunk_text,
        cache_lang,
        &req.voice_id,
        output_format.as_str(),
        req.settings.speed.to_bits(),
        req.settings.pitch_semitones.to_bits(),
        &req.dict_version,
    );

    let permit = state
        .cache
        .acquire_or_wait(key)
        .await
        .map_err(|err| error_response(StatusCode::BAD_GATEWAY, "tts_failed", err))?;

    match permit {
        FlightPermit::Cached {
            audio,
            detected_language: _,
            status,
        } => {
            let elapsed_ms = started.elapsed().as_millis() as u64;
            match status {
                CacheStatus::Hit => state
                    .metrics
                    .record_tts_hit(chunk_text.chars().count(), elapsed_ms),
                CacheStatus::Coalesced => state
                    .metrics
                    .record_tts_coalesced(chunk_text.chars().count(), elapsed_ms),
                CacheStatus::Miss => {}
            }
            Ok((audio, status, elapsed_ms))
        }
        FlightPermit::Leader(leader) => {
            let slot_permit = match acquire_tts_permit(state).await {
                Ok(p) => p,
                Err(resp) => {
                    leader.complete_err("The local CPU speech engine is busy.".into());
                    return Err(resp);
                }
            };
            let synth_opts = SynthesisOptions {
                language: req.engine_lang.to_owned(),
                voice: req.base_voice.clone(),
                settings: req.settings,
                output_format,
            };
            let owned_text = chunk_text.to_owned();
            let code_switch = req.code_switch_hinglish;
            let clone_pair = state
                .clone_engine
                .clone()
                .zip(state.store.sample_path(&req.voice_id));
            let result = tokio::task::spawn_blocking(move || {
                let _permit = slot_permit;
                if let Some((clone_engine, ref_wav)) = clone_pair {
                    clone_engine.synthesize_cloned(&owned_text, &ref_wav, &synth_opts)
                } else {
                    engine.synthesize(&owned_text, &synth_opts, code_switch)
                }
            })
            .await;

            match result {
                Ok(Ok(wav)) => {
                    let bytes = Bytes::from(wav);
                    let elapsed_ms = started.elapsed().as_millis() as u64;
                    leader.complete_ok(bytes.clone(), req.detected_lang.clone());
                    state.metrics.record_tts_miss(
                        chunk_text.chars().count(),
                        elapsed_ms,
                        elapsed_ms,
                    );
                    Ok((bytes, CacheStatus::Miss, elapsed_ms))
                }
                Ok(Err(err)) => {
                    state.metrics.record_tts_error();
                    let msg = err.to_string();
                    leader.complete_err(msg.clone());
                    Err(error_response(
                        StatusCode::BAD_GATEWAY,
                        "tts_failed",
                        "Local speech synthesis failed. Check the model runtime logs.",
                    ))
                }
                Err(_) => {
                    state.metrics.record_tts_error();
                    leader.complete_err("synthesis task panicked".into());
                    Err(error_response(
                        StatusCode::BAD_GATEWAY,
                        "tts_failed",
                        "Local speech synthesis failed.",
                    ))
                }
            }
        }
    }
}

async fn execute_tts_response(state: AppState, req: ResolvedTtsRequest) -> Response {
    let Some(engine) = state.tts.clone() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "tts_not_configured",
            "Install Mithi Tiny and set SWARAI_MITHI_DIR.",
        );
    };

    let req_id = next_req_id(&state);
    let char_cost = req.text.chars().count();
    let (audio, cache_status, latency_ms) =
        match synthesize_cached_chunk(&state, engine, &req.text, &req, req.output_format).await {
            Ok(out) => out,
            Err(resp) => return resp,
        };

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, req.output_format.content_type())
        .header(header::CACHE_CONTROL, "no-store")
        .header("x-swarai-cache", cache_status.as_header())
        .header("x-swarai-latency-ms", latency_ms.to_string())
        .header("x-swarai-detected-language", &req.detected_lang)
        .header("x-character-cost", char_cost.to_string())
        .header("request-id", req_id)
        .body(Body::from(audio))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

pub async fn speech(State(state): State<AppState>, Json(request): Json<SpeechRequest>) -> Response {
    let dict_ids: Vec<String> = request
        .pronunciation_dictionary_id
        .into_iter()
        .filter(|s| !s.trim().is_empty())
        .collect();
    let resolved = match prepare_tts_request(
        &state,
        &request.text,
        &request.language,
        &request.voice,
        request.voice_settings,
        request.speed,
        request.pitch_semitones,
        request.output_format.as_deref(),
        &dict_ids,
    ) {
        Ok(r) => r,
        Err(resp) => return resp,
    };
    execute_tts_response(state, resolved).await
}

pub async fn elevenlabs_tts(
    State(state): State<AppState>,
    Path(voice_id): Path<String>,
    Query(query): Query<OutputFormatQuery>,
    Json(request): Json<ElevenLabsTtsRequest>,
) -> Response {
    let lang = request.language_code.as_deref().unwrap_or("auto");
    let dict_ids: Vec<String> = request
        .pronunciation_dictionary_locators
        .into_iter()
        .map(|l| l.pronunciation_dictionary_id)
        .collect();
    let resolved = match prepare_tts_request(
        &state,
        &request.text,
        lang,
        &voice_id,
        request.voice_settings,
        None,
        None,
        query.output_format.as_deref(),
        &dict_ids,
    ) {
        Ok(r) => r,
        Err(resp) => return resp,
    };
    execute_tts_response(state, resolved).await
}

pub async fn elevenlabs_tts_stream(
    State(state): State<AppState>,
    Path(voice_id): Path<String>,
    Query(query): Query<OutputFormatQuery>,
    Json(request): Json<ElevenLabsTtsRequest>,
) -> Response {
    let lang = request.language_code.as_deref().unwrap_or("auto");
    let dict_ids: Vec<String> = request
        .pronunciation_dictionary_locators
        .into_iter()
        .map(|l| l.pronunciation_dictionary_id)
        .collect();
    let resolved = match prepare_tts_request(
        &state,
        &request.text,
        lang,
        &voice_id,
        request.voice_settings,
        None,
        None,
        query.output_format.as_deref(),
        &dict_ids,
    ) {
        Ok(r) => r,
        Err(resp) => return resp,
    };

    let Some(engine) = state.tts.clone() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "tts_not_configured",
            "Install Mithi Tiny and set SWARAI_MITHI_DIR.",
        );
    };

    let sentences = swar_text::split_into_sentences(&resolved.text, STREAM_CHUNK_MAX_CHARS);
    if sentences.is_empty() {
        return error_response(
            StatusCode::BAD_REQUEST,
            "invalid_text",
            "Text must contain synthesizable content.",
        );
    }

    state.metrics.record_tts_stream_start();
    let req_id = next_req_id(&state);
    let out_fmt = resolved.output_format;
    let detected_lang = resolved.detected_lang.clone();
    let char_cost = resolved.text.chars().count();
    let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(4);

    // Synthesize each sentence chunk immediately into a bounded channel for low TTFA + backpressure.
    tokio::spawn(async move {
        let emit_wav_header = out_fmt.is_wav();
        let chunk_format = match out_fmt {
            AudioOutputFormat::Wav24000 => AudioOutputFormat::Pcm24000,
            AudioOutputFormat::Wav16000 => AudioOutputFormat::Pcm16000,
            AudioOutputFormat::Wav22050 => AudioOutputFormat::Wav22050,
            other => other,
        };

        if emit_wav_header {
            // Streaming RIFF header with unknown length placeholder (0xFFFFFFFF).
            let hdr = audio::wav_header_i16(out_fmt.sample_rate_hz(), u32::MAX);
            if tx.send(Ok(Bytes::copy_from_slice(&hdr))).await.is_err() {
                return;
            }
        }

        for sentence in sentences {
            match synthesize_cached_chunk(
                &state,
                engine.clone(),
                &sentence,
                &resolved,
                chunk_format,
            )
            .await
            {
                Ok((bytes, _, _)) => {
                    let payload = if emit_wav_header
                        && chunk_format.is_wav()
                        && bytes.len() > 44
                        && &bytes[0..4] == b"RIFF"
                    {
                        bytes.slice(44..)
                    } else {
                        bytes
                    };
                    if tx.send(Ok(payload)).await.is_err() {
                        break;
                    }
                }
                Err(_) => {
                    let _ = tx
                        .send(Err(std::io::Error::other("streaming synthesis failed")))
                        .await;
                    break;
                }
            }
        }
    });

    let body_stream = stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    });

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, out_fmt.content_type())
        .header(header::CACHE_CONTROL, "no-store")
        .header("x-swarai-streaming", "true")
        .header("x-swarai-detected-language", detected_lang)
        .header("x-character-cost", char_cost.to_string())
        .header("request-id", req_id)
        .body(Body::from_stream(body_stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

#[derive(Debug, Deserialize)]
struct WsStreamInputMsg {
    #[serde(default)]
    text: String,
    #[serde(default)]
    language_code: Option<String>,
    #[serde(default)]
    voice_settings: Option<VoiceSettings>,
    #[serde(default)]
    pronunciation_dictionary_id: Option<String>,
    #[serde(default)]
    try_trigger_generation: bool,
    #[serde(default)]
    flush: bool,
}

#[derive(Debug, Serialize)]
struct WsStreamOutputMsg {
    #[serde(skip_serializing_if = "Option::is_none")]
    audio: Option<String>,
    #[serde(rename = "isFinal")]
    is_final: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    cache: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    output_format: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    latency_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

pub async fn ws_tts_stream_input(
    State(state): State<AppState>,
    Path(voice_id): Path<String>,
    Query(query): Query<OutputFormatQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    let format = query
        .output_format
        .as_deref()
        .and_then(AudioOutputFormat::parse)
        .unwrap_or(AudioOutputFormat::Pcm24000);
    if state.store.get_voice(&voice_id).is_none() {
        return error_response(StatusCode::NOT_FOUND, "voice_not_found", "Voice not found.");
    }
    ws.on_upgrade(move |socket| handle_ws_stream_input(socket, state, voice_id, format))
}

async fn handle_ws_stream_input(
    mut socket: WebSocket,
    state: AppState,
    voice_id: String,
    format: AudioOutputFormat,
) {
    state.metrics.ws_opened();
    let mut buffer = String::new();
    let mut active_lang = "auto".to_owned();
    let mut active_settings: Option<VoiceSettings> = None;
    let mut active_dict: Option<String> = None;

    while let Some(Ok(msg)) = socket.recv().await {
        match msg {
            Message::Text(raw) => {
                let Ok(parsed) = serde_json::from_str::<WsStreamInputMsg>(&raw) else {
                    let _ = send_ws_json(
                        &mut socket,
                        &WsStreamOutputMsg {
                            audio: None,
                            is_final: false,
                            cache: None,
                            language: None,
                            output_format: None,
                            latency_ms: None,
                            error: Some("invalid JSON payload".into()),
                        },
                    )
                    .await;
                    continue;
                };

                if let Some(lang) = parsed.language_code {
                    active_lang = lang;
                }
                if parsed.voice_settings.is_some() {
                    active_settings = parsed.voice_settings;
                }
                if parsed.pronunciation_dictionary_id.is_some() {
                    active_dict = parsed.pronunciation_dictionary_id;
                }

                let is_eos = parsed.text.is_empty();
                if !is_eos {
                    buffer.push_str(&parsed.text);
                }

                let ready_chunks = if is_eos || parsed.flush || parsed.try_trigger_generation {
                    let mut all = swar_text::split_into_sentences(&buffer, STREAM_CHUNK_MAX_CHARS);
                    if !is_eos && !parsed.flush && all.len() == 1 {
                        let ends_cleanly = buffer
                            .trim_end()
                            .ends_with(['.', '?', '!', '।', '॥', ';', '\n']);
                        if !ends_cleanly && buffer.chars().count() < STREAM_CHUNK_MAX_CHARS {
                            all.clear();
                        }
                    }
                    if !all.is_empty() {
                        buffer.clear();
                    }
                    all
                } else {
                    Vec::new()
                };

                if !ready_chunks.is_empty() {
                    let Some(engine) = state.tts.clone() else {
                        let _ = send_ws_json(
                            &mut socket,
                            &WsStreamOutputMsg {
                                audio: None,
                                is_final: true,
                                cache: None,
                                language: None,
                                output_format: None,
                                latency_ms: None,
                                error: Some("TTS engine is not configured".into()),
                            },
                        )
                        .await;
                        break;
                    };

                    let dict_ids: Vec<String> = active_dict.iter().cloned().collect();
                    for chunk in ready_chunks {
                        let resolved = match prepare_tts_request(
                            &state,
                            &chunk,
                            &active_lang,
                            &voice_id,
                            active_settings,
                            None,
                            None,
                            Some(format.as_str()),
                            &dict_ids,
                        ) {
                            Ok(r) => r,
                            Err(_) => {
                                let _ = send_ws_json(
                                    &mut socket,
                                    &WsStreamOutputMsg {
                                        audio: None,
                                        is_final: false,
                                        cache: None,
                                        language: None,
                                        output_format: None,
                                        latency_ms: None,
                                        error: Some("invalid synthesis parameters".into()),
                                    },
                                )
                                .await;
                                continue;
                            }
                        };

                        match synthesize_cached_chunk(
                            &state,
                            engine.clone(),
                            &resolved.text,
                            &resolved,
                            format,
                        )
                        .await
                        {
                            Ok((bytes, cache_status, latency_ms)) => {
                                let encoded =
                                    base64::engine::general_purpose::STANDARD.encode(&bytes);
                                if send_ws_json(
                                    &mut socket,
                                    &WsStreamOutputMsg {
                                        audio: Some(encoded),
                                        is_final: false,
                                        cache: Some(cache_status.as_header()),
                                        language: Some(resolved.detected_lang),
                                        output_format: Some(format.as_str()),
                                        latency_ms: Some(latency_ms),
                                        error: None,
                                    },
                                )
                                .await
                                .is_err()
                                {
                                    state.metrics.ws_closed();
                                    return;
                                }
                            }
                            Err(_) => {
                                let _ = send_ws_json(
                                    &mut socket,
                                    &WsStreamOutputMsg {
                                        audio: None,
                                        is_final: false,
                                        cache: None,
                                        language: None,
                                        output_format: None,
                                        latency_ms: None,
                                        error: Some("synthesis failed".into()),
                                    },
                                )
                                .await;
                            }
                        }
                    }
                }

                if is_eos {
                    let _ = send_ws_json(
                        &mut socket,
                        &WsStreamOutputMsg {
                            audio: None,
                            is_final: true,
                            cache: None,
                            language: None,
                            output_format: Some(format.as_str()),
                            latency_ms: None,
                            error: None,
                        },
                    )
                    .await;
                    break;
                }
            }
            Message::Ping(p) => {
                if socket.send(Message::Pong(p)).await.is_err() {
                    break;
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    state.metrics.ws_closed();
}

async fn send_ws_json<T: Serialize>(socket: &mut WebSocket, msg: &T) -> Result<(), ()> {
    let text = serde_json::to_string(msg).map_err(|_| ())?;
    socket
        .send(Message::Text(text.into()))
        .await
        .map_err(|_| ())
}

pub async fn ws_realtime(State(state): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |mut socket| async move {
        state.metrics.ws_opened();
        let _ = send_ws_json(
            &mut socket,
            &serde_json::json!({
                "type": "session.ready",
                "service": "swarai-api",
                "tts_configured": state.tts.is_some(),
                "stt_configured": state.recognizer.is_some(),
            }),
        )
        .await;

        while let Some(Ok(msg)) = socket.recv().await {
            if let Message::Text(raw) = msg {
                let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
                    let _ = send_ws_json(
                        &mut socket,
                        &serde_json::json!({ "type": "error", "message": "invalid JSON" }),
                    )
                    .await;
                    continue;
                };
                match val.get("type").and_then(|v| v.as_str()).unwrap_or("") {
                    "ping" => {
                        let _ = send_ws_json(&mut socket, &serde_json::json!({ "type": "pong" })).await;
                    }
                    "tts" => {
                        let text = val.get("text").and_then(|v| v.as_str()).unwrap_or("");
                        let voice = val.get("voice").and_then(|v| v.as_str()).unwrap_or("charvi");
                        let language = val.get("language").and_then(|v| v.as_str()).unwrap_or("auto");
                        let format = val
                            .get("output_format")
                            .and_then(|v| v.as_str())
                            .unwrap_or("pcm_24000");
                        let Some(engine) = state.tts.clone() else {
                            let _ = send_ws_json(
                                &mut socket,
                                &serde_json::json!({ "type": "error", "error": "tts_not_configured" }),
                            )
                            .await;
                            continue;
                        };
                        let resolved = match prepare_tts_request(
                            &state,
                            text,
                            language,
                            voice,
                            None,
                            None,
                            None,
                            Some(format),
                            &[],
                        ) {
                            Ok(r) => r,
                            Err(_) => {
                                let _ = send_ws_json(
                                    &mut socket,
                                    &serde_json::json!({ "type": "error", "error": "invalid_tts_request" }),
                                )
                                .await;
                                continue;
                            }
                        };
                        match synthesize_cached_chunk(
                            &state,
                            engine,
                            &resolved.text,
                            &resolved,
                            resolved.output_format,
                        )
                        .await
                        {
                            Ok((bytes, cache, latency_ms)) => {
                                let encoded =
                                    base64::engine::general_purpose::STANDARD.encode(&bytes);
                                let _ = send_ws_json(
                                    &mut socket,
                                    &serde_json::json!({
                                        "type": "audio",
                                        "audio": encoded,
                                        "output_format": resolved.output_format.as_str(),
                                        "language": resolved.detected_lang,
                                        "cache": cache.as_header(),
                                        "latency_ms": latency_ms,
                                    }),
                                )
                                .await;
                            }
                            Err(_) => {
                                let _ = send_ws_json(
                                    &mut socket,
                                    &serde_json::json!({ "type": "error", "error": "tts_failed" }),
                                )
                                .await;
                            }
                        }
                    }
                    _ => {
                        let _ = send_ws_json(
                            &mut socket,
                            &serde_json::json!({ "type": "error", "message": "unsupported event type" }),
                        )
                        .await;
                    }
                }
            } else if matches!(msg, Message::Close(_)) {
                break;
            }
        }
        state.metrics.ws_closed();
    })
}

async fn run_stt(
    state: AppState,
    audio: Bytes,
    language: LanguageMode,
    prompt: Option<String>,
    include_scribe_aliases: bool,
) -> Response {
    let started = Instant::now();
    let metadata = match validate_pcm_wav(&audio, MAX_AUDIO_BYTES, MAX_AUDIO_DURATION_MS) {
        Ok(metadata) => metadata,
        Err(SwarError::InvalidRequest(_)) => {
            return error_response(
                StatusCode::BAD_REQUEST,
                "invalid_audio",
                "Audio must be valid 16-bit PCM mono/stereo WAV, 8–48 kHz, up to 10 minutes and 25 MiB.",
            );
        }
        Err(_) => {
            return error_response(
                StatusCode::BAD_REQUEST,
                "invalid_audio",
                "The uploaded WAV file could not be validated.",
            );
        }
    };

    let Some(recognizer) = state.recognizer.clone() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "stt_not_configured",
            "No speech-recognition model is configured. Install a supported STT backend first.",
        );
    };

    let permit = match state.stt_slots.clone().try_acquire_owned() {
        Ok(permit) => permit,
        Err(_) => {
            return error_response(
                StatusCode::TOO_MANY_REQUESTS,
                "stt_busy",
                "The local CPU recognition engine is busy. Retry shortly.",
            );
        }
    };

    let options = RecognitionOptions {
        language,
        prompt,
        timestamps: true,
    };
    let audio_vec = audio.to_vec();
    let result = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        recognizer.recognize(&audio_vec, &options)
    })
    .await;

    match result {
        Ok(Ok(mut transcription)) => {
            if transcription.duration_ms.is_none() {
                transcription.duration_ms = Some(metadata.duration_ms);
            }
            state.metrics.record_stt_ok(
                transcription.duration_ms.unwrap_or(metadata.duration_ms),
                started.elapsed().as_millis() as u64,
            );
            if include_scribe_aliases {
                let payload = serde_json::json!({
                    "text": transcription.text,
                    "language": transcription.language,
                    "language_code": transcription.language,
                    "segments": transcription.segments,
                    "duration_ms": transcription.duration_ms,
                    "model": transcription.model,
                });
                (StatusCode::OK, Json(payload)).into_response()
            } else {
                (StatusCode::OK, Json(transcription)).into_response()
            }
        }
        Ok(Err(SwarError::InvalidRequest(_))) => {
            state.metrics.record_stt_error();
            error_response(
                StatusCode::BAD_REQUEST,
                "invalid_audio",
                "The recognition backend rejected the audio input.",
            )
        }
        _ => {
            state.metrics.record_stt_error();
            error_response(
                StatusCode::BAD_GATEWAY,
                "stt_failed",
                "Speech recognition failed. Check the model runtime logs.",
            )
        }
    }
}

/// Accepts a raw PCM WAV body (backwards-compatible SwarAI endpoint).
pub async fn transcriptions(
    State(state): State<AppState>,
    headers: HeaderMap,
    audio: Bytes,
) -> Response {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    if !matches!(
        content_type.split(';').next().unwrap_or("").trim(),
        "audio/wav" | "audio/x-wav"
    ) {
        return error_response(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_audio_type",
            "Send an uncompressed WAV file with Content-Type audio/wav.",
        );
    }

    let language = match parse_stt_language(
        headers
            .get("x-swarai-language")
            .and_then(|value| value.to_str().ok()),
    ) {
        Ok(language) => language,
        Err(response) => return response,
    };

    let prompt = headers
        .get("x-swarai-prompt")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if prompt.is_some_and(|value| value.chars().count() > 500) {
        return error_response(
            StatusCode::BAD_REQUEST,
            "prompt_too_long",
            "X-SwarAI-Prompt must not exceed 500 characters.",
        );
    }

    run_stt(state, audio, language, prompt.map(str::to_owned), false).await
}

/// ElevenLabs Scribe-compatible STT endpoint supporting raw WAV or multipart/form-data.
pub async fn elevenlabs_stt(
    State(state): State<AppState>,
    headers: HeaderMap,
    req: axum::extract::Request,
) -> Response {
    let ct = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    if ct.starts_with("multipart/form-data") {
        let Ok(mut mp) =
            <Multipart as axum::extract::FromRequest<AppState>>::from_request(req, &state).await
        else {
            return error_response(
                StatusCode::BAD_REQUEST,
                "invalid_multipart",
                "Could not parse multipart transcription request.",
            );
        };
        let mut audio: Option<Bytes> = None;
        let mut language_raw: Option<String> = None;
        let mut prompt_raw: Option<String> = None;

        while let Ok(Some(field)) = mp.next_field().await {
            let name = field.name().unwrap_or("").to_owned();
            if name == "file" || name == "audio" {
                match field.bytes().await {
                    Ok(bytes) if bytes.len() <= MAX_AUDIO_BYTES => audio = Some(bytes),
                    _ => {
                        return error_response(
                            StatusCode::BAD_REQUEST,
                            "invalid_audio",
                            "Audio exceeds 25 MiB or could not be read.",
                        );
                    }
                }
            } else if let Ok(text) = field.text().await {
                match name.as_str() {
                    "language_code" | "language" => language_raw = Some(text),
                    "prompt" => prompt_raw = Some(text),
                    _ => {}
                }
            }
        }

        let Some(audio) = audio else {
            return error_response(
                StatusCode::BAD_REQUEST,
                "invalid_audio",
                "Multipart upload must include a 'file' WAV field.",
            );
        };
        let language = match parse_stt_language(language_raw.as_deref()) {
            Ok(l) => l,
            Err(resp) => return resp,
        };
        let prompt = prompt_raw
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        if prompt.as_ref().is_some_and(|p| p.chars().count() > 500) {
            return error_response(
                StatusCode::BAD_REQUEST,
                "prompt_too_long",
                "prompt must not exceed 500 characters.",
            );
        }
        return run_stt(state, audio, language, prompt, true).await;
    }

    if !matches!(
        ct.split(';').next().unwrap_or("").trim(),
        "audio/wav" | "audio/x-wav"
    ) {
        return error_response(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_audio_type",
            "Send audio/wav or multipart/form-data with a WAV 'file' field.",
        );
    }

    let Ok(audio) = axum::body::to_bytes(req.into_body(), MAX_AUDIO_BYTES).await else {
        return error_response(
            StatusCode::PAYLOAD_TOO_LARGE,
            "payload_too_large",
            "Audio exceeds 25 MiB limit.",
        );
    };
    let language = match parse_stt_language(
        headers
            .get("x-swarai-language")
            .and_then(|value| value.to_str().ok()),
    ) {
        Ok(l) => l,
        Err(resp) => return resp,
    };
    let prompt = headers
        .get("x-swarai-prompt")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);

    run_stt(state, audio, language, prompt, true).await
}
