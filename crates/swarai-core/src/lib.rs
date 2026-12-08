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
