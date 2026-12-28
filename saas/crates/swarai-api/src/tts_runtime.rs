//! Single-engine multilingual speech orchestration and bounded PCM streaming.
use super::*;
use std::{collections::BTreeMap, pin::Pin, sync::atomic::{AtomicBool, Ordering}, task::{Context, Poll}, time::Instant};
use swarai_core::language::{self, LanguageError, Plan, Segment};
use swarai_models::{MithiTiny, ModelError};
use tokio::sync::mpsc;

pub(crate) fn route(text: &str, requested: Option<&str>, engine: &MithiTiny, voice: &str, streaming: bool) -> Result<Plan, Response> {
    let mut plan = language::plan(text, requested).map_err(|err| {
        let (code, message) = match err {
            LanguageError::Unsupported => ("unsupported_language", "This language is not supported. See /v1/audio/languages."),
            LanguageError::Mismatch => ("language_mismatch", "Text script does not match the requested language."),
            LanguageError::NativeScriptRequired => ("native_script_required", "Send regional words in their native script and English words in Latin script."),
            LanguageError::Empty => ("invalid_text", "Text is required."),
        };
        error_response(StatusCode::BAD_REQUEST, code, message)
    })?;
    if plan.segments.iter().any(|s| !engine.supported_languages(voice).contains(&s.language)) {
        return Err(error_response(StatusCode::BAD_REQUEST, "unsupported_language",
            "The selected model or voice cannot synthesize this language. See /v1/audio/languages."));
    }
    if streaming {
        plan.segments = plan.segments.into_iter().flat_map(|segment| {
            phrase_chunks(&segment.text).into_iter().map(move |text| Segment { language: segment.language, text })
        }).collect();
    }
    // Prevent pathological script alternation from monopolizing inference.
    if plan.segments.len() > 128 {
        return Err(error_response(StatusCode::BAD_REQUEST, "too_many_segments", "Split the request into shorter utterances."));
    }
    Ok(plan)
}

// Chunk at natural word boundaries. Never split a decimal, name or technical
// identifier inside a word. Bound first phrase without breaking words.
fn phrase_chunks(text: &str) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut word = String::new();
    for c in text.chars() {
        word.push(c);
        if c.is_whitespace() {
            current.push_str(&word);
            word.clear();
            let length = current.chars().count();
            let ends_sentence = current.trim_end().chars().last().is_some_and(|c| matches!(c, '.'|'!'|'?'|'।'|'॥'));
            if length >= 120 || (length >= 16 && ends_sentence) {
                if !current.trim().is_empty() { chunks.push(std::mem::take(&mut current)); }
            }
        }
    }
    current.push_str(&word);
    if !current.trim().is_empty() { chunks.push(current); }
    chunks
}

pub(crate) struct CancelOnDrop(pub Arc<AtomicBool>);
impl CancelOnDrop {
    pub fn new() -> Self { Self(Arc::new(AtomicBool::new(false))) }
}
impl Drop for CancelOnDrop {
    fn drop(&mut self) { self.0.store(true, Ordering::Relaxed); }
}

type AudioItem = Result<Bytes, std::io::Error>;
struct PcmStream {
    first: Option<AudioItem>,
    rx: mpsc::Receiver<AudioItem>,
    _cancel: CancelOnDrop,
}
impl tokio_stream::Stream for PcmStream {
    type Item = AudioItem;
    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if let Some(item) = self.first.take() { Poll::Ready(Some(item)) }
        else { self.rx.poll_recv(cx) }
    }
}

type Window = swarai_core::pipeline::LatencyWindow;
struct LanguageStats { complete: u64, errors: u64, cancelled: u64, first: Window, elapsed: Window }
impl LanguageStats {
    fn new() -> Self { Self { complete: 0, errors: 0, cancelled: 0, first: Window::new(256).unwrap(), elapsed: Window::new(256).unwrap() } }
}
#[derive(Default)]
pub(crate) struct TtsMetrics(std::sync::Mutex<BTreeMap<&'static str, LanguageStats>>);
impl TtsMetrics {
    pub fn observe(&self, language: &'static str, elapsed: u64, first: Option<u64>, status: &'static str) {
        if let Ok(mut map) = self.0.lock() {
            let s = map.entry(language).or_insert_with(LanguageStats::new);
            s.elapsed.observe(elapsed);
            if let Some(ms) = first { s.first.observe(ms); }
            match status { "ok" => s.complete += 1, "cancelled" => s.cancelled += 1, _ => s.errors += 1 }
        }
    }
    fn snapshot(&self) -> serde_json::Value {
        let Ok(map) = self.0.lock() else { return serde_json::json!({}); };
        let mut out = serde_json::Map::new();
        for (code, s) in map.iter() {
            out.insert((*code).into(), serde_json::json!({"completed":s.complete,"errors":s.errors,"cancelled":s.cancelled,
                "time_to_first_audio_ms":s.first.snapshot(),"elapsed_ms":s.elapsed.snapshot()}));
        }
        serde_json::Value::Object(out)
    }
}
pub(crate) async fn metrics(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({"scope":"process_http_tts","window_capacity":256,"languages":state.tts_metrics.snapshot()}))
}

pub(crate) async fn languages(State(state): State<AppState>) -> Json<serde_json::Value> {
    let engine = state.mithi.as_ref();
    let supported = engine.map(|e| e.supported_languages("charvi")).unwrap_or(&[]);
    Json(serde_json::json!({
        "engine":engine.map(|e|e.engine_name()),"configured":engine.is_some(),
        "loaded":engine.and_then(|e|e.worker_loaded()),
        "supported":supported,"mixed_script":supported.len()>1,
        "auto_detection":"script_heuristic","romanized_regional":"native_script_required",
        "planned":language::PLANNED_LANGUAGES,"pcm_sample_rates":{"min":8000,"max":48000},
        "streaming":"phrase_chunked_pcm","native_model_streaming":false,
        "quality_status":"requires_target_host_acceptance"
    }))
}

fn ms(start: Instant) -> u64 { start.elapsed().as_millis() as u64 }
fn log_segment(language: &str, engine: &MithiTiny, voice: &str, elapsed: u64, result: &Result<Vec<u8>, ModelError>) {
    let status = match result { Ok(_) => "ok", Err(ModelError::Cancelled) => "cancelled", Err(_) => "failed" };
    eprintln!("{}", serde_json::json!({"event":"tts_segment","language":language,"engine":engine.voice_engine(voice),
        "voice":voice,"inference_ms":elapsed,"status":status}));
}
fn infer(engine: &MithiTiny, segment: &Segment, voice: &str, speed: f32, cancel: &AtomicBool) -> Result<Vec<u8>, ModelError> {
    let start = Instant::now();
    let result = engine.synthesize_wav_cancellable(segment.text.trim(), segment.language, voice, speed, Some(cancel));
    log_segment(segment.language, engine, voice, ms(start), &result);
    result
}

fn pcm_wav(pcm: Vec<u8>, rate: u32) -> Vec<u8> {
    let len = pcm.len() as u32;
    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36+len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate*2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&len.to_le_bytes());
    wav.extend_from_slice(&pcm);
    wav
}
fn convert(wav: &[u8], rate: u32) -> Result<Vec<u8>, ModelError> {
    wav_to_pcm24(wav, rate).map_err(|_| ModelError::InvalidResponse)
}
fn max_pcm(rate: u32) -> usize { (rate as usize * 2 * 600).min(MAX_AUDIO_BYTES - 44) }

/// Preserve the exact old WAV response for a single non-streamed utterance.
/// Mixed scripts are concatenated as PCM, never as multiple RIFF headers.
pub(crate) fn render_complete(engine: &MithiTiny, plan: &Plan, voice: &str, speed: f32, pcm: bool, rate: u32, cancel: &AtomicBool) -> Result<Vec<u8>, ModelError> {
    if plan.segments.len() == 1 && !pcm {
        return infer(engine, &plan.segments[0], voice, speed, cancel);
    }
    let rate = if pcm { rate } else { 24000 };
    let mut audio = Vec::new();
    for segment in &plan.segments {
        let wav = infer(engine, segment, voice, speed, cancel)?;
        let part = convert(&wav, rate)?;
        if part.len() > max_pcm(rate).saturating_sub(audio.len()) { return Err(ModelError::InvalidResponse); }
        audio.extend_from_slice(&part);
    }
    Ok(if pcm { audio } else { pcm_wav(audio, rate) })
}

pub(crate) struct SynthesisJob {
    pub engine: MithiTiny, pub plan: Plan, pub voice: String, pub speed: f32,
    pub pcm: bool, pub ulaw: bool, pub rate: u32, pub streaming: bool,
    pub flight: Option<cache::FlightLeader>,
    pub permit: tokio::sync::OwnedSemaphorePermit, pub stats: Arc<TtsMetrics>,
    pub metrics: Arc<RuntimeMetrics>, pub started: Instant,
}
impl SynthesisJob {
    pub async fn respond(self) -> Response {
        let language = self.plan.language;
        let engine_name = self.engine.voice_engine(&self.voice);
        let speed = self.speed;
        let rate = self.rate;
        let pcm = self.pcm;
        let ulaw = self.ulaw;
        let started = self.started;
        let guard = CancelOnDrop::new();
        let cancel = guard.0.clone();
        if !self.streaming {
            let cache_enabled = self.flight.is_some();
            let result = tokio::task::spawn_blocking(move || {
                let _permit = self.permit;
                let result = render_complete(&self.engine, &self.plan, &self.voice, speed, pcm, rate, &cancel)
                    .map(|audio| if ulaw {
                        audio.chunks_exact(2).map(|b| swarai_core::audio::linear_to_mulaw(i16::from_le_bytes([b[0], b[1]]))).collect()
                    } else { audio });
                let result = result.map(Bytes::from);
                if let Some(leader) = self.flight {
                    match &result {
                        Ok(audio) => leader.complete_ok(audio.clone(), language.to_owned()),
                        Err(_) => leader.complete_err("synthesis failed".into()),
                    }
                }
                let elapsed = ms(started);
                let status = match &result { Ok(_) => "ok", Err(ModelError::Cancelled) => "cancelled", _ => "failed" };
                self.stats.observe(language, elapsed, result.as_ref().ok().map(|_|elapsed), status);
                self.metrics.observe(5, elapsed);
                eprintln!("{}",serde_json::json!({"event":"tts_request","language":language,"engine":engine_name,
                    "voice":self.voice,"elapsed_ms":elapsed,"first_audio_ms":result.as_ref().ok().map(|_|elapsed),"status":status}));
                result
            }).await;
            return match result {
                Ok(Ok(audio)) => {
                    let mut builder = response_builder(language, engine_name, speed, rate, pcm, ulaw, ms(started), false);
                    if cache_enabled { builder = builder.header("x-swarai-cache", "MISS"); }
                    builder.body(axum::body::Body::from(audio)).unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
                },
                _ => error_response(StatusCode::BAD_GATEWAY, "tts_failed", "Local speech synthesis failed. Check the model runtime logs."),
            };
        }
        // Bounded channel provides backpressure. Drop of handler/response sets
        // the cancel flag; the supervised blocking worker polls it every 25ms.
        let (tx, mut rx) = mpsc::channel::<AudioItem>(2);
        tokio::task::spawn_blocking(move || {
            let _permit = self.permit;
            let mut first = None;
            let mut total = 0usize;
            let mut status = "ok";
            for segment in &self.plan.segments {
                if cancel.load(Ordering::Relaxed) || tx.is_closed() { status = "cancelled"; break; }
                let chunk = infer(&self.engine, segment, &self.voice, speed, &cancel).and_then(|wav| convert(&wav, rate));
                let chunk = match chunk {
                    Ok(chunk) if chunk.len() <= max_pcm(rate).saturating_sub(total) => chunk,
                    Err(ModelError::Cancelled) => { status = "cancelled"; break; }
                    _ => {
                        status = "failed";
                        let _ = tx.blocking_send(Err(std::io::Error::other("speech generation failed")));
                        break;
                    }
                };
                total += chunk.len();
                if first.is_none() { first = Some(ms(started)); }
                if tx.blocking_send(Ok(Bytes::from(chunk))).is_err() { status = "cancelled"; break; }
            }
            let elapsed = ms(started);
            self.stats.observe(language, elapsed, first, status);
            self.metrics.observe(5, elapsed);
            eprintln!("{}",serde_json::json!({"event":"tts_request","language":language,"engine":engine_name,
                "voice":self.voice,"elapsed_ms":elapsed,"first_audio_ms":first,"status":status,"streaming":true}));
        });
        // Wait for actual first audio so a pre-audio engine failure remains HTTP 502.
        match rx.recv().await {
            Some(Ok(first)) => response_builder(language, engine_name, speed, rate, true, false, ms(started), true)
                .body(axum::body::Body::from_stream(PcmStream { first: Some(Ok(first)), rx, _cancel: guard }))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
            _ => error_response(StatusCode::BAD_GATEWAY, "tts_failed", "Local speech synthesis failed before first audio."),
        }
    }
}

pub(crate) fn response_builder(language: &str, engine: &str, speed: f32, rate: u32, pcm: bool, ulaw: bool, first_ms: u64, streaming: bool) -> axum::http::response::Builder {
    let mut response = Response::builder().status(StatusCode::OK)
        .header(header::CONTENT_TYPE, if ulaw {"audio/basic"} else if pcm {"application/octet-stream"} else {"audio/wav"})
        .header(header::CACHE_CONTROL, "no-store")
        .header("server-timing", if streaming {format!("tts_first_audio;dur={first_ms}")} else {format!("tts;dur={first_ms}")})
        .header("x-swarai-language", language)
        .header("x-swarai-engine", engine)
        .header("x-swarai-first-audio-ms", first_ms.to_string())
        .header("x-swarai-speech-speed", speed.to_string());
    if pcm { response = response.header("x-swarai-sample-rate", rate.to_string()); }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn phrase_chunking_preserves_words_and_numeric_amounts() {
        let text = "Your quote is ₹1,40,000. GST is extra. Please confirm your company and city.";
        let parts = phrase_chunks(text);
        assert!(parts.len() > 1);
        assert_eq!(parts.concat(), text);
        assert!(parts.iter().any(|s|s.contains("₹1,40,000")));
    }
    #[test]
    fn joined_wav_has_single_valid_header() {
        let wav = pcm_wav(vec![0;16000],8000);
        let meta = validate_pcm_wav(&wav,MAX_AUDIO_BYTES,MAX_AUDIO_DURATION_MS).unwrap();
        assert_eq!(meta.sample_rate_hz,8000);
        assert_eq!(meta.duration_ms,1000);
    }
}
