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
