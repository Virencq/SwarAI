//! Shared domain types and stable engine interfaces for SwarAI.

pub mod audio;
pub mod text;

pub use audio::AudioOutputFormat;
use serde::{Deserialize, Serialize};

/// Supported language routing modes. Auto mode may switch between segments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguageMode {
    Auto,
    HindiIn,
    EnglishIn,
    HinglishIn,
}

/// A stable identifier for an installed speech model.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModelId(pub String);

/// Runtime capabilities declared by a model adapter.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ModelCapabilities {
    pub text_to_speech: bool,
    pub speech_to_text: bool,
    pub streaming: bool,
    pub voice_cloning: bool,
    pub voice_design: bool,
    pub languages: Vec<String>,
}

/// Public metadata describing a SwarAI model exposed via `/v1/models`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInfo {
    pub model_id: String,
    pub name: String,
    pub description: String,
    pub can_do_text_to_speech: bool,
    pub can_do_speech_to_text: bool,
    pub can_do_voice_conversion: bool,
    pub can_use_style: bool,
    pub can_use_speaker_boost: bool,
    pub serves_pro_voices: bool,
    pub max_characters_request_free_user: usize,
    pub max_characters_request_subscribed_user: usize,
    pub configured: bool,
    pub experimental: bool,
    pub languages: Vec<ModelLanguageInfo>,
    pub license: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelLanguageInfo {
    pub language_id: String,
    pub name: String,
}

/// Common error type for model and runtime boundaries.
#[derive(Debug, thiserror::Error)]
pub enum SwarError {
    #[error("model is unavailable: {0}")]
    ModelUnavailable(String),
    #[error("unsupported capability: {0}")]
    UnsupportedCapability(String),
    #[error("invalid request: {0}")]
    InvalidRequest(String),
    #[error("inference failed: {0}")]
    Inference(String),
}

/// Metadata exposed by a model adapter without loading its weights.
pub trait ModelDescriptor: Send + Sync {
    fn id(&self) -> &ModelId;
    fn capabilities(&self) -> &ModelCapabilities;
}

/// Voice category mirroring standard voice platform taxonomy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoiceCategory {
    #[default]
    Premade,
    Cloned,
    Generated,
    Professional,
}

/// ElevenLabs-compatible voice tuning settings supported across SwarAI endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VoiceSettings {
    /// 0.0..=1.0 — controls consistency vs expressiveness.
    #[serde(default = "default_stability")]
    pub stability: f32,
    /// 0.0..=1.0 — similarity target for voice profiles.
    #[serde(default = "default_similarity")]
    pub similarity_boost: f32,
    /// 0.0..=1.0 — style exaggeration (experimental on local backends).
    #[serde(default)]
    pub style: f32,
    /// Enable mild presence boost in post-processing where applicable.
    #[serde(default)]
    pub use_speaker_boost: bool,
    /// Speaking rate multiplier (`0.5..=2.0`, default `1.0`).
    #[serde(default = "default_speed")]
    pub speed: f32,
    /// Pitch shift in semitones (`-6.0..=6.0`, default `0.0`).
    #[serde(default)]
    pub pitch_semitones: f32,
}

fn default_stability() -> f32 {
    0.5
}
fn default_similarity() -> f32 {
    0.75
}
fn default_speed() -> f32 {
    1.0
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            stability: 0.5,
            similarity_boost: 0.75,
            style: 0.0,
            use_speaker_boost: false,
            speed: 1.0,
            pitch_semitones: 0.0,
        }
    }
}

impl VoiceSettings {
    pub fn clamped(self) -> Self {
        Self {
            stability: self.stability.clamp(0.0, 1.0),
            similarity_boost: self.similarity_boost.clamp(0.0, 1.0),
            style: self.style.clamp(0.0, 1.0),
            use_speaker_boost: self.use_speaker_boost,
            speed: self.speed.clamp(0.5, 2.0),
            pitch_semitones: self.pitch_semitones.clamp(-6.0, 6.0),
        }
    }
}

/// Consent and provenance attestation required for custom/cloned voice profiles.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConsentRecord {
    pub speaker_name: String,
    pub consent_confirmed: bool,
    pub consent_reference: Option<String>,
    pub source_sample_sha256: Option<String>,
    pub recorded_at_unix: u64,
}

/// A voice profile served by `/v1/voices`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceProfile {
    pub voice_id: String,
    pub name: String,
    pub category: VoiceCategory,
    pub description: String,
    pub base_voice: String,
    pub languages: Vec<String>,
    pub labels: std::collections::BTreeMap<String, String>,
    pub settings: VoiceSettings,
    pub experimental: bool,
    /// Explicitly identifies whether acoustic identity uses a neural speaker embedding
    /// or a DSP profile layered on a built-in base voice.
    pub cloning_backend: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub consent: Option<ConsentRecord>,
}

/// One alias or phoneme replacement rule in a pronunciation dictionary.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PronunciationRule {
    pub string_to_replace: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phoneme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alphabet: Option<String>,
    #[serde(default)]
    pub case_sensitive: bool,
}

impl PronunciationRule {
    pub fn replacement(&self) -> &str {
        self.alias
            .as_deref()
            .filter(|v| !v.is_empty())
            .or_else(|| self.phoneme.as_deref().filter(|v| !v.is_empty()))
            .unwrap_or("")
    }
}

/// A named collection of pronunciation rules applied before TTS synthesis.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PronunciationDictionary {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub version_id: String,
    pub rules: Vec<PronunciationRule>,
    pub created_at_unix: u64,
}

/// Options passed to a speech-synthesis provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SynthesisOptions {
    /// Engine language (`"hi"` or `"en"`).
    pub language: String,
    /// Base backend voice identifier (for example `"charvi"` or `"satvik"`).
    pub voice: String,
    /// Voice tuning parameters (pitch, speed, stability, style).
    #[serde(default)]
    pub settings: VoiceSettings,
    /// Requested output audio encoding.
    #[serde(default)]
    pub output_format: AudioOutputFormat,
}

/// Result of language detection on text input.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanguageDetection {
    /// Normalized tag (`"hi"`, `"en"`, `"hi-en"`).
    pub language: String,
    pub mode: LanguageMode,
    pub confidence: f32,
    pub devanagari_ratio: f32,
}

/// Provider-neutral language identification interface.
pub trait LanguageDetector: Send + Sync {
    fn detect(&self, text: &str) -> LanguageDetection;
}

/// Provider-neutral synchronous speech synthesis boundary.
/// Call CPU-bound implementations from a blocking executor.
pub trait SpeechSynthesizer: Send + Sync {
    fn synthesize(&self, text: &str, options: &SynthesisOptions) -> Result<Vec<u8>, SwarError>;
}

/// Options passed to a speech-recognition provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecognitionOptions {
    /// Requested routing mode. Auto means the provider may detect the language.
    pub language: LanguageMode,
    /// Optional domain vocabulary or context hint; providers may ignore it.
    pub prompt: Option<String>,
    /// Whether the caller wants word/segment timing when supported.
    pub timestamps: bool,
}

impl Default for RecognitionOptions {
    fn default() -> Self {
        Self {
            language: LanguageMode::Auto,
            prompt: None,
            timestamps: true,
        }
    }
}

/// One recognized span. Times are milliseconds from the start of the audio.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptSegment {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    /// BCP-47-style language tag when the provider can identify it (for example hi-IN or en-IN).
    pub language: Option<String>,
    /// Provider confidence, normalized to 0.0..=1.0 when available.
    pub confidence: Option<f32>,
}

/// Normalized speech-recognition output independent of the underlying model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transcription {
    pub text: String,
    /// Detected dominant language, if the provider reports one.
    pub language: Option<String>,
    pub segments: Vec<TranscriptSegment>,
    pub duration_ms: Option<u64>,
    pub model: Option<String>,
}

/// Synchronous inference boundary. Call CPU-bound implementations from a blocking
/// executor; implementations must enforce their own input and resource limits.
pub trait SpeechRecognizer: Send + Sync {
    fn recognize(
        &self,
        audio: &[u8],
        options: &RecognitionOptions,
    ) -> Result<Transcription, SwarError>;
}

/// Metadata for a validated PCM WAV upload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PcmWavMetadata {
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub bits_per_sample: u16,
    pub data_bytes: usize,
    pub duration_ms: u64,
}

/// Validate a bounded, uncompressed PCM WAV before handing audio to an STT backend.
/// This intentionally accepts only 16-bit PCM mono/stereo at 8–48 kHz; compressed
/// WAV, float WAV and malformed chunk layouts are rejected rather than guessed.
pub fn validate_pcm_wav(
    audio: &[u8],
    max_bytes: usize,
    max_duration_ms: u64,
) -> Result<PcmWavMetadata, SwarError> {
    if audio.len() > max_bytes {
        return Err(SwarError::InvalidRequest(
            "audio upload exceeds byte limit".into(),
        ));
    }
    if audio.len() < 12 || &audio[0..4] != b"RIFF" || &audio[8..12] != b"WAVE" {
        return Err(SwarError::InvalidRequest(
            "expected a RIFF/WAVE file".into(),
        ));
    }

    let riff_size = u32::from_le_bytes(audio[4..8].try_into().unwrap()) as usize;
    let riff_end = riff_size
        .checked_add(8)
        .ok_or_else(|| SwarError::InvalidRequest("invalid RIFF size".into()))?;
    if riff_end > audio.len() || riff_end < 12 {
        return Err(SwarError::InvalidRequest("truncated RIFF container".into()));
    }

    let mut offset = 12usize;
    let mut format: Option<(u16, u16, u32, u32, u16, u16)> = None;
    let mut data_len: Option<usize> = None;
    while offset.checked_add(8).is_some_and(|end| end <= riff_end) {
        let chunk_id = &audio[offset..offset + 4];
        let chunk_len =
            u32::from_le_bytes(audio[offset + 4..offset + 8].try_into().unwrap()) as usize;
        let body_start = offset + 8;
        let body_end = body_start
            .checked_add(chunk_len)
            .ok_or_else(|| SwarError::InvalidRequest("invalid WAV chunk length".into()))?;
        if body_end > riff_end {
            return Err(SwarError::InvalidRequest("truncated WAV chunk".into()));
        }

        if chunk_id == b"fmt " {
            if chunk_len < 16 || format.is_some() {
                return Err(SwarError::InvalidRequest("invalid WAV format chunk".into()));
            }
            let body = &audio[body_start..body_end];
            format = Some((
                u16::from_le_bytes(body[0..2].try_into().unwrap()),
                u16::from_le_bytes(body[2..4].try_into().unwrap()),
                u32::from_le_bytes(body[4..8].try_into().unwrap()),
                u32::from_le_bytes(body[8..12].try_into().unwrap()),
                u16::from_le_bytes(body[12..14].try_into().unwrap()),
                u16::from_le_bytes(body[14..16].try_into().unwrap()),
            ));
        } else if chunk_id == b"data" && data_len.replace(chunk_len).is_some() {
            return Err(SwarError::InvalidRequest(
                "multiple WAV data chunks are unsupported".into(),
            ));
        }

        offset = body_end
            .checked_add(chunk_len % 2)
            .ok_or_else(|| SwarError::InvalidRequest("invalid WAV chunk padding".into()))?;
    }
    if offset != riff_end {
        return Err(SwarError::InvalidRequest(
            "malformed trailing WAV chunk data".into(),
        ));
    }

    let (encoding, channels, sample_rate, byte_rate, block_align, bits) =
        format.ok_or_else(|| SwarError::InvalidRequest("WAV format chunk is missing".into()))?;
    let bytes =
        data_len.ok_or_else(|| SwarError::InvalidRequest("WAV audio data is missing".into()))?;
    if encoding != 1
        || !matches!(channels, 1 | 2)
        || !(8_000..=48_000).contains(&sample_rate)
        || bits != 16
    {
        return Err(SwarError::InvalidRequest(
            "only 16-bit PCM mono/stereo WAV at 8–48 kHz is supported".into(),
        ));
    }
    let expected_align = channels
        .checked_mul(bits / 8)
        .ok_or_else(|| SwarError::InvalidRequest("invalid WAV block alignment".into()))?;
    let expected_rate = sample_rate
        .checked_mul(expected_align as u32)
        .ok_or_else(|| SwarError::InvalidRequest("invalid WAV byte rate".into()))?;
    if block_align != expected_align
        || byte_rate != expected_rate
        || bytes % block_align as usize != 0
    {
        return Err(SwarError::InvalidRequest(
            "inconsistent WAV format metadata".into(),
        ));
    }
    let duration_ms = ((bytes as u128) * 1000 / byte_rate as u128) as u64;
    if duration_ms == 0 || duration_ms > max_duration_ms {
        return Err(SwarError::InvalidRequest(
            "audio duration is empty or exceeds the duration limit".into(),
        ));
    }

    Ok(PcmWavMetadata {
        sample_rate_hz: sample_rate,
        channels,
        bits_per_sample: bits,
        data_bytes: bytes,
        duration_ms,
    })
}

#[cfg(test)]
mod recognition_contract_tests {
    use super::*;

    #[test]
    fn recognition_options_default_to_auto_with_timestamps() {
        let options = RecognitionOptions::default();
        assert_eq!(options.language, LanguageMode::Auto);
        assert!(options.timestamps);
        assert!(options.prompt.is_none());
    }

    #[test]
    fn transcript_contract_round_trips_through_json() {
        let transcript = Transcription {
            text: "नमस्ते, how are you?".into(),
            language: Some("hi-en".into()),
            segments: vec![TranscriptSegment {
                start_ms: 0,
                end_ms: 1250,
                text: "नमस्ते, how are you?".into(),
                language: Some("hi-en".into()),
                confidence: None,
            }],
            duration_ms: Some(1250),
            model: Some("test-provider".into()),
        };
        let encoded = serde_json::to_string(&transcript).expect("serialize transcript");
        let decoded: Transcription =
            serde_json::from_str(&encoded).expect("deserialize transcript");
        assert_eq!(decoded.text, transcript.text);
        assert_eq!(decoded.segments.len(), 1);
        assert_eq!(decoded.segments[0].end_ms, 1250);
    }

    #[test]
    fn voice_settings_clamp_out_of_range_values() {
        let s = VoiceSettings {
            stability: 5.0,
            similarity_boost: -1.0,
            style: 2.0,
            use_speaker_boost: true,
            speed: 9.0,
            pitch_semitones: -12.0,
        }
        .clamped();
        assert_eq!(s.stability, 1.0);
        assert_eq!(s.similarity_boost, 0.0);
        assert_eq!(s.style, 1.0);
        assert_eq!(s.speed, 2.0);
        assert_eq!(s.pitch_semitones, -6.0);
    }
}

#[cfg(test)]
mod pcm_wav_validation_tests {
    use super::*;

    fn wav(sample_rate: u32, channels: u16, frames: u32) -> Vec<u8> {
        let align = channels * 2;
        let data_len = frames * align as u32;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&sample_rate.to_le_bytes());
        bytes.extend_from_slice(&(sample_rate * align as u32).to_le_bytes());
        bytes.extend_from_slice(&align.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        bytes.resize(44 + data_len as usize, 0);
        bytes
    }

    #[test]
    fn accepts_bounded_mono_pcm_wav() {
        let audio = wav(16_000, 1, 16_000);
        let meta = validate_pcm_wav(&audio, 1_000_000, 2_000).unwrap();
        assert_eq!(meta.sample_rate_hz, 16_000);
        assert_eq!(meta.channels, 1);
        assert_eq!(meta.duration_ms, 1_000);
    }

    #[test]
    fn rejects_oversized_upload_before_parsing() {
        let audio = wav(16_000, 1, 16_000);
        assert!(validate_pcm_wav(&audio, 100, 2_000).is_err());
    }

    #[test]
    fn rejects_truncated_riff() {
        let mut audio = wav(16_000, 1, 100);
        audio.truncate(20);
        assert!(validate_pcm_wav(&audio, 1_000_000, 2_000).is_err());
    }

    #[test]
    fn rejects_duration_over_limit() {
        let audio = wav(16_000, 1, 32_000);
        assert!(validate_pcm_wav(&audio, 1_000_000, 1_000).is_err());
    }

    #[test]
    fn rejects_non_pcm_encoding() {
        let mut audio = wav(16_000, 1, 100);
        audio[20..22].copy_from_slice(&3u16.to_le_bytes());
        assert!(validate_pcm_wav(&audio, 1_000_000, 2_000).is_err());
    }
}
