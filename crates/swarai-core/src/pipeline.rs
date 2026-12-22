//! Bounded, turn-scoped frame transport for real-time voice processors.
//! One channel per stage edge; all edges in a session share one TurnClock.
use std::sync::Arc;
use tokio::sync::{mpsc, watch};

pub const MAX_PCM_SAMPLES: usize = 9_600;
pub const MAX_TEXT_BYTES: usize = 16_384;
pub const MAX_QUEUE_FRAMES: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    Audio { pcm: Arc<[i16]>, sample_rate: u32 },
    Transcript { text: String, is_final: bool },
    ReplyText(String),
    SpeechStarted,
    SpeechEnded,
    EndTurn,
}

impl Frame {
    fn valid(&self) -> bool {
        match self {
            Self::Audio { pcm, sample_rate } => {
                (8_000..=48_000).contains(sample_rate)
                    && !pcm.is_empty()
                    && pcm.len() <= MAX_PCM_SAMPLES
                    && pcm.len() <= (*sample_rate as usize / 5)
            }
            Self::Transcript { text, .. } | Self::ReplyText(text) => text.len() <= MAX_TEXT_BYTES,
            _ => true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Envelope {
    pub turn: u64,
    pub frame: Frame,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PipelineError {
    #[error("frame exceeds bounds or has invalid audio format")]
    InvalidFrame,
    #[error("invalid queue capacity")]
    InvalidCapacity,
    #[error("frame belongs to an interrupted turn")]
    StaleTurn,
    #[error("pipeline queue is full")]
    Full,
    #[error("pipeline queue is closed")]
    Closed,
    #[error("turn sequence exhausted")]
    Exhausted,
}

/// Out-of-band interruption signal; clone into each processor and transport.
#[derive(Clone)]
pub struct TurnClock(watch::Sender<u64>);

impl Default for TurnClock {
    fn default() -> Self {
        Self(watch::channel(0).0)
    }
}

impl TurnClock {
    pub fn current(&self) -> u64 {
        *self.0.borrow()
    }

    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.0.subscribe()
    }

    /// Invalidates all frames from previous turns, even if queues are full.
    pub fn interrupt(&self) -> Result<u64, PipelineError> {
        let mut next = None;
        self.0.send_if_modified(|turn| {
            if let Some(value) = turn.checked_add(1) {
                *turn = value;
                next = Some(value);
                true
            } else {
                false
            }
        });
        next.ok_or(PipelineError::Exhausted)
    }

    pub fn is_current(&self, turn: u64) -> bool {
        self.current() == turn
    }
}

#[derive(Clone)]
pub struct FrameSender {
    tx: mpsc::Sender<Envelope>,
    clock: TurnClock,
}

pub struct FrameReceiver {
    rx: mpsc::Receiver<Envelope>,
    clock: TurnClock,
}

pub fn bounded_edge(
    clock: &TurnClock,
    capacity: usize,
) -> Result<(FrameSender, FrameReceiver), PipelineError> {
    if !(1..=MAX_QUEUE_FRAMES).contains(&capacity) {
        return Err(PipelineError::InvalidCapacity);
    }
    let (tx, rx) = mpsc::channel(capacity);
    Ok((
        FrameSender { tx, clock: clock.clone() },
        FrameReceiver { rx, clock: clock.clone() },
    ))
}

impl FrameSender {
    /// Non-blocking ingress; a full queue is explicit, never silently ignored.
    pub fn try_send(&self, envelope: Envelope) -> Result<(), PipelineError> {
        if !envelope.frame.valid() {
            return Err(PipelineError::InvalidFrame);
        }
        if !self.clock.is_current(envelope.turn) {
            return Err(PipelineError::StaleTurn);
        }
        self.tx.try_send(envelope).map_err(|e| match e {
            mpsc::error::TrySendError::Full(_) => PipelineError::Full,
            mpsc::error::TrySendError::Closed(_) => PipelineError::Closed,
        })
    }

    /// Await capacity or interruption, whichever occurs first.
    pub async fn send(&self, envelope: Envelope) -> Result<(), PipelineError> {
        if !envelope.frame.valid() {
            return Err(PipelineError::InvalidFrame);
        }
        let mut changes = self.clock.subscribe();
        if *changes.borrow_and_update() != envelope.turn {
            return Err(PipelineError::StaleTurn);
        }
        tokio::select! {
            biased;
            _ = changes.changed() => Err(PipelineError::StaleTurn),
            permit = self.tx.reserve() => {
                let permit = permit.map_err(|_| PipelineError::Closed)?;
                if !self.clock.is_current(envelope.turn) {
                    return Err(PipelineError::StaleTurn);
                }
                permit.send(envelope);
                Ok(())
            }
        }
    }
}

impl FrameReceiver {
    /// Skips invalidated frames. Consumers must recheck the turn before playout
    /// or external side effects; interruption cannot retract audio already sent.
    pub async fn recv(&mut self) -> Option<Envelope> {
        while let Some(envelope) = self.rx.recv().await {
            if self.clock.is_current(envelope.turn) {
                return Some(envelope);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(turn: u64, text: &str) -> Envelope {
        Envelope { turn, frame: Frame::ReplyText(text.into()) }
    }

    #[tokio::test]
    async fn bounded_queue_and_turn_invalidation() {
        let clock = TurnClock::default();
        let (tx, mut rx) = bounded_edge(&clock, 1).unwrap();
        tx.try_send(reply(0, "old")).unwrap();
        assert_eq!(tx.try_send(reply(0, "overflow")), Err(PipelineError::Full));
        assert_eq!(clock.interrupt().unwrap(), 1);
        assert_eq!(tx.try_send(reply(0, "late")), Err(PipelineError::StaleTurn));
        let (sent, received) = tokio::join!(tx.send(reply(1, "new")), rx.recv());
        assert!(sent.is_ok());
        assert_eq!(received, Some(reply(1, "new")));
    }

    #[tokio::test]
    async fn interruption_releases_waiting_sender() {
        let clock = TurnClock::default();
        let (tx, _rx) = bounded_edge(&clock, 1).unwrap();
        tx.try_send(reply(0, "queued")).unwrap();
        let (sent, _) = tokio::join!(tx.send(reply(0, "waiting")), async {
            tokio::task::yield_now().await;
            clock.interrupt().unwrap();
        });
        assert_eq!(sent, Err(PipelineError::StaleTurn));
    }

    #[tokio::test]
    async fn validates_audio_and_closed_edges() {
        let clock = TurnClock::default();
        assert!(matches!(bounded_edge(&clock, 0), Err(PipelineError::InvalidCapacity)));
        let (tx, rx) = bounded_edge(&clock, 2).unwrap();
        let invalid = Envelope {
            turn: 0,
            frame: Frame::Audio { pcm: Arc::from(vec![0i16; 1601]), sample_rate: 8000 },
        };
        assert_eq!(tx.try_send(invalid), Err(PipelineError::InvalidFrame));
        drop(rx);
        assert_eq!(tx.try_send(reply(0, "closed")), Err(PipelineError::Closed));
    }
}


/// Session-owned endpoint detector and turn clock. Ingress is serialized by the
/// transport owner; speech onset invalidates previous response frames.
pub struct AudioSession {
    clock: TurnClock,
    detector: crate::vad::EndpointDetector,
    closed: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("session is closed")]
    Closed,
    #[error(transparent)]
    Vad(#[from] crate::vad::VadError),
    #[error(transparent)]
    Pipeline(#[from] PipelineError),
}

#[derive(Debug, PartialEq, Eq)]
pub enum SessionEvent {
    None,
    SpeechStarted { turn: u64 },
    Utterance { turn: u64, pcm: Vec<i16>, forced: bool },
}

impl AudioSession {
    pub fn new(threshold: u16) -> Result<Self, SessionError> {
        Self::with_vad_config(crate::vad::VadConfig::baseline(threshold))
    }

    pub fn with_vad_config(config: crate::vad::VadConfig) -> Result<Self, SessionError> {
        Ok(Self { clock: TurnClock::default(), detector: crate::vad::EndpointDetector::with_config(config)?, closed: false })
    }

    pub fn clock(&self) -> &TurnClock { &self.clock }

    /// Read the current bounded utterance for optional partial recognition.
    pub fn active_pcm(&self) -> Option<&[i16]> { self.detector.active_pcm() }

    pub fn ingest(&mut self, pcm: &[i16]) -> Result<SessionEvent, SessionError> {
        if self.closed { return Err(SessionError::Closed); }
        match self.detector.push(pcm)? {
            crate::vad::VadEvent::None => Ok(SessionEvent::None),
            crate::vad::VadEvent::SpeechStarted => Ok(SessionEvent::SpeechStarted { turn: self.clock.interrupt()? }),
            crate::vad::VadEvent::Utterance { pcm, forced } => Ok(SessionEvent::Utterance { turn: self.clock.current(), pcm, forced }),
        }
    }

    pub fn interrupt(&mut self) -> Result<u64, SessionError> {
        if self.closed { return Err(SessionError::Closed); }
        self.detector.reset();
        Ok(self.clock.interrupt()?)
    }

    pub fn close(&mut self) -> Result<(), SessionError> {
        if !self.closed {
            self.closed = true;
            self.detector.reset();
            self.clock.interrupt()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod session_tests {
    use super::*;
    #[tokio::test]
    async fn onset_invalidates_queued_reply_and_close_rejects_ingress() {
        let mut session = AudioSession::new(300).unwrap();
        let (tx, mut rx) = bounded_edge(session.clock(), 2).unwrap();
        tx.try_send(Envelope { turn: 0, frame: Frame::ReplyText("old".into()) }).unwrap();
        let speech = [1000; crate::vad::FRAME_SAMPLES];
        for _ in 0..2 { assert_eq!(session.ingest(&speech).unwrap(), SessionEvent::None); }
        assert_eq!(session.ingest(&speech).unwrap(), SessionEvent::SpeechStarted { turn: 1 });
        tx.try_send(Envelope { turn: 1, frame: Frame::ReplyText("new".into()) }).unwrap();
        assert_eq!(rx.recv().await.unwrap().turn, 1);
        let silence = [0; crate::vad::FRAME_SAMPLES];
        for _ in 0..24 { session.ingest(&silence).unwrap(); }
        assert!(matches!(session.ingest(&silence).unwrap(), SessionEvent::Utterance { turn: 1, forced: false, .. }));
        session.close().unwrap();
        assert!(matches!(session.ingest(&speech), Err(SessionError::Closed)));
        assert_eq!(session.clock().current(), 2);
        session.close().unwrap();
        assert_eq!(session.clock().current(), 2);
    }
}


/// Admission control for local conversational sessions. The permit is held
/// for the lifetime of the admitted session, including transport cleanup.
#[derive(Clone)]
pub struct SessionPool {
    permits: Arc<tokio::sync::Semaphore>,
}

#[derive(Debug, thiserror::Error)]
pub enum AdmissionError {
    #[error("session limit must be between 1 and 64")]
    InvalidLimit,
    #[error("session capacity exhausted or admission closed")]
    Unavailable,
    #[error(transparent)]
    Session(#[from] SessionError),
}

pub struct AdmittedSession {
    session: AudioSession,
    _permit: tokio::sync::OwnedSemaphorePermit,
}

impl SessionPool {
    pub fn new(limit: usize) -> Result<Self, AdmissionError> {
        if !(1..=64).contains(&limit) { return Err(AdmissionError::InvalidLimit); }
        Ok(Self { permits: Arc::new(tokio::sync::Semaphore::new(limit)) })
    }

    pub fn try_open(&self, threshold: u16) -> Result<AdmittedSession, AdmissionError> {
        self.try_open_with_vad(crate::vad::VadConfig::baseline(threshold))
    }

    pub fn try_open_with_vad(&self, config: crate::vad::VadConfig) -> Result<AdmittedSession, AdmissionError> {
        let permit = self.permits.clone().try_acquire_owned().map_err(|_| AdmissionError::Unavailable)?;
        Ok(AdmittedSession { session: AudioSession::with_vad_config(config)?, _permit: permit })
    }

    pub fn available(&self) -> usize { self.permits.available_permits() }

    /// Reject new sessions; existing sessions remain owned by their transports.
    pub fn stop_admission(&self) { self.permits.close(); }
}

impl AdmittedSession {
    pub fn session(&mut self) -> &mut AudioSession { &mut self.session }
}

impl Drop for AdmittedSession {
    fn drop(&mut self) { let _ = self.session.close(); }
}

#[cfg(test)]
mod admission_tests {
    use super::*;
    #[test]
    fn capacity_is_bounded_and_recovered() {
        assert!(SessionPool::new(0).is_err());
        let pool = SessionPool::new(1).unwrap();
        assert!(pool.try_open(0).is_err());
        assert_eq!(pool.available(), 1);
        let mut session = pool.try_open(300).unwrap();
        let clock = session.session().clock().clone();
        assert!(matches!(pool.try_open(300), Err(AdmissionError::Unavailable)));
        drop(session);
        assert_eq!(clock.current(), 1);
        assert_eq!(pool.available(), 1);
        pool.stop_admission();
        assert!(matches!(pool.try_open(300), Err(AdmissionError::Unavailable)));
    }
}

 
/// Decode one transport message into a fixed-size 20 ms PCM16LE frame.
/// Reject partial or oversized messages before modifying session state.
pub fn decode_pcm_message(bytes: &[u8]) -> Result<[i16; crate::vad::FRAME_SAMPLES], PipelineError> {
    if bytes.len() != crate::vad::FRAME_SAMPLES * 2 {
        return Err(PipelineError::InvalidFrame);
    }
    let mut pcm = [0i16; crate::vad::FRAME_SAMPLES];
    for (sample, pair) in pcm.iter_mut().zip(bytes.chunks_exact(2)) {
        *sample = i16::from_le_bytes([pair[0], pair[1]]);
    }
    Ok(pcm)
}

impl AudioSession {
    pub fn ingest_pcm_message(&mut self, bytes: &[u8]) -> Result<SessionEvent, SessionError> {
        if self.closed { return Err(SessionError::Closed); }
        let pcm = decode_pcm_message(bytes)?;
        self.ingest(&pcm)
    }
}

#[cfg(test)]
mod transport_pcm_tests {
    use super::*;
    #[test]
    fn validates_exact_length_and_signed_little_endian() {
        let mut bytes = [0u8; crate::vad::FRAME_SAMPLES * 2];
        bytes[..2].copy_from_slice(&i16::MIN.to_le_bytes());
        bytes[2..4].copy_from_slice(&i16::MAX.to_le_bytes());
        let pcm = decode_pcm_message(&bytes).unwrap();
        assert_eq!(pcm[0], i16::MIN);
        assert_eq!(pcm[1], i16::MAX);
        assert_eq!(decode_pcm_message(&bytes[..639]), Err(PipelineError::InvalidFrame));
        assert_eq!(decode_pcm_message(&[0; 641]), Err(PipelineError::InvalidFrame));
    }
    #[test]
    fn malformed_message_does_not_advance_turn() {
        let mut session = AudioSession::new(300).unwrap();
        let bytes: Vec<u8> = (0..crate::vad::FRAME_SAMPLES).flat_map(|_| 1000i16.to_le_bytes()).collect();
        for _ in 0..2 {
            assert_eq!(session.ingest_pcm_message(&bytes).unwrap(), SessionEvent::None);
        }
        assert!(session.ingest_pcm_message(&[0]).is_err());
        assert_eq!(session.clock().current(), 0);
        assert_eq!(session.ingest_pcm_message(&bytes).unwrap(), SessionEvent::SpeechStarted { turn: 1 });
    }
}


/// Provider-neutral conversation context; only completed turns are retained.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exchange {
    pub user: String,
    pub assistant: String,
}

#[derive(Clone)]
pub struct ConversationHistory {
    entries: std::collections::VecDeque<Exchange>,
    capacity: usize,
    last_turn: Option<u64>,
}

impl ConversationHistory {
    pub fn new(capacity: usize) -> Result<Self, PipelineError> {
        if !(1..=32).contains(&capacity) { return Err(PipelineError::InvalidCapacity); }
        Ok(Self { entries: std::collections::VecDeque::with_capacity(capacity), capacity, last_turn: None })
    }

    pub fn entries(&self) -> &std::collections::VecDeque<Exchange> { &self.entries }

    pub fn commit(&mut self, clock: &TurnClock, turn: u64, exchange: Exchange) -> Result<(), PipelineError> {
        if !clock.is_current(turn) || self.last_turn.is_some_and(|last| turn <= last) {
            return Err(PipelineError::StaleTurn);
        }
        if exchange.user.trim().is_empty() || exchange.assistant.trim().is_empty() ||
            exchange.user.len() > MAX_TEXT_BYTES || exchange.assistant.len() > MAX_TEXT_BYTES {
            return Err(PipelineError::InvalidFrame);
        }
        if self.entries.len() == self.capacity { self.entries.pop_front(); }
        self.entries.push_back(exchange);
        self.last_turn = Some(turn);
        Ok(())
    }
}

/// Async provider boundary. Implementations stream reply frames through the
/// bounded sender and observe turn changes before performing external effects.
pub trait ReplyProvider: Send + Sync {
    fn stream_reply<'a>(
        &'a self,
        turn: u64,
        user: &'a str,
        history: &'a ConversationHistory,
        clock: TurnClock,
        output: FrameSender,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), crate::SwarError>> + Send + 'a>>;
}

#[cfg(test)]
mod history_tests {
    use super::*;
    fn exchange() -> Exchange { Exchange { user: "hello".into(), assistant: "namaste".into() } }
    #[test]
    fn history_rejects_stale_duplicate_and_evicts_oldest() {
        let clock = TurnClock::default();
        let mut history = ConversationHistory::new(1).unwrap();
        history.commit(&clock, 0, exchange()).unwrap();
        assert_eq!(history.commit(&clock, 0, exchange()), Err(PipelineError::StaleTurn));
        clock.interrupt().unwrap();
        assert_eq!(history.commit(&clock, 0, exchange()), Err(PipelineError::StaleTurn));
        history.commit(&clock, 1, Exchange { user: "next".into(), assistant: "yes".into() }).unwrap();
        assert_eq!(history.entries().len(), 1);
        assert_eq!(history.entries()[0].user, "next");
    }
}


/// Lightweight incremental speech segmentation. Punctuation is a heuristic,
/// not linguistic sentence detection; providers may supply richer boundaries.
pub struct SpeechSegmenter {
    pending: String,
    max_chars: usize,
    chars: usize,
    short_first: bool,
    first: bool,
}

impl SpeechSegmenter {
    pub fn new(max_chars: usize) -> Result<Self, PipelineError> {
        if !(16..=1024).contains(&max_chars) { return Err(PipelineError::InvalidCapacity); }
        Ok(Self { pending: String::new(), max_chars, chars: 0, short_first: false, first: true })
    }

    /// Prefer a short first clause for lower time to first audio.
    pub fn for_conversation() -> Self {
        Self { pending: String::new(), max_chars: 180, chars: 0, short_first: true, first: true }
    }

    pub fn push(&mut self, fragment: &str) -> Result<Vec<String>, PipelineError> {
        if fragment.len() > MAX_TEXT_BYTES { return Err(PipelineError::InvalidFrame); }
        let mut segments = Vec::new();
        for ch in fragment.chars() {
            self.pending.push(ch);
            self.chars += 1;
            let first_boundary = self.short_first && self.first &&
                ((self.chars >= 24 && ch.is_whitespace() &&
                  matches!(self.pending.trim_end().chars().last(), Some(',' | '，' | ':'))) ||
                 (self.chars >= 64 && ch.is_whitespace()) || self.chars >= 96);
            if first_boundary || matches!(ch, '!' | '?' | '।' | '॥' | '\n') ||
                (ch.is_whitespace() && self.pending.trim_end().ends_with('.')) ||
                self.chars >= self.max_chars {
                if let Some(segment) = self.finish() { segments.push(segment); }
            }
        }
        Ok(segments)
    }

    pub fn finish(&mut self) -> Option<String> {
        self.chars = 0;
        let pending = std::mem::take(&mut self.pending);
        let trimmed = pending.trim();
        if trimmed.is_empty() { None } else {
            self.first = false;
            Some(trimmed.to_owned())
        }
    }

    pub fn reset(&mut self) {
        self.pending.clear();
        self.chars = 0;
        self.first = true;
    }
}

#[cfg(test)]
mod segmentation_tests {
    use super::*;
    #[test]
    fn conversation_starts_at_a_short_clause_and_resets() {
        let mut s = SpeechSegmenter::for_conversation();
        assert_eq!(s.push("Thank you for calling today, ").unwrap(), vec!["Thank you for calling today,"]);
        assert!(s.push("we can discuss the available options,").unwrap().is_empty());
        s.reset();
        assert_eq!(s.push("Thank you for calling today, ").unwrap().len(), 1);
    }

    #[test]
    fn handles_hindi_and_fragmented_english_without_splitting_decimal() {
        let mut s = SpeechSegmenter::new(128).unwrap();
        assert!(s.push("Price is 1.").unwrap().is_empty());
        assert_eq!(s.push("5 lakh. नमस्ते।").unwrap(), vec!["Price is 1.5 lakh.", "नमस्ते।"]);
        assert!(s.push("Thank").unwrap().is_empty());
        assert_eq!(s.push(" you!").unwrap(), vec!["Thank you!"]);
        assert!(s.finish().is_none());
    }
    #[test]
    fn bounds_buffer_and_discards_cancelled_tail() {
        let mut s = SpeechSegmenter::new(16).unwrap();
        assert_eq!(s.push("abcdefghijklmnop").unwrap(), vec!["abcdefghijklmnop"]);
        s.push("old").unwrap();
        s.reset();
        assert!(s.finish().is_none());
    }
}


#[derive(Debug, PartialEq, Eq)]
pub enum ReplyDelta {
    Text(String),
    Done,
    Ignore,
}

/// Decode a complete SSE data payload (after transport-level event assembly).
/// Reject provider errors and malformed payloads instead of treating them as text.
pub fn decode_reply_delta(data: &str) -> Result<ReplyDelta, crate::SwarError> {
    if data.len() > MAX_TEXT_BYTES {
        return Err(crate::SwarError::InvalidRequest("SSE payload too large".into()));
    }
    if data.trim() == "[DONE]" { return Ok(ReplyDelta::Done); }
    let value: serde_json::Value = serde_json::from_str(data)
        .map_err(|_| crate::SwarError::Inference("invalid SSE JSON".into()))?;
    if value.get("error").is_some_and(|e| !e.is_null()) {
        return Err(crate::SwarError::Inference("LLM provider returned an error".into()));
    }
    let choices = value.get("choices").and_then(|v| v.as_array())
        .ok_or_else(|| crate::SwarError::Inference("missing SSE choices".into()))?;
    if choices.is_empty() { return Ok(ReplyDelta::Ignore); }
    if choices.len() != 1 {
        return Err(crate::SwarError::Inference("expected a single streamed choice".into()));
    }
    let choice = &choices[0];
    if choice.get("index").and_then(|v| v.as_u64()) != Some(0) {
        return Err(crate::SwarError::Inference("unexpected choice index".into()));
    }
    match choice.pointer("/delta/content") {
        Some(serde_json::Value::String(text)) if !text.is_empty() => Ok(ReplyDelta::Text(text.clone())),
        Some(serde_json::Value::String(_)) | Some(serde_json::Value::Null) | None => Ok(ReplyDelta::Ignore),
        _ => Err(crate::SwarError::Inference("unsupported delta content".into())),
    }
}

#[cfg(test)]
mod reply_delta_tests {
    use super::*;
    #[test]
    fn decodes_text_done_and_metadata() {
        assert_eq!(decode_reply_delta(r#"{"choices":[{"index":0,"delta":{"content":"नमस्ते"}}]}"#).unwrap(), ReplyDelta::Text("नमस्ते".into()));
        assert_eq!(decode_reply_delta("[DONE]").unwrap(), ReplyDelta::Done);
        assert_eq!(decode_reply_delta(r#"{"choices":[]}"#).unwrap(), ReplyDelta::Ignore);
        assert!(decode_reply_delta(r#"{"error":{"message":"failed"}}"#).is_err());
        assert!(decode_reply_delta("broken").is_err());
    }
}


/// Incremental SSE parser for LF/CRLF streams. UTF-8 is validated only after
/// a complete line arrives, allowing multibyte characters across chunks.
#[derive(Default)]
pub struct SseAssembler {
    line: Vec<u8>,
    data: String,
    has_data: bool,
}

impl SseAssembler {
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<ReplyDelta>, crate::SwarError> {
        if bytes.len() > 65536 {
            return Err(crate::SwarError::InvalidRequest("SSE chunk too large".into()));
        }
        let mut events = Vec::new();
        for &byte in bytes {
            if byte != b'\n' {
                if self.line.len() >= MAX_TEXT_BYTES {
                    return Err(crate::SwarError::Inference("SSE line too large".into()));
                }
                self.line.push(byte);
                continue;
            }
            let raw = std::mem::take(&mut self.line);
            let line = std::str::from_utf8(&raw)
                .map_err(|_| crate::SwarError::Inference("invalid SSE UTF-8".into()))?;
            let line = line.strip_suffix('\r').unwrap_or(line);
            if line.is_empty() {
                if self.has_data {
                    events.push(decode_reply_delta(&self.data)?);
                    self.data.clear();
                    self.has_data = false;
                }
            } else if line == "data" || line.starts_with("data:") {
                let value = line.strip_prefix("data:").unwrap_or("");
                let value = value.strip_prefix(' ').unwrap_or(value);
                if self.data.len() + value.len() + usize::from(self.has_data) > MAX_TEXT_BYTES {
                    return Err(crate::SwarError::Inference("SSE event too large".into()));
                }
                if self.has_data { self.data.push('\n'); }
                self.data.push_str(value);
                self.has_data = true;
            }
        }
        Ok(events)
    }

    /// EOF with an unfinished event is a transport failure, not completion.
    pub fn finish(&self) -> Result<(), crate::SwarError> {
        if !self.line.is_empty() || self.has_data {
            return Err(crate::SwarError::Inference("truncated SSE event".into()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod sse_assembly_tests {
    use super::*;
    #[test]
    fn handles_bytewise_utf8_and_crlf() {
        let mut parser = SseAssembler::default();
        let input = "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"नमस्ते\"}}]}\r\n\r\ndata: [DONE]\n\n";
        let mut events = Vec::new();
        for byte in input.bytes() { events.extend(parser.push(&[byte]).unwrap()); }
        assert_eq!(events, vec![ReplyDelta::Text("नमस्ते".into()), ReplyDelta::Done]);
        parser.finish().unwrap();
    }
    #[test]
    fn rejects_truncated_and_oversized_events() {
        let mut parser = SseAssembler::default();
        parser.push(b"data: [DONE]\n").unwrap();
        assert!(parser.finish().is_err());
        let mut parser = SseAssembler::default();
        assert!(parser.push(&vec![b'x'; MAX_TEXT_BYTES + 1]).is_err());
    }
}


/// Fixed-capacity rolling latency window; no allocations on observation
/// after construction. Percentiles use the nearest-rank definition.
pub struct LatencyWindow {
    samples: std::collections::VecDeque<u64>,
    capacity: usize,
    observed: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LatencySnapshot {
    pub samples: usize,
    pub observed: u64,
    pub p50_ms: u64,
    pub p95_ms: u64,
    pub p99_ms: u64,
    pub max_ms: u64,
}

impl LatencyWindow {
    pub fn new(capacity: usize) -> Result<Self, PipelineError> {
        if !(1..=4096).contains(&capacity) {
            return Err(PipelineError::InvalidCapacity);
        }
        Ok(Self { samples: std::collections::VecDeque::with_capacity(capacity), capacity, observed: 0 })
    }
    pub fn observe(&mut self, milliseconds: u64) {
        if self.samples.len() == self.capacity { self.samples.pop_front(); }
        self.samples.push_back(milliseconds);
        self.observed = self.observed.saturating_add(1);
    }
    pub fn snapshot(&self) -> Option<LatencySnapshot> {
        if self.samples.is_empty() { return None; }
        let mut sorted: Vec<u64> = self.samples.iter().copied().collect();
        sorted.sort_unstable();
        let n = sorted.len();
        let rank = |p: usize| sorted[(p * n).div_ceil(100) - 1];
        Some(LatencySnapshot {
            samples: n, observed: self.observed,
            p50_ms: rank(50), p95_ms: rank(95), p99_ms: rank(99), max_ms: sorted[n - 1],
        })
    }
}

#[cfg(test)]
mod latency_window_tests {
    use super::*;
    #[test]
    fn nearest_rank_and_eviction() {
        let mut window = LatencyWindow::new(100).unwrap();
        assert!(window.snapshot().is_none());
        for ms in 1..=100 { window.observe(ms); }
        let s = window.snapshot().unwrap();
        assert_eq!((s.p50_ms,s.p95_ms,s.p99_ms,s.max_ms),(50,95,99,100));
        window.observe(101);
        let s = window.snapshot().unwrap();
        assert_eq!((s.samples,s.observed,s.p50_ms,s.max_ms),(100,101,51,101));
        assert!(LatencyWindow::new(0).is_err());
        assert!(LatencyWindow::new(4097).is_err());
    }
}
