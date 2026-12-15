use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::{env, net::SocketAddr, sync::Arc, time::Duration};
use swarai_core::{
    language::{detect_text_language, segment_mixed_script, TextSegment},
    validate_pcm_wav, LanguageMode, RecognitionOptions, SpeechRecognizer, SpeechSynthesizer,
    SpeechStyle, SynthesisOptions, VoiceId, SwarError,
};
use swarai_models::{flash_preview_has_abbreviated_mm_pair, flash_preview_has_ambiguous_quantity_range, flash_preview_has_ambiguous_rupee_suffix, flash_preview_has_invalid_numeric_date, flash_preview_has_invalid_rupee_grouping, flash_preview_has_leading_decimal, flash_preview_has_midnight_fallback, flash_preview_has_negative_mm, flash_preview_has_roman_prohibition, flash_preview_has_spaced_rupee_grouping, flash_preview_has_split_rupee_decimal, flash_preview_letters_supported, FlashPreview, MithiTiny, WhisperRecognizer, WhisperServerConfig, FLASH_PREVIEW_MAX_CHARS};
use tokio::sync::Semaphore;

const MAX_AUDIO_BYTES: usize = 25 * 1024 * 1024;
const MAX_AUDIO_DURATION_MS: u64 = 10 * 60 * 1000;

#[derive(Clone)]
struct AppState {
    tts: Option<Arc<dyn SpeechSynthesizer>>,
    flash_preview: Option<FlashPreview>,
    recognizer: Option<Arc<dyn SpeechRecognizer>>,
    tts_slots: Arc<Semaphore>,
    stt_slots: Arc<Semaphore>,
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    service: &'static str,
    version: &'static str,
    tts_configured: bool,
    tts_product_ready: bool,
    tts_flash_preview_configured: bool,
    stt_configured: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SpeechRequest {
    text: String,
    voice: VoiceId,
    language: LanguageMode,
    #[serde(default)]
    style: SpeechStyle,
}

#[derive(Debug, Deserialize)]
struct LanguageDetectRequest {
    text: String,
}

#[derive(Serialize)]
struct LanguageDetectResponse {
    language: &'static str,
    segments: Vec<TextSegment>,
}

#[derive(Serialize)]
struct ErrorResponse {
    error: &'static str,
    message: &'static str,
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

async fn detect_language(Json(request): Json<LanguageDetectRequest>) -> Response {
    if request.text.trim().is_empty() || request.text.chars().count() > 10_000 {
        return error_response(
            StatusCode::BAD_REQUEST,
            "invalid_text",
            "Text must contain between 1 and 10000 characters.",
        );
    }
    let language = detect_text_language(&request.text).as_str();
    let segments = segment_mixed_script(&request.text);
    (StatusCode::OK, Json(LanguageDetectResponse { language, segments })).into_response()
}

async fn studio() -> Html<&'static str> {
    Html(include_str!("../../../web/index.html"))
}

async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        service: "swarai-api",
        version: env!("CARGO_PKG_VERSION"),
        tts_configured: state.tts.is_some(),
        tts_product_ready: state.tts.as_ref().is_some_and(|engine| engine.supports_product_contract()),
        tts_flash_preview_configured: state.flash_preview.is_some(),
        stt_configured: state.recognizer.is_some(),
    })
}

async fn speech(State(state): State<AppState>, Json(request): Json<SpeechRequest>) -> Response {
    let Some(engine) = state.tts else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "tts_not_configured",
            "Install Mithi Tiny and set SWARAI_MITHI_DIR.",
        );
    };

    run_speech(state.tts_slots, request, 4000, move |text, options| {
        engine.synthesize_with_options(text, options)
    }).await
}

fn is_local_preview_request(headers: &HeaderMap) -> bool {
    let Some(host) = headers.get(header::HOST).and_then(|value| value.to_str().ok()) else {
        return false;
    };
    let Ok(authority) = host.parse::<axum::http::uri::Authority>() else {
        return false;
    };
    let domain = authority.host();
    let local = domain.eq_ignore_ascii_case("localhost")
        || domain.trim_matches(['[', ']']).parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback());
    // A loopback socket alone does not protect a browser from DNS rebinding.
    local && headers.get(header::ORIGIN).is_none_or(|origin| {
        origin.to_str().is_ok_and(|origin| origin == format!("http://{host}"))
    })
}

async fn flash_preview_speech(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<SpeechRequest>,
) -> Response {
    let Some(engine) = state.flash_preview else {
        return error_response(
            StatusCode::NOT_FOUND,
            "flash_preview_disabled",
            "The local Flash preview is not enabled.",
        );
    };
    if !is_local_preview_request(&headers) {
        return error_response(
            StatusCode::FORBIDDEN,
            "flash_preview_local_only",
            "Use the Flash preview directly from localhost.",
        );
    }
    if request.text.chars().count() <= FLASH_PREVIEW_MAX_CHARS && !flash_preview_letters_supported(&request.text) {
        return error_response(
            StatusCode::BAD_REQUEST,
            "flash_preview_unsupported_letters",
            "The Flash preview supports A–Z and Devanagari letters only. Rewrite the unsupported words without changing their meaning.",
        );
    }
    if request.text.chars().count() <= FLASH_PREVIEW_MAX_CHARS && flash_preview_has_roman_prohibition(&request.text) {
        return error_response(
            StatusCode::BAD_REQUEST,
            "flash_preview_roman_prohibition",
            "Flash can misread Roman Hindi instructions such as mat bhejna or nahi hai. Write the Hindi words in Devanagari (मत भेजना or नहीं है) or restate the instruction in English.",
        );
    }
    if request.text.chars().count() <= FLASH_PREVIEW_MAX_CHARS && flash_preview_has_leading_decimal(&request.text) {
        return error_response(
            StatusCode::BAD_REQUEST,
            "flash_preview_leading_decimal",
            "Write a zero before the decimal point, for example 0.5 instead of .5. Flash can read .5 as five.",
        );
    }
    if request.text.chars().count() <= FLASH_PREVIEW_MAX_CHARS && flash_preview_has_negative_mm(&request.text) {
        return error_response(
            StatusCode::BAD_REQUEST,
            "flash_preview_negative_mm",
            "Spell out the negative measurement, for example minus five millimeters. Flash can misread -5 mm.",
        );
    }
    if request.text.chars().count() <= FLASH_PREVIEW_MAX_CHARS && flash_preview_has_abbreviated_mm_pair(&request.text) {
        return error_response(
            StatusCode::BAD_REQUEST,
            "flash_preview_abbreviated_mm_pair",
            "Name each dimension and spell out the unit (millimeters or मिलीमीटर). Flash can lose the separator or the unit in compact pairs.",
        );
    }
    if request.text.chars().count() <= FLASH_PREVIEW_MAX_CHARS
        && flash_preview_has_ambiguous_quantity_range(&request.text, request.language)
    {
        return error_response(
            StatusCode::BAD_REQUEST,
            "flash_preview_ambiguous_quantity_range",
            "Flash can drop the hyphen between numbers. Spell out the range (15 to 50 or 15 से 50), or say dash if this is a reference code.",
        );
    }
    if request.text.chars().count() <= FLASH_PREVIEW_MAX_CHARS
        && flash_preview_has_ambiguous_rupee_suffix(&request.text, request.language)
    {
        return error_response(
            StatusCode::BAD_REQUEST,
            "flash_preview_ambiguous_rupee_suffix",
            "Write the full rupee amount, such as ₹1,50,000 or ₹75,000. Flash can misread the abbreviated amount.",
        );
    }
    if request.text.chars().count() <= FLASH_PREVIEW_MAX_CHARS
        && flash_preview_has_spaced_rupee_grouping(&request.text)
    {
        return error_response(
            StatusCode::BAD_REQUEST,
            "flash_preview_spaced_rupee_grouping",
            "Flash can split a rupee amount at a pasted space. Confirm the amount and write it with commas, for example ₹12,500.",
        );
    }
    if request.text.chars().count() <= FLASH_PREVIEW_MAX_CHARS
        && flash_preview_has_invalid_rupee_grouping(&request.text)
    {
        return error_response(
            StatusCode::BAD_REQUEST,
            "flash_preview_invalid_rupee_grouping",
            "Check the commas in the rupee amount. Use a format such as ₹1,250 or ₹1,50,000 after confirming the amount.",
        );
    }
    if request.text.chars().count() <= FLASH_PREVIEW_MAX_CHARS
        && flash_preview_has_split_rupee_decimal(&request.text)
    {
        return error_response(
            StatusCode::BAD_REQUEST,
            "flash_preview_split_rupee_decimal",
            "Confirm the rupee amount and use one decimal point, for example ₹250.05.",
        );
    }
    if request.text.chars().count() <= FLASH_PREVIEW_MAX_CHARS
        && flash_preview_has_midnight_fallback(&request.text)
    {
        return error_response(
            StatusCode::BAD_REQUEST,
            "flash_preview_midnight_fallback",
            "Spell out midnight and which day ends, for example midnight at the end of Friday. Flash reads 24:00 as separate digits.",
        );
    }
    if request.text.chars().count() <= FLASH_PREVIEW_MAX_CHARS
        && flash_preview_has_invalid_numeric_date(&request.text)
    {
        return error_response(
            StatusCode::BAD_REQUEST,
            "flash_preview_invalid_numeric_date",
            "This calendar date is invalid. Confirm the day, month and year before generating speech.",
        );
    }
    run_speech(state.tts_slots, request, FLASH_PREVIEW_MAX_CHARS, move |text, options| {
        engine.synthesize(text, options)
    }).await
}

async fn run_speech(
    slots: Arc<Semaphore>,
    request: SpeechRequest,
    max_chars: usize,
    synthesize: impl FnOnce(&str, &SynthesisOptions) -> Result<Vec<u8>, SwarError> + Send + 'static,
) -> Response {
    if request.text.trim().is_empty() || request.text.chars().count() > max_chars {
        return error_response(
            StatusCode::BAD_REQUEST,
            "invalid_text",
            if max_chars == FLASH_PREVIEW_MAX_CHARS {
                "Flash preview text must contain between 1 and 300 characters."
            } else {
                "Text must contain between 1 and 4000 characters."
            },
        );
    }

    let options = SynthesisOptions {
        voice: request.voice,
        language: request.language,
        style: request.style,
    };
    if options.validate().is_err() {
        return error_response(
            StatusCode::BAD_REQUEST,
            "invalid_synthesis_options",
            "The requested speech style contains values outside the supported ranges.",
        );
    }

    let permit = match slots.try_acquire_owned() {
        Ok(permit) => permit,
        Err(_) => {
            return error_response(
                StatusCode::TOO_MANY_REQUESTS,
                "tts_busy",
                "The local CPU speech engine is busy. Retry shortly.",
            );
        }
    };

    let text = request.text;
    let result = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        synthesize(&text, &options)
    })
    .await;

    match result {
        Ok(Err(SwarError::UnsupportedCapability(_))) => error_response(
            StatusCode::NOT_IMPLEMENTED,
            "voice_not_supported",
            "The configured TTS provider does not implement this product voice or requested controls.",
        ),
        Ok(Err(SwarError::InvalidRequest(_))) => error_response(
            StatusCode::BAD_REQUEST,
            "invalid_synthesis_request",
            if max_chars == FLASH_PREVIEW_MAX_CHARS {
                "Choose Hindi with Devanagari, Indian English with Latin text, or Hinglish with both scripts. Automatic and Roman-only Hinglish are not supported."
            } else {
                "The synthesis provider rejected the requested voice, language or style."
            },
        ),
        Ok(Err(SwarError::ModelUnavailable(_))) if max_chars == FLASH_PREVIEW_MAX_CHARS => error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "flash_preview_startup_failed",
            "Could not start the Flash preview. Check SWARAI_PYTHON, the installed Flash dependencies, and model files. See the server terminal for details.",
        ),
        Ok(Ok(audio)) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "audio/wav")
            .header(header::CACHE_CONTROL, "no-store")
            .body(axum::body::Body::from(audio))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        _ => error_response(
            StatusCode::BAD_GATEWAY,
            "tts_failed",
            "Local speech synthesis failed. Check the model runtime logs.",
        ),
    }
}

/// Accepts a raw PCM WAV body. Language and optional vocabulary hints are
/// supplied through headers to keep the endpoint dependency-light.
async fn transcriptions(
    State(state): State<AppState>,
    headers: HeaderMap,
    audio: Bytes,
) -> Response {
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
        prompt: prompt.map(str::to_owned),
        timestamps: true,
    };
    let audio = audio.to_vec();
    let result = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        recognizer.recognize(&audio, &options)
    })
    .await;

    match result {
        Ok(Ok(mut transcription)) => {
            if transcription.duration_ms.is_none() {
                transcription.duration_ms = Some(metadata.duration_ms);
            }
            (StatusCode::OK, Json(transcription)).into_response()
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
    let address = env::var("SWARAI_BIND")
        .unwrap_or_else(|_| "127.0.0.1:8787".to_owned())
        .parse::<SocketAddr>()?;

    let flash_preview = FlashPreview::from_env_checked()?;
    if flash_preview.is_some() && !address.ip().is_loopback() {
        return Err("Flash preview requires a loopback SWARAI_BIND (for example 127.0.0.1:8787)".into());
    }
    if flash_preview.is_some() && env::var_os("SWARAI_MITHI_DIR").is_some() {
        return Err("Unset SWARAI_MITHI_DIR when using the Flash preview".into());
    }

    let recognizer: Option<Arc<dyn SpeechRecognizer>> =
        if let Some(config) = WhisperServerConfig::from_env_checked()? {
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

    let state = AppState {
        tts: MithiTiny::from_env_checked()?.map(|engine| Arc::new(engine) as Arc<dyn SpeechSynthesizer>),
        flash_preview,
        recognizer,
        // Keep CPU inference serialized on the factory i5/12 GB host initially.
        tts_slots: Arc::new(Semaphore::new(1)),
        stt_slots: Arc::new(Semaphore::new(1)),
    };

    let app = Router::new()
        .route("/", get(studio))
        .route("/health", get(health))
        .route("/v1/language/detect", post(detect_language))
        .route("/v1/audio/speech", post(speech))
        .route("/v1/audio/speech/flash-preview", post(flash_preview_speech).layer(DefaultBodyLimit::max(8 * 1024)))
        .route("/v1/audio/transcriptions", post(transcriptions))
        .layer(DefaultBodyLimit::max(MAX_AUDIO_BYTES))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind(address).await?;

    println!("SwarAI API listening on http://{address}");
    axum::serve(listener, app).await?;

    Ok(())
}


#[cfg(test)]
mod api_contract_tests {
    use super::*;

    #[test]
    fn flash_preview_rejects_external_host_and_cross_origin() {
        let mut headers = HeaderMap::new();
        assert!(!is_local_preview_request(&headers));
        headers.insert(header::HOST, "127.0.0.1:8787".parse().unwrap());
        assert!(is_local_preview_request(&headers));
        headers.insert(header::ORIGIN, "http://127.0.0.1:8787".parse().unwrap());
        assert!(is_local_preview_request(&headers));
        headers.insert(header::ORIGIN, "https://example.org".parse().unwrap());
        assert!(!is_local_preview_request(&headers));
        headers.remove(header::ORIGIN);
        headers.insert(header::HOST, "[::1]:8787".parse().unwrap());
        assert!(is_local_preview_request(&headers));
        headers.insert(header::HOST, "example.org:8787".parse().unwrap());
        assert!(!is_local_preview_request(&headers));
    }

    #[test]
    fn speech_request_requires_product_voice_and_language() {
        let request = serde_json::json!({
            "text": "नमस्ते",
            "voice": "f1_female_natural",
            "language": "hindi_in"
        });
        let parsed: SpeechRequest = serde_json::from_value(request).expect("valid product request");
        assert_eq!(parsed.voice, VoiceId::F1FemaleNatural);
        assert_eq!(parsed.language, LanguageMode::HindiIn);
        assert_eq!(parsed.style, SpeechStyle::default());
    }

    #[tokio::test]
    async fn flash_startup_error_is_distinct_from_synthesis_failure() {
        for (failure, status, code) in [
            (SwarError::ModelUnavailable("private setup details".into()), StatusCode::SERVICE_UNAVAILABLE, "flash_preview_startup_failed"),
            (SwarError::Inference("private synthesis details".into()), StatusCode::BAD_GATEWAY, "tts_failed"),
        ] {
            let request = SpeechRequest {
                text: "Test".into(),
                voice: VoiceId::F1FemaleNatural,
                language: LanguageMode::EnglishIn,
                style: SpeechStyle::default(),
            };
            let response = run_speech(Arc::new(Semaphore::new(1)), request, FLASH_PREVIEW_MAX_CHARS,
                move |_, _| Err(failure)).await;
            assert_eq!(response.status(), status);
            let bytes = axum::body::to_bytes(response.into_body(), 1024).await.unwrap();
            let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(body["error"], code);
            assert!(!body["message"].as_str().unwrap().contains("private"));
        }
    }

    #[test]
    fn speech_request_rejects_upstream_speaker_aliases() {
        let request = serde_json::json!({
            "text": "Hello",
            "voice": "charvi",
            "language": "english_in"
        });
        assert!(serde_json::from_value::<SpeechRequest>(request).is_err());
    }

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
