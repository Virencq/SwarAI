//! Bounded 16 kHz mono PCM endpointing baseline. No model weights or dependencies.
//! Energy-based VAD is a baseline, not a noise-robust neural VAD.
use std::collections::VecDeque;

pub const SAMPLE_RATE: u32 = 16_000;
pub const FRAME_SAMPLES: usize = 320; // 20 ms
const PRE_ROLL: usize = 10;
const ONSET: usize = 3;
const END_SILENCE: usize = 25;
const MAX_FRAMES: usize = 750;

#[derive(Debug, PartialEq, Eq)]
pub enum VadEvent {
    None,
    SpeechStarted,
    Utterance { pcm: Vec<i16>, forced: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum VadError {
    #[error("expected exactly 320 mono PCM16 samples at 16 kHz")]
    InvalidFrame,
    #[error("RMS threshold must be in 1..=32767")]
    InvalidThreshold,
}

pub struct EndpointDetector {
    threshold_squared: i64,
    pre_roll: VecDeque<[i16; FRAME_SAMPLES]>,
    active: Option<Vec<i16>>,
    voiced: usize,
    silent: usize,
}

impl EndpointDetector {
    pub fn new(rms_threshold: u16) -> Result<Self, VadError> {
        if !(1..=32767).contains(&rms_threshold) {
            return Err(VadError::InvalidThreshold);
        }
        Ok(Self {
            threshold_squared: i64::from(rms_threshold).pow(2),
            pre_roll: VecDeque::with_capacity(PRE_ROLL),
            active: None,
            voiced: 0,
            silent: 0,
        })
    }

    pub fn reset(&mut self) {
        self.active = None;
        self.pre_roll.clear();
        self.voiced = 0;
        self.silent = 0;
    }

    pub fn push(&mut self, samples: &[i16]) -> Result<VadEvent, VadError> {
        let frame: [i16; FRAME_SAMPLES] = samples.try_into().map_err(|_| VadError::InvalidFrame)?;
        let energy: i64 = samples.iter().map(|&v| i64::from(v).pow(2)).sum();
        let speech = energy >= self.threshold_squared * FRAME_SAMPLES as i64;
        if let Some(active) = self.active.as_mut() {
            active.extend_from_slice(&frame);
            self.silent = if speech { 0 } else { self.silent + 1 };
            let forced = active.len() >= MAX_FRAMES * FRAME_SAMPLES;
            if forced || self.silent >= END_SILENCE {
                let pcm = self.active.take().expect("active utterance");
                self.reset();
                return Ok(VadEvent::Utterance { pcm, forced });
            }
            return Ok(VadEvent::None);
        }
        if self.pre_roll.len() == PRE_ROLL {
            self.pre_roll.pop_front();
        }
        self.pre_roll.push_back(frame);
        self.voiced = if speech { self.voiced + 1 } else { 0 };
        if self.voiced >= ONSET {
            let mut pcm = Vec::with_capacity(MAX_FRAMES * FRAME_SAMPLES);
            for frame in self.pre_roll.drain(..) {
                pcm.extend_from_slice(&frame);
            }
            self.active = Some(pcm);
            self.silent = 0;
            self.voiced = 0;
            return Ok(VadEvent::SpeechStarted);
        }
        Ok(VadEvent::None)
    }

    /// Borrow bounded active audio without allocating or changing endpoint state.
    pub fn active_pcm(&self) -> Option<&[i16]> { self.active.as_deref() }

    /// Explicit end-of-input flush; returns only an already detected utterance.
    pub fn finish(&mut self) -> Option<Vec<i16>> {
        let result = self.active.take();
        self.reset();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_speech_and_silence_with_preroll() {
        let mut vad = EndpointDetector::new(300).unwrap();
        let silence = [0; FRAME_SAMPLES];
        let speech = [1000; FRAME_SAMPLES];
        for _ in 0..10 {
            assert_eq!(vad.push(&silence).unwrap(), VadEvent::None);
        }
        for _ in 0..2 {
            assert_eq!(vad.push(&speech).unwrap(), VadEvent::None);
        }
        assert_eq!(vad.push(&speech).unwrap(), VadEvent::SpeechStarted);
        for _ in 0..24 {
            assert_eq!(vad.push(&silence).unwrap(), VadEvent::None);
        }
        assert!(matches!(vad.push(&silence).unwrap(), VadEvent::Utterance { pcm, forced: false } if pcm.len() == 35 * FRAME_SAMPLES));
        assert!(vad.finish().is_none());
    }

    #[test]
    fn caps_continuous_speech_at_fifteen_seconds() {
        let mut vad = EndpointDetector::new(300).unwrap();
        let speech = [1000; FRAME_SAMPLES];
        for _ in 0..MAX_FRAMES - 1 {
            vad.push(&speech).unwrap();
        }
        assert!(matches!(vad.push(&speech).unwrap(), VadEvent::Utterance { pcm, forced: true } if pcm.len() == MAX_FRAMES * FRAME_SAMPLES));
    }

    #[test]
    fn rejects_bad_frames_and_resets() {
        assert!(EndpointDetector::new(0).is_err());
        let mut vad = EndpointDetector::new(300).unwrap();
        assert_eq!(vad.push(&[0; 10]), Err(VadError::InvalidFrame));
        for _ in 0..3 {
            vad.push(&[1000; FRAME_SAMPLES]).unwrap();
        }
        vad.reset();
        assert!(vad.finish().is_none());
    }
}

#[cfg(test)]
#[test]
fn active_audio_is_bounded_and_non_destructive() {
    let mut vad = EndpointDetector::new(300).unwrap();
    assert!(vad.active_pcm().is_none());
    for _ in 0..3 { vad.push(&[1000; FRAME_SAMPLES]).unwrap(); }
    assert_eq!(vad.active_pcm().unwrap().len(), 3 * FRAME_SAMPLES);
    vad.push(&[1000; FRAME_SAMPLES]).unwrap();
    assert_eq!(vad.active_pcm().unwrap().len(), 4 * FRAME_SAMPLES);
    assert_eq!(vad.finish().unwrap().len(), 4 * FRAME_SAMPLES);
    assert!(vad.active_pcm().is_none());
}
