//! Zero-dependency, allocation-light PCM audio DSP and codec helpers.
//!
//! Covers WAV framing, resampling, pitch/speed adjustment, silence trimming,
//! click-free chunk concatenation, and G.711 mu-law 8 kHz telephony output.

use crate::SwarError;
use serde::{Deserialize, Serialize};

/// Supported output audio encodings for TTS REST, streaming, and telephony paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioOutputFormat {
    /// 16-bit signed LE PCM inside a RIFF/WAVE container at 24 kHz (native Mithi rate).
    #[default]
    Wav24000,
    /// 16-bit signed LE PCM inside a RIFF/WAVE container at 16 kHz (standard ASR/VoIP rate).
    Wav16000,
    /// 16-bit signed LE PCM inside a RIFF/WAVE container at 22.05 kHz.
    Wav22050,
    /// Raw headerless 16-bit signed LE PCM mono at 24 kHz (lowest overhead streaming).
    Pcm24000,
    /// Raw headerless 16-bit signed LE PCM mono at 16 kHz.
    Pcm16000,
    /// Raw headerless 16-bit signed LE PCM mono at 8 kHz (telephony linear PCM).
    Pcm8000,
    /// Raw ITU-T G.711 mu-law mono at 8 kHz (standard SIP / VoiceLink telephony).
    Ulaw8000,
}

impl AudioOutputFormat {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "wav" | "wav_24000" => Some(Self::Wav24000),
            "wav_16000" => Some(Self::Wav16000),
            "wav_22050" => Some(Self::Wav22050),
            "pcm" | "pcm_24000" => Some(Self::Pcm24000),
            "pcm_16000" => Some(Self::Pcm16000),
            "pcm_8000" => Some(Self::Pcm8000),
            "ulaw" | "ulaw_8000" | "mulaw_8000" => Some(Self::Ulaw8000),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Wav24000 => "wav_24000",
            Self::Wav16000 => "wav_16000",
            Self::Wav22050 => "wav_22050",
            Self::Pcm24000 => "pcm_24000",
            Self::Pcm16000 => "pcm_16000",
            Self::Pcm8000 => "pcm_8000",
            Self::Ulaw8000 => "ulaw_8000",
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Wav24000 | Self::Wav16000 | Self::Wav22050 => "audio/wav",
            Self::Pcm24000 | Self::Pcm16000 | Self::Pcm8000 => "audio/pcm",
            Self::Ulaw8000 => "audio/basic",
        }
    }

    pub fn sample_rate_hz(self) -> u32 {
        match self {
            Self::Wav24000 | Self::Pcm24000 => 24_000,
            Self::Wav22050 => 22_050,
            Self::Wav16000 | Self::Pcm16000 => 16_000,
            Self::Pcm8000 | Self::Ulaw8000 => 8_000,
        }
    }

    pub fn is_wav(self) -> bool {
        matches!(self, Self::Wav24000 | Self::Wav16000 | Self::Wav22050)
    }

    pub fn is_stream_friendly(self) -> bool {
        !self.is_wav()
    }
}

/// Decoded mono 16-bit PCM extracted from a WAV container.
#[derive(Debug, Clone)]
pub struct MonoPcm {
    pub sample_rate_hz: u32,
    pub samples: Vec<i16>,
}

/// Extract mono 16-bit PCM samples from a validated RIFF/WAVE buffer.
/// Stereo inputs are averaged to mono without intermediate float allocation.
pub fn extract_pcm_i16(wav: &[u8]) -> Result<MonoPcm, SwarError> {
    let meta = crate::validate_pcm_wav(wav, 25 * 1024 * 1024, 10 * 60 * 1000)?;
    let riff_size = u32::from_le_bytes(wav[4..8].try_into().unwrap()) as usize;
    let riff_end = riff_size.saturating_add(8).min(wav.len());

    let mut offset = 12usize;
    let mut data_range = None;
    while offset.checked_add(8).is_some_and(|end| end <= riff_end) {
        let chunk_id = &wav[offset..offset + 4];
        let chunk_len =
            u32::from_le_bytes(wav[offset + 4..offset + 8].try_into().unwrap()) as usize;
        let body_start = offset + 8;
        let body_end = body_start + chunk_len;
        if chunk_id == b"data" {
            data_range = Some(body_start..body_end);
            break;
        }
        offset = body_end + (chunk_len & 1);
    }

    let range =
        data_range.ok_or_else(|| SwarError::InvalidRequest("WAV data chunk missing".into()))?;
    let data = &wav[range];
    let samples = if meta.channels == 1 {
        let mut out = Vec::with_capacity(data.len() / 2);
        for chunk in data.chunks_exact(2) {
            out.push(i16::from_le_bytes([chunk[0], chunk[1]]));
        }
        out
    } else {
        let mut out = Vec::with_capacity(data.len() / 4);
        for chunk in data.chunks_exact(4) {
            let l = i16::from_le_bytes([chunk[0], chunk[1]]) as i32;
            let r = i16::from_le_bytes([chunk[2], chunk[3]]) as i32;
            out.push(((l + r) / 2) as i16);
        }
        out
    };

    Ok(MonoPcm {
        sample_rate_hz: meta.sample_rate_hz,
        samples,
    })
}

/// Build a canonical 44-byte RIFF/WAVE header for mono 16-bit PCM.
pub fn wav_header_i16(sample_rate_hz: u32, data_bytes: u32) -> [u8; 44] {
    let mut header = [0u8; 44];
    header[0..4].copy_from_slice(b"RIFF");
    header[4..8].copy_from_slice(&data_bytes.saturating_add(36).to_le_bytes());
    header[8..12].copy_from_slice(b"WAVE");
    header[12..16].copy_from_slice(b"fmt ");
    header[16..20].copy_from_slice(&16u32.to_le_bytes());
    header[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    header[22..24].copy_from_slice(&1u16.to_le_bytes()); // mono
    header[24..28].copy_from_slice(&sample_rate_hz.to_le_bytes());
    header[28..32].copy_from_slice(&sample_rate_hz.saturating_mul(2).to_le_bytes());
    header[32..34].copy_from_slice(&2u16.to_le_bytes()); // block align
    header[34..36].copy_from_slice(&16u16.to_le_bytes()); // bits per sample
    header[36..40].copy_from_slice(b"data");
    header[40..44].copy_from_slice(&data_bytes.to_le_bytes());
    header
}

/// Encode mono 16-bit PCM samples as a complete RIFF/WAVE byte vector.
pub fn encode_wav_i16(samples: &[i16], sample_rate_hz: u32) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + samples.len() * 2);
    out.extend_from_slice(&wav_header_i16(sample_rate_hz, data_bytes));
    encode_pcm_i16_into(samples, &mut out);
    out
}

/// Append raw little-endian 16-bit PCM bytes into an existing buffer.
pub fn encode_pcm_i16_into(samples: &[i16], out: &mut Vec<u8>) {
    out.reserve(samples.len() * 2);
    for &sample in samples {
        out.extend_from_slice(&sample.to_le_bytes());
    }
}

/// Second-order Direct Form II Transposed biquad low-pass filter state.
struct BiquadLowpass {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl BiquadLowpass {
    fn new(sample_rate_hz: f64, cutoff_hz: f64, q: f64) -> Self {
        let w0 = 2.0 * std::f64::consts::PI * cutoff_hz / sample_rate_hz;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self {
            b0: ((1.0 - cos_w0) * 0.5) / a0,
            b1: (1.0 - cos_w0) / a0,
            b2: ((1.0 - cos_w0) * 0.5) / a0,
            a1: (-2.0 * cos_w0) / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Apply a zero-dependency 4th-order Butterworth low-pass filter in `f64` precision.
/// Used automatically before downsampling to prevent high-frequency fold-back aliasing
/// (notably on Hindi sibilants resampled from 24 kHz to 8 kHz telephony).
fn lowpass_butterworth_4th(samples: &[i16], sample_rate_hz: u32, cutoff_hz: f64) -> Vec<f64> {
    let sr = sample_rate_hz as f64;
    if samples.is_empty() || sr <= 0.0 || cutoff_hz <= 0.0 || cutoff_hz >= 0.49 * sr {
        return samples.iter().map(|&s| s as f64).collect();
    }
    // Exact 4th-order Butterworth cascaded biquad Q factors: 1/(2 cos(pi/8)), 1/(2 cos(3pi/8)).
    let mut s1 = BiquadLowpass::new(sr, cutoff_hz, 0.541_196_100_146_197);
    let mut s2 = BiquadLowpass::new(sr, cutoff_hz, 1.306_562_964_876_376_6);
    let mut out = Vec::with_capacity(samples.len());
    for &sample in samples {
        let y = s2.process(s1.process(sample as f64));
        out.push(y);
    }
    out
}

/// Fast linear resampling for mono 16-bit PCM with clamping.
/// When downsampling (`dst_rate < src_rate`), runs a 4th-order Butterworth
/// anti-aliasing low-pass filter at `0.42 * dst_rate` first (e.g., ~3.36 kHz for 8 kHz μ-law).
pub fn resample_linear(samples: &[i16], src_rate: u32, dst_rate: u32) -> Vec<i16> {
    if samples.is_empty() || src_rate == 0 || dst_rate == 0 {
        return Vec::new();
    }
    if src_rate == dst_rate {
        return samples.to_vec();
    }
    let ratio = src_rate as f64 / dst_rate as f64;
    let dst_len = ((samples.len() as f64) / ratio).round().max(1.0) as usize;
    let last = (samples.len() - 1) as f64;
    let mut out = Vec::with_capacity(dst_len);
    if dst_rate < src_rate {
        let cutoff_hz = (0.42 * dst_rate as f64).min(0.45 * src_rate as f64);
        let filtered = lowpass_butterworth_4th(samples, src_rate, cutoff_hz);
        let last_idx = filtered.len() - 1;
        for i in 0..dst_len {
            let pos = (i as f64 * ratio).min(last);
            let idx = pos as usize;
            let frac = pos - idx as f64;
            let a = filtered[idx];
            let b = filtered[(idx + 1).min(last_idx)];
            let val = (a + (b - a) * frac).round().clamp(-32768.0, 32767.0);
            out.push(val as i16);
        }
    } else {
        for i in 0..dst_len {
            let pos = (i as f64 * ratio).min(last);
            let idx = pos as usize;
            let frac = pos - idx as f64;
            let a = samples[idx] as f64;
            let b = samples[(idx + 1).min(samples.len() - 1)] as f64;
            let val = (a + (b - a) * frac).round().clamp(-32768.0, 32767.0);
            out.push(val as i16);
        }
    }
    out
}

/// Normalize mono 16-bit PCM loudness toward `target_rms` with bounded gain `[0.25, 4.0]`
/// and a hard peak ceiling (`30_000` ≈ -0.77 dBFS) to avoid clipping when stitching
/// multi-language spans. Very quiet/silent buffers (`rms < 120`) are left unchanged so
/// noise floors are never boosted.
pub fn normalize_rms_i16(samples: &[i16], target_rms: f32) -> Vec<i16> {
    if samples.is_empty() || !target_rms.is_finite() || target_rms <= 0.0 {
        return samples.to_vec();
    }
    let mut sum_sq = 0.0f64;
    let mut peak = 0.0f64;
    for &sample in samples {
        let s = sample as f64;
        sum_sq += s * s;
        let abs = s.abs();
        if abs > peak {
            peak = abs;
        }
    }
    let rms = (sum_sq / samples.len() as f64).sqrt();
    if rms < 120.0 || peak <= 0.0 {
        return samples.to_vec();
    }
    let desired_gain = (target_rms as f64 / rms).clamp(0.25, 4.0);
    let max_safe_gain = 30_000.0 / peak;
    let gain = desired_gain.min(max_safe_gain);
    if (gain - 1.0).abs() < 0.02 {
        return samples.to_vec();
    }
    samples
        .iter()
        .map(|&s| ((s as f64) * gain).round().clamp(-32768.0, 32767.0) as i16)
        .collect()
}

/// Lightweight pitch & speed adjustment using playback-rate scaling.
///
/// `pitch_semitones` is clamped to `[-6.0, 6.0]` and `speed` to `[0.5, 2.0]`.
/// When both are effectively neutral, the slice is returned unchanged.
pub fn apply_pitch_and_speed(samples: &[i16], pitch_semitones: f32, speed: f32) -> Vec<i16> {
    let pitch = pitch_semitones.clamp(-6.0, 6.0) as f64;
    let speed = speed.clamp(0.5, 2.0) as f64;
    let factor = speed * 2.0f64.powf(pitch / 12.0);
    if (factor - 1.0).abs() < 0.005 || samples.is_empty() {
        return samples.to_vec();
    }
    let dst_len = ((samples.len() as f64) / factor).round().max(1.0) as usize;
    let last = (samples.len() - 1) as f64;
    let mut out = Vec::with_capacity(dst_len);
    for i in 0..dst_len {
        let pos = (i as f64 * factor).min(last);
        let idx = pos as usize;
        let frac = pos - idx as f64;
        let a = samples[idx] as f64;
        let b = samples[(idx + 1).min(samples.len() - 1)] as f64;
        let val = (a + (b - a) * frac).round().clamp(-32768.0, 32767.0);
        out.push(val as i16);
    }
    out
}

/// Trim excessive leading and trailing silence while retaining a small natural guard margin.
pub fn trim_silence(samples: &[i16], sample_rate_hz: u32, threshold: i16, keep_ms: u32) -> &[i16] {
    if samples.is_empty() {
        return samples;
    }
    let thr = threshold.unsigned_abs();
    let Some(first) = samples.iter().position(|s| s.unsigned_abs() > thr) else {
        return &[];
    };
    let last = samples
        .iter()
        .rposition(|s| s.unsigned_abs() > thr)
        .unwrap_or(first);
    let pad = ((sample_rate_hz as u64 * keep_ms as u64) / 1000) as usize;
    let start = first.saturating_sub(pad);
    let end = (last + 1 + pad).min(samples.len());
    &samples[start..end]
}

/// Concatenate multiple mono PCM segments with micro-fades and a configurable pause
/// so sentence or Hinglish language-switch boundaries never click or clip.
pub fn concat_pcm_with_pause(segments: &[&[i16]], sample_rate_hz: u32, pause_ms: u32) -> Vec<i16> {
    let pause_len = ((sample_rate_hz as u64 * pause_ms as u64) / 1000) as usize;
    let fade_len = ((sample_rate_hz as u64 * 4) / 1000).max(1) as usize; // 4 ms micro-fade
    let total_samples: usize = segments.iter().map(|s| s.len()).sum::<usize>()
        + pause_len.saturating_mul(segments.len().saturating_sub(1));
    let mut out = Vec::with_capacity(total_samples);

    for (idx, seg) in segments.iter().enumerate() {
        if seg.is_empty() {
            continue;
        }
        let start_out = out.len();
        out.extend_from_slice(seg);
        let len = seg.len();
        let f = fade_len.min(len / 2);
        for i in 0..f {
            let gain = i as f32 / f as f32;
            out[start_out + i] = (out[start_out + i] as f32 * gain).round() as i16;
            let tail = start_out + len - 1 - i;
            out[tail] = (out[tail] as f32 * gain).round() as i16;
        }
        if idx + 1 < segments.len() && pause_len > 0 {
            out.resize(out.len() + pause_len, 0);
        }
    }
    out
}

/// Encode a single signed 16-bit linear PCM sample into ITU-T G.711 mu-law.
#[inline]
pub fn linear_to_mulaw(sample: i16) -> u8 {
    const BIAS: i32 = 0x84;
    const CLIP: i32 = 32_635;

    let mut pcm = sample as i32;
    let sign = if pcm < 0 {
        pcm = -pcm;
        0x80u8
    } else {
        0x00u8
    };
    if pcm > CLIP {
        pcm = CLIP;
    }
    pcm += BIAS;

    let mut exponent = 7u8;
    let mut mask = 0x4000i32;
    while exponent > 0 && (pcm & mask) == 0 {
        exponent -= 1;
        mask >>= 1;
    }
    let mantissa = ((pcm >> (exponent + 3)) & 0x0F) as u8;
    !(sign | (exponent << 4) | mantissa)
}

/// Encode mono 16-bit PCM samples into 8 kHz G.711 mu-law bytes.
pub fn encode_mulaw_8000(samples: &[i16], src_rate_hz: u32) -> Vec<u8> {
    if src_rate_hz == 8_000 {
        samples.iter().map(|&s| linear_to_mulaw(s)).collect()
    } else {
        let down = resample_linear(samples, src_rate_hz, 8_000);
        down.into_iter().map(linear_to_mulaw).collect()
    }
}

/// Convert mono 16-bit PCM into any supported SwarAI [`AudioOutputFormat`].
pub fn encode_output_format(
    samples: &[i16],
    src_rate_hz: u32,
    format: AudioOutputFormat,
) -> Vec<u8> {
    let target_rate = format.sample_rate_hz();
    match format {
        AudioOutputFormat::Ulaw8000 => encode_mulaw_8000(samples, src_rate_hz),
        AudioOutputFormat::Wav24000 | AudioOutputFormat::Wav16000 | AudioOutputFormat::Wav22050 => {
            if src_rate_hz == target_rate {
                encode_wav_i16(samples, target_rate)
            } else {
                let resampled = resample_linear(samples, src_rate_hz, target_rate);
                encode_wav_i16(&resampled, target_rate)
            }
        }
        AudioOutputFormat::Pcm24000 | AudioOutputFormat::Pcm16000 | AudioOutputFormat::Pcm8000 => {
            let mut out = Vec::with_capacity(
                ((samples.len() as u64 * target_rate as u64) / src_rate_hz.max(1) as u64) as usize
                    * 2,
            );
            if src_rate_hz == target_rate {
                encode_pcm_i16_into(samples, &mut out);
            } else {
                let resampled = resample_linear(samples, src_rate_hz, target_rate);
                encode_pcm_i16_into(&resampled, &mut out);
            }
            out
        }
    }
}

/// Convert a PCM WAV byte slice directly into the target output format.
/// Fast-paths native `wav_24000` with neutral pitch/speed to avoid decoding/re-encoding!
pub fn transcode_wav(
    wav: &[u8],
    format: AudioOutputFormat,
    pitch_semitones: f32,
    speed: f32,
) -> Result<Vec<u8>, SwarError> {
    let neutral_dsp = pitch_semitones.abs() < 0.01 && (speed - 1.0).abs() < 0.01;
    let mono = extract_pcm_i16(wav)?;
    if neutral_dsp && format.is_wav() && mono.sample_rate_hz == format.sample_rate_hz() {
        return Ok(wav.to_vec());
    }
    let processed = if neutral_dsp {
        mono.samples
    } else {
        apply_pitch_and_speed(&mono.samples, pitch_semitones, speed)
    };
    Ok(encode_output_format(
        &processed,
        mono.sample_rate_hz,
        format,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_pcm(rate: u32, hz: f32, frames: usize) -> Vec<i16> {
        (0..frames)
            .map(|i| {
                let t = i as f32 / rate as f32;
                (0.5 * (2.0 * std::f32::consts::PI * hz * t).sin() * 32767.0) as i16
            })
            .collect()
    }

    #[test]
    fn parses_all_output_formats() {
        assert_eq!(
            AudioOutputFormat::parse("ulaw_8000"),
            Some(AudioOutputFormat::Ulaw8000)
        );
        assert_eq!(
            AudioOutputFormat::parse("pcm_16000"),
            Some(AudioOutputFormat::Pcm16000)
        );
        assert_eq!(
            AudioOutputFormat::parse("wav_24000"),
            Some(AudioOutputFormat::Wav24000)
        );
        assert_eq!(AudioOutputFormat::parse("mp3_unknown"), None);
    }

    #[test]
    fn round_trips_wav_and_resamples_to_16k_and_mulaw() {
        let samples = sine_pcm(24_000, 440.0, 2_400); // 100 ms
        let wav = encode_wav_i16(&samples, 24_000);
        let decoded = extract_pcm_i16(&wav).unwrap();
        assert_eq!(decoded.sample_rate_hz, 24_000);
        assert_eq!(decoded.samples, samples);

        let wav16 = transcode_wav(&wav, AudioOutputFormat::Wav16000, 0.0, 1.0).unwrap();
        let meta16 = crate::validate_pcm_wav(&wav16, 1_000_000, 5_000).unwrap();
        assert_eq!(meta16.sample_rate_hz, 16_000);
        assert_eq!(meta16.duration_ms, 100);

        let ulaw = encode_output_format(&samples, 24_000, AudioOutputFormat::Ulaw8000);
        assert_eq!(ulaw.len(), 800); // 100 ms @ 8 kHz = 800 bytes
    }

    #[test]
    fn trims_silence_and_concats_with_pause() {
        let mut padded = vec![0i16; 1000];
        padded.extend_from_slice(&[5000, -5000, 4000]);
        padded.extend_from_slice(&vec![0i16; 1000]);
        let trimmed = trim_silence(&padded, 16_000, 100, 10);
        assert!(trimmed.len() < padded.len());
        assert!(trimmed.len() > 3);

        let joined = concat_pcm_with_pause(&[&[1000; 200], &[2000; 200]], 16_000, 50);
        assert_eq!(joined.len(), 200 + 800 + 200);
    }

    #[test]
    fn mulaw_encodes_silence_to_0xff() {
        assert_eq!(linear_to_mulaw(0), 0xFF);
        assert_ne!(linear_to_mulaw(10_000), linear_to_mulaw(-10_000));
    }

    #[test]
    fn speed_and_pitch_scale_duration_predictably() {
        let samples = sine_pcm(24_000, 300.0, 2_400);
        let faster = apply_pitch_and_speed(&samples, 0.0, 2.0);
        assert!((faster.len() as i32 - 1_200).abs() <= 2);
        let neutral = apply_pitch_and_speed(&samples, 0.0, 1.0);
        assert_eq!(neutral.len(), samples.len());
    }

    fn rms(samples: &[i16]) -> f64 {
        let sum_sq: f64 = samples.iter().map(|&s| (s as f64) * (s as f64)).sum();
        (sum_sq / samples.len().max(1) as f64).sqrt()
    }

    #[test]
    fn downsampling_attenuates_aliasing_tones_and_preserves_speech_band() {
        let speech_24k = sine_pcm(24_000, 1_000.0, 4_800);
        let alias_24k = sine_pcm(24_000, 6_000.0, 4_800);

        let speech_8k = resample_linear(&speech_24k, 24_000, 8_000);
        let alias_8k = resample_linear(&alias_24k, 24_000, 8_000);

        // Skip initial filter transient when measuring steady-state RMS.
        let speech_ratio = rms(&speech_8k[100..]) / rms(&speech_24k[300..]);
        let alias_ratio = rms(&alias_8k[100..]) / rms(&alias_24k[300..]);

        assert!(speech_ratio > 0.85, "speech band attenuated too much: {speech_ratio}");
        assert!(alias_ratio < 0.12, "aliasing tone not attenuated enough: {alias_ratio}");
    }

    #[test]
    fn normalize_rms_balances_spans_without_clipping() {
        let quiet = sine_pcm(24_000, 300.0, 2_400)
            .into_iter()
            .map(|s| s / 8)
            .collect::<Vec<_>>();
        let very_quiet = sine_pcm(24_000, 300.0, 2_400)
            .into_iter()
            .map(|s| s / 16)
            .collect::<Vec<_>>();
        let loud = sine_pcm(24_000, 300.0, 2_400);
        let silent = vec![10i16; 400];

        let norm_quiet = normalize_rms_i16(&quiet, 3_800.0);
        let norm_very_quiet = normalize_rms_i16(&very_quiet, 3_800.0);
        let norm_loud = normalize_rms_i16(&loud, 3_800.0);
        let norm_silent = normalize_rms_i16(&silent, 3_800.0);

        assert!((rms(&norm_quiet) - 3_800.0).abs() < 250.0);
        assert!((rms(&norm_very_quiet) / rms(&very_quiet) - 4.0).abs() < 0.05);
        assert!((rms(&norm_loud) - 3_800.0).abs() < 250.0);
        assert_eq!(norm_silent, silent);

        let spiky = {
            let mut v = sine_pcm(24_000, 300.0, 2_400)
                .into_iter()
                .map(|s| s / 10)
                .collect::<Vec<_>>();
            v[100] = 15_000;
            v
        };
        let norm_spiky = normalize_rms_i16(&spiky, 5_000.0);
        let peak = norm_spiky.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(peak <= 30_000, "peak exceeded ceiling: {peak}");
    }
}
