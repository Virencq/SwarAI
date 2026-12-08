//! Persistent model adapters used by the SwarAI runtime.
//!
//! Mithi Tiny is hosted in one isolated Python process. Model weights are
//! loaded once per API process and reused for sequential requests.

use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{Arc, Mutex},
};

use serde::{Deserialize, Serialize};
use thiserror::Error;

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
    #[error("failed to start the Mithi worker: {0}")]
    ProcessStart(#[from] std::io::Error),
    #[error("Mithi worker failed: {0}")]
    ProcessFailed(String),
    #[error("Mithi worker returned an invalid response")]
    InvalidResponse,
    #[error("Mithi runtime did not produce a WAV file")]
    MissingOutput,
}

#[derive(Debug, Serialize)]
struct WorkerRequest<'a> {
    text: &'a str,
    language: &'a str,
    voice: &'a str,
    output_path: String,
}

#[derive(Debug, Deserialize)]
struct WorkerResponse {
    ok: bool,
    #[serde(default)]
    error: String,
}

struct Worker {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Worker {
    fn start(python: &PathBuf, script: &PathBuf, model_dir: &PathBuf, threads: usize) -> Result<Self, ModelError> {
        if !script.is_file() {
            return Err(ModelError::NotConfigured);
        }
        let mut child = Command::new(python)
            .arg(script)
            .arg(model_dir)
            .arg(threads.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        let input = child.stdin.take().ok_or_else(|| ModelError::ProcessFailed("worker stdin unavailable".into()))?;
        let output = child.stdout.take().ok_or_else(|| ModelError::ProcessFailed("worker stdout unavailable".into()))?;
        Ok(Self { child, input, output: BufReader::new(output) })
    }

    fn synthesize(&mut self, request: &WorkerRequest<'_>) -> Result<(), ModelError> {
        if let Some(status) = self.child.try_wait()? {
            return Err(ModelError::ProcessFailed(format!("worker exited: {status}")));
        }
        let line = serde_json::to_vec(request).map_err(|e| ModelError::ProcessFailed(e.to_string()))?;
        self.input.write_all(&line)?;
        self.input.write_all(b"\n")?;
        self.input.flush()?;

        let mut response_line = String::new();
        self.output.read_line(&mut response_line)?;
        if response_line.is_empty() {
            return Err(ModelError::ProcessFailed("worker closed its response stream".into()));
        }
        let response: WorkerResponse =
            serde_json::from_str(&response_line).map_err(|_| ModelError::InvalidResponse)?;
        if !response.ok {
            return Err(ModelError::ProcessFailed(response.error));
        }
        Ok(())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Configuration for the local Mithi Tiny TTS model pack.
#[derive(Clone)]
pub struct MithiTiny {
    model_dir: PathBuf,
    python: PathBuf,
    worker_script: PathBuf,
    threads: usize,
    worker: Arc<Mutex<Option<Worker>>>,
}

impl MithiTiny {
    pub fn from_env() -> Option<Self> {
        let model_dir = PathBuf::from(std::env::var_os("SWARAI_MITHI_DIR")?);
        let python = std::env::var_os("SWARAI_PYTHON")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("python3"));
        let worker_script = std::env::var_os("SWARAI_WORKER_SCRIPT")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/opt/swarai/runtime/mithi_worker.py"));
        let threads = std::env::var("SWARAI_TTS_THREADS")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|value| (1..=4).contains(value))
            .unwrap_or(2);

        if !model_dir.join("run.py").is_file() || !worker_script.is_file() {
            return None;
        }
        Some(Self {
            model_dir,
            python,
            worker_script,
            threads,
            worker: Arc::new(Mutex::new(None)),
        })
    }

    pub fn new(
        model_dir: impl Into<PathBuf>,
        python: impl Into<PathBuf>,
        worker_script: impl Into<PathBuf>,
        threads: usize,
    ) -> Self {
        Self {
            model_dir: model_dir.into(),
            python: python.into(),
            worker_script: worker_script.into(),
            threads: threads.clamp(1, 4),
            worker: Arc::new(Mutex::new(None)),
        }
    }

    /// Synthesize one utterance and return a 24 kHz mono WAV byte stream.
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

        let (output_dir, output_path) = create_output_location()?;

        let request = WorkerRequest {
            text,
            language,
            voice,
            output_path: output_path.to_string_lossy().into_owned(),
        };

        let result = {
            let mut guard = self.worker.lock().map_err(|_| ModelError::ProcessFailed("worker lock poisoned".into()))?;
            if guard.is_none() {
                *guard = Some(Worker::start(&self.python, &self.worker_script, &self.model_dir, self.threads)?);
            }
            guard.as_mut().expect("worker initialized").synthesize(&request)
        };

        if let Err(error) = result {
            let _ = std::fs::remove_dir_all(&output_dir);
            // Drop a failed worker so the next request can start a clean one.
            if let Ok(mut guard) = self.worker.lock() {
                *guard = None;
            }
            return Err(error);
        }

        let audio = std::fs::read(&output_path);
        let _ = std::fs::remove_file(&output_path);
        let audio = audio.map_err(|_| ModelError::MissingOutput)?;        let audio = std::fs::read(&output_path);
        let _ = std::fs::remove_dir_all(&output_dir);
        let audio = audio.map_err(|_| ModelError::MissingOutput)?;

        if audio.len() < 44 || &audio[0..4] != b"RIFF" || &audio[8..12] != b"WAVE" {
            return Err(ModelError::MissingOutput);
        }
        Ok(audio)
    }
}

static NEXT_OUTPUT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Allocate a private per-request directory so the model cannot follow a
/// pre-created symlink in the shared system temporary directory.
fn create_output_location() -> Result<(PathBuf, PathBuf), ModelError> {
    for _ in 0..32 {
        let sequence = NEXT_OUTPUT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "swarai-tts-{}-{sequence}",
            std::process::id()
        ));
        match std::fs::create_dir(&directory) {
            Ok(()) => return Ok((directory.clone(), directory.join("output.wav"))),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(ModelError::ProcessStart(error)),
        }
    }
    Err(ModelError::ProcessFailed("could not allocate a private output directory".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_text_without_starting_worker() {
        let model = MithiTiny::new(".", "python3", "missing-worker.py", 2);
        assert!(matches!(model.synthesize_wav("  ", "hi", "charvi"), Err(ModelError::InvalidText)));
    }

    #[test]
    fn rejects_unsupported_language_without_starting_worker() {
        let model = MithiTiny::new(".", "python3", "missing-worker.py", 2);
        assert!(matches!(model.synthesize_wav("Namaste", "hinglish", "charvi"), Err(ModelError::InvalidLanguage(_))));
    }

    #[test]
    fn rejects_unknown_voice_without_starting_worker() {
        let model = MithiTiny::new(".", "python3", "missing-worker.py", 2);
        assert!(matches!(model.synthesize_wav("Namaste", "hi", "unknown"), Err(ModelError::InvalidVoice(_))));
    }
}
