//! Shared domain types and stable engine interfaces for SwarAI.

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
    pub languages: Vec<String>,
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

/// Synchronous text-to-speech boundary. CPU-bound implementations must be called
/// from a blocking executor and must enforce their own input/resource limits.
/// Voice identifiers are provider-neutral product IDs; adapters own the mapping
/// to upstream speaker assets.
pub trait SpeechSynthesizer: Send + Sync {
    /// Legacy provider-specific entry point retained for existing adapters.
    fn synthesize_wav(
        &self,
        text: &str,
        language: &str,
        voice: &str,
    ) -> Result<Vec<u8>, SwarError>;

    /// Whether this adapter can honor the four-voice product synthesis contract.
    /// Legacy adapters default to false until they explicitly implement it.
    fn supports_product_contract(&self) -> bool {
        false
    }

    /// Provider-neutral product entry point. Providers must override this only
    /// when they can honor the requested product voice, language and style.
    /// The default fails closed instead of silently substituting a speaker or
    /// ignoring prosody controls.
    fn synthesize_with_options(
        &self,
        _text: &str,
        _options: &SynthesisOptions,
    ) -> Result<Vec<u8>, SwarError> {
        Err(SwarError::UnsupportedCapability(
            "provider does not implement the product synthesis contract".into(),
        ))
    }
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
    validated_pcm_data(audio, max_bytes, max_duration_ms).map(|(metadata, _)| metadata)
}

/// Reject generated PCM with no varying sample frames. Ordinary silence in
/// microphone uploads is still valid input, and this makes no loudness or
/// intelligibility judgment about non-constant audio.
pub fn validate_generated_pcm_wav(
    audio: &[u8],
    max_bytes: usize,
    max_duration_ms: u64,
) -> Result<PcmWavMetadata, SwarError> {
    let (metadata, pcm) = validated_pcm_data(audio, max_bytes, max_duration_ms)?;
    let frame_bytes = usize::from(metadata.channels * (metadata.bits_per_sample / 8));
    let mut frames = pcm.chunks_exact(frame_bytes);
    let first = frames.next().ok_or_else(|| SwarError::InvalidRequest("generated WAV has no audio frames".into()))?;
    if !frames.any(|frame| frame != first) {
        return Err(SwarError::InvalidRequest("generated WAV contains only constant sample frames".into()));
    }
    Ok(metadata)
}

fn validated_pcm_data(
    audio: &[u8],
    max_bytes: usize,
    max_duration_ms: u64,
) -> Result<(PcmWavMetadata, &[u8]), SwarError> {
    if audio.len() > max_bytes {
        return Err(SwarError::InvalidRequest("audio upload exceeds byte limit".into()));
    }
    if audio.len() < 12 || &audio[0..4] != b"RIFF" || &audio[8..12] != b"WAVE" {
        return Err(SwarError::InvalidRequest("expected a RIFF/WAVE file".into()));
    }

    let riff_size = u32::from_le_bytes(audio[4..8].try_into().unwrap()) as usize;
    let riff_end = riff_size.checked_add(8)
        .ok_or_else(|| SwarError::InvalidRequest("invalid RIFF size".into()))?;
    if riff_end > audio.len() || riff_end < 12 {
        return Err(SwarError::InvalidRequest("truncated RIFF container".into()));
    }

    let mut offset = 12usize;
    let mut format: Option<(u16, u16, u32, u32, u16, u16)> = None;
    let mut data: Option<&[u8]> = None;
    while offset.checked_add(8).is_some_and(|end| end <= riff_end) {
        let chunk_id = &audio[offset..offset + 4];
        let chunk_len = u32::from_le_bytes(audio[offset + 4..offset + 8].try_into().unwrap()) as usize;
        let body_start = offset + 8;
        let body_end = body_start.checked_add(chunk_len)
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
        } else if chunk_id == b"data" {
            if data.replace(&audio[body_start..body_end]).is_some() {
                return Err(SwarError::InvalidRequest("multiple WAV data chunks are unsupported".into()));
            }
        }

        offset = body_end.checked_add(chunk_len % 2)
            .ok_or_else(|| SwarError::InvalidRequest("invalid WAV chunk padding".into()))?;
    }
    if offset != riff_end {
        return Err(SwarError::InvalidRequest("malformed trailing WAV chunk data".into()));
    }

    let (encoding, channels, sample_rate, byte_rate, block_align, bits) =
        format.ok_or_else(|| SwarError::InvalidRequest("WAV format chunk is missing".into()))?;
    let pcm = data.ok_or_else(|| SwarError::InvalidRequest("WAV audio data is missing".into()))?;
    let bytes = pcm.len();
    if encoding != 1 || !matches!(channels, 1 | 2) || !(8_000..=48_000).contains(&sample_rate) || bits != 16 {
        return Err(SwarError::InvalidRequest("only 16-bit PCM mono/stereo WAV at 8–48 kHz is supported".into()));
    }
    let expected_align = channels.checked_mul(bits / 8)
        .ok_or_else(|| SwarError::InvalidRequest("invalid WAV block alignment".into()))?;
    let expected_rate = sample_rate.checked_mul(expected_align as u32)
        .ok_or_else(|| SwarError::InvalidRequest("invalid WAV byte rate".into()))?;
    if block_align != expected_align || byte_rate != expected_rate || bytes % block_align as usize != 0 {
        return Err(SwarError::InvalidRequest("inconsistent WAV format metadata".into()));
    }
    let duration_ms = ((bytes as u128) * 1000 / byte_rate as u128) as u64;
    if duration_ms == 0 || duration_ms > max_duration_ms {
        return Err(SwarError::InvalidRequest("audio duration is empty or exceeds the duration limit".into()));
    }

    Ok((PcmWavMetadata {
        sample_rate_hz: sample_rate,
        channels,
        bits_per_sample: bits,
        data_bytes: bytes,
        duration_ms,
    }, pcm))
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
    fn generated_audio_rejects_constant_stereo_but_allows_quiet_varying_pcm() {
        let mut audio = wav(16_000, 2, 100);
        // Each channel has its own DC offset, but neither changes over time.
        for frame in audio[44..].chunks_exact_mut(4) {
            frame.copy_from_slice(&[1, 0, 2, 0]);
        }
        // The same PCM remains valid at the microphone/STT input boundary.
        assert!(validate_pcm_wav(&audio, 1_000_000, 2_000).is_ok());
        assert!(validate_generated_pcm_wav(&audio, 1_000_000, 2_000).is_err());
        *audio.last_mut().unwrap() = 1;
        assert!(validate_generated_pcm_wav(&audio, 1_000_000, 2_000).is_ok());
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

/// Deterministic transcript-language detection and mixed-script segmentation.
pub mod language;


/// Stable SwarAI product voice IDs. These are not upstream model speaker IDs;
/// each adapter must explicitly map them to a distinct, verified voice asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoiceId {
    M1MaleNatural,
    M2MaleProfessional,
    F1FemaleNatural,
    F2FemaleProfessional,
}

impl VoiceId {
    pub const ALL: [Self; 4] = [
        Self::M1MaleNatural,
        Self::M2MaleProfessional,
        Self::F1FemaleNatural,
        Self::F2FemaleProfessional,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::M1MaleNatural => "m1_male_natural",
            Self::M2MaleProfessional => "m2_male_professional",
            Self::F1FemaleNatural => "f1_female_natural",
            Self::F2FemaleProfessional => "f2_female_professional",
        }
    }

    /// Parse only the stable public product identifiers; upstream model speaker
    /// names are deliberately not accepted at this API boundary.
    pub fn parse(value: &str) -> Result<Self, SwarError> {
        match value {
            "m1_male_natural" => Ok(Self::M1MaleNatural),
            "m2_male_professional" => Ok(Self::M2MaleProfessional),
            "f1_female_natural" => Ok(Self::F1FemaleNatural),
            "f2_female_professional" => Ok(Self::F2FemaleProfessional),
            _ => Err(SwarError::InvalidRequest("unsupported product voice identifier".into())),
        }
    }
}

/// Shared style conditioning. These values do not imply separate emotion models.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VocalStyle {
    Neutral,
    Friendly,
    Happy,
    Empathetic,
    Confident,
    Serious,
}

/// Provider-neutral prosody controls. Adapters may reject controls they cannot
/// faithfully implement; they must not silently claim model-native emotion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeechStyle {
    pub style: VocalStyle,
    /// Style strength, 0–100.
    pub intensity: u8,
    /// Pitch shift in semitones, -12–12.
    pub pitch_semitones: i8,
    /// Relative speaking pace in percent, 50–200.
    pub pace_percent: u16,
    /// Additional pause after sentence boundaries, milliseconds, 0–2000.
    pub pause_ms: u16,
    /// Emphasis strength, 0–100.
    pub emphasis: u8,
}

impl Default for SpeechStyle {
    fn default() -> Self {
        Self {
            style: VocalStyle::Neutral,
            intensity: 50,
            pitch_semitones: 0,
            pace_percent: 100,
            pause_ms: 0,
            emphasis: 0,
        }
    }
}

impl SpeechStyle {
    pub fn validate(&self) -> Result<(), SwarError> {
        if !(-12..=12).contains(&self.pitch_semitones) {
            return Err(SwarError::InvalidRequest("pitch_semitones must be between -12 and 12".into()));
        }
        if !(50..=200).contains(&self.pace_percent) {
            return Err(SwarError::InvalidRequest("pace_percent must be between 50 and 200".into()));
        }
        if self.pause_ms > 2_000 {
            return Err(SwarError::InvalidRequest("pause_ms must not exceed 2000".into()));
        }
        if self.intensity > 100 {
            return Err(SwarError::InvalidRequest("intensity must be between 0 and 100".into()));
        }
        if self.emphasis > 100 {
            return Err(SwarError::InvalidRequest("emphasis must be between 0 and 100".into()));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SynthesisOptions {
    pub voice: VoiceId,
    pub language: LanguageMode,
    #[serde(default)]
    pub style: SpeechStyle,
}

impl SynthesisOptions {
    pub fn validate(&self) -> Result<(), SwarError> {
        self.style.validate()
    }
}

#[cfg(test)]
mod synthesis_product_contract_tests {
    use super::*;

    #[test]
    fn exposes_exactly_four_stable_product_voice_ids() {
        assert_eq!(VoiceId::ALL.len(), 4);
        let ids: Vec<_> = VoiceId::ALL.iter().map(|voice| voice.as_str()).collect();
        assert_eq!(ids, [
            "m1_male_natural",
            "m2_male_professional",
            "f1_female_natural",
            "f2_female_professional",
        ]);
    }

    #[test]
    fn parses_only_the_four_public_product_voice_ids() {
        for voice in VoiceId::ALL {
            assert_eq!(VoiceId::parse(voice.as_str()).unwrap(), voice);
        }
        assert!(VoiceId::parse("charvi").is_err());
        assert!(VoiceId::parse("satvik").is_err());
        assert!(VoiceId::parse("unknown").is_err());
    }

    #[test]
    fn voice_ids_and_shared_styles_have_stable_json_names() {
        assert_eq!(serde_json::to_string(&VoiceId::F1FemaleNatural).unwrap(), "\"f1_female_natural\"");
        assert_eq!(serde_json::to_string(&VocalStyle::Empathetic).unwrap(), "\"empathetic\"");
    }

    #[test]
    fn partial_style_json_uses_shared_defaults() {
        let style: SpeechStyle = serde_json::from_str(r#"{"style":"friendly","intensity":70}"#)
            .expect("partial style uses defaults");
        assert_eq!(style.style, VocalStyle::Friendly);
        assert_eq!(style.intensity, 70);
        assert_eq!(style.pace_percent, 100);
        assert_eq!(style.pitch_semitones, 0);
    }

    #[test]
    fn default_style_is_neutral_and_valid() {
        let style = SpeechStyle::default();
        assert_eq!(style.style, VocalStyle::Neutral);
        assert_eq!(style.pace_percent, 100);
        assert!(style.validate().is_ok());
    }

    #[test]
    fn rejects_out_of_range_pitch_pace_and_pause() {
        let mut style = SpeechStyle::default();
        style.pitch_semitones = 13;
        assert!(style.validate().is_err());
        style.pitch_semitones = 0;
        style.pace_percent = 201;
        assert!(style.validate().is_err());
        style.pace_percent = 100;
        style.pause_ms = 2001;
        assert!(style.validate().is_err());
        style.pause_ms = 0;
        style.intensity = 101;
        assert!(style.validate().is_err());
        style.intensity = 50;
        style.emphasis = 101;
        assert!(style.validate().is_err());
    }
}
