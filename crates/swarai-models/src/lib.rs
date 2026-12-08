//! Model adapters used by the SwarAI runtime.
//!
//! The first adapter runs Mithi Tiny as an isolated local process. This keeps
//! model-specific Python dependencies out of the Rust API process while the
//! public control plane remains Rust-native.

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

use thiserror::Error;

static OUTPUT_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Error)]
pub enum ModelError {
    #[error("Mithi Tiny is not configured; set SWARAI_MITHI_DIR")]
    NotConfigured,
    #[error("invalid language code: {0}")]
    InvalidLanguage(String),
    #[error("invalid voice: {0}")]
    InvalidVoice(String),
    #[error("text must contain between 1 and 4000 characters")]
    InvalidText,
    #[error("failed to start the Mithi runtime: {0}")]
    ProcessStart(#[from] std::io::Error),
    #[error("Mithi runtime failed: {0}")]
    ProcessFailed(String),
    #[error("Mithi runtime did not produce a WAV file")]
    MissingOutput,
}

/// Configuration for the local Mithi Tiny TTS model pack.
///
/// The model is not bundled with SwarAI. Install it separately and point this
/// adapter at the directory containing the run.py script and downloaded weights.
#[derive(Debug, Clone)]
pub struct MithiTiny {
    model_dir: PathBuf,
    python: PathBuf,
    threads: usize,
}

impl MithiTiny {
    pub fn from_env() -> Option<Self> {
        let model_dir = std::env::var_os("SWARAI_MITHI_DIR")?;
        let python = std::env::var_os("SWARAI_PYTHON")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("python3"));
        let threads = std::env::var("SWARAI_TTS_THREADS")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|value| (1..=4).contains(value))
            .unwrap_or(2);

        let model_dir = PathBuf::from(model_dir);
        if !model_dir.join("run.py").is_file() {
            return None;
        }

        Some(Self {
            model_dir,
            python,
            threads,
        })
    }

    pub fn new(model_dir: impl Into<PathBuf>, python: impl Into<PathBuf>, threads: usize) -> Self {
        Self {
            model_dir: model_dir.into(),
            python: python.into(),
            threads: threads.clamp(1, 4),
        }
    }

    /// Synthesize one utterance and return a 24 kHz mono WAV byte stream.
    ///
    /// The process is launched without a shell; user text is passed as a single
    /// argument and is never interpolated into a command string.
    pub fn synthesize_wav(
        &self,
        text: &str,
        language: &str,
        voice: &str,
    ) -> Result<Vec<u8>, ModelError> {
        if text.trim().is_empty() || text.chars().count() > 4000 {
            return Err(ModelError::InvalidText);
        }
        if !matches!(language, "hi" | "en") {
            return Err(ModelError::InvalidLanguage(language.to_owned()));
        }
        if !matches!(voice, "satvik" | "charvi") {
            return Err(ModelError::InvalidVoice(voice.to_owned()));
        }

        let script = self.model_dir.join("run.py");
        if !script.is_file() {
            return Err(ModelError::NotConfigured);
        }

        let sequence = OUTPUT_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let output = std::env::temp_dir().join(format!(
            "swarai-tts-{}-{sequence}.wav",
            std::process::id()
        ));

        let result = Command::new(&self.python)
            .current_dir(&self.model_dir)
            .arg(Path::new("run.py"))
            .arg("--device")
            .arg("cpu")
            .arg("--threads")
            .arg(self.threads.to_string())
            .arg("--lang")
            .arg(language)
            .arg("--voice")
            .arg(voice)
            .arg("--text")
            .arg(text)
            .arg("--out")
            .arg(&output)
            .output();

        let process = match result {
            Ok(process) => process,
            Err(error) => {
                let _ = std::fs::remove_file(&output);
                return Err(ModelError::ProcessStart(error));
            }
        };

        if !process.status.success() {
            let _ = std::fs::remove_file(&output);
            let stderr = String::from_utf8_lossy(&process.stderr);
            return Err(ModelError::ProcessFailed(stderr.chars().take(1200).collect()));
        }

        let audio = std::fs::read(&output);
        let _ = std::fs::remove_file(&output);
        let audio = audio.map_err(|_| ModelError::MissingOutput)?;
        if audio.len() < 44 || &audio[0..4] != b"RIFF" || &audio[8..12] != b"WAVE" {
            return Err(ModelError::MissingOutput);
        }

        Ok(audio)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_text() {
        let model = MithiTiny::new(".", "python3", 2);
        assert!(matches!(
            model.synthesize_wav("  ", "hi", "charvi"),
            Err(ModelError::InvalidText)
        ));
    }

    #[test]
    fn rejects_unsupported_language() {
        let model = MithiTiny::new(".", "python3", 2);
        assert!(matches!(
            model.synthesize_wav("Namaste", "hinglish", "charvi"),
            Err(ModelError::InvalidLanguage(_))
        ));
    }

    #[test]
    fn rejects_unknown_voice() {
        let model = MithiTiny::new(".", "python3", 2);
        assert!(matches!(
            model.synthesize_wav("Namaste", "hi", "unknown"),
            Err(ModelError::InvalidVoice(_))
        ));
    }
}
