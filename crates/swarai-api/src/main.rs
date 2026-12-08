use axum::{
    extract::State,
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::{env, net::SocketAddr, sync::Arc};
use swarai_models::MithiTiny;
use tokio::sync::Semaphore;

#[derive(Clone)]
struct AppState {
    mithi: Option<MithiTiny>,
    tts_slots: Arc<Semaphore>,
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    service: &'static str,
    version: &'static str,
    tts_configured: bool,
}

#[derive(Debug, Deserialize)]
struct SpeechRequest {
    text: String,
    #[serde(default = "default_language")]
    language: String,
    #[serde(default = "default_voice")]
    voice: String,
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

async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        service: "swarai-api",
        version: env!("CARGO_PKG_VERSION"),
        tts_configured: state.mithi.is_some(),
    })
}

async fn speech(State(state): State<AppState>, Json(request): Json<SpeechRequest>) -> Response {
    let Some(engine) = state.mithi else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(ErrorResponse {
                error: "tts_not_configured",
                message: "Install Mithi Tiny and set SWARAI_MITHI_DIR.",
            }),
        )
            .into_response();
    };

    if request.text.trim().is_empty() || request.text.chars().count() > 4000 {
        return (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: "invalid_text",
                message: "Text must contain between 1 and 4000 characters.",
            }),
        )
            .into_response();
    }

    let permit = match state.tts_slots.clone().try_acquire_owned() {
        Ok(permit) => permit,
        Err(_) => {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                Json(ErrorResponse {
                    error: "tts_busy",
                    message: "The local CPU speech engine is busy. Retry shortly.",
                }),
            )
                .into_response();
        }
    };

    let text = request.text;
    let language = request.language;
    let voice = request.voice;
    let result = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        engine.synthesize_wav(&text, &language, &voice)
    })
    .await;

    match result {
        Ok(Ok(audio)) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "audio/wav")
            .header(header::CACHE_CONTROL, "no-store")
            .body(axum::body::Body::from(audio))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        _ => (
            StatusCode::BAD_GATEWAY,
            Json(ErrorResponse {
                error: "tts_failed",
                message: "Local speech synthesis failed. Check the model runtime logs.",
            }),
        )
            .into_response(),
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let address = env::var("SWARAI_BIND")
        .unwrap_or_else(|_| "127.0.0.1:8787".to_owned())
        .parse::<SocketAddr>()?;

    let state = AppState {
        mithi: MithiTiny::from_env(),
        // The factory i5/12 GB host starts with one synthesis at a time.
        // Increase only after measuring CPU, RAM and real-time factor.
        tts_slots: Arc::new(Semaphore::new(1)),
    };

    let app = Router::new()
        .route("/health", get(health))
        .route("/v1/audio/speech", post(speech))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind(address).await?;

    println!("SwarAI API listening on http://{address}");
    axum::serve(listener, app).await?;

    Ok(())
}
