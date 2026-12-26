mod auth;
mod cache;
mod handlers;
mod metrics;
mod store;

use auth::{ApiKeyAuth, require_api_key};
use axum::{
    Router,
    extract::DefaultBodyLimit,
    middleware,
    routing::{delete, get, post},
};
use cache::AudioCache;
use handlers::{AppState, MAX_AUDIO_BYTES, TtsBackend};
use metrics::Metrics;
use std::{
    env,
    net::SocketAddr,
    sync::{Arc, atomic::AtomicU64},
    time::Duration,
};
use store::PlatformStore;
use swarai_core::SpeechRecognizer;
use swarai_models::{
    MithiTiny, VoiceCloneEngine, WhisperRecognizer, WhisperServerConfig, parse_bounded_env,
};
use tokio::sync::Semaphore;

pub fn build_router(state: AppState, auth: ApiKeyAuth) -> Router {
    Router::new()
        // Studio UI & observability
        .route("/", get(handlers::studio))
        .route("/favicon.ico", get(handlers::favicon))
        .route("/health", get(handlers::health))
        .route("/metrics", get(handlers::metrics))
        // Models & usage
        .route("/v1/models", get(handlers::models))
        .route("/v1/usage", get(handlers::usage))
        .route("/v1/user/subscription", get(handlers::subscription))
        // Voice library & consent-first voice profiles
        .route(
            "/v1/voices",
            get(handlers::list_voices).post(handlers::create_voice_any),
        )
        .route("/v1/voices/add", post(handlers::create_voice_any))
        .route(
            "/v1/voices/{voice_id}",
            get(handlers::get_voice).delete(handlers::delete_voice),
        )
        .route(
            "/v1/voices/{voice_id}/settings",
            get(handlers::get_voice_settings).post(handlers::update_voice_settings),
        )
        // Pronunciation dictionaries
        .route(
            "/v1/pronunciation-dictionaries",
            get(handlers::list_dictionaries).post(handlers::create_dictionary),
        )
        .route(
            "/v1/pronunciation-dictionaries/{id}",
            delete(handlers::delete_dictionary),
        )
        // Text-to-speech (SwarAI native + ElevenLabs-compatible REST, stream & WS)
        .route("/v1/audio/speech", post(handlers::speech))
        .route(
            "/v1/text-to-speech/{voice_id}",
            post(handlers::elevenlabs_tts),
        )
        .route(
            "/v1/text-to-speech/{voice_id}/stream",
            post(handlers::elevenlabs_tts_stream),
        )
        .route(
            "/v1/text-to-speech/{voice_id}/stream-input",
            get(handlers::ws_tts_stream_input),
        )
        .route("/v1/realtime", get(handlers::ws_realtime))
        // Speech-to-text (SwarAI raw WAV + ElevenLabs Scribe multipart/raw)
        .route("/v1/audio/transcriptions", post(handlers::transcriptions))
        .route("/v1/speech-to-text", post(handlers::elevenlabs_stt))
        .layer(middleware::from_fn_with_state(auth, require_api_key))
        .layer(DefaultBodyLimit::max(MAX_AUDIO_BYTES))
        .with_state(state)
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let address = env::var("SWARAI_BIND")
        .unwrap_or_else(|_| "127.0.0.1:8787".to_owned())
        .parse::<SocketAddr>()?;

    let recognizer: Option<Arc<dyn SpeechRecognizer>> = if let Some(config) =
        WhisperServerConfig::from_env_checked()?
    {
        let startup_secs = parse_bounded_env("SWARAI_WHISPER_STARTUP_TIMEOUT_SECS", 120, 1, 600)?;
        let request_secs = parse_bounded_env("SWARAI_WHISPER_REQUEST_TIMEOUT_SECS", 120, 5, 3600)?;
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

    let mithi = MithiTiny::from_env_checked()?;
    let tts_concurrency = mithi.as_ref().map(|m| m.concurrency()).unwrap_or(1);
    let tts: Option<Arc<dyn TtsBackend>> = mithi.map(|m| Arc::new(m) as Arc<dyn TtsBackend>);
    let clone_engine = VoiceCloneEngine::from_env_checked()?.map(Arc::new);
    let clone_enabled = clone_engine.is_some();

    let stt_concurrency = parse_bounded_env("SWARAI_STT_CONCURRENCY", 1, 1, 4)? as usize;
    let queue_wait_ms = parse_bounded_env("SWARAI_TTS_QUEUE_WAIT_MS", 0, 0, 60_000)?;
    let cache_mb = parse_bounded_env("SWARAI_TTS_CACHE_MB", 64, 0, 1024)? as usize;
    let cache_ttl_secs = parse_bounded_env("SWARAI_TTS_CACHE_TTL_SECS", 3600, 10, 86_400)?;

    let auth = ApiKeyAuth::from_env();
    let auth_enabled = auth.is_enabled();

    let state = AppState {
        tts,
        clone_engine,
        recognizer,
        tts_slots: Arc::new(Semaphore::new(tts_concurrency)),
        stt_slots: Arc::new(Semaphore::new(stt_concurrency)),
        tts_queue_wait: Duration::from_millis(queue_wait_ms),
        cache: AudioCache::new(cache_mb * 1024 * 1024, Duration::from_secs(cache_ttl_secs)),
        metrics: Metrics::default(),
        store: PlatformStore::from_env(),
        auth_enabled,
        next_request_id: Arc::new(AtomicU64::new(1)),
    };

    let app = build_router(state, auth);
    let listener = tokio::net::TcpListener::bind(address).await?;

    println!(
        "SwarAI Voice Intelligence Engine listening on http://{address} (auth={}, clone={}, cache={} MiB, tts_concurrency={tts_concurrency})",
        if auth_enabled { "on" } else { "off" },
        if clone_enabled { "on" } else { "off" },
        cache_mb
    );
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{Request, StatusCode, header},
    };
    use serde_json::json;
    use swarai_core::{SynthesisOptions, TranscriptSegment, Transcription, audio};
    use tower::ServiceExt;

    struct MockTts {
        calls: Arc<AtomicU64>,
    }

    impl TtsBackend for MockTts {
        fn synthesize(
            &self,
            _text: &str,
            options: &SynthesisOptions,
            _code_switch: bool,
        ) -> Result<Vec<u8>, swarai_models::ModelError> {
            self.calls
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let samples = vec![1200i16; 2400]; // 100 ms @ 24 kHz
            Ok(audio::encode_output_format(
                &samples,
                24_000,
                options.output_format,
            ))
        }

        fn concurrency(&self) -> usize {
            2
        }
    }

    struct MockStt;

    impl SpeechRecognizer for MockStt {
        fn recognize(
            &self,
            _audio: &[u8],
            _options: &swarai_core::RecognitionOptions,
        ) -> Result<Transcription, swarai_core::SwarError> {
            Ok(Transcription {
                text: "Namaste testing".into(),
                language: Some("hi-en".into()),
                segments: vec![TranscriptSegment {
                    start_ms: 0,
                    end_ms: 500,
                    text: "Namaste testing".into(),
                    language: Some("hi-en".into()),
                    confidence: None,
                }],
                duration_ms: Some(500),
                model: Some("mock-stt".into()),
            })
        }
    }

    fn test_app(auth_csv: &str) -> (Router, Arc<AtomicU64>) {
        let calls = Arc::new(AtomicU64::new(0));
        let auth = ApiKeyAuth::from_csv(auth_csv);
        let state = AppState {
            tts: Some(Arc::new(MockTts {
                calls: calls.clone(),
            })),
            clone_engine: None,
            recognizer: Some(Arc::new(MockStt)),
            tts_slots: Arc::new(Semaphore::new(2)),
            stt_slots: Arc::new(Semaphore::new(1)),
            tts_queue_wait: Duration::from_millis(500),
            cache: AudioCache::new(10 * 1024 * 1024, Duration::from_secs(60)),
            metrics: Metrics::default(),
            store: PlatformStore::new(None),
            auth_enabled: auth.is_enabled(),
            next_request_id: Arc::new(AtomicU64::new(1)),
        };
        (build_router(state, auth), calls)
    }

    #[tokio::test]
    async fn models_voices_and_consent_cloning_flow() {
        let (app, _) = test_app("");

        let res = app
            .clone()
            .oneshot(Request::get("/v1/models").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let models: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), 1 << 20)
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(models.as_array().unwrap().len() >= 2);

        // Consent missing must fail.
        let bad = app
            .clone()
            .oneshot(
                Request::post("/v1/voices")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({"name": "NoConsent", "speaker_name": "X", "consent_confirmed": false})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad.status(), StatusCode::BAD_REQUEST);

        // Consent confirmed succeeds.
        let ok = app
            .clone()
            .oneshot(
                Request::post("/v1/voices")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "name": "Priya Support",
                            "speaker_name": "Priya",
                            "consent_confirmed": true,
                            "base_voice": "charvi",
                            "settings": {"pitch_semitones": 1.0, "speed": 1.05}
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok.status(), StatusCode::CREATED);
        let created: serde_json::Value =
            serde_json::from_slice(&axum::body::to_bytes(ok.into_body(), 1 << 20).await.unwrap())
                .unwrap();
        let voice_id = created["voice_id"].as_str().unwrap();

        let del = app
            .oneshot(
                Request::delete(format!("/v1/voices/{voice_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(del.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn elevenlabs_tts_caches_and_supports_ulaw_streaming() {
        let (app, calls) = test_app("");

        let body = json!({
            "text": "Namaste sir! Your order is ready.",
            "language_code": "hinglish"
        })
        .to_string();

        let r1 = app
            .clone()
            .oneshot(
                Request::post("/v1/text-to-speech/charvi?output_format=ulaw_8000")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(body.clone()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(r1.status(), StatusCode::OK);
        assert_eq!(r1.headers().get("x-swarai-cache").unwrap(), "MISS");
        assert_eq!(
            r1.headers().get("x-swarai-detected-language").unwrap(),
            "hi-en"
        );
        let b1 = axum::body::to_bytes(r1.into_body(), 1 << 20).await.unwrap();
        assert_eq!(b1.len(), 800); // 100 ms mu-law @ 8 kHz

        // Second request must be served straight from cache with 0 extra model calls.
        let r2 = app
            .clone()
            .oneshot(
                Request::post("/v1/text-to-speech/charvi?output_format=ulaw_8000")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(r2.status(), StatusCode::OK);
        assert_eq!(r2.headers().get("x-swarai-cache").unwrap(), "HIT");
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 1);

        // Streaming endpoint splits 2 sentences -> 2 chunks.
        let s = app
            .oneshot(
                Request::post("/v1/text-to-speech/charvi/stream?output_format=pcm_16000")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({"text": "Hello one. नमस्ते दो।", "language_code": "auto"}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(s.status(), StatusCode::OK);
        assert_eq!(s.headers().get("x-swarai-streaming").unwrap(), "true");
        let streamed = axum::body::to_bytes(s.into_body(), 1 << 20).await.unwrap();
        assert_eq!(streamed.len(), 3200 * 2); // two 100ms @ 16kHz 16-bit PCM chunks
    }

    #[tokio::test]
    async fn api_key_auth_protects_v1_but_leaves_health_open() {
        let (app, _) = test_app("secret_key_123");

        let health = app
            .clone()
            .oneshot(Request::get("/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(health.status(), StatusCode::OK);

        let unauth = app
            .clone()
            .oneshot(Request::get("/v1/voices").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

        let auth_ok = app
            .oneshot(
                Request::get("/v1/voices")
                    .header("xi-api-key", "secret_key_123")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(auth_ok.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn scribe_stt_accepts_raw_wav_and_returns_language_code() {
        let (app, _) = test_app("");
        let wav = audio::encode_wav_i16(&vec![0i16; 16_000], 16_000);
        let res = app
            .oneshot(
                Request::post("/v1/speech-to-text")
                    .header(header::CONTENT_TYPE, "audio/wav")
                    .body(Body::from(wav))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let payload: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), 1 << 20)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(payload["text"], "Namaste testing");
        assert_eq!(payload["language_code"], "hi-en");
    }
}
