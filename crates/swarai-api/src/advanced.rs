//! Optional local speech capabilities. Base APIs stay unchanged.
use super::*;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use rand_core::{OsRng, RngCore};

#[derive(Clone)]
pub(crate) struct Advanced {
    native: bool,
    diarization: bool,
    native_slots: Arc<Semaphore>,
    rtc: Option<Arc<RtcBridge>>,
}

impl Advanced {
    pub(crate) async fn from_env(authenticated: bool, port: u16) -> Result<Self, Box<dyn std::error::Error>> {
        fn configured(var: &str, required: &[&str]) -> Result<bool, Box<dyn std::error::Error>> {
            let Some(root) = env::var_os(var) else { return Ok(false); };
            let root = std::path::PathBuf::from(root);
            if !root.is_dir() || required.iter().any(|file| !root.join(file).is_file()) {
                return Err(format!("Invalid {var} model directory").into());
            }
            Ok(true)
        }
        let native = configured("SWARAI_NATIVE_STT_DIR", &["tokens.txt"])?;
        let diarization = configured("SWARAI_DIARIZATION_DIR", &["model.int8.onnx",
            "3dspeaker_speech_eres2net_base_sv_zh-cn_3dspeaker_16k.onnx"])?;
        let rtc_enabled = match env::var("SWARAI_WEBRTC_ENABLED").as_deref() {
            Ok("true") => true,
            Ok("false") | Err(env::VarError::NotPresent) => false,
            _ => return Err("SWARAI_WEBRTC_ENABLED must be true or false".into()),
        };
        if (native || diarization || rtc_enabled) && !authenticated {
            return Err("Advanced speech requires the authenticated local preview".into());
        }
        let rtc = if rtc_enabled { Some(Arc::new(RtcBridge::start(port).await?)) } else { None };
        Ok(Self { native, diarization, native_slots: Arc::new(Semaphore::new(1)), rtc })
    }

    pub(crate) fn capabilities(&self) -> serde_json::Value {
        serde_json::json!({
            "native_streaming_stt": {"configured":self.native,"language":"en","model":"zipformer","sample_rate":16000},
            "diarization":{"configured":self.diarization,"offline":true},
            "webrtc":{"configured":self.rtc.is_some(),"local_only":true}
        })
    }
}

pub(crate) async fn capabilities(State(state): State<AppState>) -> Json<serde_json::Value> {
    let mut capabilities = state.advanced.capabilities();
    capabilities["adaptive_delivery"] = serde_json::json!({"enabled":state.adaptive_delivery,"emotion_recognition":false,"voice_identity_preserved":true,"context_fields":["delivery_context","speed"]});
    Json(capabilities)
}

pub(crate) async fn native_stt(
    State(state): State<AppState>, headers: HeaderMap, ws: WebSocketUpgrade,
) -> Response {
    if headers.contains_key(header::ORIGIN) &&
        !browser_origin_allowed(&headers, env::var("SWARAI_REALTIME_BROWSER_ORIGIN").ok().as_deref()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !state.advanced.native {
        return error_response(StatusCode::SERVICE_UNAVAILABLE, "native_stt_not_configured", "Install the streaming English Zipformer model.");
    }
    let Ok(session) = state.advanced.native_slots.clone().try_acquire_owned() else {
        return error_response(StatusCode::TOO_MANY_REQUESTS, "native_stt_busy", "One native streaming session is supported.");
    };
    ws.max_message_size(6400).max_frame_size(6400).protocols(["swarai.v1"])
        .on_upgrade(move |socket| native_loop(socket, state, session))
}

async fn send_json(socket: &mut WebSocket, value: serde_json::Value) -> bool {
    realtime_send(socket, Message::Text(value.to_string().into())).await.is_ok()
}

async fn native_loop(mut socket: WebSocket, state: AppState, _session: tokio::sync::OwnedSemaphorePermit) {
    let Ok(Ok(permit)) = tokio::time::timeout(Duration::from_secs(10), state.inference_slots.clone().acquire_owned()).await else {
        let _ = send_json(&mut socket, serde_json::json!({"type":"error","code":"inference_busy"})).await;
        return;
    };
    let initialized = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        swarai_models::NativeSttStream::start()
    }).await;
    let Ok(Ok(mut worker)) = initialized else {
        let _ = send_json(&mut socket, serde_json::json!({"type":"error","code":"native_stt_init_failed"})).await;
        return;
    };
    if !send_json(&mut socket, serde_json::json!({"type":"ready","language":"en","sample_rate":16000})).await { return; }
    let deadline = tokio::time::Instant::now() + state.session_max_age;
    let mut previous = String::new();
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() { break; }
        let Ok(Some(Ok(message))) = tokio::time::timeout(remaining.min(state.session_idle_timeout), socket.recv()).await else { break; };
        let pcm = match message {
            Message::Binary(bytes) if !bytes.is_empty() && bytes.len() <= 6400 && bytes.len() % 2 == 0 =>
                Some(bytes.chunks_exact(2).map(|v| i16::from_le_bytes([v[0],v[1]])).collect::<Vec<_>>()),
            Message::Text(text) if text.as_str() == "commit" => None,
            Message::Close(_) => break,
            Message::Ping(_) | Message::Pong(_) => continue,
            _ => { let _ = send_json(&mut socket, serde_json::json!({"type":"error","code":"invalid_pcm"})).await; break; }
        };
        let Ok(Ok(permit)) = tokio::time::timeout(Duration::from_secs(5), state.inference_slots.clone().acquire_owned()).await else {
            let _ = send_json(&mut socket, serde_json::json!({"type":"error","code":"inference_busy"})).await;
            break;
        };
        let result = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let result = worker.update(pcm.as_deref());
            (worker, result)
        }).await;
        let Ok((returned, Ok((text, final_result)))) = result else {
            let _ = send_json(&mut socket, serde_json::json!({"type":"error","code":"native_stt_failed"})).await;
            return;
        };
        worker = returned;
        if final_result || text != previous {
            let kind = if final_result { "transcript_final" } else { "transcript_partial" };
            if !send_json(&mut socket, serde_json::json!({"type":kind,"text":text,"final":final_result})).await { break; }
            previous = if final_result { String::new() } else { text };
        }
    }
    // Worker drop kills and reaps the native process. Do not block Tokio.
    let _ = tokio::task::spawn_blocking(move || drop(worker)).await;
}

pub(crate) async fn diarization(State(state): State<AppState>, request: Request) -> Response {
    if !state.advanced.diarization {
        return error_response(StatusCode::SERVICE_UNAVAILABLE, "diarization_not_configured", "Install the diarization models.");
    }
    if !request.headers().get(header::CONTENT_TYPE).and_then(|v|v.to_str().ok())
        .is_some_and(|v| matches!(v.split(';').next().unwrap_or("").trim(),"audio/wav"|"audio/x-wav")) {
        return error_response(StatusCode::UNSUPPORTED_MEDIA_TYPE, "invalid_audio_type", "Send a raw PCM WAV body.");
    }
    let bytes = match Bytes::from_request(request, &state).await {
        Ok(bytes) => bytes,
        Err(error) => return error.into_response(),
    };
    if validate_pcm_wav(&bytes, MAX_AUDIO_BYTES, MAX_AUDIO_DURATION_MS).is_err() {
        return error_response(StatusCode::BAD_REQUEST, "invalid_audio", "Expected a bounded PCM WAV recording.");
    }
    let Ok(permit) = state.inference_slots.clone().try_acquire_owned() else {
        return error_response(StatusCode::TOO_MANY_REQUESTS, "inference_busy", "Retry after active speech inference.");
    };
    match tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let raw = wav_to_pcm24(&bytes, 16000).map_err(|e| e.to_string())?;
        let pcm: Vec<i16> = raw.chunks_exact(2).map(|v|i16::from_le_bytes([v[0],v[1]])).collect();
        swarai_models::diarize_pcm_wav(&utterance_wav(&pcm)).map_err(|e| e.to_string())
    }).await {
        Ok(Ok(value)) => Json(value).into_response(),
        _ => error_response(StatusCode::BAD_GATEWAY, "diarization_failed", "Local diarization failed; verify model runtime."),
    }
}

struct RtcBridge {
    client: reqwest::Client,
    token: String,
    child: std::sync::Mutex<std::process::Child>,
}

impl Drop for RtcBridge {
    fn drop(&mut self) {
        if let Ok(child) = self.child.get_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl RtcBridge {
    async fn start(api_port: u16) -> Result<Self, Box<dyn std::error::Error>> {
        let mut random = [0u8;32];
        OsRng.try_fill_bytes(&mut random).map_err(|_| "Unable to generate RTC bridge secret")?;
        let token = random.iter().map(|v| format!("{v:02x}")).collect::<String>();
        let python = env::var_os("SWARAI_WEBRTC_PYTHON").unwrap_or_else(|| "python3".into());
        let script = env::var_os("SWARAI_WEBRTC_WORKER").unwrap_or_else(|| "runtime/webrtc_bridge.py".into());
        let client = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(30)).build()?;
        let child = std::process::Command::new(python).arg(script)
            .env("SWARAI_RTC_PRIVATE_TOKEN", &token)
            .env("SWARAI_RTC_API_PORT", api_port.to_string())
            .env_remove("SWARAI_OPERATOR_API_KEY").env_remove("SWARAI_KEY_RECOVERY_SECRET")
            .env_remove("SWARAI_LLM_API_KEY")
            .stdin(std::process::Stdio::null()).spawn()?;
        let bridge = Self { client,
            token, child:std::sync::Mutex::new(child) };
        for _ in 0..60 {
            if bridge.client.get("http://127.0.0.1:8788/health").bearer_auth(&bridge.token)
                .timeout(Duration::from_millis(500)).send().await.is_ok_and(|r|r.status().is_success()) {
                return Ok(bridge);
            }
            if bridge.child.lock().map_err(|_| "RTC bridge lock poisoned")?.try_wait()?.is_some() {
                return Err("WebRTC bridge exited; run tools/install-advanced.ps1".into());
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        Err("WebRTC bridge startup timed out".into())
    }
}

#[derive(Deserialize)]
pub(crate) struct Offer {
    sdp: String,
    #[serde(rename="type")]
    kind: String,
    mode: Option<String>,
    voice: Option<String>,
}

pub(crate) async fn offer(State(state): State<AppState>, headers: HeaderMap, Json(offer): Json<Offer>) -> Response {
    let Some(bridge) = state.advanced.rtc else {
        return error_response(StatusCode::SERVICE_UNAVAILABLE, "webrtc_not_configured", "Enable the local WebRTC bridge.");
    };
    let Some(authorization) = headers.get(header::AUTHORIZATION).and_then(|v|v.to_str().ok()) else {
        return error_response(StatusCode::UNAUTHORIZED, "api_key_required", "Use a scoped API key.");
    };
    if headers.contains_key("x-swarai-studio-organization") {
        return error_response(StatusCode::FORBIDDEN, "api_key_required", "WebRTC requires a scoped API key.");
    }
    let mode = offer.mode.as_deref().unwrap_or("conversation");
    if !matches!(mode,"native_stt"|"conversation") || offer.kind != "offer" || offer.sdp.len() > 65536 ||
        (mode == "native_stt" && !state.advanced.native) {
        return error_response(StatusCode::BAD_REQUEST, "invalid_webrtc_offer", "Select an enabled mode and valid SDP offer.");
    }
    let voice = offer.voice.as_deref().unwrap_or("charvi");
    if mode == "conversation" && (!VOICE_CATALOG.iter().any(|v| v.id == voice) || !state.mithi.as_ref().is_some_and(|e| e.supports_voice(voice))) {
        return error_response(StatusCode::BAD_REQUEST, "invalid_voice", "Select a configured voice.");
    }
    let body = serde_json::json!({"sdp":offer.sdp,"type":"offer","mode":mode,"voice":voice,"authorization":authorization});
    let reply = bridge.client.post("http://127.0.0.1:8788/offer").bearer_auth(&bridge.token).json(&body).send().await;
    match reply {
        Ok(r) if r.status().is_success() => match r.json::<serde_json::Value>().await {
            Ok(value) => Json(value).into_response(),
            Err(_) => error_response(StatusCode::BAD_GATEWAY,"invalid_webrtc_answer","Invalid bridge response."),
        },
        Ok(r) if r.status() == reqwest::StatusCode::TOO_MANY_REQUESTS =>
            error_response(StatusCode::TOO_MANY_REQUESTS,"webrtc_busy","Only one local WebRTC peer is supported."),
        _ => error_response(StatusCode::BAD_GATEWAY,"webrtc_failed","WebRTC negotiation failed; check bridge logs."),
    }
}
