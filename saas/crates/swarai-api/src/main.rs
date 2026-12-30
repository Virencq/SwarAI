mod identity;
mod advanced;
mod adaptive;
mod tts_runtime;
mod cache;
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, FromRequest, Multipart, Path, Query, Request, State},
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::{env, net::SocketAddr, sync::Arc, time::Duration};
use swarai_core::{
    validate_pcm_wav, LanguageMode, RecognitionOptions, SpeechRecognizer, SwarError,
    Transcription,
};
use swarai_models::{FasterWhisperRecognizer, MithiTiny, SherpaRecognizer, WhisperRecognizer, WhisperServerConfig};
use tokio::sync::Semaphore;

const MAX_AUDIO_BYTES: usize = 25 * 1024 * 1024;
const MAX_AUDIO_DURATION_MS: u64 = 10 * 60 * 1000;

#[derive(Clone)]
struct AppState {
    advanced: advanced::Advanced,
    adaptive_delivery: bool,
    mithi: Option<MithiTiny>,
    recognizer: Option<Arc<dyn SpeechRecognizer>>,
    stt_engine: &'static str,
    stt_slots: Arc<Semaphore>,
    tts_slots: Arc<Semaphore>,
    sessions: swarai_core::pipeline::SessionPool,
    session_max_age: Duration,
    session_idle_timeout: Duration,
    vad_config: swarai_core::vad::VadConfig,
    browser_tickets: Arc<std::sync::Mutex<BrowserTickets>>,
    llm: Option<Arc<dyn swarai_core::pipeline::ReplyProvider>>,
    metrics: Arc<RuntimeMetrics>,
    tts_metrics: Arc<tts_runtime::TtsMetrics>,
    audio_cache: cache::AudioCache,
    identity: Option<Arc<std::sync::Mutex<rusqlite::Connection>>>,
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    service: &'static str,
    version: &'static str,
    tts_configured: bool,
    tts_loaded: Option<bool>,
    tts_languages: Vec<&'static str>,
    stt_configured: bool,
    tts_engine: &'static str,
    stt_engine: &'static str,
    llm_configured: bool,
    identity_configured: bool,
    tts_cache_entries: usize,
    tts_cache_bytes: usize,
    tts_cache_budget_bytes: usize,
}

#[derive(Debug, Deserialize)]
struct SpeechRequest {
    #[serde(alias = "input")]
    text: String,
    #[serde(default)]
    language: Option<String>,
    #[serde(default = "default_voice")]
    voice: String,
    #[serde(alias = "model_id")]
    model: Option<String>,
    response_format: Option<String>,
    speed: Option<f32>,
    sample_rate: Option<u32>,
    #[serde(default)]
    stream: bool,
    /// Explicit opt-in; authenticated namespace only, never default for personal content.
    #[serde(default)]
    cache: bool,
    // Optional caller-provided previous customer transcript, never persisted.
    delivery_context: Option<String>,
    // Optional explicit delivery preset; native support varies by voice.
    delivery_style: Option<String>,
}

const TTS_MODEL: &str = "swarai-tts";
const STT_MODEL: &str = "swarai-stt";

fn wav_to_pcm24(wav: &[u8], rate: u32) -> Result<Vec<u8>, SwarError> {
    use swarai_core::audio::{extract_pcm_i16, resample_linear, encode_pcm_i16_into};
    if !(8000..=48000).contains(&rate) {
        return Err(SwarError::InvalidRequest("invalid PCM sample rate".into()));
    }
    let mono = extract_pcm_i16(wav)?;
    // Preserve the existing floor-duration contract and output size limit.
    let frames = (mono.samples.len() as u64 * u64::from(rate) / u64::from(mono.sample_rate_hz)) as usize;
    if frames == 0 || frames > MAX_AUDIO_BYTES / 2 {
        return Err(SwarError::InvalidRequest("PCM output exceeds limit".into()));
    }
    let mut samples = resample_linear(&mono.samples, mono.sample_rate_hz, rate);
    samples.truncate(frames);
    let mut pcm = Vec::with_capacity(samples.len() * 2);
    encode_pcm_i16_into(&samples, &mut pcm);
    Ok(pcm)
}

fn model_card(id: &str) -> serde_json::Value {
    serde_json::json!({"id":id,"object":"model","created":0,"owned_by":"swarai"})
}

fn available_models(state: &AppState) -> Vec<serde_json::Value> {
    let mut data = Vec::new();
    if state.mithi.is_some() { data.push(model_card(TTS_MODEL)); }
    if state.recognizer.is_some() { data.push(model_card(STT_MODEL)); }
    data
}

async fn models(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({"object":"list","data":available_models(&state)}))
}

async fn model_detail(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if (id == TTS_MODEL && state.mithi.is_some()) || (id == STT_MODEL && state.recognizer.is_some()) {
        Json(model_card(&id)).into_response()
    } else {
        error_response(StatusCode::NOT_FOUND, "model_not_found", "Model is not configured.")
    }
}

async fn audio_models(State(state): State<AppState>) -> Json<serde_json::Value> {
    let mut data = Vec::new();
    if let Some(engine) = &state.mithi {
        data.push(serde_json::json!({"id":TTS_MODEL,"task":"text-to-speech",
            "engine":engine.engine_name(),"loaded":engine.worker_loaded(),
            "languages":engine.supported_languages("charvi"),"formats":["wav","pcm"],"native_streaming":false,
            "phrase_streaming_pcm":true,"single_checkpoint":engine.engine_name()=="mithi-edge"}));
    }
    if state.recognizer.is_some() {
        let zipformer = state.stt_engine == "zipformer";
        data.push(serde_json::json!({"id":STT_MODEL,"task":"automatic-speech-recognition",
            "engine":state.stt_engine,"loaded":null,
            "languages":if zipformer { vec!["en"] } else if state.stt_engine == "omnilingual" {
                swarai_core::language::EDGE_LANGUAGES.to_vec()
            } else { vec!["en","hi"] },
            "language_detection":if state.stt_engine == "omnilingual" {"transcript_script_heuristic"} else {"provider"},
            "formats":["json","text","verbose_json"],"native_http_streaming":false,
            "vocabulary_hint_supported":matches!(state.stt_engine,"whisper" | "faster-whisper")}));
    }
    Json(serde_json::json!({"object":"list","data":data}))
}

#[test]
fn openai_speech_accepts_input_and_pcm() {
    let request: SpeechRequest = serde_json::from_value(serde_json::json!({"input":"Hello","model":TTS_MODEL,"voice":"satvik","response_format":"pcm"})).unwrap();
    assert_eq!(request.text,"Hello");
    assert_eq!(request.response_format.as_deref(),Some("pcm"));
    assert!(request.language.is_none());
    assert!(!request.stream);
    assert!(!request.cache);
    let options: SpeechRequest = serde_json::from_value(serde_json::json!({"text":"Hello","response_format":"ulaw","cache":true})).unwrap();
    assert!(options.cache);
    assert_eq!(options.response_format.as_deref(), Some("ulaw"));
    let streaming: SpeechRequest = serde_json::from_value(serde_json::json!({"input":"வணக்கம்","language":"ta","response_format":"pcm","sample_rate":8000,"stream":true})).unwrap();
    assert!(streaming.stream);
    let wav = utterance_wav(&vec![1000;16000]);
    let pcm = wav_to_pcm24(&wav,24000).unwrap();
    assert_eq!(pcm.len(),48000);
    assert_eq!(i16::from_le_bytes([pcm[0],pcm[1]]),1000);
}

#[derive(Serialize)]
struct ErrorResponse {
    error: &'static str,
    message: &'static str,
}

fn default_language() -> String {
    "hi".to_owned()
}

fn default_voice() -> String {
    "charvi".to_owned()
}

fn bounded_seconds_from_env(name: &str, default: u64, minimum: u64, maximum: u64) -> Result<u64, Box<dyn std::error::Error>> {
    let raw = match std::env::var_os(name) {
        Some(value) => value.into_string().map_err(|_| format!("{name} must be valid UTF-8"))?,
        None => return Ok(default),
    };
    let value = raw.parse::<u64>().map_err(|_| format!("{name} must be an integer"))?;
    if !(minimum..=maximum).contains(&value) {
        return Err(format!("{name} must be between {minimum} and {maximum}").into());
    }
    Ok(value)
}

fn error_response(status: StatusCode, error: &'static str, message: &'static str) -> Response {
    (status, Json(ErrorResponse { error, message })).into_response()
}

fn parse_language(value: Option<&str>) -> Result<LanguageMode, Response> {
    match value.unwrap_or("auto").trim().to_ascii_lowercase().as_str() {
        "auto" => Ok(LanguageMode::Auto),
        "hindi_in" => Ok(LanguageMode::HindiIn),
        "english_in" => Ok(LanguageMode::EnglishIn),
        "hinglish_in" => Ok(LanguageMode::HinglishIn),
        _ => Err(error_response(
            StatusCode::BAD_REQUEST,
            "invalid_language",
            "X-SwarAI-Language must be auto, hindi_in, english_in, or hinglish_in.",
        )),
    }
}

async fn studio() -> Html<&'static str> {
    Html(include_str!("../../../web/index.html"))
}

async fn landing_page(require_auth: bool) -> Response {
    if require_auth {
        axum::response::Redirect::to("/developers").into_response()
    } else {
        studio().await.into_response()
    }
}

#[tokio::test]
async fn authenticated_landing_page_routes_to_customer_sign_in() {
    let response = landing_page(true).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(response.headers().get(header::LOCATION).unwrap().to_str().unwrap(), "/developers");
    assert_eq!(landing_page(false).await.status(), StatusCode::OK);
    assert_eq!(studio().await.into_response().status(), StatusCode::OK);
}


async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        service: "swarai-api",
        version: env!("CARGO_PKG_VERSION"),
        tts_configured: state.mithi.is_some(),
        tts_loaded: state.mithi.as_ref().and_then(|e| e.worker_loaded()),
        tts_languages: state.mithi.as_ref().map(|e|e.supported_languages("charvi").to_vec()).unwrap_or_default(),
        stt_configured: state.recognizer.is_some(),
        tts_engine: state.mithi.as_ref().map_or("disabled", |e| e.engine_name()),
        stt_engine: state.stt_engine,
        llm_configured: state.llm.is_some(),
        identity_configured: state.identity.is_some(),
        tts_cache_entries: state.audio_cache.entry_count(),
        tts_cache_bytes: state.audio_cache.used_bytes(),
        tts_cache_budget_bytes: state.audio_cache.max_bytes(),
    })
}

// Readiness is deliberately separate from liveness and voice quality acceptance.
async fn readiness(State(state): State<AppState>) -> Response {
    let database_ready = match state.identity {
        Some(db) => matches!(
            tokio::task::spawn_blocking(move || {
                let db = db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
                db.query_row("SELECT 1", [], |row| row.get::<_, i64>(0))
            }).await,
            Ok(Ok(1))
        ),
        None => false,
    };
    let model_ready = state.mithi.as_ref().is_some_and(|e| !matches!(e.engine_name(), "mithi-edge" | "kitten-pico") || e.worker_loaded() != Some(false));
    let ready = readiness_gate(model_ready, state.recognizer.is_some(), database_ready);
    let status = if ready { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    (status, Json(serde_json::json!({"status": if ready {"ready"} else {"not_ready"}}))).into_response()
}

fn readiness_gate(tts: bool, stt: bool, database: bool) -> bool {
    tts && stt && database
}

fn parse_auth_required(value: Option<&str>) -> Result<bool, &'static str> {
    match value {
        None | Some("false") => Ok(false),
        Some("true") => Ok(true),
        _ => Err("SWARAI_REQUIRE_AUTH must be true or false"),
    }
}

fn valid_operator_key(key: &str) -> bool {
    (32..=256).contains(&key.len()) &&
        key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod release_guard_tests {
    use super::*;
    #[test]
    fn readiness_requires_every_dependency() {
        assert!(readiness_gate(true, true, true));
        for (tts, stt, db) in [(false,true,true),(true,false,true),(true,true,false)] {
            assert!(!readiness_gate(tts, stt, db));
        }
    }
    #[test]
    fn auth_configuration_rejects_malformed_values() {
        assert_eq!(parse_auth_required(None), Ok(false));
        assert_eq!(parse_auth_required(Some("true")), Ok(true));
        assert!(parse_auth_required(Some("1")).is_err());
        assert!(parse_auth_required(Some("")).is_err());
        assert!(valid_operator_key(&"a".repeat(32)));
        assert!(!valid_operator_key(&"a".repeat(31)));
        assert!(!valid_operator_key(&format!("{} ", "a".repeat(32))));
    }
}

async fn speech(
    State(state): State<AppState>,
    principal: Option<axum::Extension<TenantPrincipal>>,
    headers: HeaderMap,
    Json(request): Json<SpeechRequest>,
) -> Response {
    let started = std::time::Instant::now();
    if request.text.trim().is_empty() || request.text.chars().count() > 4000 {
        return error_response(
            StatusCode::BAD_REQUEST,
            "invalid_text",
            "Text must contain between 1 and 4000 characters.",
        );
    }
    if request.model.as_deref().is_some_and(|model| model != TTS_MODEL) {
        return error_response(StatusCode::BAD_REQUEST,"invalid_model","Use swarai-tts.");
    }
    let format = request.response_format.as_deref().unwrap_or("wav");
    if !matches!(format, "wav" | "pcm" | "ulaw") {
        return error_response(StatusCode::BAD_REQUEST,"unsupported_format","Use wav, pcm or ulaw (8 kHz G.711).");
    }
    if request.speed.is_some_and(|s| !(0.85..=1.15).contains(&s)) || request.delivery_context.as_ref().is_some_and(|v| v.len() > 16000) {
        return error_response(StatusCode::BAD_REQUEST,"invalid_delivery","Speed must be 0.85–1.15 and delivery context at most 16000 bytes.");
    }
    let explicit_style = match request.delivery_style.as_deref() {
        Some(name) => match adaptive::Delivery::parse(name) {
            Some(style) => Some(style),
            None => return error_response(StatusCode::BAD_REQUEST,"invalid_delivery_style","Use neutral, calm, clear, concise, warm, or empathetic."),
        },
        None => None,
    };
    let rate = request.sample_rate.unwrap_or(if format == "ulaw" { 8000 } else { 24000 });
    if !(8000..=48000).contains(&rate) || (format == "wav" && request.sample_rate.is_some()) {
        return error_response(StatusCode::BAD_REQUEST,"unsupported_sample_rate","PCM rate must be 8–48 kHz; WAV retains native rate.");
    }
    if format == "ulaw" && rate != 8000 {
        return error_response(StatusCode::BAD_REQUEST,"unsupported_sample_rate","G.711 mu-law requires 8000 Hz.");
    }
    if request.stream && format != "pcm" {
        return error_response(StatusCode::BAD_REQUEST,"unsupported_streaming_format","Streaming requires response_format=pcm.");
    }
    if !VOICE_CATALOG.iter().any(|voice| voice.id == request.voice) || state.mithi.as_ref().is_some_and(|engine| !engine.supports_voice(&request.voice)) {
        return error_response(
            StatusCode::BAD_REQUEST,
            "invalid_voice",
            "Select a supported voice from /v1/voices.",
        );
    }

    if let Some(db) = state.identity.clone() {
        let voice = request.voice.clone();
        let enabled = tokio::task::spawn_blocking(move || {
            let db = db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
            Ok::<bool, rusqlite::Error>(identity::voice_settings(&db)?.iter().any(|v| v.voice_id == voice && v.enabled))
        }).await;
        match enabled {
            Ok(Ok(true)) => (),
            Ok(Ok(false)) => return error_response(StatusCode::BAD_REQUEST, "voice_disabled", "Select an enabled voice."),
            _ => return error_response(StatusCode::SERVICE_UNAVAILABLE, "voice_registry_unavailable", "Voice registry unavailable."),
        }
    }

    let Some(engine) = state.mithi else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "tts_not_configured",
            "Configure a local TTS model (Kitten Pico, Mithi Edge, Mithi, Kokoro or Indic).",
        );
    };

    let plan = match tts_runtime::route(&request.text, request.language.as_deref(), &engine, &request.voice, request.stream) {
        Ok(plan) => plan,
        Err(response) => return response,
    };
    let style = explicit_style.unwrap_or_else(|| {
        if state.adaptive_delivery {
            request.delivery_context.as_deref().map(adaptive::select).unwrap_or_default()
        } else { adaptive::Delivery::Neutral }
    });
    let suggested = style.speed(false);
    let speed = request.speed.unwrap_or(if engine.supports_speed(&request.voice) { suggested } else { 1.0 });
    if speed != 1.0 && !engine.supports_speed(&request.voice) {
        return error_response(StatusCode::BAD_REQUEST,"unsupported_speed","This voice only supports speed 1.0.");
    }
    // Cache is explicit, memory-only, and separated by authenticated organization.
    // Never use it for anonymous, streaming, or ticket-only requests.
    let cache_scope = principal.map(|p| format!("tenant:{}", p.0.organization_id))
        .or_else(|| operator_authorized(&headers).then(|| "operator".to_owned()));
    let cache_key = if request.cache && !request.stream && state.audio_cache.max_bytes() > 0 {
        cache_scope.as_ref().map(|scope| {
            let route = serde_json::json!([scope, engine.voice_engine(&request.voice), &plan.segments]);
            cache::AudioCache::key_for(&route.to_string(), plan.language, &request.voice,
                &format!("{format}:{rate}"), speed.to_bits(), 0, "")
        })
    } else { None };
    let flight = if let Some(key) = cache_key {
        match state.audio_cache.acquire_or_wait(key).await {
            Ok(cache::FlightPermit::Cached { audio, status, .. }) => {
                let elapsed = started.elapsed().as_millis() as u64;
                return tts_runtime::response_builder(plan.language, engine.voice_engine(&request.voice), speed, rate,
                    format != "wav", format == "ulaw", elapsed, false)
                    .header("x-swarai-cache", status.as_header())
                    .body(axum::body::Body::from(audio))
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
            }
            Ok(cache::FlightPermit::Leader(leader)) => Some(leader),
            Err(_) => return error_response(StatusCode::SERVICE_UNAVAILABLE,"tts_busy","Synthesis unavailable. Retry shortly."),
        }
    } else { None };
    let permit = match state.tts_slots.clone().try_acquire_owned() {
        Ok(permit) => permit,
        Err(_) => {
            return error_response(
                StatusCode::TOO_MANY_REQUESTS,
                "tts_busy",
                "The local CPU speech engine is busy. Retry shortly.",
            );
        }
    };

    tts_runtime::SynthesisJob { engine, plan, voice: request.voice, speed,
        pcm: format != "wav", ulaw: format == "ulaw", rate, streaming: request.stream, permit, flight,
        stats: state.tts_metrics, metrics: state.metrics, started }.respond().await
}

/// Small compatibility adapter; reuses the same authorization, voice policy,
/// model, output validation, cache and inference slots as native speech.
#[derive(Deserialize, Default)]
struct CompatOutputQuery { output_format: Option<String> }

fn compat_output_format(value: Option<&str>, stream: bool) -> Option<(&'static str, Option<u32>)> {
    match value.unwrap_or(if stream { "pcm_24000" } else { "wav" }) {
        "wav" if !stream => Some(("wav", None)),
        "pcm_8000" => Some(("pcm", Some(8000))),
        "pcm_16000" => Some(("pcm", Some(16000))),
        "pcm_24000" => Some(("pcm", Some(24000))),
        "ulaw_8000" if !stream => Some(("ulaw", Some(8000))),
        _ => None,
    }
}

async fn compat_speech(
    State(state): State<AppState>, Path(voice): Path<String>,
    Query(query): Query<CompatOutputQuery>, principal: Option<axum::Extension<TenantPrincipal>>,
    headers: HeaderMap, Json(mut request): Json<SpeechRequest>,
) -> Response {
    let Some((format, rate)) = compat_output_format(query.output_format.as_deref(), false) else {
        return error_response(StatusCode::BAD_REQUEST, "unsupported_format", "Use wav, pcm_8000, pcm_16000, pcm_24000 or ulaw_8000.");
    };
    request.voice = voice;
    request.response_format = Some(format.into());
    request.sample_rate = rate;
    request.stream = false;
    speech(State(state), principal, headers, Json(request)).await
}

async fn compat_speech_stream(
    State(state): State<AppState>, Path(voice): Path<String>,
    Query(query): Query<CompatOutputQuery>, principal: Option<axum::Extension<TenantPrincipal>>,
    headers: HeaderMap, Json(mut request): Json<SpeechRequest>,
) -> Response {
    let Some((format, rate)) = compat_output_format(query.output_format.as_deref(), true) else {
        return error_response(StatusCode::BAD_REQUEST, "unsupported_format", "Streaming supports pcm_8000, pcm_16000 or pcm_24000.");
    };
    request.voice = voice;
    request.response_format = Some(format.into());
    request.sample_rate = rate;
    request.stream = true;
    speech(State(state), principal, headers, Json(request)).await
}

#[test]
fn compatibility_formats_are_explicit() {
    assert_eq!(compat_output_format(None, false), Some(("wav", None)));
    assert_eq!(compat_output_format(None, true), Some(("pcm", Some(24000))));
    assert_eq!(compat_output_format(Some("ulaw_8000"), false), Some(("ulaw", Some(8000))));
    assert!(compat_output_format(Some("ulaw_8000"), true).is_none());
    assert!(compat_output_format(Some("mp3_44100_128"), false).is_none());
}

/// Accepts raw PCM WAV and OpenAI-style multipart WAV without added codecs.
async fn transcriptions(
    State(state): State<AppState>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let organization = request.extensions().get::<TenantPrincipal>().map(|p| p.organization_id.clone());
    let vocabulary = match load_stt_vocabulary(&state, organization).await { Ok(v) => v, Err(response) => return response };
    let multipart = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(';').next() == Some("multipart/form-data"));
    if multipart {
        return multipart_transcription(state, request, vocabulary).await;
    }
    let audio = match Bytes::from_request(request, &state).await {
        Ok(audio) => audio,
        Err(error) => return error.into_response(),
    };
    transcribe_raw(state, headers, audio, vocabulary).await
}

async fn multipart_transcription(state: AppState, request: Request, vocabulary: String) -> Response {
    let invalid = || error_response(StatusCode::BAD_REQUEST,"invalid_multipart","Provide one PCM WAV file, model swarai-stt, and supported optional fields.");
    let mut form = match Multipart::from_request(request, &state).await {
        Ok(form) => form,
        Err(error) => return error.into_response(),
    };
    let mut audio = None;
    let mut fields = std::collections::HashMap::<String,String>::new();
    loop {
        let field = match form.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(_) => return invalid(),
        };
        let name = field.name().unwrap_or("").to_owned();
        if name == "file" {
            if audio.is_some() { return invalid(); }
            audio = match field.bytes().await {
                Ok(bytes) if bytes.len() <= MAX_AUDIO_BYTES => Some(bytes),
                _ => return invalid(),
            };
        } else {
            if !matches!(name.as_str(),"model"|"language"|"prompt"|"response_format"|"temperature"|"timestamp_granularities[]"|"stream") || fields.contains_key(&name) { return invalid(); }
            let value = match field.text().await {
                Ok(value) if value.len() <= 2000 => value,
                _ => return invalid(),
            };
            fields.insert(name,value);
        }
    }
    if fields.get("model").map(String::as_str) != Some(STT_MODEL) { return invalid(); }
    let format = match fields.get("response_format").map(String::as_str) {
        None | Some("json") => TranscriptFormat::Json,
        Some("text") => TranscriptFormat::Text,
        Some("verbose_json") => TranscriptFormat::Verbose,
        _ => return invalid(),
    };
    if fields.get("stream").is_some_and(|v| v != "false") {
        return error_response(StatusCode::BAD_REQUEST, "streaming_not_supported", "Use /v1/realtime for provisional transcripts; HTTP transcription is final-only.");
    }
    if fields.get("temperature").is_some_and(|v| v.parse::<f32>().ok() != Some(0.0)) ||
        fields.get("timestamp_granularities[]").is_some_and(|v| v != "segment" || format != TranscriptFormat::Verbose) {
        return invalid();
    }
    let mode = match fields.get("language").map(String::as_str) {
        None | Some("auto"|"multi"|"") => LanguageMode::Auto,
        Some("hi"|"hi-IN"|"hindi_in") => LanguageMode::HindiIn,
        Some("en"|"en-IN"|"english_in") => LanguageMode::EnglishIn,
        Some("hinglish_in") => LanguageMode::HinglishIn,
        _ => return invalid(),
    };
    let Some(audio) = audio else { return invalid(); };
    let prompt = fields.remove("prompt");
    recognize_audio(state, audio, mode, prompt, format, vocabulary).await
}

async fn transcribe_raw(state: AppState, headers: HeaderMap, audio: Bytes, vocabulary: String) -> Response {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    if !matches!(content_type.split(';').next().unwrap_or("").trim(), "audio/wav" | "audio/x-wav") {
        return error_response(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_audio_type",
            "Send an uncompressed WAV file with Content-Type audio/wav.",
        );
    }

    let language = match parse_language(
        headers.get("x-swarai-language").and_then(|value| value.to_str().ok()),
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

    recognize_audio(state, audio, language, prompt.map(str::to_owned), TranscriptFormat::Legacy, vocabulary).await
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TranscriptFormat { Legacy, Json, Text, Verbose }

fn transcription_response(format: TranscriptFormat, transcription: Transcription) -> Response {
    match format {
        TranscriptFormat::Legacy => Json(transcription).into_response(),
        TranscriptFormat::Text => transcription.text.into_response(),
        TranscriptFormat::Json => {
            // Retain existing multipart fields for backwards compatibility.
            Json(transcription).into_response()
        }
        TranscriptFormat::Verbose => {
            let segments: Vec<_> = transcription.segments.iter().enumerate().map(|(id, segment)| {
                serde_json::json!({"id":id,"start":segment.start_ms as f64 / 1000.0,
                    "end":segment.end_ms as f64 / 1000.0,"text":segment.text})
            }).collect();
            Json(serde_json::json!({"task":"transcribe","text":transcription.text,
                "language":transcription.language,"duration":transcription.duration_ms.map(|v| v as f64 / 1000.0),
                "segments":segments,"model":transcription.model})).into_response()
        }
    }
}

#[test]
fn verbose_transcription_uses_seconds_without_fabricating_segments() {
    let transcript = Transcription { text:"hello".into(), language:None, duration_ms:Some(1500), model:None,
        segments:vec![swarai_core::TranscriptSegment { start_ms:250, end_ms:1250, text:"hello".into(),
            language:None, confidence:None }] };
    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
    runtime.block_on(async {
        let response = transcription_response(TranscriptFormat::Verbose, transcript.clone());
        let bytes = axum::body::to_bytes(response.into_body(), 4096).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["segments"][0]["start"], 0.25);
        assert_eq!(value["segments"][0]["end"], 1.25);
        assert_eq!(value["duration"], 1.5);
        assert!(value["language"].is_null());
        let mut empty = transcript;
        empty.segments.clear();
        let response = transcription_response(TranscriptFormat::Verbose, empty);
        let bytes = axum::body::to_bytes(response.into_body(), 4096).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["segments"], serde_json::json!([]));
    });
}

async fn recognize_audio(state: AppState, audio: Bytes, language: LanguageMode, prompt: Option<String>, format: TranscriptFormat, vocabulary: String) -> Response {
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

    if prompt.as_ref().is_some_and(|v| v.chars().count() > 500) {
        return error_response(StatusCode::BAD_REQUEST,"prompt_too_long","Prompt must not exceed 500 characters.");
    }
    let Some(recognizer) = state.recognizer else {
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
        prompt: combine_stt_prompt(prompt.as_deref(), &vocabulary),
        timestamps: true,
    };
    let audio = audio.to_vec();
    let started = std::time::Instant::now();
    let metrics = state.metrics.clone();
    let result = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        recognizer.recognize(&audio, &options)
    })
    .await;

    let elapsed = started.elapsed().as_millis() as u64;
    metrics.observe(6, elapsed);
    match result {
        Ok(Ok(mut transcription)) => {
            if transcription.duration_ms.is_none() {
                transcription.duration_ms = Some(metadata.duration_ms);
            }
            let mut response = transcription_response(format, transcription);
            if let Ok(value) = axum::http::HeaderValue::from_str(&format!("stt;dur={elapsed}")) {
                response.headers_mut().insert("server-timing", value);
            }
            response
        }
        Ok(Err(SwarError::InvalidRequest(_))) => error_response(
            StatusCode::BAD_REQUEST,
            "invalid_audio",
            "The recognition backend rejected the audio input.",
        ),
        _ => error_response(
            StatusCode::BAD_GATEWAY,
            "stt_failed",
            "Speech recognition failed. Check the model runtime logs.",
        ),
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    if env::args().nth(1).as_deref() == Some("--create-admin") {
        let path = env::var("SWARAI_IDENTITY_DB")?;
        if path.is_empty() || path == ":memory:" { return Err("Persistent identity database required".into()); }
        let email = env::var("SWARAI_ADMIN_EMAIL")?;
        let password = env::var("SWARAI_ADMIN_PASSWORD")?;
        let mut db = identity::open(std::path::Path::new(&path))?;
        identity::create_platform_admin(&mut db, &email, &password)?;
        println!("Platform administrator created. Sign in at /admin.");
        return Ok(());
    }
    let address = env::var("SWARAI_BIND")
        .unwrap_or_else(|_| "127.0.0.1:8787".to_owned())
        .parse::<SocketAddr>()?;

    // Reject remote listeners before starting model subprocesses or opening storage.
    if !address.ip().is_loopback() {
        return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied,
            "SwarAI preview must bind to loopback").into());
    }

    // Validate the deployment security configuration before loading speech models.
    let auth_setting = match env::var("SWARAI_REQUIRE_AUTH") {
        Ok(value) => Some(value),
        Err(env::VarError::NotPresent) => None,
        Err(error) => return Err(error.into()),
    };
    let require_auth = parse_auth_required(auth_setting.as_deref())
        .map_err(|message| std::io::Error::new(std::io::ErrorKind::InvalidInput, message))?;
    let operator_key = match env::var("SWARAI_OPERATOR_API_KEY") {
        Ok(key) if valid_operator_key(&key) => Some(key),
        Ok(_) => return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput,
            "SWARAI_OPERATOR_API_KEY must contain 32–256 URL-safe characters").into()),
        Err(env::VarError::NotPresent) => None,
        Err(error) => return Err(error.into()),
    };
    if require_auth && (operator_key.is_none() || env::var_os("SWARAI_IDENTITY_DB").is_none()) {
        return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied,
            "Authenticated deployment requires an operator key and persistent identity database").into());
    }

    let adaptive_noise = match env::var("SWARAI_VAD_ADAPTIVE") {
        Ok(value) if value == "true" => true,
        Ok(value) if value == "false" => false,
        Err(env::VarError::NotPresent) => true,
        _ => return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "SWARAI_VAD_ADAPTIVE must be true or false").into()),
    };
    let vad_config = swarai_core::vad::VadConfig {
        rms_threshold: bounded_seconds_from_env("SWARAI_VAD_RMS", 300, 1, 32767)? as u16,
        onset_frames: bounded_seconds_from_env("SWARAI_VAD_ONSET_FRAMES", 3, 2, 10)? as usize,
        end_silence_frames: bounded_seconds_from_env("SWARAI_VAD_END_FRAMES", 20, 10, 75)? as usize,
        adaptive_noise,
    };
    // Validate once before model initialization and fail fast on bad settings.
    swarai_core::vad::EndpointDetector::with_config(vad_config)?;
    let edge_selected = matches!(env::var("SWARAI_TTS_ENGINE").as_deref(), Ok("mithi-edge"));
    if edge_selected && env::var_os("SWARAI_NATIVE_STT_DIR").is_some() {
        return Err("Single-model profile cannot also load native Zipformer; remove SWARAI_NATIVE_STT_DIR".into());
    }
    let stt_choice = env::var("SWARAI_STT_ENGINE").unwrap_or_else(|_| if edge_selected {"omnilingual".into()} else if env::var_os("SWARAI_FASTER_WHISPER_DIR").is_some() {"faster-whisper".into()} else {"whisper".into()});
    let stt_engine = match stt_choice.as_str() {
        "faster-whisper" => "faster-whisper", "whisper" => "whisper", "zipformer" => "zipformer", "omnilingual" => "omnilingual",
        _ => return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "SWARAI_STT_ENGINE must be faster-whisper, whisper, zipformer or omnilingual").into()),
    };
    let recognizer: Option<Arc<dyn SpeechRecognizer>> =
        if stt_engine == "faster-whisper" {
            let adapter = tokio::task::spawn_blocking(FasterWhisperRecognizer::from_env).await??;
            Some(Arc::new(adapter))
        } else if stt_engine != "whisper" {
            let adapter = tokio::task::spawn_blocking(move || SherpaRecognizer::from_env(stt_engine)).await??;
            Some(Arc::new(adapter))
        } else if let Some(config) = WhisperServerConfig::from_env_checked()? {
            let startup_secs = bounded_seconds_from_env("SWARAI_WHISPER_STARTUP_TIMEOUT_SECS", 120, 1, 600)?;
            let request_secs = bounded_seconds_from_env("SWARAI_WHISPER_REQUEST_TIMEOUT_SECS", 120, 5, 3600)?;
            // Whisper startup includes a blocking HTTP inference probe.
            // Run process startup and that probe off the Tokio runtime thread.
            let adapter = tokio::task::spawn_blocking(move || {
                WhisperRecognizer::start(
                    &config,
                    Duration::from_secs(startup_secs),
                    Duration::from_secs(request_secs),
                )
            })
            .await??;
            Some(Arc::new(adapter))
        } else {
            None
        };

    let identity = match env::var_os("SWARAI_IDENTITY_DB") {
        Some(path) => {
            let path = std::path::PathBuf::from(path);
            if path.as_os_str().is_empty() || path == std::path::Path::new(":memory:") {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "Identity database requires a persistent path").into());
            }
            let db = tokio::task::spawn_blocking(move || identity::open(&path)).await??;
            Some(Arc::new(std::sync::Mutex::new(db)))
        }
        None => None,
    };
    let llm = HttpReplyProvider::from_env()?;
    let state = AppState {
        advanced: advanced::Advanced::from_env(require_auth, address.port()).await?,
        adaptive_delivery: adaptive::enabled_from_env()?,
        identity,
        llm,
        vad_config,
        browser_tickets: Arc::new(std::sync::Mutex::new(BrowserTickets::default())),
        metrics: Arc::new(RuntimeMetrics::new()),
        tts_metrics: Arc::new(tts_runtime::TtsMetrics::default()),
        audio_cache: cache::AudioCache::new(
            (bounded_seconds_from_env("SWARAI_TTS_CACHE_MIB", 16, 0, 256)? as usize) * 1024 * 1024,
            Duration::from_secs(bounded_seconds_from_env("SWARAI_TTS_CACHE_TTL_SECS", 120, 1, 3600)?),
        ),
        mithi: MithiTiny::selected_from_env()?,
        stt_engine: if recognizer.is_some() { stt_engine } else { "disabled" },
        recognizer,
        // One worker per stage. STT and TTS may overlap, each with bounded threads.
        stt_slots: Arc::new(Semaphore::new(1)),
        tts_slots: Arc::new(Semaphore::new(1)),
        sessions: swarai_core::pipeline::SessionPool::new(bounded_seconds_from_env("SWARAI_MAX_SESSIONS", 3, 1, 64)? as usize)?,
        session_max_age: Duration::from_secs(bounded_seconds_from_env("SWARAI_SESSION_MAX_SECS", 1800, 60, 7200)?),
        session_idle_timeout: Duration::from_secs(bounded_seconds_from_env("SWARAI_SESSION_IDLE_SECS", 60, 10, 300)?),
    };

    if state.audio_cache.max_bytes() > 0 {
        let cache = state.audio_cache.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(5));
            loop {
                interval.tick().await;
                cache.purge_expired();
            }
        });
    }

    // Warm the selected primary voice before accepting calls.
    let prewarm = match env::var("SWARAI_TTS_PREWARM").as_deref() {
        Ok("true") | Err(env::VarError::NotPresent) => true,
        Ok("false") => false,
        _ => return Err("SWARAI_TTS_PREWARM must be true or false".into()),
    };
    if prewarm && let Some(engine) = state.mithi.clone() {
        let voice = env::var("SWARAI_TTS_WARM_VOICE").unwrap_or_else(|_| "charvi".into());
        let language = env::var("SWARAI_TTS_WARM_LANGUAGE").unwrap_or_else(|_| "en".into());
        let phrase = match language.as_str() {
            "en" => "Hello.",
            "hi" => "नमस्ते।",
            _ => return Err("SWARAI_TTS_WARM_LANGUAGE must be en or hi".into()),
        };
        let started = std::time::Instant::now();
        tokio::task::spawn_blocking(move || {
            engine.synthesize_wav(phrase, &language, &voice)?;
            if matches!(engine.engine_name(), "mithi-edge" | "kitten-pico") {
                // Warm both core languages and voices before accepting calls.
                for (lang, phrase) in [("en","Hello."),("hi","नमस्ते।")] {
                    for selected in ["charvi","satvik"] {
                        if lang != language || selected != voice {
                            engine.synthesize_wav(phrase, lang, selected)?;
                        }
                    }
                }
            }
            Ok::<(), swarai_models::ModelError>(())
        }).await??;
        println!("SwarAI TTS prewarmed in {} ms", started.elapsed().as_millis());
    }

    // Default is keep-warm for phone calls. Offloading never interrupts an in-flight worker.
    let idle_secs = bounded_seconds_from_env("SWARAI_TTS_IDLE_SECS", 0, 0, 86400)?;
    if idle_secs > 0 && let Some(engine) = state.mithi.clone() {
        tokio::spawn(async move {
            let interval = Duration::from_secs(idle_secs.min(5));
            let timeout = Duration::from_secs(idle_secs);
            loop {
                tokio::time::sleep(interval).await;
                let engine = engine.clone();
                let _ = tokio::task::spawn_blocking(move || engine.unload_if_idle(timeout)).await;
            }
        });
    }

    let app = Router::new()
        .route("/", get(move || landing_page(require_auth)))
        .route("/studio", get(studio))
        .route("/developers", get(|| async { Html(include_str!("../../../web/developers.html")) }))
        .route("/developers.js", get(|| async { ([(header::CONTENT_TYPE,"text/javascript")],include_str!("../../../web/developers.js")) }))
        .route("/account/browser-config", get(account_browser_config))
        .route("/admin", get(|| async { Html(include_str!("../../../web/admin.html")) }))
        .route("/admin/login", post(platform_login))
        .route("/v1/admin/customers", get(platform_customers))
        .route("/admin.js", get(|| async { ([(header::CONTENT_TYPE,"text/javascript")],include_str!("../../../web/admin.js")) }))
        .route("/v1/admin/overview", get(platform_overview))
        .route("/v1/admin/organizations", get(platform_organizations))
        .route("/v1/admin/organizations/status", post(platform_organization_status))
        .route("/v1/admin/keys", get(platform_keys))
        .route("/v1/admin/keys/revoke", post(platform_revoke_key))
        .route("/v1/admin/activations", get(platform_pending_activations))
        .route("/v1/admin/activations/issue", post(platform_issue_activation))
        .route("/admin/voices", get(|| async { Html(include_str!("../../../web/admin-voices.html")) }))
        .route("/realtime-capture.js", get(|| async { ([(header::CONTENT_TYPE, "text/javascript")], include_str!("../../../web/realtime-capture.js")) }))
        .route("/health", get(health))
        .route("/ready", get(readiness))
        .route("/account/login", post(account_login))
        .route("/account/register", post(account_register))
        .route("/account/verification/pending", get(account_pending_verification))
        .route("/account/verification/issue", post(account_issue_verification))
        .route("/account/verification/confirm", post(account_confirm_verification))
        .route("/account/logout", post(account_logout))
        .route("/account/me", get(account_me))
        .route("/account/keys/issue", post(account_issue_key))
        .route("/account/keys", get(account_list_keys))
        .route("/account/stt/vocabulary", get(account_get_vocabulary).post(account_save_vocabulary))
        .route("/account/keys/revoke", post(account_revoke_key))
        .route("/account/keys/delete", post(account_delete_key))
        .route("/account/keys/copy", post(account_copy_key))
        .route("/v1/models", get(models))
        .route("/v1/models/{id}", get(model_detail))
        .route("/v1/audio/models", get(audio_models))
        .route("/v1/audio/languages", get(tts_runtime::languages))
        .route("/v1/audio/voices", get(voices))
        .route("/v1/voices", get(voices))
        .route("/v1/admin/voices", get(admin_voices).post(admin_update_voice))
        .route("/v1/realtime/ticket", post(issue_browser_ticket))
        .route("/v1/audio/speech", post(speech))
        .route("/v1/text-to-speech/{voice_id}", post(compat_speech))
        .route("/v1/text-to-speech/{voice_id}/stream", post(compat_speech_stream))
        .route("/v1/speech-to-text", post(transcriptions))
        .route("/v1/audio/transcriptions", post(transcriptions))
        .route("/v1/audio/diarization", post(advanced::diarization))
        .route("/v1/audio/capabilities", get(advanced::capabilities))
        .route("/v1/realtime/stt", get(advanced::native_stt))
        .route("/v1/realtime/webrtc", post(advanced::offer))
        .route("/webrtc", get(|| async { Html(include_str!("../../../web/webrtc.html")) }))
        .layer(DefaultBodyLimit::max(MAX_AUDIO_BYTES));
    // Experimental endpoint is disabled on non-loopback listeners.
    let app = if address.ip().is_loopback() { app.route("/v1/realtime", get(realtime)).route("/v1/metrics/latency", get(latency_metrics)).route("/v1/metrics/resources", get(resource_metrics)).route("/v1/metrics/tts", get(tts_runtime::metrics)) } else { app };
    let identity_auth = state.identity.clone();
    let ticket_state = state.browser_tickets.clone();
    let app = app.with_state(state);
    // Fail closed until authenticated remote deployment is implemented.
    if !address.ip().is_loopback() {
        return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied,
            "Unauthenticated SwarAI preview must bind to loopback").into());
    }
    let mut app = app;
    // Single-operator mode remains available for local development.
    if let Some(key) = operator_key {
        if identity_auth.is_none() {
            app = app.layer(axum::middleware::from_fn_with_state(Arc::new(key), operator_auth));
        }
    }
    if let Some(db) = identity_auth {
        app = app.layer(axum::middleware::from_fn_with_state(db, tenant_auth));
    }
    app = app.layer(axum::middleware::from_fn_with_state(
        Arc::new(std::sync::Mutex::new(AccountRateLimit::new())),
        account_rate_limit,
    ));
    app = app.layer(axum::middleware::from_fn_with_state(ticket_state, browser_ticket_auth));
    // Outermost layer: security headers also apply to middleware rejections.
    let app = app.layer(axum::middleware::from_fn(security_headers));
    let listener = tokio::net::TcpListener::bind(address).await?;

    println!("SwarAI API listening on http://{address}");
    axum::serve(listener, app).await?;

    Ok(())
}


#[cfg(test)]
mod api_contract_tests {
    use super::*;

    #[test]
    fn language_header_defaults_to_auto() {
        assert!(matches!(parse_language(None), Ok(LanguageMode::Auto)));
    }

    #[test]
    fn language_header_accepts_all_declared_modes() {
        assert!(matches!(parse_language(Some("hindi_in")), Ok(LanguageMode::HindiIn)));
        assert!(matches!(parse_language(Some("english_in")), Ok(LanguageMode::EnglishIn)));
        assert!(matches!(parse_language(Some("hinglish_in")), Ok(LanguageMode::HinglishIn)));
        assert!(matches!(parse_language(Some("AUTO")), Ok(LanguageMode::Auto)));
    }

    #[test]
    fn language_header_rejects_unknown_modes() {
        assert!(parse_language(Some("fr")).is_err());
    }
}


#[cfg(test)]
mod startup_config_tests {
    use super::*;

    #[test]
    fn timeout_values_must_be_within_declared_bounds() {
        assert_eq!(validate_seconds("5", 5, 600).unwrap(), 5);
        assert_eq!(validate_seconds("600", 5, 600).unwrap(), 600);
        assert!(validate_seconds("4", 5, 600).is_err());
        assert!(validate_seconds("601", 5, 600).is_err());
        assert!(validate_seconds("invalid", 5, 600).is_err());
    }

    fn validate_seconds(raw: &str, minimum: u64, maximum: u64) -> Result<u64, ()> {
        let value = raw.parse::<u64>().map_err(|_| ())?;
        if !(minimum..=maximum).contains(&value) { return Err(()); }
        Ok(value)
    }
}

 
// Single-use, short-lived credentials for browser WebSocket upgrades.
#[derive(Clone)]
struct BrowserTicketPrincipal;
#[derive(Default)]
struct BrowserTickets {
    entries: std::collections::HashMap<[u8; 32], (std::time::Instant, Option<TenantPrincipal>)>,
}
impl BrowserTickets {
    fn issue(&mut self, principal: Option<TenantPrincipal>, now: std::time::Instant) -> Option<String> {
        use rand_core::{OsRng, RngCore};
        use sha2::{Digest, Sha256};
        self.entries.retain(|_, (expires, _)| *expires > now);
        if self.entries.len() >= 64 { return None; }
        let mut random = [0u8; 32];
        OsRng.try_fill_bytes(&mut random).ok()?;
        let token = random.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let digest: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        self.entries.insert(digest, (now + Duration::from_secs(20), principal));
        Some(token)
    }
    fn consume(&mut self, token: &str, now: std::time::Instant) -> Option<Option<TenantPrincipal>> {
        use sha2::{Digest, Sha256};
        if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
        let digest: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        let (expires, principal) = self.entries.remove(&digest)?;
        (expires > now).then_some(principal)
    }
}

async fn issue_browser_ticket(State(state): State<AppState>, request: axum::extract::Request) -> Response {
    let allowed = env::var("SWARAI_REALTIME_BROWSER_ORIGIN").ok();
    if !browser_origin_allowed(request.headers(), allowed.as_deref()) {
        return error_response(StatusCode::FORBIDDEN, "invalid_origin", "Browser origin is not configured.");
    }
    let principal = request.extensions().get::<TenantPrincipal>().cloned();
    if principal.is_none() && !operator_authorized(request.headers()) {
        return error_response(StatusCode::UNAUTHORIZED, "authentication_required", "API key required.");
    }
    let ticket = state.browser_tickets.lock().ok()
        .and_then(|mut tickets| tickets.issue(principal, std::time::Instant::now()));
    match ticket {
        Some(ticket) => Json(serde_json::json!({"ticket":ticket,"expires_in":20})).into_response(),
        None => error_response(StatusCode::TOO_MANY_REQUESTS, "ticket_unavailable", "Retry shortly."),
    }
}

async fn browser_ticket_auth(
    State(tickets): State<Arc<std::sync::Mutex<BrowserTickets>>>,
    mut request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    if request.method() == axum::http::Method::GET && request.uri().path() == "/v1/realtime" {
        let mut offered = request.headers().get_all("sec-websocket-protocol").iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(',').map(str::trim))
            .filter_map(|value| value.strip_prefix("swarai.ticket."));
        if let Some(token) = offered.next() {
            let allowed = env::var("SWARAI_REALTIME_BROWSER_ORIGIN").ok();
            if offered.next().is_some() || !browser_origin_allowed(request.headers(), allowed.as_deref()) {
                return error_response(StatusCode::FORBIDDEN, "invalid_ticket_origin", "Invalid browser upgrade.");
            }
            let principal = tickets.lock().ok()
                .and_then(|mut tickets| tickets.consume(token, std::time::Instant::now()));
            match principal {
                Some(principal) => {
                    request.extensions_mut().insert(BrowserTicketPrincipal);
                    if let Some(principal) = principal { request.extensions_mut().insert(principal); }
                }
                None => return error_response(StatusCode::UNAUTHORIZED, "invalid_ticket", "Expired or invalid realtime ticket."),
            }
        }
    }
    next.run(request).await
}

#[test]
fn browser_tickets_expire_and_are_single_use() {
    let mut tickets = BrowserTickets::default();
    let now = std::time::Instant::now();
    let token = tickets.issue(None, now).unwrap();
    assert!(tickets.consume(&token, now).is_some());
    assert!(tickets.consume(&token, now).is_none());
    let token = tickets.issue(None, now).unwrap();
    assert!(tickets.consume(&token, now + Duration::from_secs(20)).is_none());
    for _ in 0..64 { assert!(tickets.issue(None, now).is_some()); }
    assert!(tickets.issue(None, now).is_none());
    assert!(tickets.issue(None, now + Duration::from_secs(21)).is_some());
}

#[derive(Deserialize)]
struct RealtimeOptions {
    #[serde(default = "default_voice")]
    voice: String,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    partial: bool,
}

fn realtime_voice_options(options: &RealtimeOptions) -> Result<(&'static str, Option<&'static str>), &'static str> {
    let voice = VOICE_CATALOG.iter().find(|v| v.id == options.voice)
        .ok_or("invalid_voice")?.id;
    let language = match options.language.as_deref() {
        None => None,
        Some(value) => match swarai_core::language::normalize(value) {
            Some("auto") => None,
            Some("hi-en") => Some("hi-en"),
            Some(code) if swarai_core::language::EDGE_LANGUAGES.contains(&code) => Some(code),
            _ => return Err("invalid_language"),
        },
    };
    Ok((voice, language))
}

#[test]
fn realtime_voice_options_validate_catalog_and_language() {
    let options = |voice: &str, language: Option<&str>| RealtimeOptions {
        voice: voice.to_owned(), language: language.map(str::to_owned), partial: false,
    };
    assert_eq!(realtime_voice_options(&options("satvik", Some("en"))), Ok(("satvik", Some("en"))));
    assert_eq!(realtime_voice_options(&options("charvi", None)), Ok(("charvi", None)));
    assert!(realtime_voice_options(&options("unknown", None)).is_err());
    assert!(realtime_voice_options(&options("charvi", Some("fr"))).is_err());
}

async fn realtime(
    State(state): State<AppState>,
    Query(options): Query<RealtimeOptions>,
    principal: Option<axum::Extension<TenantPrincipal>>,
    headers: HeaderMap,
    ws: axum::extract::ws::WebSocketUpgrade,
) -> Response {
    // Explicit opt-in for a trusted local browser origin. This is CSRF
    // protection, not user authentication; the route remains loopback-only.
    if headers.contains_key(header::ORIGIN) {
        let allowed = env::var("SWARAI_REALTIME_BROWSER_ORIGIN").ok();
        if !browser_origin_allowed(&headers, allowed.as_deref()) {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    let (voice, language) = match realtime_voice_options(&options) {
        Ok(config) => config,
        Err(code) => return error_response(StatusCode::BAD_REQUEST, code, "Select a supported voice and language."),
    };
    if state.mithi.as_ref().is_some_and(|engine| !engine.supports_voice(voice)) {
        return error_response(StatusCode::BAD_REQUEST, "invalid_voice", "Voice unavailable for active engine.");
    }
    if let (Some(engine), Some(code)) = (&state.mithi, language) {
        let supported = engine.supported_languages(voice);
        if !(supported.contains(&code) || (code == "hi-en" && supported.contains(&"hi") && supported.contains(&"en"))) {
            return error_response(StatusCode::BAD_REQUEST, "unsupported_language", "Voice cannot synthesize the selected language.");
        }
    }
    if let Some(db) = state.identity.clone() {
        match tokio::task::spawn_blocking(move || {
            let db = db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
            Ok::<bool, rusqlite::Error>(identity::voice_settings(&db)?.iter().any(|v| v.voice_id == voice && v.enabled))
        }).await {
            Ok(Ok(true)) => (),
            Ok(Ok(false)) => return error_response(StatusCode::BAD_REQUEST, "voice_disabled", "Select an enabled voice."),
            _ => return error_response(StatusCode::SERVICE_UNAVAILABLE, "voice_registry_unavailable", "Voice registry unavailable."),
        }
    }
    let vocabulary = match load_stt_vocabulary(&state, principal.map(|p| p.0.organization_id)).await { Ok(v) => v, Err(response) => return response };
    let session = match state.sessions.try_open_with_vad(state.vad_config) {
        Ok(session) => session,
        Err(_) => return StatusCode::TOO_MANY_REQUESTS.into_response(),
    };
    ws.protocols(["swarai.v1"]).max_message_size(640).max_frame_size(640).on_upgrade(move |socket| realtime_loop(socket, session, state, voice, language, options.partial, vocabulary))
}

async fn realtime_loop(
    mut socket: axum::extract::ws::WebSocket,
    mut admitted: swarai_core::pipeline::AdmittedSession,
    state: AppState,
    voice: &'static str,
    language: Option<&'static str>,
    partial_enabled: bool,
    vocabulary: String,
) {
    use axum::extract::ws::Message;
    use swarai_core::pipeline::{SessionEvent, ConversationHistory, Exchange, Frame, bounded_edge, MAX_TEXT_BYTES};
    let mut history = ConversationHistory::new(8).expect("valid history capacity");
    let clock = admitted.session().clock().clone();
    let (reply_tx, mut reply_rx) = bounded_edge(&clock, 8).expect("valid queue capacity");
    let mut pending: Option<(u64, String, String)> = None;
    let mut segmenter = swarai_core::pipeline::SpeechSegmenter::for_conversation();
    let mut reply_task: Option<AbortOnDrop> = None;
    let mut final_stt_task: Option<AbortOnDrop> = None;
    let mut partial_stt_task: Option<AbortOnDrop> = None;
    let mut next_partial_samples = 32_000usize;
    let mut partial_count = 0u8;
    let mut audio_sequence = 0u32;
    let mut utterance_ended: Option<(u64, std::time::Instant)> = None;
    let mut first_reply = true;
    let mut delivery_speed = 1.0f32;
    let mut elevated_level = false;
    let mut level_tracker = adaptive::LevelTracker::default();
    let mut muted_turn: Option<u64> = None;
    let (mut tts_tx, tts_rx) = tokio::sync::mpsc::channel(8);
    let (audio_tx, mut audio_rx) = tokio::sync::mpsc::channel(1);
    let mut tts_worker = AbortOnDrop(tokio::spawn(session_tts_worker(state.clone(), clock.clone(), tts_rx, audio_tx.clone(), voice, language)));
    let (results_tx, mut results_rx) = tokio::sync::mpsc::channel::<(u64, serde_json::Value)>(1);
    // Bound the lifetime of even a connected but abandoned client.
    let max_age = tokio::time::sleep(state.session_max_age);
    let idle = tokio::time::sleep(state.session_idle_timeout);
    tokio::pin!(max_age, idle);
    loop {
        // Explicit deadline checks prevent sustained ready traffic from
        // indefinitely delaying session expiry.
        if tokio::time::Instant::now() >= max_age.deadline() ||
            tokio::time::Instant::now() >= idle.deadline() { break; }
        let message = tokio::select! {
            _ = &mut max_age => break,
            _ = &mut idle => break,
            incoming = socket.recv() => match incoming {
                Some(Ok(message)) => {
                    if matches!(&message, Message::Binary(bytes) if bytes.len() == 640) {
                        idle.as_mut().reset(tokio::time::Instant::now() + state.session_idle_timeout);
                    }
                    message
                },
                _ => break,
            },
            Some((turn, audio, queue_ms, synthesis_ms)) = audio_rx.recv() => {
                if !clock.is_current(turn) || muted_turn == Some(turn) { continue; }
                if audio.is_ok() {
                    state.metrics.observe(3, queue_ms);
                    state.metrics.observe(4, synthesis_ms);
                }
                let timing = serde_json::json!({"type":"tts_latency","turn":turn,"queue_ms":queue_ms,"synthesis_ms":synthesis_ms,"ok":audio.is_ok()});
                if realtime_send(&mut socket, Message::Text(timing.to_string().into())).await.is_err() { break; }
                let event = match audio {
                    Ok(wav) => {
                        let mut packet = Vec::with_capacity(12 + wav.len());
                        if audio_sequence == 0 {
                            if let Some((id, started)) = utterance_ended {
                                if id == turn {
                                    let elapsed = started.elapsed().as_millis() as u64;
                                    state.metrics.observe(2, elapsed);
                                    let metric = serde_json::json!({"type":"latency","turn":turn,"stage":"endpoint_to_first_audio_ms","value":elapsed});
                                    if realtime_send(&mut socket, Message::Text(metric.to_string().into())).await.is_err() { break; }
                                }
                            }
                        }
                        packet.extend_from_slice(&turn.to_le_bytes());
                        packet.extend_from_slice(&audio_sequence.to_le_bytes());
                        audio_sequence = audio_sequence.saturating_add(1);
                        packet.extend_from_slice(&wav);
                        if realtime_send(&mut socket, Message::Binary(packet.into())).await.is_err() { break; }
                        continue;
                    },
                    Err(code) => serde_json::json!({"type":"error","code":code,"turn":turn}),
                };
                if realtime_send(&mut socket, Message::Text(event.to_string().into())).await.is_err() { break; }
                continue;
            },
            reply = reply_rx.recv() => {
                if let Some(reply) = reply {
                    if !clock.is_current(reply.turn) { continue; }
                    let mut segments = Vec::new();
                    let event = match reply.frame {
                        Frame::ReplyText(text) => {
                            if first_reply {
                                first_reply = false;
                                if let Some((id, started)) = utterance_ended {
                                    if id == reply.turn {
                                        let elapsed = started.elapsed().as_millis() as u64;
                                        state.metrics.observe(1, elapsed);
                                        let metric = serde_json::json!({"type":"latency","turn":id,"stage":"endpoint_to_first_reply_ms","value":elapsed});
                                        if realtime_send(&mut socket, Message::Text(metric.to_string().into())).await.is_err() { break; }
                                    }
                                }
                            }
                            if let Some((turn, _, full)) = pending.as_mut() {
                                if *turn == reply.turn && full.len() + text.len() <= MAX_TEXT_BYTES { full.push_str(&text); }
                            }
                            match segmenter.push(&text) {
                                Ok(parts) => segments = parts,
                                Err(_) => { segmenter.reset(); continue; }
                            }
                            serde_json::json!({"type":"reply_delta","turn":reply.turn,"text":text})
                        },
                        Frame::EndTurn => {
                            if let Some(tail) = segmenter.finish() { segments.push(tail); }
                            if let Some((turn, user, assistant)) = pending.take() {
                                if turn == reply.turn { let _ = history.commit(&clock, turn, Exchange { user, assistant }); }
                            }
                            serde_json::json!({"type":"reply_done","turn":reply.turn})
                        },
                        _ => continue,
                    };
                    if realtime_send(&mut socket, Message::Text(event.to_string().into())).await.is_err() { break; }
                    for text in segments {
                        if !clock.is_current(reply.turn) { break; }
                        let queued = muted_turn != Some(reply.turn) && tts_tx.try_send((reply.turn, text.clone(), std::time::Instant::now(), delivery_speed)).is_ok();
                        if !queued && muted_turn != Some(reply.turn) {
                            muted_turn = Some(reply.turn);
                            let failure = serde_json::json!({"type":"audio_cancelled","turn":reply.turn,"reason":"tts_queue_full"});
                            if realtime_send(&mut socket, Message::Text(failure.to_string().into())).await.is_err() { return; }
                        }
                        let event = serde_json::json!({"type":"speech_segment","turn":reply.turn,"text":text,"tts_queued":queued});
                        if realtime_send(&mut socket, Message::Text(event.to_string().into())).await.is_err() { return; }
                    }
                }
                continue;
            },
            result = results_rx.recv() => {
                if let Some((turn, event)) = result {
                    if !clock.is_current(turn) { continue; }
                    // Never emit a late provisional result after endpointing.
                    if event["type"] == "transcript_partial" && utterance_ended.is_some_and(|(id, _)| id == turn) { continue; }
                    if realtime_send(&mut socket, Message::Text(event.to_string().into())).await.is_err() { break; }
                    if event["type"] == "transcript_final" {
                        if let Some(ms) = event["stt_elapsed_ms"].as_u64() { state.metrics.observe(0, ms); }
                        if let (Some(provider), Some(user)) = (state.llm.clone(), event.pointer("/transcript/text").and_then(|v| v.as_str())) {
                            if user.trim().is_empty() || user.len() > MAX_TEXT_BYTES { continue; }
                            drop(reply_task.take());
                            let user = user.to_owned();
                            if state.adaptive_delivery {
                                let style = adaptive::select(&user);
                                delivery_speed = if state.mithi.as_ref().is_some_and(|e| e.supports_speed(voice)) { style.speed(elevated_level) } else { 1.0 };
                                let delivery = serde_json::json!({"type":"delivery_style","turn":turn,"style":style.name(),"speed":delivery_speed,"voice":voice});
                                if realtime_send(&mut socket, Message::Text(delivery.to_string().into())).await.is_err() { break; }
                            }
                            segmenter.reset();
                            pending = Some((turn, user.clone(), String::new()));
                            let snapshot = history.clone();
                            let output = reply_tx.clone();
                            let clock = clock.clone();
                            let tx = results_tx.clone();
                            reply_task = Some(AbortOnDrop(tokio::spawn(async move {
                                if provider.stream_reply(turn, &user, &snapshot, clock.clone(), output).await.is_err() && clock.is_current(turn) {
                                    let _ = tx.send((turn, serde_json::json!({"type":"error","code":"llm_failed","turn":turn}))).await;
                                }
                            })));
                        }
                    }
                }
                continue;
            }
        };
        let event = match message {
            Message::Binary(bytes) => match admitted.session().ingest_pcm_message(&bytes) {
                Ok(SessionEvent::None) => {
                    // Preview is opt-in and opportunistic: never queue a partial
                    // inference or take another CPU permit on a busy host.
                    if partial_enabled && partial_count < 3 &&
                        partial_stt_task.as_ref().is_none_or(|task| task.0.is_finished()) {
                        if let Some(pcm) = admitted.session().active_pcm() {
                            if pcm.len() >= next_partial_samples {
                                if let (Some(recognizer), Ok(permit)) = (state.recognizer.clone(), state.stt_slots.clone().try_acquire_owned()) {
                                    next_partial_samples = pcm.len() + 32_000;
                                    partial_count += 1;
                                    let wav = utterance_wav(pcm);
                                    let turn = clock.current();
                                    let tx = results_tx.clone();
                                    let clock = clock.clone();
                                    let recognition_options = RecognitionOptions { prompt: combine_stt_prompt(None, &vocabulary), ..RecognitionOptions::default() };
                                    partial_stt_task = Some(AbortOnDrop(tokio::spawn(async move {
                                        let result = tokio::task::spawn_blocking(move || {
                                            let _permit = permit;
                                            recognizer.recognize(&wav, &recognition_options)
                                        }).await;
                                        if !clock.is_current(turn) { return; }
                                        if let Ok(Ok(transcript)) = result {
                                            if !transcript.text.trim().is_empty() {
                                                let _ = tx.try_send((turn, serde_json::json!({"type":"transcript_partial","turn":turn,"text":transcript.text,"provisional":true})));
                                            }
                                        }
                                    })));
                                }
                            }
                        }
                    }
                    continue;
                },
                Ok(SessionEvent::SpeechStarted { turn }) => serde_json::json!({"type":"speech_started","turn":turn}),
                Ok(SessionEvent::Utterance { turn, pcm, forced }) => {
                    elevated_level = state.adaptive_delivery && level_tracker.observe(&pcm);
                    utterance_ended = Some((turn, std::time::Instant::now()));
                    first_reply = true;
                    // Stop forwarding partial results. A running blocking model
                    // invocation may retain its permit until it finishes.
                    drop(partial_stt_task.take());
                    drop(final_stt_task.take());
                    let Some(recognizer) = state.recognizer.clone() else {
                        if realtime_send(&mut socket, Message::Text(serde_json::json!({"type":"error","code":"stt_not_configured","turn":turn}).to_string().into())).await.is_err() { break; }
                        continue;
                    };
                    let slots = state.stt_slots.clone();
                    let wav = utterance_wav(&pcm);
                    let tx = results_tx.clone();
                    let clock = admitted.session().clock().clone();
                    let recognition_options = RecognitionOptions { prompt: combine_stt_prompt(None, &vocabulary), ..RecognitionOptions::default() };
                    final_stt_task = Some(AbortOnDrop(tokio::spawn(async move {
                        let started = std::time::Instant::now();
                        let mut changes = clock.subscribe();
                        if *changes.borrow_and_update() != turn { return; }
                        let permit = tokio::select! {
                            biased;
                            _ = changes.changed() => return,
                            result = tokio::time::timeout(Duration::from_secs(10), slots.acquire_owned()) => match result {
                                Ok(Ok(permit)) => permit,
                                _ => {
                                    if clock.is_current(turn) {
                                        let _ = tx.send((turn, serde_json::json!({"type":"error","code":"stt_busy","turn":turn}))).await;
                                    }
                                    return;
                                }
                            },
                        };
                        if !clock.is_current(turn) { return; }
                        let result = tokio::task::spawn_blocking(move || {
                            let _permit = permit;
                            recognizer.recognize(&wav, &recognition_options)
                        }).await;
                        if !clock.is_current(turn) { return; }
                        let event = match result {
                            Ok(Ok(transcript)) => serde_json::json!({"type":"transcript_final","turn":turn,"forced":forced,"transcript":transcript,"stt_elapsed_ms":started.elapsed().as_millis() as u64}),
                            _ => serde_json::json!({"type":"error","code":"stt_failed","turn":turn}),
                        };
                        let _ = tx.send((turn, event)).await;
                    })));
                    continue;
                },
                Err(_) => serde_json::json!({"type":"error","code":"invalid_audio"}),
            },
            Message::Text(text) if text.as_str() == "interrupt" => match admitted.session().interrupt() {
                Ok(turn) => serde_json::json!({"type":"interrupted","turn":turn}),
                Err(_) => break,
            },
            Message::Close(_) => break,
            Message::Ping(_) | Message::Pong(_) => continue,
            _ => serde_json::json!({"type":"error","code":"unsupported_message"}),
        };
        if event["type"] == "speech_started" || event["type"] == "interrupted" {
            pending = None;
            drop(partial_stt_task.take());
            drop(final_stt_task.take());
            next_partial_samples = 32_000;
            partial_count = 0;
            audio_sequence = 0;
            utterance_ended = None;
            first_reply = true;
            muted_turn = None;
            delivery_speed = 1.0;
            elevated_level = false;
            // Replace the entire queue on a new turn so obsolete segments cannot
            // occupy capacity while a previous blocking inference finishes.
            let (new_tx, new_rx) = tokio::sync::mpsc::channel(8);
            tts_tx = new_tx;
            tts_worker.0.abort();
            tts_worker = AbortOnDrop(tokio::spawn(session_tts_worker(state.clone(), clock.clone(), new_rx, audio_tx.clone(), voice, language)));
            segmenter.reset();
            drop(reply_task.take());
        }
        if realtime_send(&mut socket, Message::Text(event.to_string().into())).await.is_err() { break; }
    }
    drop(reply_task.take());
}

 
/// Encode bounded VAD output as mono 16 kHz PCM16 WAV for the existing adapter.
fn utterance_wav(pcm: &[i16]) -> Vec<u8> {
    let len = (pcm.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&16000u32.to_le_bytes());
    wav.extend_from_slice(&32000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&len.to_le_bytes());
    for sample in pcm { wav.extend_from_slice(&sample.to_le_bytes()); }
    wav
}

#[test]
fn utterance_wav_matches_recognition_contract() {
    let wav = utterance_wav(&[1000; 320]);
    let meta = validate_pcm_wav(&wav, 1024, 100).unwrap();
    assert_eq!(meta.duration_ms, 20);
    assert_eq!(meta.sample_rate_hz, 16000);
    assert_eq!(meta.channels, 1);
}


/// Optional LLM adapter. Configuration is supplied by the trusted server owner.
struct HttpReplyProvider {
    client: reqwest::Client,
    endpoint: reqwest::Url,
    model: String,
    api_key: Option<String>,
    adaptive_delivery: bool,
}

impl HttpReplyProvider {
    fn new(endpoint: &str, model: String, api_key: Option<String>) -> Result<Self, SwarError> {
        let endpoint = reqwest::Url::parse(endpoint)
            .map_err(|_| SwarError::InvalidRequest("invalid LLM endpoint".into()))?;
        let local = matches!(endpoint.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        if !(endpoint.scheme() == "https" || (local && endpoint.scheme() == "http")) ||
            !endpoint.username().is_empty() || endpoint.password().is_some() ||
            model.trim().is_empty() || model.len() > 256 {
            return Err(SwarError::InvalidRequest("invalid LLM configuration".into()));
        }
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(90))
            .build().map_err(|_| SwarError::Inference("LLM client initialization failed".into()))?;
        Ok(Self { client, endpoint, model, api_key, adaptive_delivery: adaptive::enabled_from_env()? })
    }
}

impl swarai_core::pipeline::ReplyProvider for HttpReplyProvider {
    fn stream_reply<'a>(
        &'a self, turn: u64, user: &'a str,
        history: &'a swarai_core::pipeline::ConversationHistory,
        clock: swarai_core::pipeline::TurnClock,
        output: swarai_core::pipeline::FrameSender,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), SwarError>> + Send + 'a>> {
        Box::pin(async move {
            use swarai_core::pipeline::{Envelope, Frame, ReplyDelta, SseAssembler, MAX_TEXT_BYTES};
            if user.trim().is_empty() || user.len() > MAX_TEXT_BYTES {
                return Err(SwarError::InvalidRequest("invalid LLM input".into()));
            }
            let mut changes = clock.subscribe();
            if *changes.borrow_and_update() != turn { return Ok(()); }
            let mut messages = Vec::new();
            messages.push(serde_json::json!({"role":"system","content":"Answer briefly in the language of the latest caller message. Use native Indian script for Hindi, Tamil, Telugu, Kannada, Malayalam, Punjabi, Bengali, Marathi, Gujarati and Odia words; keep English words and product names in Latin script. Do not translate the caller to English or write regional speech in Romanized spelling. If needed, ask which supported language the caller prefers."}));
            if self.adaptive_delivery {
                let style = adaptive::select(user);
                messages.push(serde_json::json!({"role":"system","content":format!("You are a voice assistant. {} Use normal spoken text, not emotion labels or stage directions. Never claim to know the caller's feelings.", style.instruction())}));
            }
            for entry in history.entries() {
                messages.push(serde_json::json!({"role":"user","content":entry.user}));
                messages.push(serde_json::json!({"role":"assistant","content":entry.assistant}));
            }
            messages.push(serde_json::json!({"role":"user","content":user}));
            let mut request = self.client.post(self.endpoint.clone())
                .json(&serde_json::json!({"model":self.model,"messages":messages,"stream":true,"n":1,"max_tokens":512}));
            if let Some(key) = &self.api_key { request = request.bearer_auth(key); }
            let mut response = tokio::select! {
                biased;
                _ = changes.changed() => return Ok(()),
                result = request.send() => result.map_err(|_| SwarError::Inference("LLM request failed".into()))?,
            };
            if !response.status().is_success() {
                return Err(SwarError::Inference(format!("LLM HTTP status {}", response.status().as_u16())));
            }
            let mut parser = SseAssembler::default();
            let mut total = 0usize;
            loop {
                let chunk = tokio::select! {
                    biased;
                    _ = changes.changed() => return Ok(()),
                    result = response.chunk() => result.map_err(|_| SwarError::Inference("LLM stream failed".into()))?,
                };
                let Some(chunk) = chunk else {
                    parser.finish()?;
                    return Err(SwarError::Inference("LLM stream ended without completion".into()));
                };
                for part in chunk.chunks(65536) {
                    for delta in parser.push(part)? {
                        let frame = match delta {
                            ReplyDelta::Ignore => continue,
                            ReplyDelta::Done => Frame::EndTurn,
                            ReplyDelta::Text(text) => {
                                total += text.len();
                                if total > MAX_TEXT_BYTES { return Err(SwarError::Inference("LLM reply exceeds limit".into())); }
                                Frame::ReplyText(text)
                            }
                        };
                        let done = matches!(frame, Frame::EndTurn);
                        if let Err(error) = output.send(Envelope { turn, frame }).await {
                            if !clock.is_current(turn) { return Ok(()); }
                            return Err(SwarError::Inference(error.to_string()));
                        }
                        if done { return Ok(()); }
                    }
                }
            }
        })
    }
}


impl HttpReplyProvider {
    fn from_env() -> Result<Option<Arc<dyn swarai_core::pipeline::ReplyProvider>>, SwarError> {
        fn optional(name: &str) -> Result<Option<String>, SwarError> {
            match std::env::var(name) {
                Ok(value) if !value.trim().is_empty() => Ok(Some(value)),
                Ok(_) | Err(std::env::VarError::NotPresent) => Ok(None),
                Err(_) => Err(SwarError::InvalidRequest(format!("{name} must be UTF-8"))),
            }
        }
        let endpoint = optional("SWARAI_LLM_ENDPOINT")?;
        let model = optional("SWARAI_LLM_MODEL")?;
        let key = optional("SWARAI_LLM_API_KEY")?;
        match (endpoint, model, key) {
            (None, None, None) => Ok(None),
            (Some(endpoint), Some(model), key) => Ok(Some(Arc::new(Self::new(&endpoint, model, key)?))),
            _ => Err(SwarError::InvalidRequest("configure both SWARAI_LLM_ENDPOINT and SWARAI_LLM_MODEL".into())),
        }
    }
}


struct AbortOnDrop(tokio::task::JoinHandle<()>);
impl Drop for AbortOnDrop {
    fn drop(&mut self) { self.0.abort(); }
}

async fn session_tts_worker(
    state: AppState,
    clock: swarai_core::pipeline::TurnClock,
    mut jobs: tokio::sync::mpsc::Receiver<(u64, String, std::time::Instant, f32)>,
    output: tokio::sync::mpsc::Sender<(u64, Result<Vec<u8>, &'static str>, u64, u64)>,
    voice: &'static str,
    language: Option<&'static str>,
) {
    while let Some((turn, text, queued_at, speed)) = jobs.recv().await {
        if !clock.is_current(turn) { continue; }
        let mut queue_ms = queued_at.elapsed().as_millis() as u64;
        let mut synthesis_ms = 0;
        let audio = if let Some(engine) = state.mithi.clone() {
            // Realtime synthesis must honor the same registry as the HTTP API.
            // Fail closed if registry access fails; never synthesize a disabled voice.
            if let Some(db) = state.identity.clone() {
                let enabled = tokio::task::spawn_blocking(move || {
                    let db = db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
                    Ok::<bool, rusqlite::Error>(identity::voice_settings(&db)?.iter().any(|v| v.voice_id == voice && v.enabled))
                }).await;
                let code = match enabled {
                    Ok(Ok(true)) => None,
                    Ok(Ok(false)) => Some("voice_disabled"),
                    _ => Some("voice_registry_unavailable"),
                };
                if let Some(code) = code {
                    if clock.is_current(turn) && output.send((turn, Err(code), queue_ms, 0)).await.is_err() { break; }
                    continue;
                }
            }
            let mut changes = clock.subscribe();
            if *changes.borrow_and_update() != turn { continue; }
            let permit = tokio::select! {
                biased;
                _ = changes.changed() => continue,
                result = state.tts_slots.clone().acquire_owned() => match result {
                    Ok(permit) => permit,
                    Err(_) => break,
                },
            };
            let plan = match tts_runtime::route(&text, language, &engine, voice, false) {
                Ok(plan) => plan,
                Err(_) => {
                    drop(permit);
                    if clock.is_current(turn) && output.send((turn, Err("unsupported_language"), queue_ms, 0)).await.is_err() { break; }
                    continue;
                }
            };
            queue_ms = queued_at.elapsed().as_millis() as u64;
            let started = std::time::Instant::now();
            let guard = tts_runtime::CancelOnDrop::new();
            let cancel = guard.0.clone();
            let task = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                tts_runtime::render_complete(&engine, &plan, voice, speed, false, 24000, &cancel)
            });
            let result = tokio::select! {
                biased;
                _ = changes.changed() => { drop(guard); continue; },
                result = task => result,
            };
            synthesis_ms = started.elapsed().as_millis() as u64;
            match result {
                Ok(Ok(wav)) if wav.len() <= 4 * 1024 * 1024 => Ok(wav),
                _ => Err("tts_failed"),
            }
        } else { Err("tts_not_configured") };
        if clock.is_current(turn) && output.send((turn, audio, queue_ms, synthesis_ms)).await.is_err() { break; }
    }
}


fn browser_origin_allowed(headers: &HeaderMap, allowed: Option<&str>) -> bool {
    let Some(allowed) = allowed else { return false; };
    let Ok(url) = reqwest::Url::parse(allowed) else { return false; };
    if !matches!(url.scheme(), "http" | "https") ||
        !matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")) ||
        url.origin().ascii_serialization() != allowed {
        return false;
    }
    let mut origins = headers.get_all(header::ORIGIN).iter();
    origins.next().and_then(|v| v.to_str().ok()) == Some(allowed) && origins.next().is_none()
}

#[test]
fn realtime_browser_origin_is_explicit_and_local() {
    let mut headers = HeaderMap::new();
    headers.insert(header::ORIGIN, "http://localhost:8000".parse().unwrap());
    assert!(browser_origin_allowed(&headers, Some("http://localhost:8000")));
    assert!(!browser_origin_allowed(&headers, None));
    assert!(!browser_origin_allowed(&headers, Some("http://localhost:8001")));
    headers.insert(header::ORIGIN, "https://example.com".parse().unwrap());
    assert!(!browser_origin_allowed(&headers, Some("https://example.com")));
}


/// Bound socket write stalls so a non-reading peer cannot retain a session
/// indefinitely. On timeout callers must terminate the socket, not retry.
async fn realtime_send(
    socket: &mut axum::extract::ws::WebSocket,
    message: axum::extract::ws::Message,
) -> Result<(), ()> {
    match tokio::time::timeout(Duration::from_secs(2), socket.send(message)).await {
        Ok(Ok(())) => Ok(()),
        _ => Err(()),
    }
}


struct RuntimeMetrics {
    windows: [std::sync::Mutex<swarai_core::pipeline::LatencyWindow>; 7],
}
impl RuntimeMetrics {
    fn new() -> Self {
        Self { windows: std::array::from_fn(|_| std::sync::Mutex::new(
            swarai_core::pipeline::LatencyWindow::new(512).expect("valid metrics capacity")
        )) }
    }
    fn observe(&self, index: usize, ms: u64) {
        if let Some(window) = self.windows.get(index) {
            if let Ok(mut window) = window.lock() { window.observe(ms); }
        }
    }
}
async fn latency_metrics(State(state): State<AppState>) -> Json<serde_json::Value> {
    let names = ["stt_elapsed_ms", "endpoint_to_first_reply_ms", "endpoint_to_first_audio_ms", "tts_queue_ms", "tts_synthesis_ms", "http_tts_elapsed_ms", "http_stt_elapsed_ms"];
    let mut metrics = serde_json::Map::new();
    for (name, window) in names.into_iter().zip(state.metrics.windows.iter()) {
        let snapshot = window.lock().ok().and_then(|w| w.snapshot());
        metrics.insert(name.to_owned(), serde_json::json!(snapshot));
    }
    Json(serde_json::json!({"scope":"process_realtime_and_http","window_capacity":512,"metrics":metrics}))
}


/// Linux procfs counters describe this API process, not external model workers.
#[derive(Serialize, Default)]
struct ProcessResources {
    resident_bytes: Option<u64>,
    peak_resident_bytes: Option<u64>,
    threads: Option<u64>,
    cpu_user_ticks: Option<u64>,
    cpu_system_ticks: Option<u64>,
}

fn parse_process_resources(status: &str, stat: &str) -> ProcessResources {
    fn field(status: &str, key: &str) -> Option<u64> {
        status.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            if name != key { return None; }
            value.split_whitespace().next()?.parse().ok()
        })
    }
    // The command name may contain spaces or parentheses; use the last ')'.
    let tail: Vec<&str> = stat.rsplit_once(')').map(|(_, rest)| rest.split_whitespace().collect()).unwrap_or_default();
    ProcessResources {
        resident_bytes: field(status, "VmRSS").and_then(|v| v.checked_mul(1024)),
        peak_resident_bytes: field(status, "VmHWM").and_then(|v| v.checked_mul(1024)),
        threads: field(status, "Threads"),
        cpu_user_ticks: tail.get(11).and_then(|v| v.parse().ok()),
        cpu_system_ticks: tail.get(12).and_then(|v| v.parse().ok()),
    }
}

async fn resource_metrics(State(state): State<AppState>) -> Json<serde_json::Value> {
    let resources = tokio::task::spawn_blocking(|| {
        #[cfg(target_os = "linux")]
        {
            let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
            let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
            parse_process_resources(&status, &stat)
        }
        #[cfg(not(target_os = "linux"))]
        { ProcessResources::default() }
    }).await.unwrap_or_default();
    Json(serde_json::json!({
        "scope":"api_process_only",
        "platform":std::env::consts::OS,
        "process":resources,
        "available_session_slots":state.sessions.available(),
        "available_stt_slots":state.stt_slots.available_permits(),
        "available_tts_slots":state.tts_slots.available_permits(),
        "available_inference_slots":(state.stt_slots.available_permits() + state.tts_slots.available_permits())
    }))
}

#[test]
fn parses_procfs_resources() {
    let status = "VmRSS: 1024 kB\nVmHWM: 2048 kB\nThreads: 4\n";
    let stat = "123 (name with ) spaces) S 0 0 0 0 0 0 0 0 0 0 12 34";
    let r = parse_process_resources(status, stat);
    assert_eq!(r.resident_bytes, Some(1048576));
    assert_eq!(r.peak_resident_bytes, Some(2097152));
    assert_eq!(r.threads, Some(4));
    assert_eq!(r.cpu_user_ticks, Some(12));
    assert_eq!(r.cpu_system_ticks, Some(34));
}


/// Baseline browser hardening for the local preview. Inline script/style
/// allowances are temporary until the Studio assets are externalized.
async fn security_headers(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    for (name, value) in [
        ("x-content-type-options", "nosniff"),
        ("x-frame-options", "DENY"),
        ("referrer-policy", "no-referrer"),
        ("permissions-policy", "camera=(), geolocation=(), microphone=(self)"),
        ("cache-control", "no-store"),
        ("content-security-policy", "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; connect-src 'self'; media-src 'self' blob:; img-src 'self' data:; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'"),
    ] {
        headers.insert(axum::http::HeaderName::from_static(name), axum::http::HeaderValue::from_static(value));
    }
    response
}


async fn operator_auth(
    State(key): State<Arc<String>>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    if request.uri().path().starts_with("/v1/") && request.extensions().get::<BrowserTicketPrincipal>().is_none() {
        let mut values = request.headers().get_all(header::AUTHORIZATION).iter();
        let supplied = values.next().and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "));
        let valid = values.next().is_none() && supplied.is_some_and(|v| operator_key_matches(key.as_bytes(), v.as_bytes()));
        if !valid {
            return (axum::http::StatusCode::UNAUTHORIZED,
                [(header::WWW_AUTHENTICATE, "Bearer")],
                "Authentication required").into_response();
        }
    }
    next.run(request).await
}

fn operator_key_matches(expected: &[u8], supplied: &[u8]) -> bool {
    if expected.len() != supplied.len() { return false; }
    let mut difference = 0u8;
    for (&a, &b) in expected.iter().zip(supplied) { difference |= a ^ b; }
    std::hint::black_box(difference) == 0
}

#[test]
fn operator_key_comparison() {
    assert!(operator_key_matches(b"secret", b"secret"));
    assert!(!operator_key_matches(b"secret", b"secreT"));
    assert!(!operator_key_matches(b"secret", b"short"));
}

#[derive(Serialize)]
struct VoiceDefinition {
    id: &'static str,
    name: &'static str,
    gender: &'static str,
    languages: &'static [&'static str],
    quality_status: &'static str,
}
const VOICE_CATALOG: &[VoiceDefinition] = &[
    VoiceDefinition { id: "charvi", name: "Charvi", gender: "female", languages: &["hi","en"], quality_status: "preview" },
    VoiceDefinition { id: "satvik", name: "Satvik", gender: "male", languages: &["hi","en"], quality_status: "preview" },
    VoiceDefinition { id: "kokoro_beta", name: "Kokoro Beta", gender: "female", languages: &["hi","en"], quality_status: "preview" },
    VoiceDefinition { id: "kokoro_psi", name: "Kokoro Psi", gender: "male", languages: &["hi","en"], quality_status: "preview" },
];

async fn voices(State(state): State<AppState>) -> Response {
    let settings = if let Some(db) = state.identity.clone() {
        match tokio::task::spawn_blocking(move || {
            let db = db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
            identity::voice_settings(&db)
        }).await {
            Ok(Ok(settings)) => Some(settings),
            _ => return error_response(StatusCode::SERVICE_UNAVAILABLE, "voice_registry_unavailable", "Voice registry unavailable."),
        }
    } else { None };
    let mut available = Vec::new();
    if let Some(engine) = &state.mithi {
        for voice in VOICE_CATALOG.iter().filter(|v| engine.supports_voice(v.id)) {
            let name = match &settings {
                Some(settings) => match settings.iter().find(|v| v.voice_id == voice.id && v.enabled) {
                    Some(setting) => setting.display_name.as_str(),
                    None => continue,
                },
                None => voice.name,
            };
            let name = match (engine.voice_engine(voice.id), voice.id) { ("kitten-pico", "charvi") => format!("{name} (Eleanor / Priya)"), ("kitten-pico", "satvik") => format!("{name} (Otis / Arjun)"), ("kitten-pico", "kokoro_beta") => "Edith / Priya (Kitten Pico)".to_owned(), ("kitten-pico", "kokoro_psi") => "Frank / Arjun (Kitten Pico)".to_owned(), ("kokoro", "charvi") => format!("{name} (Kokoro Alpha)"), ("kokoro", "satvik") => format!("{name} (Kokoro Omega)"), ("kokoro", "kokoro_beta") => format!("{name} (hf_beta)"), ("indic", "charvi") => format!("{name} (Indic female)"), ("indic", "satvik") => format!("{name} (Indic male)"), _ => name.to_owned() };
            available.push(serde_json::json!({"id":voice.id,"name":name,"gender":voice.gender,"languages":engine.supported_languages(voice.id),"quality_status":voice.quality_status,"engine":engine.voice_engine(voice.id),"speed_supported":engine.supports_speed(voice.id)}));
        }
    }
    Json(serde_json::json!({"voices":available,"engine_configured":state.mithi.is_some(),"production_approved":false})).into_response()
}

#[test]
fn voice_catalog_has_unique_ids_and_default() {
    let mut ids = std::collections::HashSet::new();
    for voice in VOICE_CATALOG {
        assert!(ids.insert(voice.id));
        assert!(!voice.languages.is_empty());
    }
    assert!(ids.contains(default_voice().as_str()));
}


fn operator_authorized(headers: &HeaderMap) -> bool {
    let Ok(key) = env::var("SWARAI_OPERATOR_API_KEY") else { return false; };
    if !valid_operator_key(&key) { return false; }
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let supplied = values.next().and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer "));
    values.next().is_none() && supplied.is_some_and(|v| operator_key_matches(key.as_bytes(),v.as_bytes()))
}

async fn admin_voices(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !platform_access(&state,&headers).await {
        return error_response(StatusCode::UNAUTHORIZED,"authentication_required","Administrator credentials required.");
    }
    let engine = state.mithi.clone();
    let Some(db) = state.identity else {
        return error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Configure persistent identity storage.");
    };
    match tokio::task::spawn_blocking(move || {
        let db = db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
        identity::voice_settings(&db)
    }).await {
        Ok(Ok(mut settings)) => {
            settings.retain(|v| engine.as_ref().is_some_and(|e| e.supports_voice(&v.voice_id)));
            Json(serde_json::json!({"voices":settings,"engine":engine.as_ref().map(|e|e.engine_name())})).into_response()
        },
        _ => error_response(StatusCode::SERVICE_UNAVAILABLE,"voice_registry_unavailable","Voice registry unavailable."),
    }
}

#[derive(Deserialize)]
struct VoiceUpdate { voice_id: String, display_name: String, enabled: bool }

async fn admin_update_voice(State(state): State<AppState>, headers: HeaderMap, Json(update): Json<VoiceUpdate>) -> Response {
    if !platform_access(&state,&headers).await {
        return error_response(StatusCode::UNAUTHORIZED,"authentication_required","Administrator credentials required.");
    }
    if !VOICE_CATALOG.iter().any(|v| v.id == update.voice_id) {
        return error_response(StatusCode::BAD_REQUEST,"invalid_voice","Unknown voice.");
    }
    let Some(db) = state.identity else {
        return error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Configure persistent identity storage.");
    };
    match tokio::task::spawn_blocking(move || {
        let db = db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
        identity::update_voice_setting(&db,&update.voice_id,&update.display_name,update.enabled)
    }).await {
        Ok(Ok(true)) => StatusCode::NO_CONTENT.into_response(),
        Ok(Ok(false)) => error_response(StatusCode::BAD_REQUEST,"invalid_voice_settings","Invalid voice settings."),
        _ => error_response(StatusCode::SERVICE_UNAVAILABLE,"voice_registry_unavailable","Voice registry unavailable."),
    }
}

fn required_scope(method: &axum::http::Method, path: &str) -> Option<&'static str> {
    match (method.as_str(), path) {
        ("POST", "/v1/audio/speech") => Some("speech:write"),
        ("POST", path) if path.strip_prefix("/v1/text-to-speech/").is_some_and(|tail| {
            let voice = tail.strip_suffix("/stream").unwrap_or(tail);
            !voice.is_empty() && !voice.contains('/')
        }) => Some("speech:write"),
        ("POST", "/v1/speech-to-text") => Some("transcription:write"),
        ("POST", "/v1/audio/transcriptions") | ("POST", "/v1/audio/diarization") => Some("transcription:write"),
        ("GET", "/v1/realtime/stt") | ("POST", "/v1/realtime/webrtc") => Some("realtime:connect"),
        ("GET", "/v1/realtime") | ("POST", "/v1/realtime/ticket") => Some("realtime:connect"),
        ("GET", "/v1/voices") | ("GET", "/v1/audio/voices") | ("GET", "/v1/audio/languages") => Some("speech:write"),
        ("GET", "/v1/models") | ("GET", "/v1/audio/models") | ("GET", "/v1/audio/capabilities") => Some("speech:write"),
        ("GET", path) if path.starts_with("/v1/models/") => Some("speech:write"),
        _ => None,
    }
}

#[derive(Clone)]
struct TenantPrincipal { organization_id: String }

async fn tenant_auth(
    State(db): State<Arc<std::sync::Mutex<rusqlite::Connection>>>,
    mut request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    if !request.uri().path().starts_with("/v1/") || operator_authorized(request.headers()) || request.extensions().get::<BrowserTicketPrincipal>().is_some() {
        return next.run(request).await;
    }
    if request.uri().path().starts_with("/v1/admin/") || matches!(request.uri().path(), "/v1/metrics/latency" | "/v1/metrics/resources" | "/v1/metrics/tts") {
        let allowed = account_mutation_origin(request.headers());
        let token = account_bearer(request.headers());
        if allowed && let Some(token) = token {
            let authorized = tokio::task::spawn_blocking(move || {
                let db = db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
                identity::platform_admin_session(&db,&token)
            }).await;
            if matches!(authorized, Ok(Ok(true))) { return next.run(request).await; }
        }
        return error_response(StatusCode::FORBIDDEN,"operator_required","Platform administrator required.");
    }
    let Some(scope) = required_scope(request.method(), request.uri().path()) else {
        return error_response(StatusCode::FORBIDDEN,"access_denied","Operator authorization required.");
    };
    let token = {
        let mut values = request.headers().get_all(header::AUTHORIZATION).iter();
        let token = values.next().and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer "));
        if values.next().is_some() { None } else { token.map(str::to_owned) }
    };
    let Some(token) = token else {
        return error_response(StatusCode::UNAUTHORIZED,"authentication_required","API key or signed-in Studio session required.");
    };
    // Studio sessions are limited to explicit browser speech operations.
    // External API clients continue using scoped keys; never accept a customer
    // session for administrator endpoints or direct WebSocket upgrades.
    if request.headers().contains_key("x-swarai-studio-organization") {
        let permitted = matches!((request.method().as_str(), request.uri().path()),
            ("GET", "/v1/voices") | ("GET", "/v1/audio/languages") | ("POST", "/v1/audio/speech") |
            ("POST", "/v1/audio/transcriptions") | ("POST", "/v1/realtime/ticket"));
        let organization_id = {
            let mut values = request.headers().get_all("x-swarai-studio-organization").iter();
            let value = values.next().and_then(|v| v.to_str().ok())
                .filter(|v| v.len()==64 && v.bytes().all(|b| b.is_ascii_hexdigit()));
            if values.next().is_some() { None } else { value.map(str::to_owned) }
        };
        let Some(organization_id) = organization_id.filter(|_| permitted && account_mutation_origin(request.headers())) else {
            return error_response(StatusCode::FORBIDDEN,"studio_access_denied","Invalid Studio request.");
        };
        let org = organization_id.clone();
        let result = tokio::task::spawn_blocking(move || {
            let db = db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
            identity::authorize_studio_session(&db, &token, &org)
        }).await;
        return match result {
            Ok(Ok(true)) => {
                request.extensions_mut().insert(TenantPrincipal { organization_id });
                next.run(request).await
            }
            Ok(Ok(false)) => error_response(StatusCode::UNAUTHORIZED,"invalid_studio_session","Sign in to an active customer workspace."),
            _ => error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Authorization service unavailable."),
        };
    }
    let discovery = request.method() == axum::http::Method::GET &&
        (matches!(request.uri().path(), "/v1/models" | "/v1/audio/models" | "/v1/audio/capabilities") ||
            request.uri().path().starts_with("/v1/models/"));
    match tokio::task::spawn_blocking(move || {
        let db = db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
        let authorized = identity::authorize_api_key(&db, &token, scope)?;
        if authorized.is_none() && discovery {
            identity::authorize_api_key(&db, &token, "transcription:write")
        } else { Ok(authorized) }
    }).await {
        Ok(Ok(Some(organization_id))) => {
            request.extensions_mut().insert(TenantPrincipal { organization_id });
            next.run(request).await
        }
        Ok(Ok(None)) => error_response(StatusCode::UNAUTHORIZED,"invalid_api_key","Invalid or unauthorized API key."),
        _ => error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Authorization service unavailable."),
    }
}

#[test]
fn tenant_scope_mapping_is_explicit() {
    use axum::http::Method;
    assert_eq!(required_scope(&Method::POST,"/v1/audio/speech"),Some("speech:write"));
    assert_eq!(required_scope(&Method::POST,"/v1/text-to-speech/charvi"),Some("speech:write"));
    assert_eq!(required_scope(&Method::POST,"/v1/text-to-speech/charvi/stream"),Some("speech:write"));
    assert_eq!(required_scope(&Method::POST,"/v1/speech-to-text"),Some("transcription:write"));
    assert_eq!(required_scope(&Method::POST,"/v1/text-to-speech/charvi/other"),None);
    assert_eq!(required_scope(&Method::GET,"/v1/realtime"),Some("realtime:connect"));
    assert_eq!(required_scope(&Method::GET,"/v1/audio/models"),Some("speech:write"));
    assert_eq!(required_scope(&Method::GET,"/v1/models/swarai-stt"),Some("speech:write"));
    assert_eq!(required_scope(&Method::POST,"/v1/models/swarai-stt"),None);
    assert_eq!(required_scope(&Method::GET,"/v1/audio/voices"),Some("speech:write"));
    assert_eq!(required_scope(&Method::GET,"/v1/realtime/stt"),Some("realtime:connect"));
    assert_eq!(required_scope(&Method::POST,"/v1/realtime/webrtc"),Some("realtime:connect"));
    assert_eq!(required_scope(&Method::POST,"/v1/audio/diarization"),Some("transcription:write"));
    assert_eq!(required_scope(&Method::POST,"/v1/admin/voices"),None);
    assert_eq!(required_scope(&Method::GET,"/v1/metrics/resources"),None);
}

#[derive(Deserialize)]
struct AccountLogin { email: String, password: String }

fn account_bearer(headers: &HeaderMap) -> Option<String> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let token = values.next()?.to_str().ok()?.strip_prefix("Bearer ")?;
    if values.next().is_some() || token.len()!=64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
    Some(token.to_owned())
}

fn account_browser_origin(headers: &HeaderMap) -> bool {
    let configured = env::var("SWARAI_ACCOUNT_BROWSER_ORIGIN").ok();
    browser_origin_allowed(headers, configured.as_deref())
}
fn account_operator_request(headers: &HeaderMap) -> bool {
    !headers.contains_key(header::ORIGIN) && operator_authorized(headers)
}
fn account_mutation_origin(headers: &HeaderMap) -> bool {
    !headers.contains_key(header::ORIGIN) || account_browser_origin(headers)
}
fn browser_registration_enabled() -> bool {
    matches!(env::var("SWARAI_BROWSER_REGISTRATION").as_deref(), Ok("true"))
}
async fn account_browser_config(State(state): State<AppState>) -> Json<serde_json::Value> {
    let enabled = state.identity.is_some() && env::var("SWARAI_ACCOUNT_BROWSER_ORIGIN").ok().is_some_and(|origin| {
        let mut headers = HeaderMap::new();
        if let Ok(value) = origin.parse::<axum::http::HeaderValue>() { headers.insert(header::ORIGIN,value); }
        browser_origin_allowed(&headers,Some(&origin))
    });
    Json(serde_json::json!({"browser_login_enabled":enabled,"registration_enabled":enabled && browser_registration_enabled()}))
}

async fn account_login(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<AccountLogin>) -> Response {
    // Same-origin browser credentials or authorized native provisioning.
    // Sessions are explicit bearer tokens, never ambient cookies.
    if !account_browser_origin(&headers) && !account_operator_request(&headers) {
        return error_response(StatusCode::FORBIDDEN,"origin_not_allowed","Browser origin or local operator authorization required.");
    }
    let Some(db)=state.identity else { return error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."); };
    match tokio::task::spawn_blocking(move || {
        let db=db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
        identity::login(&db,&input.email,&input.password)
    }).await {
        Ok(Ok(Some(token))) => ([(header::CACHE_CONTROL,"no-store")], Json(serde_json::json!({"session_token":token,"expires_in":43200}))).into_response(),
        Ok(Ok(None)) => error_response(StatusCode::UNAUTHORIZED,"invalid_credentials","Invalid credentials."),
        _ => error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."),
    }
}

async fn account_me(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(token)=account_bearer(&headers) else { return error_response(StatusCode::UNAUTHORIZED,"authentication_required","Session required."); };
    let Some(db)=state.identity else { return error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."); };
    match tokio::task::spawn_blocking(move || {
        let db=db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
        let Some(user_id) = identity::session_user(&db,&token)? else { return Ok(None); };
        let mut stmt = db.prepare("SELECT o.id,o.name,m.role FROM memberships m JOIN organizations o ON o.id=m.organization_id WHERE m.user_id=?1 AND o.disabled_at IS NULL ORDER BY o.name,o.id LIMIT 100")?;
        let organizations = stmt.query_map([&user_id], |r| Ok(serde_json::json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"role":r.get::<_,String>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok::<_,rusqlite::Error>(Some(serde_json::json!({"user_id":user_id,"organizations":organizations})))
    }).await {
        Ok(Ok(Some(account))) => Json(account).into_response(),
        Ok(Ok(None)) => error_response(StatusCode::UNAUTHORIZED,"invalid_session","Invalid session."),
        _ => error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."),
    }
}

async fn account_logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(token)=account_bearer(&headers).filter(|_| account_mutation_origin(&headers)) else { return error_response(StatusCode::UNAUTHORIZED,"authentication_required","Session required."); };
    let Some(db)=state.identity else { return error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."); };
    match tokio::task::spawn_blocking(move || {
        let db=db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
        identity::revoke_session(&db,&token)
    }).await {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        _ => error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."),
    }
}

#[test]
fn account_bearer_rejects_duplicate_and_wrong_type() {
    let mut headers=HeaderMap::new();
    let value=format!("Bearer {}", "a".repeat(64));
    headers.insert(header::AUTHORIZATION,value.parse().unwrap());
    assert!(account_bearer(&headers).is_some());
    headers.append(header::AUTHORIZATION,value.parse().unwrap());
    assert!(account_bearer(&headers).is_none());
    headers.insert(header::AUTHORIZATION,"Bearer swk_invalid".parse().unwrap());
    assert!(account_bearer(&headers).is_none());
}

#[derive(Deserialize)]
struct AccountRegistration { email: String, password: String, organization: String }
#[derive(Deserialize)]
struct VerificationIssue { user_id: String }
#[derive(Deserialize)]
struct VerificationConfirm { token: String }

// Local browser signup is opt-in. The operator must deliver the verification
// token to the actual mailbox owner; there is no automatic email delivery.
async fn account_register(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<AccountRegistration>) -> Response {
    if !account_operator_request(&headers) && !(browser_registration_enabled() && account_browser_origin(&headers)) {
        return error_response(StatusCode::UNAUTHORIZED,"authentication_required","Local operator required.");
    }
    let Some(db)=state.identity else { return error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."); };
    match tokio::task::spawn_blocking(move || {
        let mut db=db.lock().map_err(|_| identity::RegistrationError::Database(rusqlite::Error::InvalidQuery))?;
        identity::register(&mut db,&input.email,&input.password,&input.organization)
    }).await {
        Ok(Ok(account)) => (StatusCode::CREATED,Json(account)).into_response(),
        Ok(Err(identity::RegistrationError::InvalidInput | identity::RegistrationError::Credentials)) => error_response(StatusCode::BAD_REQUEST,"invalid_registration","Invalid registration details."),
        Ok(Err(identity::RegistrationError::Database(rusqlite::Error::SqliteFailure(e,_)))) if e.code == rusqlite::ErrorCode::ConstraintViolation => error_response(StatusCode::CONFLICT,"registration_conflict","Account could not be created."),
        _ => error_response(StatusCode::SERVICE_UNAVAILABLE,"registration_unavailable","Registration unavailable."),
    }
}

async fn account_pending_verification(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !account_operator_request(&headers) {
        return error_response(StatusCode::UNAUTHORIZED,"authentication_required","Local operator required.");
    }
    let Some(db) = state.identity else { return error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."); };
    match tokio::task::spawn_blocking(move || {
        let db = db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
        let mut stmt = db.prepare("SELECT id,email_normalized,created_at FROM users WHERE email_verified_at IS NULL AND disabled_at IS NULL ORDER BY created_at DESC,id LIMIT 100")?;
        let users = stmt.query_map([], |r| Ok(serde_json::json!({"user_id":r.get::<_,String>(0)?,"email":r.get::<_,String>(1)?,"created_at":r.get::<_,i64>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok::<_,rusqlite::Error>(users)
    }).await {
        Ok(Ok(users)) => Json(serde_json::json!({"users":users})).into_response(),
        _ => error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."),
    }
}

async fn account_issue_verification(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<VerificationIssue>) -> Response {
    if headers.contains_key(header::ORIGIN) || !operator_authorized(&headers) {
        return error_response(StatusCode::UNAUTHORIZED,"authentication_required","Local operator required.");
    }
    let Some(db)=state.identity else { return error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."); };
    match tokio::task::spawn_blocking(move || {
        let db=db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
        identity::issue_email_verification(&db,&input.user_id)
    }).await {
        Ok(Ok(Some(token))) => Json(serde_json::json!({"verification_token":token,"expires_in":3600})).into_response(),
        Ok(Ok(None)) => error_response(StatusCode::NOT_FOUND,"verification_unavailable","Account unavailable for verification."),
        _ => error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."),
    }
}

async fn account_confirm_verification(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<VerificationConfirm>) -> Response {
    if !account_operator_request(&headers) && !account_browser_origin(&headers) {
        return error_response(StatusCode::UNAUTHORIZED,"authentication_required","Local operator required.");
    }
    let Some(db)=state.identity else { return error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."); };
    match tokio::task::spawn_blocking(move || {
        let mut db=db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
        identity::verify_email(&mut db,&input.token)
    }).await {
        Ok(Ok(true)) => StatusCode::NO_CONTENT.into_response(),
        Ok(Ok(false)) => error_response(StatusCode::BAD_REQUEST,"invalid_verification","Invalid or expired verification token."),
        _ => error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."),
    }
}

 
// A process-wide bounded budget for expensive local account operations.
// Do not trust forwarded IP headers. Public deployment remains prohibited.
struct AccountRateLimit {
    window: std::time::Instant,
    used: u32,
}
impl AccountRateLimit {
    fn new() -> Self { Self { window: std::time::Instant::now(), used: 0 } }
    fn admit(&mut self, now: std::time::Instant) -> bool {
        if now.saturating_duration_since(self.window) >= Duration::from_secs(60) {
            self.window = now;
            self.used = 0;
        }
        if self.used >= 12 { return false; }
        self.used += 1;
        true
    }
}
async fn account_rate_limit(
    State(limit): State<Arc<std::sync::Mutex<AccountRateLimit>>>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    if request.method() == axum::http::Method::POST && matches!(
        request.uri().path(),
        "/admin/login" | "/account/login" | "/account/register" | "/account/verification/issue" | "/account/verification/confirm" | "/account/keys/issue" | "/account/keys/copy"
    ) {
        let admitted = match limit.lock() {
            Ok(mut guard) => guard.admit(std::time::Instant::now()),
            Err(_) => return error_response(StatusCode::SERVICE_UNAVAILABLE, "rate_limit_unavailable", "Account operations unavailable."),
        };
        if !admitted {
            let mut response = error_response(StatusCode::TOO_MANY_REQUESTS, "rate_limit", "Account operation limit reached.");
            response.headers_mut().insert(header::RETRY_AFTER, axum::http::HeaderValue::from_static("60"));
            return response;
        }
    }
    next.run(request).await
}
#[cfg(test)]
mod account_rate_limit_tests {
    use super::*;
    #[test]
    fn budget_is_bounded_and_resets() {
        let mut limit = AccountRateLimit::new();
        let start = limit.window;
        for _ in 0..12 { assert!(limit.admit(start)); }
        assert!(!limit.admit(start + Duration::from_secs(59)));
        assert!(limit.admit(start + Duration::from_secs(60)));
    }
}

#[derive(Deserialize)]
struct AccountKeyIssue { organization_id: String, label: String, scopes: Vec<String>, ttl_seconds: i64 }
#[derive(Deserialize)]
struct AccountKeyRevoke { organization_id: String, key_id: String }

// Browser and native clients use explicit bearer sessions; no cookie auth.
async fn account_issue_key(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<AccountKeyIssue>) -> Response {
    let Some(token)=account_bearer(&headers).filter(|_| account_mutation_origin(&headers)) else {
        return error_response(StatusCode::UNAUTHORIZED,"authentication_required","Authorized session required.");
    };
    let Some(db)=state.identity else { return error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."); };
    match tokio::task::spawn_blocking(move || {
        let mut db=db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
        identity::issue_api_key(&mut db,&token,&input.organization_id,&input.label,&input.scopes,input.ttl_seconds)
    }).await {
        Ok(Ok(Some(key))) => (StatusCode::CREATED, [(header::CACHE_CONTROL,"no-store")], Json(serde_json::json!({"id":key.id,"token":key.token}))).into_response(),
        Ok(Ok(None)) => error_response(StatusCode::FORBIDDEN,"key_issue_denied","Key issuance denied."),
        _ => error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."),
    }
}

#[derive(Deserialize)]
struct AccountKeyQuery { organization_id: String }

async fn account_list_keys(
    State(state): State<AppState>,
    headers: HeaderMap,
    axum::extract::Query(input): axum::extract::Query<AccountKeyQuery>,
) -> Response {
    let Some(token) = account_bearer(&headers) else {
        return error_response(StatusCode::UNAUTHORIZED,"authentication_required","Session required.");
    };
    let Some(db) = state.identity else {
        return error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable.");
    };
    match tokio::task::spawn_blocking(move || {
        let db = db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
        let Some(user) = identity::session_user(&db, &token)? else { return Ok(None); };
        let allowed: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM memberships m JOIN organizations o ON o.id=m.organization_id WHERE m.user_id=?1 AND m.organization_id=?2 AND m.role IN ('owner','admin') AND o.disabled_at IS NULL)",
            rusqlite::params![user,input.organization_id], |r| r.get(0))?;
        if !allowed { return Ok(None); }
        let recovery=identity::recovery_secret()?;
        let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|_|rusqlite::Error::InvalidQuery)?.as_secs() as i64;
        let mut stmt = db.prepare("SELECT id,label,created_at,expires_at,revoked_at,token_hash FROM api_keys WHERE organization_id=?1 AND deleted_at IS NULL ORDER BY created_at DESC,id LIMIT 1000")?;
        let rows = stmt.query_map([&input.organization_id], |r| {
            let id:String=r.get(0)?;
            let expires:Option<i64>=r.get(3)?;
            let revoked:Option<i64>=r.get(4)?;
            let digest:Vec<u8>=r.get(5)?;
            let copyable=revoked.is_none() && expires.is_none_or(|e|e>now) && identity::recoverable_api_key(recovery.as_ref(),&input.organization_id,&id,&digest).is_some();
            Ok(serde_json::json!({"id":id,"label":r.get::<_,String>(1)?,"created_at":r.get::<_,i64>(2)?,"expires_at":expires,"revoked_at":revoked,"copyable":copyable}))
        })?;
        let mut keys = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut scopes = db.prepare("SELECT scope FROM api_key_scopes WHERE key_id=?1 ORDER BY scope")?;
        for key in &mut keys {
            let id = key["id"].as_str().ok_or(rusqlite::Error::InvalidQuery)?;
            let values = scopes.query_map([id], |r| r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            key["scopes"] = serde_json::json!(values);
        }
        Ok::<_,rusqlite::Error>(Some(keys))
    }).await {
        Ok(Ok(Some(keys))) => ([(header::CACHE_CONTROL,"no-store")],Json(serde_json::json!({"keys":keys}))).into_response(),
        Ok(Ok(None)) => error_response(StatusCode::FORBIDDEN,"key_list_denied","Key listing denied."),
        _ => error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."),
    }
}

async fn account_revoke_key(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<AccountKeyRevoke>) -> Response {
    let Some(token)=account_bearer(&headers).filter(|_| account_mutation_origin(&headers)) else {
        return error_response(StatusCode::UNAUTHORIZED,"authentication_required","Authorized session required.");
    };
    let Some(db)=state.identity else { return error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."); };
    match tokio::task::spawn_blocking(move || {
        let mut db=db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
        identity::revoke_api_key(&mut db,&token,&input.organization_id,&input.key_id)
    }).await {
        Ok(Ok(true)) => StatusCode::NO_CONTENT.into_response(),
        Ok(Ok(false)) => error_response(StatusCode::FORBIDDEN,"key_revoke_denied","Key revocation denied."),
        _ => error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."),
    }
}

async fn account_copy_key(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<AccountKeyRevoke>) -> Response {
    let Some(token)=account_bearer(&headers).filter(|_|account_mutation_origin(&headers)) else {
        return error_response(StatusCode::UNAUTHORIZED,"authentication_required","Authorized session required.");
    };
    let Some(db)=state.identity else { return error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."); };
    match tokio::task::spawn_blocking(move || {
        let db=db.lock().map_err(|_|rusqlite::Error::InvalidQuery)?;
        identity::copy_api_key(&db,&token,&input.organization_id,&input.key_id,identity::recovery_secret()?.as_ref())
    }).await {
        Ok(Ok(Some(key))) => ([(header::CACHE_CONTROL,"no-store")],Json(serde_json::json!({"token":key}))).into_response(),
        Ok(Ok(None)) => error_response(StatusCode::FORBIDDEN,"key_copy_denied","Key unavailable for copying. Check permissions or create a replacement for a legacy key."),
        _ => error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Key recovery unavailable."),
    }
}

async fn account_delete_key(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<AccountKeyRevoke>) -> Response {
    let Some(token)=account_bearer(&headers).filter(|_| account_mutation_origin(&headers)) else {
        return error_response(StatusCode::UNAUTHORIZED,"authentication_required","Authorized session required.");
    };
    let Some(db)=state.identity else { return error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."); };
    match tokio::task::spawn_blocking(move || {
        let mut db=db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
        identity::delete_api_key(&mut db,&token,&input.organization_id,&input.key_id)
    }).await {
        Ok(Ok(true)) => StatusCode::NO_CONTENT.into_response(),
        Ok(Ok(false)) => error_response(StatusCode::FORBIDDEN,"key_delete_denied","Key deletion denied."),
        _ => error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."),
    }
}


// Platform administration is separate from tenant accounts. The local operator
// credential is never returned to the browser or included in a session token.
async fn platform_access(state: &AppState, headers: &HeaderMap) -> bool {
    if !account_mutation_origin(headers) { return false; }
    if operator_authorized(headers) { return true; }
    let Some(token)=account_bearer(headers) else { return false; };
    let Some(db)=state.identity.clone() else { return false; };
    matches!(tokio::task::spawn_blocking(move || {
        let db=db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
        identity::platform_admin_session(&db,&token)
    }).await,Ok(Ok(true)))
}
async fn platform_login(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<AccountLogin>) -> Response {
    if !account_browser_origin(&headers) && !account_operator_request(&headers) {
        return error_response(StatusCode::FORBIDDEN,"origin_not_allowed","Configured local browser origin required.");
    }
    let Some(db)=state.identity else { return error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."); };
    match tokio::task::spawn_blocking(move || {
        let db=db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
        identity::platform_admin_login(&db,&input.email,&input.password)
    }).await {
        Ok(Ok(Some(token))) => ([(header::CACHE_CONTROL,"no-store")],Json(serde_json::json!({"session_token":token,"expires_in":43200}))).into_response(),
        Ok(Ok(None)) => error_response(StatusCode::UNAUTHORIZED,"invalid_credentials","Invalid administrator credentials."),
        _ => error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."),
    }
}
async fn platform_db<F>(state: AppState, headers: HeaderMap, operation: F) -> Response
where F: FnOnce(&mut rusqlite::Connection) -> rusqlite::Result<serde_json::Value> + Send + 'static {
    if !platform_access(&state,&headers).await {
        return error_response(StatusCode::FORBIDDEN,"operator_required","Authorized local operator required.");
    }
    let Some(db) = state.identity else {
        return error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Configure persistent identity storage.");
    };
    match tokio::task::spawn_blocking(move || {
        let mut db = db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
        operation(&mut db)
    }).await {
        Ok(Ok(data)) => Json(data).into_response(),
        _ => error_response(StatusCode::SERVICE_UNAVAILABLE,"admin_operation_failed","Platform operation failed."),
    }
}
async fn platform_overview(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let health = serde_json::json!({
        "tts_configured":state.mithi.is_some(),"stt_configured":state.recognizer.is_some(),
        "tts_engine":state.mithi.as_ref().map_or("disabled", |e|e.engine_name()),"stt_engine":state.stt_engine,
        "llm_configured":state.llm.is_some(),"available_session_slots":state.sessions.available(),
        "available_inference_slots":(state.stt_slots.available_permits() + state.tts_slots.available_permits())
    });
    platform_db(state,headers,move |db| {
        let count = |sql: &str| db.query_row(sql,[],|r|r.get::<_,i64>(0));
        Ok(serde_json::json!({
            "users":count("SELECT count(*) FROM users u WHERE NOT EXISTS (SELECT 1 FROM platform_admins a WHERE a.user_id=u.id)")?,
            "pending_activation":count("SELECT count(*) FROM users WHERE email_verified_at IS NULL AND disabled_at IS NULL")?,
            "organizations":count("SELECT count(*) FROM organizations")?,
            "disabled_organizations":count("SELECT count(*) FROM organizations WHERE disabled_at IS NOT NULL")?,
            "active_keys":count("SELECT count(*) FROM api_keys k JOIN organizations o ON o.id=k.organization_id WHERE k.revoked_at IS NULL AND (k.expires_at IS NULL OR k.expires_at>unixepoch()) AND o.disabled_at IS NULL")?,
            "health":health
        }))
    }).await
}

#[derive(Deserialize)]
struct PlatformPage { #[serde(default)] offset: u32 }
async fn platform_customers(State(state): State<AppState>, headers: HeaderMap, Query(page): Query<PlatformPage>) -> Response {
    platform_db(state,headers,move |db| {
        let mut stmt=db.prepare("SELECT u.id,u.email_normalized,u.created_at,u.email_verified_at,u.disabled_at,(SELECT count(*) FROM memberships m WHERE m.user_id=u.id) FROM users u WHERE NOT EXISTS (SELECT 1 FROM platform_admins a WHERE a.user_id=u.id) ORDER BY u.created_at DESC,u.id LIMIT 101 OFFSET ?1")?;
        let mut rows=stmt.query_map([page.offset],|r|Ok(serde_json::json!({"id":r.get::<_,String>(0)?,"email":r.get::<_,String>(1)?,"created_at":r.get::<_,i64>(2)?,"email_verified_at":r.get::<_,Option<i64>>(3)?,"disabled_at":r.get::<_,Option<i64>>(4)?,"memberships":r.get::<_,i64>(5)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let more=rows.len()>100; rows.truncate(100);
        Ok(serde_json::json!({"users":rows,"has_more":more}))
    }).await
}
async fn platform_organizations(State(state): State<AppState>, headers: HeaderMap, Query(page): Query<PlatformPage>) -> Response {
    platform_db(state,headers,move |db| {
        let mut stmt=db.prepare("SELECT o.id,o.name,o.created_at,o.disabled_at,(SELECT count(*) FROM memberships m WHERE m.organization_id=o.id) FROM organizations o ORDER BY o.created_at DESC,o.id LIMIT 101 OFFSET ?1")?;
        let mut rows=stmt.query_map([page.offset],|r|Ok(serde_json::json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"created_at":r.get::<_,i64>(2)?,"disabled_at":r.get::<_,Option<i64>>(3)?,"members":r.get::<_,i64>(4)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let more=rows.len()>100; rows.truncate(100);
        Ok(serde_json::json!({"organizations":rows,"has_more":more}))
    }).await
}
#[derive(Deserialize)]
struct PlatformOrgStatus { organization_id: String, disabled: bool }
async fn platform_organization_status(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<PlatformOrgStatus>) -> Response {
    platform_db(state,headers,move |db| {
        let changed=db.execute("UPDATE organizations SET disabled_at=CASE WHEN ?1 THEN COALESCE(disabled_at,unixepoch()) ELSE NULL END WHERE id=?2",rusqlite::params![input.disabled,input.organization_id])?;
        Ok(serde_json::json!({"changed":changed==1}))
    }).await
}
#[derive(Deserialize)]
struct PlatformKeyQuery { organization_id: String, #[serde(default)] offset: u32 }
async fn platform_keys(State(state): State<AppState>, headers: HeaderMap, Query(input): Query<PlatformKeyQuery>) -> Response {
    platform_db(state,headers,move |db| {
        let mut stmt=db.prepare("SELECT id,label,created_at,expires_at,revoked_at,deleted_at FROM api_keys WHERE organization_id=?1 ORDER BY created_at DESC,id LIMIT 101 OFFSET ?2")?;
        let mut rows=stmt.query_map(rusqlite::params![input.organization_id,input.offset],|r|Ok(serde_json::json!({"id":r.get::<_,String>(0)?,"label":r.get::<_,String>(1)?,"created_at":r.get::<_,i64>(2)?,"expires_at":r.get::<_,Option<i64>>(3)?,"revoked_at":r.get::<_,Option<i64>>(4)?,"deleted_at":r.get::<_,Option<i64>>(5)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let more=rows.len()>100; rows.truncate(100);
        Ok(serde_json::json!({"keys":rows,"has_more":more}))
    }).await
}
async fn platform_revoke_key(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<AccountKeyRevoke>) -> Response {
    platform_db(state,headers,move |db| {
        let changed=db.execute("UPDATE api_keys SET revoked_at=unixepoch() WHERE id=?1 AND organization_id=?2 AND revoked_at IS NULL",rusqlite::params![input.key_id,input.organization_id])?;
        Ok(serde_json::json!({"changed":changed==1}))
    }).await
}
async fn platform_pending_activations(State(state): State<AppState>, headers: HeaderMap, Query(page): Query<PlatformPage>) -> Response {
    platform_db(state,headers,move |db| {
        let mut stmt=db.prepare("SELECT id,email_normalized,created_at FROM users WHERE email_verified_at IS NULL AND disabled_at IS NULL ORDER BY created_at DESC,id LIMIT 101 OFFSET ?1")?;
        let mut rows=stmt.query_map([page.offset],|r|Ok(serde_json::json!({"user_id":r.get::<_,String>(0)?,"email":r.get::<_,String>(1)?,"created_at":r.get::<_,i64>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let more=rows.len()>100; rows.truncate(100);
        Ok(serde_json::json!({"users":rows,"has_more":more}))
    }).await
}
async fn platform_issue_activation(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<VerificationIssue>) -> Response {
    platform_db(state,headers,move |db| {
        let token=identity::issue_email_verification(db,&input.user_id)?;
        Ok(serde_json::json!({"verification_token":token,"expires_in":3600}))
    }).await
}


// Explicit request hints have priority; append only whole vocabulary terms
// that fit the existing model adapter's 500-character limit.
fn combine_stt_prompt(explicit: Option<&str>, vocabulary: &str) -> Option<String> {
    let mut result = explicit.unwrap_or("").trim().to_owned();
    for term in vocabulary.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if result.split(',').any(|existing| existing.trim().eq_ignore_ascii_case(term)) { continue; }
        let separator = if result.is_empty() { "" } else { ", " };
        if result.chars().count() + separator.len() + term.chars().count() > 500 { continue; }
        result.push_str(separator);
        result.push_str(term);
    }
    (!result.is_empty()).then_some(result)
}
async fn load_stt_vocabulary(state: &AppState, organization: Option<String>) -> Result<String, Response> {
    let Some(org) = organization else { return Ok(String::new()); };
    let Some(db) = state.identity.clone() else { return Err(error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Vocabulary storage unavailable.")); };
    match tokio::task::spawn_blocking(move || {
        let db = db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
        identity::stt_vocabulary(&db,&org)
    }).await {
        Ok(Ok(vocabulary)) => Ok(vocabulary),
        _ => Err(error_response(StatusCode::SERVICE_UNAVAILABLE,"vocabulary_unavailable","Workspace vocabulary unavailable.")),
    }
}
#[derive(Deserialize)]
struct VocabularyUpdate { organization_id: String, vocabulary: String }
async fn account_get_vocabulary(State(state): State<AppState>, headers: HeaderMap, Query(input): Query<AccountKeyQuery>) -> Response {
    let Some(token) = account_bearer(&headers) else { return error_response(StatusCode::UNAUTHORIZED,"authentication_required","Session required."); };
    let Some(db) = state.identity else { return error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."); };
    match tokio::task::spawn_blocking(move || {
        let db = db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
        identity::account_stt_vocabulary(&db,&token,&input.organization_id)
    }).await {
        Ok(Ok(Some(vocabulary))) => Json(serde_json::json!({"vocabulary":vocabulary})).into_response(),
        Ok(Ok(None)) => error_response(StatusCode::FORBIDDEN,"vocabulary_denied","Workspace access denied."),
        _ => error_response(StatusCode::SERVICE_UNAVAILABLE,"vocabulary_unavailable","Vocabulary unavailable."),
    }
}
async fn account_save_vocabulary(State(state): State<AppState>, headers: HeaderMap, Json(input): Json<VocabularyUpdate>) -> Response {
    let Some(token) = account_bearer(&headers).filter(|_| account_mutation_origin(&headers)) else { return error_response(StatusCode::UNAUTHORIZED,"authentication_required","Session required."); };
    let vocabulary = input.vocabulary.split(',').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
    if vocabulary.chars().count()>500 || vocabulary.chars().any(char::is_control) { return error_response(StatusCode::BAD_REQUEST,"invalid_vocabulary","Vocabulary must contain at most 500 characters, comma-separated."); }
    let Some(db) = state.identity else { return error_response(StatusCode::SERVICE_UNAVAILABLE,"identity_unavailable","Identity storage unavailable."); };
    match tokio::task::spawn_blocking(move || {
        let mut db = db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
        identity::set_stt_vocabulary(&mut db,&token,&input.organization_id,&vocabulary)
    }).await {
        Ok(Ok(true)) => StatusCode::NO_CONTENT.into_response(),
        Ok(Ok(false)) => error_response(StatusCode::FORBIDDEN,"vocabulary_denied","Workspace access denied."),
        _ => error_response(StatusCode::SERVICE_UNAVAILABLE,"vocabulary_unavailable","Vocabulary unavailable."),
    }
}
#[test]
fn stt_vocabulary_merges_without_truncating_terms() {
    assert_eq!(combine_stt_prompt(Some("Neway"),"neway, C-arm table").as_deref(),Some("Neway, C-arm table"));
    assert_eq!(combine_stt_prompt(None,"").as_deref(),None);
    let long = "अ".repeat(498);
    assert_eq!(combine_stt_prompt(Some(&long),"long term").unwrap(),long);
}
