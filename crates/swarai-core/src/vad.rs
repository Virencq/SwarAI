//! Bounded 16 kHz mono PCM endpointing baseline. No model weights or dependencies.
//! Energy-based VAD is a baseline, not a noise-robust neural VAD.
use std::collections::VecDeque;

pub const SAMPLE_RATE: u32 = 16_000;
pub const FRAME_SAMPLES: usize = 320; // 20 ms
const PRE_ROLL: usize = 10;
const ONSET: usize = 3;
const END_SILENCE: usize = 25;
const MAX_FRAMES: usize = 750;

#[derive(Debug, Clone, Copy)]
pub struct VadConfig {
    pub rms_threshold: u16,
    pub onset_frames: usize,
    pub end_silence_frames: usize,
    pub adaptive_noise: bool,
}

impl VadConfig {
    pub fn baseline(rms_threshold: u16) -> Self {
        Self { rms_threshold, onset_frames: ONSET, end_silence_frames: END_SILENCE, adaptive_noise: false }
    }
}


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
    #[error("onset must be 2..=10 frames and endpoint silence 10..=75 frames")]
    InvalidTiming,
}

pub struct EndpointDetector {
    threshold_squared: i64,
    noise_power: i64,
    config: VadConfig,
    pre_roll: VecDeque<[i16; FRAME_SAMPLES]>,
    active: Option<Vec<i16>>,
    voiced: usize,
    silent: usize,
}

impl EndpointDetector {
    pub fn new(rms_threshold: u16) -> Result<Self, VadError> {
        Self::with_config(VadConfig::baseline(rms_threshold))
    }

    pub fn with_config(config: VadConfig) -> Result<Self, VadError> {
        if !(1..=32767).contains(&config.rms_threshold) {
            return Err(VadError::InvalidThreshold);
        }
        if !(2..=PRE_ROLL).contains(&config.onset_frames) || !(10..=75).contains(&config.end_silence_frames) {
            return Err(VadError::InvalidTiming);
        }
        Ok(Self {
            threshold_squared: i64::from(config.rms_threshold).pow(2),
            noise_power: 0,
            config,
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
        let power = energy / FRAME_SAMPLES as i64;
        // A 2x RMS margin above learned idle noise, bounded to prevent
        // excessive sensitivity loss. Freeze the estimate during onset/speech.
        let threshold = if self.config.adaptive_noise {
            self.threshold_squared.max((4 * self.noise_power).min(4 * self.threshold_squared))
        } else { self.threshold_squared };
        let speech = power >= threshold;
        if self.config.adaptive_noise && self.active.is_none() && self.voiced == 0 && !speech {
            self.noise_power = (31 * self.noise_power + power) / 32;
        }
        if let Some(active) = self.active.as_mut() {
            active.extend_from_slice(&frame);
            self.silent = if speech { 0 } else { self.silent + 1 };
            let forced = active.len() >= MAX_FRAMES * FRAME_SAMPLES;
            if forced || self.silent >= self.config.end_silence_frames {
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
        if self.voiced >= self.config.onset_frames {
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

#[cfg(test)]
mod adaptive_tests {
    use super::*;
    #[test]
    fn idle_noise_adaptation_and_speech_detection() {
        let mut config = VadConfig::baseline(300);
        config.adaptive_noise = true;
        config.onset_frames = 2;
        config.end_silence_frames = 10;
        let mut vad = EndpointDetector::with_config(config).unwrap();
        for _ in 0..200 { assert_eq!(vad.push(&[250; FRAME_SAMPLES]).unwrap(), VadEvent::None); }
        // Learned floor rejects a modest rise above the static threshold.
        for _ in 0..10 { assert_eq!(vad.push(&[350; FRAME_SAMPLES]).unwrap(), VadEvent::None); }
        assert_eq!(vad.push(&[1000; FRAME_SAMPLES]).unwrap(), VadEvent::None);
        assert_eq!(vad.push(&[1000; FRAME_SAMPLES]).unwrap(), VadEvent::SpeechStarted);
        for _ in 0..9 { assert_eq!(vad.push(&[250; FRAME_SAMPLES]).unwrap(), VadEvent::None); }
        assert!(matches!(vad.push(&[250; FRAME_SAMPLES]).unwrap(), VadEvent::Utterance { forced: false, .. }));
    }

    #[test]
    fn timing_bounds_reject_unsafe_configuration() {
        let mut config = VadConfig::baseline(300);
        config.onset_frames = 11;
        assert!(matches!(EndpointDetector::with_config(config), Err(VadError::InvalidTiming)));
        config.onset_frames = 3;
        config.end_silence_frames = 9;
        assert!(matches!(EndpointDetector::with_config(config), Err(VadError::InvalidTiming)));
    }
}
