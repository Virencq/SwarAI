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
