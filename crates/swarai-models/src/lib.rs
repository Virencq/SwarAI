//! Persistent model adapters used by the SwarAI runtime.
//!
//! Mithi Tiny is hosted in one isolated Python process. Model weights are
//! loaded once per worker and reused for sequential requests.

use std::{
    io::{BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{mpsc, Arc, Mutex},
    net::{SocketAddr, TcpStream},
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

use swarai_core::{LanguageMode, SpeechRecognizer, SpeechStyle, SpeechSynthesizer, SwarError, SynthesisOptions, VoiceId};

#[derive(Debug, Error)]
pub enum ModelError {
    #[error("Mithi Tiny is not configured; set SWARAI_MITHI_DIR")]
    NotConfigured,
    #[error("invalid TTS configuration: {0}")]
    InvalidConfiguration(String),
    #[error("invalid language code: {0}")]
    InvalidLanguage(String),
    #[error("invalid voice: {0}")]
    InvalidVoice(String),
    #[error("text must contain between 1 and 4000 characters")]
    InvalidText,
    #[error("failed to start the Mithi worker: {0}")]
    ProcessStart(#[from] std::io::Error),
    #[error("Mithi worker did not start: {0}")]
    WorkerStartup(#[source] Box<ModelError>),
    #[error("Mithi worker failed: {0}")]
    ProcessFailed(String),
    #[error("Mithi worker request timed out after {0} seconds")]
    Timeout(u64),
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
    #[serde(default)]
    ready: bool,
    #[serde(default)]
    ok: bool,
    #[serde(default)]
    error: String,
}

struct Worker {
    child: Child,
    input: ChildStdin,
    responses: mpsc::Receiver<Result<String, String>>,
    timeout: Duration,
    timeout_secs: u64,
}

impl Worker {
    fn start(
        python: &PathBuf,
        script: &PathBuf,
        model_dir: &PathBuf,
        threads: usize,
        timeout_secs: u64,
    ) -> Result<Self, ModelError> {
        if !script.is_file() || !model_dir.join("run.py").is_file() {
            return Err(ModelError::NotConfigured);
        }
        let mut child = Command::new(python)
            // The Rust JSONL protocol is UTF-8 even when the parent uses a legacy code page.
            .env("PYTHONIOENCODING", "utf-8")
            // WAV output paths travel through JSON too; use UTF-8 for file paths.
            .env("PYTHONUTF8", "1")
            .arg(script)
            .arg(model_dir)
            .arg(threads.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        let input = match child.stdin.take() {
            Some(input) => input,
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(ModelError::ProcessFailed("worker stdin unavailable".into()));
            }
        };
        let output = match child.stdout.take() {
            Some(output) => output,
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(ModelError::ProcessFailed("worker stdout unavailable".into()));
            }
        };
        let (sender, responses) = mpsc::channel();
        if let Err(error) = std::thread::Builder::new()
            .name("swarai-worker-reader".into())
            .spawn(move || read_worker_responses(output, sender))
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(ModelError::ProcessStart(error));
        }

        let mut worker = Self {
            child,
            input,
            responses,
            timeout: Duration::from_secs(timeout_secs),
            timeout_secs,
        };
        // Model loading can be slow on the factory CPU. Do not accept requests
        // until the worker confirms that the model is loaded and ready.
        // Treat every failed readiness handshake as a failed child lifecycle.
        // Child does not kill itself when dropped, so explicitly reap it on all
        // error paths (including malformed JSON and an early worker exit).
        let readiness = (|| {
            let handshake = match worker.responses.recv_timeout(worker.timeout) {
                Ok(Ok(line)) => line,
                Ok(Err(error)) => return Err(ModelError::ProcessFailed(error)),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    return Err(ModelError::Timeout(worker.timeout_secs));
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(ModelError::ProcessFailed("worker exited before readiness".into()));
                }
            };
            let response: WorkerResponse =
                serde_json::from_str(&handshake).map_err(|_| ModelError::InvalidResponse)?;
            if !response.ready {
                return Err(ModelError::ProcessFailed(
                    if response.error.is_empty() {
                        "worker did not report ready".into()
                    } else {
                        response.error
                    },
                ));
            }
            Ok(())
        })();

        if let Err(error) = readiness {
            let _ = worker.child.kill();
            let _ = worker.child.wait();
            return Err(error);
        }
        Ok(worker)
    }

    fn synthesize(&mut self, request: &WorkerRequest<'_>) -> Result<(), ModelError> {
        if let Some(status) = self.child.try_wait()? {
            return Err(ModelError::ProcessFailed(format!("worker exited: {status}")));
        }
        let line = serde_json::to_vec(request).map_err(|e| ModelError::ProcessFailed(e.to_string()))?;
        self.input.write_all(&line)?;
        self.input.write_all(b"\n")?;
        self.input.flush()?;

        let response_line = match self.responses.recv_timeout(self.timeout) {
            Ok(Ok(line)) => line,
            Ok(Err(error)) => return Err(ModelError::ProcessFailed(error)),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let _ = self.child.kill();
                let _ = self.child.wait();
                return Err(ModelError::Timeout(self.timeout_secs));
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(ModelError::ProcessFailed("worker response reader stopped".into()));
            }
        };
        let response: WorkerResponse =
            serde_json::from_str(&response_line).map_err(|_| ModelError::InvalidResponse)?;
        if !response.ok {
            return Err(ModelError::ProcessFailed(response.error));
        }
        Ok(())
    }
}

const MAX_WORKER_RESPONSE_BYTES: usize = 1_048_576;

/// Read one newline-delimited worker message without allowing an unbounded
/// stdout line to allocate arbitrary memory. The limit includes the newline.
fn read_bounded_worker_line<R: BufRead>(reader: &mut R) -> std::io::Result<Option<String>> {
    let mut bytes = Vec::new();
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if bytes.is_empty() {
                return Ok(None);
            }
            break;
        }

        let newline = available.iter().position(|byte| *byte == b'\n');
        let available_count = newline.map_or(available.len(), |index| index + 1);
        let remaining = MAX_WORKER_RESPONSE_BYTES.saturating_add(1).saturating_sub(bytes.len());
        let take = available_count.min(remaining);
        bytes.extend_from_slice(&available[..take]);
        reader.consume(take);

        if bytes.len() > MAX_WORKER_RESPONSE_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "worker response exceeded 1 MiB",
            ));
        }
        if newline.is_some() && take == available_count {
            break;
        }
    }

    String::from_utf8(bytes)
        .map(Some)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

fn read_worker_responses(output: ChildStdout, sender: mpsc::Sender<Result<String, String>>) {
    let mut reader = BufReader::new(output);
    loop {
        match read_bounded_worker_line(&mut reader) {
            Ok(Some(line)) => {
                if sender.send(Ok(line)).is_err() {
                    return;
                }
            }
            Ok(None) => {
                let _ = sender.send(Err("worker closed its response stream".into()));
                return;
            }
            Err(error) => {
                let _ = sender.send(Err(format!("worker response read failed: {error}")));
                return;
            }
        }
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
pub struct MithiTiny(MithiWorker);

#[derive(Clone)]
struct MithiWorker {
    model_dir: PathBuf,
    python: PathBuf,
    worker_script: PathBuf,
    threads: usize,
    timeout_secs: u64,
    worker: Arc<Mutex<Option<Worker>>>,
}

fn validate_mithi_paths(model_dir: &std::path::Path, worker_script: &std::path::Path) -> Result<(), ModelError> {
    if !model_dir.join("run.py").is_file() {
        return Err(ModelError::InvalidConfiguration(
            "SWARAI_MITHI_DIR does not contain run.py".into(),
        ));
    }
    if !worker_script.is_file() {
        return Err(ModelError::InvalidConfiguration(
            "SWARAI_WORKER_SCRIPT must name an existing worker script".into(),
        ));
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
struct ModelManifest {
    version: u32,
    files: Vec<ModelManifestFile>,
}

#[derive(Debug, Deserialize)]
struct ModelManifestFile {
    path: String,
    sha256: String,
}

/// Verify a bounded JSON manifest against files contained by the model directory.
/// Paths must be relative and may not escape the canonical model root, including
/// through symlinks. Hashing is streamed so large model files do not load in RAM.
fn verify_file_manifest(root_dir: &std::path::Path, manifest_path: &std::path::Path, setting_name: &str) -> Result<std::collections::BTreeSet<String>, ModelError> {
    const MAX_MANIFEST_BYTES: u64 = 1_048_576;
    const MAX_MANIFEST_FILES: usize = 4096;

    let root = std::fs::canonicalize(root_dir).map_err(|e| {
        ModelError::InvalidConfiguration(format!("cannot resolve integrity root: {e}"))
    })?;
    let metadata = std::fs::metadata(manifest_path).map_err(|e| {
        ModelError::InvalidConfiguration(format!("cannot read {setting_name}: {e}"))
    })?;
    if !metadata.is_file() || metadata.len() > MAX_MANIFEST_BYTES {
        return Err(ModelError::InvalidConfiguration(
            format!("{setting_name} must be a regular file no larger than 1 MiB"),
        ));
    }
    let bytes = std::fs::read(manifest_path).map_err(|e| {
        ModelError::InvalidConfiguration(format!("cannot read {setting_name}: {e}"))
    })?;
    let manifest: ModelManifest = serde_json::from_slice(&bytes).map_err(|e| {
        ModelError::InvalidConfiguration(format!("invalid JSON in {setting_name}: {e}"))
    })?;
    if manifest.version != 1 {
        return Err(ModelError::InvalidConfiguration(
            "model manifest version must be 1".into(),
        ));
    }
    if manifest.files.is_empty() || manifest.files.len() > MAX_MANIFEST_FILES {
        return Err(ModelError::InvalidConfiguration(
            "model manifest must contain between 1 and 4096 files".into(),
        ));
    }

    let mut seen = std::collections::BTreeSet::new();
    for entry in &manifest.files {
        let relative = std::path::Path::new(&entry.path);
        if relative.as_os_str().is_empty()
            || relative.is_absolute()
            || relative.components().any(|part| !matches!(part, std::path::Component::Normal(_)))
        {
            return Err(ModelError::InvalidConfiguration(format!(
                "manifest path is not a safe relative path: {}", entry.path
            )));
        }
        if !seen.insert(entry.path.clone()) {
            return Err(ModelError::InvalidConfiguration(format!(
                "duplicate model manifest path: {}", entry.path
            )));
        }
        if entry.sha256.len() != 64 || !entry.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(ModelError::InvalidConfiguration(format!(
                "invalid SHA-256 value for manifest path: {}", entry.path
            )));
        }

        let candidate = root.join(relative);
        let resolved = std::fs::canonicalize(&candidate).map_err(|e| {
            ModelError::InvalidConfiguration(format!(
                "manifest file is missing or unreadable ({}): {e}", entry.path
            ))
        })?;
        if !resolved.starts_with(&root) || !resolved.is_file() {
            return Err(ModelError::InvalidConfiguration(format!(
                "manifest path escapes model directory or is not a file: {}", entry.path
            )));
        }

        let mut file = std::fs::File::open(&resolved).map_err(|e| {
            ModelError::InvalidConfiguration(format!("cannot open model file {}: {e}", entry.path))
        })?;
        let mut hasher = Sha256::new();
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let count = file.read(&mut buffer).map_err(|e| {
                ModelError::InvalidConfiguration(format!("cannot hash model file {}: {e}", entry.path))
            })?;
            if count == 0 { break; }
            hasher.update(&buffer[..count]);
        }
        let actual = format!("{:x}", hasher.finalize());
        if !actual.eq_ignore_ascii_case(&entry.sha256) {
            return Err(ModelError::InvalidConfiguration(format!(
                "SHA-256 mismatch for model file: {}", entry.path
            )));
        }
    }
    Ok(seen)
}

fn require_manifest_entry(
    verified: &std::collections::BTreeSet<String>,
    integrity_root: &std::path::Path,
    name: &str,
    artifact: &std::path::Path,
) -> Result<(), ModelError> {
    let root = std::fs::canonicalize(integrity_root).map_err(|e| {
        ModelError::InvalidConfiguration(format!("cannot resolve integrity root: {e}"))
    })?;
    let resolved = std::fs::canonicalize(artifact).map_err(|e| {
        ModelError::InvalidConfiguration(format!("cannot resolve Whisper {name} path: {e}"))
    })?;
    let relative = resolved.strip_prefix(&root).map_err(|_| {
        ModelError::InvalidConfiguration(format!(
            "Whisper {name} must be inside SWARAI_WHISPER_INTEGRITY_ROOT when manifest verification is enabled"
        ))
    })?;
    let relative = relative.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/");
    if !verified.contains(&relative) {
        return Err(ModelError::InvalidConfiguration(format!(
            "Whisper {name} is not covered by SWARAI_WHISPER_MANIFEST: {relative}"
        )));
    }
    Ok(())
}

fn parse_bounded_value(raw: &str, default: u64, minimum: u64, maximum: u64) -> Result<u64, &'static str> {
    if raw.is_empty() { return Ok(default); }
    let value = raw.parse::<u64>().map_err(|_| "must be an integer")?;
    if !(minimum..=maximum).contains(&value) { return Err("is outside the allowed range"); }
    Ok(value)
}

fn parse_bounded_env(name: &str, default: u64, minimum: u64, maximum: u64) -> Result<u64, ModelError> {
    let Some(raw) = std::env::var_os(name) else { return Ok(default); };
    let raw = raw.to_str().ok_or_else(|| ModelError::InvalidConfiguration(format!("{name} must be valid UTF-8")))?;
    parse_bounded_value(raw, default, minimum, maximum)
        .map_err(|reason| ModelError::InvalidConfiguration(format!("{name} {reason}")))
}

impl MithiTiny {
    /// Absence disables TTS; partial or invalid explicit configuration is an error.
    pub fn from_env_checked() -> Result<Option<Self>, ModelError> {
        let Some(model_dir) = std::env::var_os("SWARAI_MITHI_DIR").map(PathBuf::from) else {
            return Ok(None);
        };
        if model_dir.as_os_str().is_empty() || !model_dir.is_dir() {
            return Err(ModelError::InvalidConfiguration(
                "SWARAI_MITHI_DIR must name an existing model directory".into(),
            ));
        }

        let python = std::env::var_os("SWARAI_PYTHON")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("python3"));
        let worker_script = std::env::var_os("SWARAI_WORKER_SCRIPT")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/opt/swarai/runtime/mithi_worker.py"));
        validate_mithi_paths(&model_dir, &worker_script)?;
        if let Some(manifest_path) = std::env::var_os("SWARAI_MODEL_MANIFEST") {
            verify_file_manifest(&model_dir, &PathBuf::from(manifest_path), "SWARAI_MODEL_MANIFEST")?;
        }

        let threads = parse_bounded_env("SWARAI_TTS_THREADS", 2, 1, 4)? as usize;
        let timeout_secs = parse_bounded_env("SWARAI_TTS_TIMEOUT_SECS", 120, 5, 600)?;

        Ok(Some(Self(MithiWorker {
            model_dir,
            python,
            worker_script,
            threads,
            timeout_secs,
            worker: Arc::new(Mutex::new(None)),
        })))
    }

    /// Backwards-compatible optional loader; application code should use the checked loader.
    pub fn from_env() -> Option<Self> {
        Self::from_env_checked().ok().flatten()
    }

    pub fn new(
        model_dir: impl Into<PathBuf>,
        python: impl Into<PathBuf>,
        worker_script: impl Into<PathBuf>,
        threads: usize,
    ) -> Self {
        Self(MithiWorker::new(model_dir.into(), python.into(), worker_script.into(), threads, 120))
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

        self.0.synthesize(text, language, voice)
    }
}

impl MithiWorker {
    fn new(model_dir: PathBuf, python: PathBuf, worker_script: PathBuf, threads: usize, timeout_secs: u64) -> Self {
        Self {
            model_dir, python, worker_script, threads: threads.clamp(1, 4), timeout_secs,
            worker: Arc::new(Mutex::new(None)),
        }
    }

    fn synthesize(&self, text: &str, language: &str, voice: &str) -> Result<Vec<u8>, ModelError> {
        self.synthesize_validating(text, language, voice, validate_tts_wav)
    }

    fn synthesize_validating(
        &self,
        text: &str,
        language: &str,
        voice: &str,
        validate_output: fn(&[u8]) -> Result<(), ModelError>,
    ) -> Result<Vec<u8>, ModelError> {
        let (output_dir, output_path) = create_output_location()?;
        let request = WorkerRequest {
            text,
            language,
            voice,
            output_path: output_path.to_string_lossy().into_owned(),
        };

        let result = (|| {
            let mut guard = self.worker.lock().map_err(|_| ModelError::ProcessFailed("worker lock poisoned".into()))?;
            let attempt = (|| {
                // An idle worker may have stopped between requests. Replace
                // it before sending this request, never replay after writing.
                if let Some(worker) = guard.as_mut() {
                    let exited = worker.child.try_wait().map_err(|error| {
                        ModelError::ProcessFailed(format!("cannot check TTS worker status: {error}"))
                    })?.is_some();
                    // The reader can see EOF before the OS reports exit.
                    // There must be no queued response while we own the idle lock.
                    if exited || !matches!(worker.responses.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                        *guard = None;
                    }
                }
                if guard.is_none() {
                    *guard = Some(Worker::start(
                        &self.python,
                        &self.worker_script,
                        &self.model_dir,
                        self.threads,
                        self.timeout_secs,
                    ).map_err(|error| ModelError::WorkerStartup(Box::new(error)))?);
                }
                guard.as_mut().expect("worker initialized").synthesize(&request)?;

                let mut audio = Vec::new();
                std::fs::File::open(&output_path)
                    .and_then(|file| file.take(25 * 1024 * 1024 + 1).read_to_end(&mut audio))
                    .map_err(|_| ModelError::MissingOutput)?;
                validate_output(&audio)?;
                Ok(audio)
            })();
            // Retire a failed worker before releasing the lock. Otherwise a
            // waiting caller can reuse the failed child, or have its replacement
            // killed by an earlier request's cleanup.
            if attempt.is_err() {
                *guard = None;
            }
            attempt
        })();

        let _ = std::fs::remove_dir_all(&output_dir);
        result
    }
}

impl SpeechSynthesizer for MithiTiny {
    fn synthesize_wav(
        &self,
        text: &str,
        language: &str,
        voice: &str,
    ) -> Result<Vec<u8>, SwarError> {
        MithiTiny::synthesize_wav(self, text, language, voice).map_err(|error| {
            match &error {
                ModelError::InvalidText
                | ModelError::InvalidLanguage(_)
                | ModelError::InvalidVoice(_) => SwarError::InvalidRequest(error.to_string()),
                _ => SwarError::Inference(error.to_string()),
            }
        })
    }
}

/// A strictly opt-in test adapter. It intentionally does not implement the
/// production SpeechSynthesizer contract and cannot be installed as one.
#[derive(Clone)]
pub struct FlashPreview(MithiWorker);

pub const FLASH_PREVIEW_MAX_CHARS: usize = 300;

impl FlashPreview {
    pub fn from_env_checked() -> Result<Option<Self>, ModelError> {
        let Some(model_dir) = std::env::var_os("SWARAI_FLASH_PREVIEW_DIR").map(PathBuf::from) else {
            return Ok(None);
        };
        let worker = PathBuf::from("runtime/mithi_flash_worker.py");
        if !model_dir.join("run.py").is_file() || !worker.is_file() {
            return Err(ModelError::InvalidConfiguration(
                "SWARAI_FLASH_PREVIEW_DIR must contain the pinned run.py; launch SwarAI from the repository root".into(),
            ));
        }
        let python = std::env::var_os("SWARAI_PYTHON")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("python3"));
        let threads = parse_bounded_env("SWARAI_TTS_THREADS", 2, 1, 4)? as usize;
        let timeout = parse_bounded_env("SWARAI_TTS_TIMEOUT_SECS", 120, 5, 600)?;
        Ok(Some(Self(MithiWorker::new(model_dir, python, worker, threads, timeout))))
    }

    pub fn synthesize(&self, text: &str, options: &SynthesisOptions) -> Result<Vec<u8>, SwarError> {
        let (language, voice) = flash_preview_inputs(text, options)?;
        self.0.synthesize_validating(text, language, voice, validate_flash_wav).map_err(|error| {
            eprintln!("Flash preview: {error}");
            if matches!(error, ModelError::WorkerStartup(_)) {
                SwarError::ModelUnavailable("Flash preview could not start".into())
            } else {
                SwarError::Inference("Flash preview worker failed".into())
            }
        })
    }
}

/// Do not send unsupported letters into Flash's pronunciation engine.
/// Limit Latin letters to the ASCII spellings exercised by the preview; keep
/// Devanagari letters and marks. Numbers and punctuation follow the existing path.
pub fn flash_preview_letters_supported(text: &str) -> bool {
    text.chars().all(|c| {
        !c.is_alphabetic() || c.is_ascii_alphabetic() || ('\u{0900}'..='\u{097F}').contains(&c)
    })
}

/// Flash treats a bare decimal point in ".5 mm" as punctuation, losing the
/// fractional scale. Refuse it at the start of a numeric token; don't rewrite.
pub fn flash_preview_has_leading_decimal(text: &str) -> bool {
    let mut previous = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '.' && previous.is_none_or(|p: char| {
            p.is_whitespace() || "([{\"'‘“:+-−±₹$×=".contains(p)
        }) && chars.peek().is_some_and(|next| matches!(*next, '0'..='9' | '\u{0966}'..='\u{096F}')) {
            return true;
        }
        previous = Some(c);
    }
    false
}

/// In Flash's negative-number path, "mm" can be pronounced as only /m/.
pub fn flash_preview_has_negative_mm(text: &str) -> bool {
    fn digit(c: char) -> bool {
        matches!(c, '0'..='9' | '\u{0966}'..='\u{096F}')
    }
    let mut previous = None;
    for (at, c) in text.char_indices() {
        let starts_token = previous.is_none_or(|p: char| {
            p.is_whitespace() || "([{\"'‘“:=×".contains(p)
        });
        previous = Some(c);
        if !starts_token || !matches!(c, '-' | '−') {
            continue;
        }
        let mut tail = &text[at + c.len_utf8()..];
        let digits = tail.find(|v| !digit(v)).unwrap_or(tail.len());
        if digits == 0 {
            continue;
        }
        tail = &tail[digits..];
        if let Some(fraction) = tail.strip_prefix('.') {
            let end = fraction.find(|v| !digit(v)).unwrap_or(fraction.len());
            if end == 0 {
                continue;
            }
            tail = &fraction[end..];
        }
        if tail.trim_start().strip_prefix("mm").is_some_and(|after| {
            after.chars().next().is_none_or(|v| v.is_whitespace() || ".,!?;:)]}।॥\"'’”".contains(v))
        }) {
            return true;
        }
    }
    false
}

/// The pinned frontend can lose the unit or separator in a compact numeric
/// dimension pair. Let the author state the unit and axis order.
pub fn flash_preview_has_abbreviated_mm_pair(text: &str) -> bool {
    fn digit(c: char) -> bool {
        matches!(c, '0'..='9' | '\u{0966}'..='\u{096F}')
    }
    fn decimal(value: &str) -> bool {
        let mut parts = value.split('.');
        let digits = |part: &str| !part.is_empty() && part.chars().all(digit);
        parts.next().is_some_and(digits) && parts.next().is_none_or(digits) && parts.next().is_none()
    }
    for (index, separator) in text.match_indices(['×', 'x', '*']) {
        let left = text[..index].trim_end();
        let prefix = left.trim_end_matches(|c| digit(c) || c == '.');
        if !decimal(&left[prefix.len()..]) || !prefix.chars().next_back().is_none_or(|c| {
            c.is_whitespace() || "([{\"'‘“:=".contains(c)
        }) {
            continue;
        }
        let right = text[index + separator.len()..].trim_start();
        let unit = right.trim_start_matches(|c| digit(c) || c == '.');
        if !decimal(&right[..right.len() - unit.len()]) {
            continue;
        }
        let unit = unit.trim_start();
        if unit.get(..2).is_some_and(|word| word.eq_ignore_ascii_case("mm"))
            && unit[2..].chars().next().is_none_or(|c| c.is_whitespace() || ".,!?;:)]}।॥\"'’”".contains(c))
        {
            return true;
        }
    }
    false
}

/// Flash can pronounce "₹1.5L" as "one point five rupees L", and "₹75K"
/// loses "thousand" on the Hindi frontend. Require an explicit amount.
pub fn flash_preview_has_ambiguous_rupee_suffix(text: &str, language: LanguageMode) -> bool {
    let digit = |c| matches!(c, '0'..='9' | '\u{0966}'..='\u{096F}');
    text.split('₹').skip(1).any(|part| {
        let raw = part.trim_start();
        if !raw.chars().next().is_some_and(digit) {
            return false;
        }
        let end = raw.find(|c| !digit(c) && c != '.' && c != ',').unwrap_or(raw.len());
        let mut suffix = raw[end..].trim_start().chars();
        let has_ambiguous_suffix = match suffix.next() {
            Some('L' | 'l') => true,
            Some('K' | 'k') => matches!(language, LanguageMode::HindiIn | LanguageMode::HinglishIn),
            _ => false,
        };
        has_ambiguous_suffix && suffix.next().is_none_or(|c| {
            c.is_whitespace() || ".,!?;:)]}।॥\"'’”".contains(c)
        })
    })
}

/// Some invoices use non-breaking or thin spaces to group rupee digits.
/// These symbols do not group the amount in the Flash frontend.
pub fn flash_preview_has_spaced_rupee_grouping(text: &str) -> bool {
    let digit = |c| matches!(c, '0'..='9' | '\u{0966}'..='\u{096f}');
    text.split('₹').skip(1).any(|part| {
        let raw = part.trim_start();
        let raw = raw.strip_prefix(['+', '-', '−']).unwrap_or(raw).trim_start();
        if !raw.chars().next().is_some_and(digit) {
            return false;
        }
        let end = raw.find(|c| !digit(c) && c != ',').unwrap_or(raw.len());
        raw[..end].chars().next_back().is_some_and(digit)
            && raw[end..].chars().next().is_some_and(|c| matches!(c, '\u{00a0}' | '\u{2009}' | '\u{202f}'))
            && (2..=3).contains(&raw[end..].chars().skip(1).take_while(|&c| digit(c)).count())
    })
}

/// Refuse malformed contiguous comma groups after a rupee sign. The pinned
/// frontend falls back to individual digits and can drop the currency word.
pub fn flash_preview_has_invalid_rupee_grouping(text: &str) -> bool {
    let digit = |c| matches!(c, '0'..='9' | '\u{0966}'..='\u{096F}');
    text.split('₹').skip(1).any(|part| {
        let unsigned = part.trim_start();
        let raw = unsigned.strip_prefix(['+', '-', '−']).unwrap_or(unsigned).trim_start();
        if !raw.chars().next().is_some_and(digit) {
            return false;
        }
        let end = raw.find(|c| !digit(c) && c != ',').unwrap_or(raw.len());
        let whole = &raw[..end];
        // A single final comma can be sentence punctuation, not part of the value.
        let whole = whole.strip_suffix(',').unwrap_or(whole);
        let mut groups = whole.split(',').map(|group| group.chars().count());
        let first = groups.next().unwrap_or(0);
        let Some(last) = groups.next_back() else { return false; };
        if last != 3 {
            return true;
        }
        let middle: Vec<_> = groups.collect();
        let western = (1..=3).contains(&first) && middle.iter().all(|&group| group == 3);
        let indian = (1..=2).contains(&first) && middle.iter().all(|&group| group == 2);
        !western && !indian
    })
}

/// A second decimal point followed by digits in one rupee token splits
/// the value into an amount and another spoken number. A trailing period
/// remains valid sentence punctuation.
pub fn flash_preview_has_split_rupee_decimal(text: &str) -> bool {
    let digit = |c| matches!(c, '0'..='9' | '\u{0966}'..='\u{096F}');
    text.split('₹').skip(1).any(|part| {
        let raw = part.trim_start();
        let raw = raw.strip_prefix(['+', '-', '−']).unwrap_or(raw).trim_start();
        if !raw.chars().next().is_some_and(digit) {
            return false;
        }
        let fractional = raw.trim_start_matches(|c| digit(c) || c == ',');
        let Some(fractional) = fractional.strip_prefix('.') else { return false; };
        if !fractional.chars().next().is_some_and(digit) {
            return false;
        }
        fractional
            .trim_start_matches(digit)
            .strip_prefix('.')
            .and_then(|rest| rest.chars().next())
            .is_some_and(digit)
    })
}

/// The pinned normalizer reads a standalone 24:00 as individual digits.
/// Ask the author for the intended day boundary; do not rewrite the date.
pub fn flash_preview_has_midnight_fallback(text: &str) -> bool {
    fn digit(c: char) -> bool {
        matches!(c, '0'..='9' | '\u{0966}'..='\u{096F}')
    }
    let mut previous = None;
    for (offset, c) in text.char_indices() {
        let starts_token = previous.is_none_or(|p: char| p.is_whitespace() || "([{\"'‘“".contains(p));
        previous = Some(c);
        if !starts_token || !matches!(c, '2' | '२') {
            continue;
        }
        let mut tail = text[offset + c.len_utf8()..].chars();
        if !matches!(tail.next(), Some('4' | '४')) || tail.next() != Some(':')
            || !matches!(tail.next(), Some('0' | '०')) || !matches!(tail.next(), Some('0' | '०'))
        {
            continue;
        }
        if tail.next().is_none_or(|next| {
            if next == '.' {
                tail.next().is_none_or(|after_dot| !digit(after_dot))
            } else {
                next.is_whitespace() || ",!?;)]}।॥\"'’”".contains(next)
            }
        }) {
            return true;
        }
    }
    false
}

/// Flash can drop a compact ASCII hyphen between short positive integers.
/// Do not interpret dates, longer references, or embedded product codes.
pub fn flash_preview_has_ambiguous_quantity_range(text: &str, mode: LanguageMode) -> bool {
    if !matches!(mode, LanguageMode::EnglishIn | LanguageMode::HinglishIn) {
        return false;
    }
    fn short_positive(value: &str) -> bool {
        (1..=3).contains(&value.len())
            && value.as_bytes()[0] != b'0'
            && value.bytes().all(|digit| digit.is_ascii_digit())
    }
    text.split(|c: char| c.is_whitespace() || ",!?;()[]{}।॥\"'‘’“”".contains(c))
        .filter_map(|token| token.trim_end_matches('.').split_once('-'))
        .any(|(left, right)| short_positive(left) && short_positive(right))
}

/// Catch impossible standalone dates before Flash falls back to reading digits.
/// Dates embedded in identifiers, URL paths or free-form month names are not parsed.
pub fn flash_preview_has_invalid_numeric_date(text: &str) -> bool {
    fn field(value: &str, min: usize, max: usize) -> Option<u32> {
        let count = value.chars().count();
        if !(min..=max).contains(&count) {
            return None;
        }
        value.chars().try_fold(0, |number, digit| match digit {
            '0'..='9' => Some(number * 10 + digit as u32 - '0' as u32),
            '०'..='९' => Some(number * 10 + digit as u32 - '०' as u32),
            _ => None,
        })
    }

    fn parse(token: &str) -> Option<(u32, u32, u32)> {
        let separator = if token.contains('/') { '/' } else { '-' };
        let mut fields = token.split(separator);
        let (first, second, third) = (fields.next()?, fields.next()?, fields.next()?);
        if fields.next().is_some() {
            return None;
        }
        let month = field(second, 1, 2)?;
        if separator == '/' {
            // The pinned Flash frontend expands two-digit years before
            // checking the calendar; mirror that here without rewriting text.
            let year = field(third, 4, 4).or_else(|| {
                field(third, 2, 2).map(|year| if year <= 50 { 2000 + year } else { 1900 + year })
            })?;
            Some((field(first, 1, 2)?, month, year))
        } else {
            Some((field(third, 1, 2)?, month, field(first, 4, 4)?))
        }
    }

    text.split(|c: char| c.is_whitespace() || ",!?;()[]{}।॥\"'‘’“”".contains(c))
        .filter_map(|token| parse(token.trim_end_matches('.')))
        .any(|(day, month, year)| {
            let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
            let last = match month {
                2 if leap => 29,
                2 => 28,
                4 | 6 | 9 | 11 => 30,
                1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
                _ => 0,
            };
            year == 0 || day == 0 || day > last
        })
}

/// Catch a small set of Roman-Hindi negatives that Flash routes through
/// English, even when the rest of the script contains Devanagari.
pub fn flash_preview_has_roman_prohibition(text: &str) -> bool {
    const BREAKS: &str = "\r\n.,!?;:()[]{}।॥\"'‘’“”";
    const GAPS: [char; 5] = [' ', '\t', '\u{00A0}', '\u{2009}', '\u{202F}'];
    text.split(|c| BREAKS.contains(c)).any(|span| {
        let mut previous: &str = "";
        span.split(GAPS).filter(|token| !token.is_empty()).any(|token| {
            let command = previous.eq_ignore_ascii_case("mat")
                && ["kijiye", "keejiye", "kariye", "karo", "karna", "bhejna"]
                    .iter().any(|verb| token.eq_ignore_ascii_case(verb));
            let negative = ["nahi", "nahin"].iter().any(|word| previous.eq_ignore_ascii_case(word))
                && ["hai", "hain", "bhejna", "karna"]
                    .iter().any(|word| token.eq_ignore_ascii_case(word));
            let trailing_prohibition = ["bhejna", "karna"]
                .iter().any(|verb| previous.eq_ignore_ascii_case(verb))
                && token.eq_ignore_ascii_case("mat");
            previous = token;
            command || negative || trailing_prohibition
        })
    })
}

fn flash_preview_inputs(text: &str, options: &SynthesisOptions) -> Result<(&'static str, &'static str), SwarError> {
    if text.trim().is_empty() || text.chars().count() > FLASH_PREVIEW_MAX_CHARS {
        return Err(SwarError::InvalidRequest("Flash preview takes 1–300 characters".into()));
    }
    if options.style != SpeechStyle::default() {
        return Err(SwarError::UnsupportedCapability("Flash preview accepts neutral defaults only".into()));
    }
    if !flash_preview_letters_supported(text) {
        return Err(SwarError::InvalidRequest("Unsupported letters in the Flash preview".into()));
    }
    if flash_preview_has_roman_prohibition(text) {
        return Err(SwarError::InvalidRequest("Write the Hindi instruction in Devanagari or translate it into English".into()));
    }
    if flash_preview_has_leading_decimal(text) {
        return Err(SwarError::InvalidRequest("Use a zero before a fractional decimal point".into()));
    }
    if flash_preview_has_negative_mm(text) {
        return Err(SwarError::InvalidRequest("Spell out negative millimeter measurements for Flash".into()));
    }
    if flash_preview_has_abbreviated_mm_pair(text) {
        return Err(SwarError::InvalidRequest("Spell out the millimeter unit for both dimensions".into()));
    }
    if flash_preview_has_ambiguous_quantity_range(text, options.language) {
        return Err(SwarError::InvalidRequest("Spell out the range or say dash if this is a reference code".into()));
    }
    if flash_preview_has_ambiguous_rupee_suffix(text, options.language) {
        return Err(SwarError::InvalidRequest("Write the full rupee amount instead of shorthand".into()));
    }
    if flash_preview_has_spaced_rupee_grouping(text) {
        return Err(SwarError::InvalidRequest("Use comma grouping instead of space grouping for rupee amounts".into()));
    }
    if flash_preview_has_invalid_rupee_grouping(text) {
        return Err(SwarError::InvalidRequest("Check the comma grouping of the rupee amount".into()));
    }
    if flash_preview_has_split_rupee_decimal(text) {
        return Err(SwarError::InvalidRequest("Confirm the rupee amount and use one decimal point".into()));
    }
    if flash_preview_has_midnight_fallback(text) {
        return Err(SwarError::InvalidRequest("Spell out midnight and which day ends".into()));
    }
    // U+0958..U+095F are consonants with a precomposed nukta. A name
    // such as ख़ाँ should route like its canonically equivalent ख़ाँ.
    let has_devanagari = text.chars().any(|c| {
        matches!(c, '\u{0904}'..='\u{0939}' | '\u{0958}'..='\u{095F}')
    });
    let has_latin = text.chars().any(|c| c.is_ascii_alphabetic());
    let language = match options.language {
        LanguageMode::HindiIn if has_devanagari => "hi",
        LanguageMode::EnglishIn if has_latin && !has_devanagari => "en",
        LanguageMode::HinglishIn if has_devanagari && has_latin => "hi",
        _ => return Err(SwarError::InvalidRequest(
            "Choose an explicit language. Use Devanagari for Hindi and mixed Devanagari/Latin for Hinglish.".into(),
        )),
    };
    let voice = match options.voice {
        VoiceId::F1FemaleNatural => "ahana",
        VoiceId::F2FemaleProfessional => "vaidehi",
        VoiceId::M1MaleNatural => "anirban",
        VoiceId::M2MaleProfessional => "nakul",
    };
    Ok((language, voice))
}

#[cfg(test)]
mod flash_preview_tests {
    use super::*;

    #[test]
    fn keeps_four_candidates_distinct_and_maps_explicit_languages() {
        for (voice, preset) in VoiceId::ALL.into_iter().zip(["anirban", "nakul", "ahana", "vaidehi"]) {
            for (language, text, expected) in [
                (LanguageMode::HindiIn, "नमस्ते", "hi"),
                (LanguageMode::EnglishIn, "Your order is ready.", "en"),
                (LanguageMode::HinglishIn, "Please पहले check करें।", "hi"),
            ] {
                let opts = SynthesisOptions { voice, language, style: SpeechStyle::default() };
                assert_eq!(flash_preview_inputs(text, &opts).unwrap(), (expected, preset));
            }
        }
    }

    #[test]
    fn accepts_precomposed_devanagari_letters_without_accepting_digits_as_script() {
        let mut opts = SynthesisOptions {
            voice: VoiceId::F1FemaleNatural,
            language: LanguageMode::HinglishIn,
            style: SpeechStyle::default(),
        };
        for text in ["Please call ख़ाँ before dispatch.", "Please call ख़ाँ before dispatch."] {
            assert_eq!(flash_preview_inputs(text, &opts).unwrap(), ("hi", "ahana"));
        }
        assert!(flash_preview_inputs("Call: १२३", &opts).is_err());
        opts.language = LanguageMode::EnglishIn;
        assert!(flash_preview_inputs("Please call ख़ाँ before dispatch.", &opts).is_err());
        opts.language = LanguageMode::HindiIn;
        assert_eq!(flash_preview_inputs("ख़ाँ", &opts).unwrap(), ("hi", "ahana"));
    }

    #[test]
    fn refuses_unverified_letters_even_when_the_requested_script_is_present() {
        let mut opts = SynthesisOptions {
            voice: VoiceId::F1FemaleNatural,
            language: LanguageMode::HinglishIn,
            style: SpeechStyle::default(),
        };
        assert!(flash_preview_inputs("Please dispatch نہ करें।", &opts).is_err());
        assert!(flash_preview_inputs("Please dispatch मत करें।", &opts).is_ok());
        opts.language = LanguageMode::EnglishIn;
        assert!(flash_preview_inputs("Please ship code АB017.", &opts).is_err());
        assert!(flash_preview_inputs("Please call José today.", &opts).is_err());
        assert!(flash_preview_inputs("Please ship code AB017 for ₹१८७५०.", &opts).is_ok());
    }

    #[test]
    fn distinguishes_bare_fractional_dots_from_other_periods() {
        for text in [".5 mm", "Keep .5 mm clearance.", "Gap .५ mm रखें।", "Offset −.5 mm.", "Price ₹.50."] {
            assert!(flash_preview_has_leading_decimal(text), "{text}");
        }
        for text in ["0.5 mm", "माप ०.५ mm रखें।", "Version v1.2.3.", "Quote ₹1,40,000.", "Do not omit punctuation."] {
            assert!(!flash_preview_has_leading_decimal(text), "{text}");
        }
    }

    #[test]
    fn detects_abbreviated_negative_millimeters_only() {
        for text in ["-5 mm", "Offset (−०.५ mm) रखें।", "Set to -5mm.", "Offset:−5.5 mm।"] {
            assert!(flash_preview_has_negative_mm(text), "{text}");
        }
        for text in ["Use 5-7 mm.", "Stock B-5 mm series.", "Use +5 mm.",
                     "Use ±5 mm.", "Use -5 m.", "Serial -5 mm2.", "Use -5. mm.",
                     "Use minus five millimeters.", "Offset माइनस पाँच millimeter रखें।"] {
            assert!(!flash_preview_has_negative_mm(text), "{text}");
        }
    }

    #[test]
    fn flags_compact_ascii_quantity_ranges_only_in_affected_modes() {
        for text in ["Order 15-50 pads.", "Use (5-7) millimeters.", "15-50 pads का order दीजिए।"] {
            assert!(flash_preview_has_ambiguous_quantity_range(text, LanguageMode::EnglishIn), "{text}");
            assert!(flash_preview_has_ambiguous_quantity_range(text, LanguageMode::HinglishIn), "{text}");
            assert!(!flash_preview_has_ambiguous_quantity_range(text, LanguageMode::HindiIn), "{text}");
        }
        for text in ["Order 15 to 50 pads.", "Order 15–50 pads.", "2028-02-29.", "Code P15-50.",
                     "Code 015-50.", "Code 555-0106.", "Code 15-50-7.", "Code 15-50B.",
                     "15.5-50 pads.", "15-50.5 pads.", "https://example.test/15-50"] {
            assert!(!flash_preview_has_ambiguous_quantity_range(text, LanguageMode::EnglishIn), "{text}");
        }
    }

    #[test]
    fn detects_impossible_standalone_numeric_dates_without_rewriting() {
        for text in ["Delivery is on 31/02/2027.", "Delivery २९/०२/२०२७ को है।",
                     "Use (2100-02-29).", "Use 00/01/2027", "Use 2027-13-12",
                     "Use 1/1/0000.", "Use 31/4/2027", "Dispatch on 31/02/27.", "Dispatch २९/०२/२७ को होगा।"] {
            assert!(flash_preview_has_invalid_numeric_date(text), "{text}");
        }
        for text in ["Delivery is on 12/01/2027.", "Delivery २९/०२/२०२८ को है।",
                     "Use 2000-2-29.", "Use 1/1/2027.", "Use 12 January 2027.",
                     "Ratio 12/01.", "Part ABC-2027-02-29", "Use 2027-02-29B",
                     "https://example.test/31/02/2027", "Use 2027-02-29.5", "Dispatch on 06/07/27.",
                     "Use 29/02/00.", "Use SKU-31/02/27.", "Use https://example.test/31/02/27"] {
            assert!(!flash_preview_has_invalid_numeric_date(text), "{text}");
        }
    }

    #[test]
    fn detects_abbreviated_mm_in_compact_dimension_pairs_only() {
        for text in ["Gasket का size 1.5 × 2.5 mm है।", "Slot (१.५ x २.५ mm) है।",
                     "Size=1.5×2.5mm.", "Gasket measures 10 x 12 MM.",
                     "Gasket size is 1.5*2.5 mm.", "Gasket का size (१.५ * २.५ MM) है।"] {
            assert!(flash_preview_has_abbreviated_mm_pair(text), "{text}");
        }
        for text in ["Gasket 2.5 mm.", "Use 5-7 mm.", "A1.5x2.5mm.", "Keep 1.5 x 2.5 mm2.",
                     "Use 1.5 × 2.5 millimeters.", "Gasket की लंबाई 1.5 मिलीमीटर है।", "Use 1.5 × 2.5 cm.",
                     "Enter 1.5..2 × 2.5 mm.", "Reference 1.5 X 2.5 mm.", "Code A1.5*2.5mm.", "Use 1.5 * 2.5 mm2."] {
            assert!(!flash_preview_has_abbreviated_mm_pair(text), "{text}");
        }
    }

    #[test]
    fn flags_only_ambiguous_rupee_suffixes_in_the_affected_modes() {
        for text in ["The quote is ₹1.5L.", "Quotation ₹ १.५ l है।", "Price (₹15 L) today."] {
            assert!(flash_preview_has_ambiguous_rupee_suffix(text, LanguageMode::EnglishIn), "{text}");
            assert!(flash_preview_has_ambiguous_rupee_suffix(text, LanguageMode::HinglishIn), "{text}");
        }
        for text in ["Quotation ₹75K है।", "कुल ₹ ७५ k है।"] {
            assert!(flash_preview_has_ambiguous_rupee_suffix(text, LanguageMode::HinglishIn), "{text}");
            assert!(flash_preview_has_ambiguous_rupee_suffix(text, LanguageMode::HindiIn), "{text}");
            assert!(!flash_preview_has_ambiguous_rupee_suffix(text, LanguageMode::EnglishIn), "{text}");
        }
        for text in ["Quote ₹1.5 lakh.", "Quote ₹5Cr.", "Quote ₹1,50,000.", "Liquid capacity is 1.5 L.",
                     "Reference ₹123 KL.", "Quote ₹1.5 लाख।", "This is SKU-5L."] {
            assert!(!flash_preview_has_ambiguous_rupee_suffix(text, LanguageMode::HinglishIn), "{text}");
        }
    }

    #[test]
    fn detects_typographic_spaces_between_rupee_groups_only() {
        for text in ["Total ₹12\u{202f}500.", "Paid ₹12\u{00a0}500 today.", "Gap ₹7\u{2009}500.",
                     "कुल ₹\u{00a0}१\u{202f}२५\u{202f}००० है।", "Refund ₹ −12\u{202f}500.75."] {
            assert!(flash_preview_has_spaced_rupee_grouping(text), "{text}");
        }
        for text in ["Total ₹12,500.", "Total ₹12500.", "Total ₹\u{00a0}12500.", "Total 12\u{202f}500.",
                     "₹500\u{202f}per carton.", "₹500\u{202f}2 cartons.", "Price ₹500,\u{00a0}20 cartons.",
                     "Price ₹12.50\u{202f}20 cartons."] {
            assert!(!flash_preview_has_spaced_rupee_grouping(text), "{text}");
        }
    }

    #[test]
    fn detects_roman_prohibitions_without_blocking_floor_mats() {
        let options = SynthesisOptions {
            voice: VoiceId::F1FemaleNatural,
            language: LanguageMode::EnglishIn,
            style: SpeechStyle::default(),
        };
        for text in [
            "Main power on mat kijiye.",
            "Please (MAT\tKARO) before packing.",
            "Switch on mat\u{202F}karna.",
            "mat keejiye",
            "mat kariye",
            "Cash on delivery available nahi hai.",
            "Items NAHIN hain.",
            "Parcel nahi bhejna.",
            "Parcel NAHIN\u{202F}BHEJNA.",
            "Parcel MAT BHEJNA.",
            "Parcel bhejna\u{202F}mat.",
            "Please dispatch nahi karna.",
            "Please dispatch NAHIN\u{202F}KARNA.",
            "Please dispatch KARNA MAT.",
        ] {
            assert!(flash_preview_has_roman_prohibition(text), "{text}");
            assert!(flash_preview_inputs(text, &options).is_err(), "{text}");
        }
        for text in [
            "Keep the mat on the floor before packing.",
            "Part MAT-KARO-17.", "SKU MAT KARO-17.", "Part MAT_KARO.",
            "Replace the mat. Karo can collect it.",
            "Address the mat\nKaro department.",
            "Do not turn on the main power before packing.",
            "Check brand Nahi for delivery.",
            "Reference NAHI-HAI-19.",
            "Reference NAHIN-BHEJNA-19.",
            "Nahi. Bhejna is a label.",
            "Send the floor mat with the parcel.",
            "Part MAT-BHEJNA-19.",
            "Part BHEJNA MAT-19.",
            "Bhejna. Mat is a sample name.",
            "Nahi. Hai will collect it.",
            "Nahi. Karna will collect it.",
            "Karna. Mat is a sample name.",
            "Part NAHI-KARNA-21.",
            "Part KARNA MAT-21.",
        ] {
            assert!(!flash_preview_has_roman_prohibition(text), "{text}");
            assert!(flash_preview_inputs(text, &options).is_ok(), "{text}");
        }
        let mixed = SynthesisOptions { language: LanguageMode::HinglishIn, ..options };
        assert!(flash_preview_inputs("Packing से पहले main power on mat kijiye।", &mixed).is_err());
        assert!(flash_preview_inputs("Packing से पहले main power on मत कीजिए।", &mixed).is_ok());
        assert!(flash_preview_inputs("इस order में available nahin hai।", &mixed).is_err());
        assert!(flash_preview_inputs("इस order में available नहीं है।", &mixed).is_ok());
        assert!(flash_preview_inputs("अभी parcel nahin bhejna।", &mixed).is_err());
        assert!(flash_preview_inputs("अभी parcel नहीं भेजना।", &mixed).is_ok());
        for text in ["अभी parcel mat bhejna।", "अभी parcel bhejna mat।"] {
            assert!(flash_preview_inputs(text, &mixed).is_err());
        }
        for text in ["अभी parcel मत भेजना।", "अभी parcel भेजना मत।", "अभी parcel भेजना।"] {
            assert!(flash_preview_inputs(text, &mixed).is_ok());
        }
    }

    #[test]
    fn rejects_a_second_decimal_only_inside_a_rupee_amount() {
        for text in ["₹250.05.50", "Total ₹१,२५०.०५.५० है।", "Credit ₹ − 250.05.50."] {
            assert!(flash_preview_has_split_rupee_decimal(text), "{text}");
        }
        for text in [
            "₹250.05.", "₹२५०.५०।", "₹250.05. Next item: 50 caps.",
            "₹1,250.05", "Code 250.05.50", "₹250.05…50 boxes",
        ] {
            assert!(!flash_preview_has_split_rupee_decimal(text), "{text}");
        }
    }

    #[test]
    fn rejects_only_invalid_grouped_rupee_tokens() {
        for text in ["Quote ₹12,50.", "Quotation ₹1,50,00 है।", "कुल ₹ १२,५०।",
                     "Adjustment ₹−1,50.", "Total ₹1,,250.", "Total ₹123,45,678."] {
            assert!(flash_preview_has_invalid_rupee_grouping(text), "{text}");
        }
        for text in ["Quote ₹1,250.", "Quote ₹1,50,000.", "Refund ₹-1,234.50.",
                     "कुल ₹ १,५०,०००।", "Quote ₹1,500,000.", "Quote ₹150000.",
                     "Quote ₹1,250, ready today.", "Quote ₹1250, ready today.", "Quote ₹5, total ₹10.",
                     "Dimensions are 12,50 here.", "Quote USD 12,50."] {
            assert!(!flash_preview_has_invalid_rupee_grouping(text), "{text}");
        }
    }

    #[test]
    fn flags_only_a_standalone_24_hour_midnight_token() {
        for text in ["24:00", "Pickup Friday at 24:00.", "Pickup शुक्रवार (२४:००) है।",
                     "पिकअप २4:0० बजे है।", "At “24:00,” tomorrow starts."] {
            assert!(flash_preview_has_midnight_fallback(text), "{text}");
        }
        for text in ["Pickup at 00:00.", "Pickup at 12:00 PM.", "Alarm at 23:59.",
                     "Code R24:00B.", "Frame 06:24:00.", "Timestamp 24:00:15.",
                     "Measurement 24:00.5.", "Pickup at midnight, at the end of Friday."] {
            assert!(!flash_preview_has_midnight_fallback(text), "{text}");
        }
    }

    #[test]
    fn fails_closed_on_auto_roman_oversized_and_prosody_requests() {
        let mut opts = SynthesisOptions {
            voice: VoiceId::F1FemaleNatural, language: LanguageMode::Auto, style: SpeechStyle::default(),
        };
        assert!(flash_preview_inputs("Hello", &opts).is_err());
        opts.language = LanguageMode::HinglishIn;
        assert!(flash_preview_inputs("Kal dispatch kar dijiye", &opts).is_err());
        assert!(flash_preview_inputs(&"Please पहले ".repeat(40), &opts).is_err());
        opts.style.pace_percent = 108;
        assert!(matches!(flash_preview_inputs("Please पहले।", &opts), Err(SwarError::UnsupportedCapability(_))));
    }
}

static NEXT_OUTPUT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Allocate a dedicated per-request directory rather than a predictable shared file.
fn create_output_location() -> Result<(PathBuf, PathBuf), ModelError> {
    for _ in 0..32 {
        let sequence = NEXT_OUTPUT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!("swarai-tts-{}-{sequence}", std::process::id()));
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&directory) {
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

    fn manifest_test_dir() -> PathBuf {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("swarai-manifest-test-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        path
    }


    #[test]
    fn flash_reports_missing_python_as_model_unavailable() {
        let root = manifest_test_dir();
        let worker_script = root.join("fixture_worker.py");
        std::fs::write(root.join("run.py"), "# fixture").unwrap();
        std::fs::write(&worker_script, "# fixture").unwrap();
        let preview = FlashPreview(MithiWorker::new(
            root.clone(), root.join("missing-python"), worker_script, 1, 5,
        ));
        let options = SynthesisOptions {
            voice: VoiceId::F1FemaleNatural,
            language: LanguageMode::EnglishIn,
            style: SpeechStyle::default(),
        };
        assert!(matches!(preview.synthesize("Test", &options), Err(SwarError::ModelUnavailable(_))));
        assert!(preview.0.worker.lock().unwrap().is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn flash_retires_worker_with_wrong_pcm_format() {
        let python = std::env::var_os("SWARAI_TEST_PYTHON")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(if cfg!(windows) { "python" } else { "python3" }));
        if !Command::new(&python).arg("--version").output().is_ok_and(|out| out.status.success()) {
            eprintln!("Skipping the subprocess test; set SWARAI_TEST_PYTHON to Python 3");
            return;
        }
        let root = manifest_test_dir();
        std::fs::write(root.join("run.py"), "# fixture\n").unwrap();
        let script = root.join("fixture_worker.py");
        std::fs::write(&script, r#"
import json
from pathlib import Path
import sys
import wave

marker = Path(sys.argv[1]) / "started"
first = not marker.exists()
marker.touch()
print('{"ready":true}', flush=True)
for line in sys.stdin:
    request = json.loads(line)
    with wave.open(request["output_path"], "wb") as audio:
        audio.setparams((2 if first else 1, 2, 16000 if first else 24000, 0, "NONE", "not compressed"))
        audio.writeframes(b"\x01\x00\x02\x00\x03\x00\x04\x00" * 120)
    print('{"ok":true}', flush=True)
"#).unwrap();
        let preview = FlashPreview(MithiWorker::new(root.clone(), python, script, 1, 5));
        let options = SynthesisOptions {
            voice: VoiceId::F1FemaleNatural,
            language: LanguageMode::EnglishIn,
            style: SpeechStyle::default(),
        };
        assert!(matches!(preview.synthesize("Preview", &options), Err(SwarError::Inference(_))));
        assert!(preview.0.worker.lock().unwrap().is_none());
        let audio = preview.synthesize("Fresh preview", &options).unwrap();
        let metadata = swarai_core::validate_pcm_wav(&audio, 1_000_000, 1000).unwrap();
        assert_eq!((metadata.sample_rate_hz, metadata.channels), (24000, 1));
        drop(preview);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn retires_a_worker_that_reports_success_but_returns_silent_audio() {
        let python = std::env::var_os("SWARAI_TEST_PYTHON")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(if cfg!(windows) { "python" } else { "python3" }));
        if !Command::new(&python).arg("--version").output().is_ok_and(|out| out.status.success()) {
            eprintln!("Skipping the subprocess test; set SWARAI_TEST_PYTHON to Python 3");
            return;
        }
        let root = manifest_test_dir();
        std::fs::write(root.join("run.py"), "# fixture\n").unwrap();
        let script = root.join("fixture_worker.py");
        std::fs::write(&script, r#"
import json
from pathlib import Path
import sys
import wave

marker = Path(sys.argv[1]) / "started"
is_first = not marker.exists()
with marker.open("a", encoding="utf-8") as seen:
    seen.write("start\n")
print('{"ready":true}', flush=True)
for line in sys.stdin:
    request = json.loads(line)
    with wave.open(request["output_path"], "wb") as audio:
        audio.setparams((1, 2, 24000, 0, "NONE", "not compressed"))
        audio.writeframes((b"\x00\x00\x00\x00" if is_first else b"\x01\x00\x02\x00") * 120)
    print('{"ok":true}', flush=True)
"#).unwrap();
        let engine = MithiWorker::new(root.clone(), python, script, 1, 5);
        assert!(matches!(engine.synthesize("Test", "en", "ahana"), Err(ModelError::MissingOutput)));
        assert!(engine.worker.lock().unwrap().is_none());

        let first = engine.synthesize("Test again", "en", "ahana").unwrap();
        let second = engine.synthesize("Reuse the healthy worker", "en", "ahana").unwrap();
        assert_eq!(first, second);
        assert_eq!(std::fs::read_to_string(root.join("started")).unwrap().lines().count(), 2);
        drop(engine);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn writes_audio_in_a_unicode_directory_from_the_worker() {
        let python = std::env::var_os("SWARAI_TEST_PYTHON")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(if cfg!(windows) { "python" } else { "python3" }));
        if !Command::new(&python).arg("--version").output().is_ok_and(|out| out.status.success()) {
            eprintln!("Skipping the subprocess test; set SWARAI_TEST_PYTHON to Python 3");
            return;
        }
        let root = manifest_test_dir();
        let dest = root.join("आवाज़ परीक्षण");
        std::fs::create_dir(&dest).unwrap();
        let output = dest.join("test.wav");
        std::fs::write(root.join("run.py"), "# fixture").unwrap();
        let script = root.join("worker.py");
        std::fs::write(&script, r#"
import json
from pathlib import Path
import sys
import wave
assert sys.flags.utf8_mode, "worker must enable UTF-8 independently of its parent"
print('{"ready":true}', flush=True)
for line in sys.stdin:
    data = json.loads(line)
    assert data["text"] == "\u0928\u092e\u0938\u094d\u0924\u0947"
    with wave.open(str(Path(data["output_path"])), "wb") as audio:
        audio.setparams((1, 2, 24000, 0, "NONE", "not compressed"))
        audio.writeframes(b"\x01\x00" * 240)
    print('{"ok":true}', flush=True)
"#).unwrap();
        let mut worker = Worker::start(&python, &script, &root, 1, 5).unwrap();
        worker.synthesize(&WorkerRequest {
            text: "नमस्ते", language: "hi", voice: "ahana",
            output_path: output.to_str().unwrap().to_owned(),
        }).unwrap();
        assert!(std::fs::read(output).unwrap().starts_with(b"RIFF"));
        drop(worker);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn verifies_manifest_hash_for_model_file() {
        let root = manifest_test_dir();
        let model_dir = root.join("model");
        std::fs::create_dir(&model_dir).unwrap();
        std::fs::write(model_dir.join("weights.bin"), b"model-data").unwrap();
        let digest = format!("{:x}", Sha256::digest(b"model-data"));
        let manifest = root.join("manifest.json");
        std::fs::write(
            &manifest,
            format!(r#"{{"version":1,"files":[{{"path":"weights.bin","sha256":"{digest}"}}]}}"#),
        ).unwrap();

        assert!(verify_file_manifest(&model_dir, &manifest, "test manifest").unwrap().contains("weights.bin"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_manifest_hash_mismatch() {
        let root = manifest_test_dir();
        let model_dir = root.join("model");
        std::fs::create_dir(&model_dir).unwrap();
        std::fs::write(model_dir.join("weights.bin"), b"model-data").unwrap();
        let manifest = root.join("manifest.json");
        std::fs::write(
            &manifest,
            r#"{"version":1,"files":[{"path":"weights.bin","sha256":"0000000000000000000000000000000000000000000000000000000000000000"}]}"#,
        ).unwrap();

        assert!(verify_file_manifest(&model_dir, &manifest, "test manifest").is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn requires_each_whisper_artifact_to_be_in_manifest() {
        let root = manifest_test_dir();
        let bin = root.join("bin");
        let models = root.join("models");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&models).unwrap();
        let executable = bin.join("whisper-server");
        let model = models.join("ggml-tiny.bin");
        std::fs::write(&executable, b"binary").unwrap();
        std::fs::write(&model, b"weights").unwrap();
        let verified = ["bin/whisper-server".to_string()].into_iter().collect();

        assert!(require_manifest_entry(&verified, &root, "executable", &executable).is_ok());
        assert!(require_manifest_entry(&verified, &root, "model", &model).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_manifest_path_traversal() {
        let root = manifest_test_dir();
        let model_dir = root.join("model");
        std::fs::create_dir(&model_dir).unwrap();
        let manifest = root.join("manifest.json");
        std::fs::write(
            &manifest,
            r#"{"version":1,"files":[{"path":"../outside.bin","sha256":"0000000000000000000000000000000000000000000000000000000000000000"}]}"#,
        ).unwrap();

        assert!(verify_file_manifest(&model_dir, &manifest, "test manifest").is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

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


/// Validate generated TTS output structurally before returning it to an API caller.
/// Keep the same bounded PCM contract used at the STT ingress boundary.
fn validate_tts_wav(audio: &[u8]) -> Result<(), ModelError> {
    generated_wav_metadata(audio, 10 * 60 * 1000).map(|_| ())
}

fn validate_flash_wav(audio: &[u8]) -> Result<(), ModelError> {
    // The pinned Flash worker emits 24 kHz mono PCM with at most 120 seconds.
    // Do not expose a changed runner format as a successful preview.
    let wav = generated_wav_metadata(audio, 120_000)?;
    if wav.sample_rate_hz != 24_000 || wav.channels != 1 || wav.data_bytes > 24_000 * 2 * 120 {
        return Err(ModelError::MissingOutput);
    }
    Ok(())
}

fn generated_wav_metadata(
    audio: &[u8],
    max_duration_ms: u64,
) -> Result<swarai_core::PcmWavMetadata, ModelError> {
    // Studio downloads one complete RIFF container. Do not pass through
    // bytes that are outside it even if the PCM inside is valid.
    let declared_size = audio.get(4..8).ok_or(ModelError::MissingOutput)?;
    let riff_len = u64::from(u32::from_le_bytes(declared_size.try_into().unwrap())) + 8;
    if riff_len != audio.len() as u64 {
        return Err(ModelError::MissingOutput);
    }
    swarai_core::validate_generated_pcm_wav(audio, 25 * 1024 * 1024, max_duration_ms)
        .map_err(|_| ModelError::MissingOutput)
}

#[cfg(test)]
mod tts_output_validation_tests {
    use super::*;

    fn pcm_wav() -> Vec<u8> {
        let sample_rate = 24_000u32;
        let channels = 1u16;
        let frames = 24_000u32;
        let data_len = frames * 2;
        let mut bytes = Vec::with_capacity(44 + data_len as usize);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&sample_rate.to_le_bytes());
        bytes.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        bytes.resize(44 + data_len as usize, 0);
        bytes[46] = 1;
        bytes
    }

    #[test]
    fn generated_wav_rejects_bytes_after_the_riff_container() {
        let mut audio = pcm_wav();
        // The declared PCM is well formed, but these bytes cannot be part of it.
        audio.extend_from_slice(b"unexpected tail");
        assert!(matches!(validate_tts_wav(&audio), Err(ModelError::MissingOutput)));
    }

    #[test]
    fn accepts_well_formed_generated_pcm_wav() {
        assert!(validate_tts_wav(&pcm_wav()).is_ok());
    }

    #[test]
    fn rejects_truncated_or_non_wav_worker_output() {
        assert!(matches!(validate_tts_wav(b"RIFF"), Err(ModelError::MissingOutput)));
        assert!(matches!(validate_tts_wav(b"not audio"), Err(ModelError::MissingOutput)));
    }
}



/// Parse whisper.cpp `verbose_json` output into SwarAI's provider-neutral result.
/// The caller must request verbose_json; plain json only guarantees full text.
/// Maximum HTTP response body accepted from the local Whisper server.
pub const MAX_WHISPER_RESPONSE_BYTES: usize = 1_048_576;

/// Parse a bounded response body before JSON deserialization. HTTP adapters
/// should collect at most MAX_WHISPER_RESPONSE_BYTES + 1 bytes and pass the
/// result here; this function independently rejects oversized buffers.
pub fn parse_whisper_verbose_json_bytes(
    body: &[u8],
) -> Result<swarai_core::Transcription, ModelError> {
    if body.len() > MAX_WHISPER_RESPONSE_BYTES {
        return Err(ModelError::InvalidResponse);
    }
    let body = std::str::from_utf8(body).map_err(|_| ModelError::InvalidResponse)?;
    parse_whisper_verbose_json(body)
}

pub fn parse_whisper_verbose_json(
    body: &str,
) -> Result<swarai_core::Transcription, ModelError> {
    if body.len() > MAX_WHISPER_RESPONSE_BYTES {
        return Err(ModelError::InvalidResponse);
    }
    #[derive(Deserialize)]
    struct WhisperResponse {
        text: String,
        #[serde(default)]
        language: Option<String>,
        #[serde(default)]
        duration: Option<f64>,
        #[serde(default)]
        segments: Vec<WhisperSegment>,
    }

    #[derive(Deserialize)]
    struct WhisperSegment {
        start: f64,
        end: f64,
        text: String,
    }

    let parsed: WhisperResponse =
        serde_json::from_str(body).map_err(|_| ModelError::InvalidResponse)?;
    // Bound provider output even if a compromised or incompatible local
    // inference process returns unexpectedly large JSON values.
    const MAX_TRANSCRIPT_BYTES: usize = 1_000_000;
    const MAX_SEGMENTS: usize = 20_000;
    const MAX_DURATION_SECONDS: f64 = 24.0 * 60.0 * 60.0;
    let duration = parsed.duration.unwrap_or(0.0);
    if parsed.text.len() > MAX_TRANSCRIPT_BYTES
        || parsed.language.as_ref().is_some_and(|language| language.len() > 32)
        || !duration.is_finite()
        || duration < 0.0
        || duration > MAX_DURATION_SECONDS
        || parsed.segments.len() > MAX_SEGMENTS
        || parsed.segments.iter().any(|s| {
            !s.start.is_finite()
                || !s.end.is_finite()
                || s.start < 0.0
                || s.end < s.start
                || s.end > MAX_DURATION_SECONDS
                || (duration > 0.0 && s.end > duration + 0.05)
                || s.text.len() > 32_000
        })
    {
        return Err(ModelError::InvalidResponse);
    }

    let duration_ms = parsed.duration.map(|seconds| (seconds * 1000.0).round() as u64);
    let segments = parsed.segments.into_iter().map(|segment| {
        swarai_core::TranscriptSegment {
            start_ms: (segment.start * 1000.0).round() as u64,
            end_ms: (segment.end * 1000.0).round() as u64,
            text: segment.text,
            // Whisper reports a language code, not a regional accent. Do not
            // mislabel generic English as Indian English or infer Hinglish.
            language: parsed.language.clone(),
            confidence: None,
        }
    }).collect();

    Ok(swarai_core::Transcription {
        text: parsed.text,
        language: parsed.language,
        segments,
        duration_ms,
        model: Some("whisper.cpp".into()),
    })
}


#[cfg(test)]
mod whisper_response_tests {
    use super::*;

    #[test]
    fn parses_verbose_json_without_inventing_regional_language() {
        let json = r#"{
            "text":" नमस्ते hello",
            "language":"hi",
            "duration":1.5,
            "segments":[
                {"start":0.0,"end":1.25,"text":" नमस्ते hello"}
            ]
        }"#;
        let result = parse_whisper_verbose_json(json).expect("valid verbose response");
        assert_eq!(result.text, " नमस्ते hello");
        assert_eq!(result.language.as_deref(), Some("hi"));
        assert_eq!(result.segments[0].start_ms, 0);
        assert_eq!(result.segments[0].end_ms, 1250);
        assert_eq!(result.segments[0].confidence, None);
    }

    #[test]
    fn rejects_non_finite_or_reversed_timestamps() {
        let json = r#"{"text":"bad","segments":[{"start":2.0,"end":1.0,"text":"bad"}]}"#;
        assert!(matches!(parse_whisper_verbose_json(json), Err(ModelError::InvalidResponse)));
    }

    #[test]
    fn rejects_provider_output_with_excessive_duration_or_segment_count() {
        let too_long = r#"{"text":"bad","duration":90000,"segments":[]}"#;
        assert!(matches!(parse_whisper_verbose_json(too_long), Err(ModelError::InvalidResponse)));

        let past_duration = r#"{"text":"bad","duration":1.0,"segments":[{"start":0.0,"end":2.0,"text":"bad"}]}"#;
        assert!(matches!(parse_whisper_verbose_json(past_duration), Err(ModelError::InvalidResponse)));
    }

    #[test]
    fn rejects_malformed_provider_json() {
        assert!(matches!(parse_whisper_verbose_json("{"), Err(ModelError::InvalidResponse)));
    }
}


/// Configuration for a locally installed whisper.cpp HTTP server.
///
/// The adapter owns the child process; the server is deliberately bound to
/// IPv4 loopback only because its inference endpoint has no SwarAI auth layer.
#[derive(Debug, Clone)]
pub struct WhisperServerConfig {
    executable: PathBuf,
    model: PathBuf,
    port: u16,
    threads: usize,
}

impl WhisperServerConfig {
    pub fn new(
        executable: impl Into<PathBuf>,
        model: impl Into<PathBuf>,
        port: u16,
        threads: usize,
    ) -> Result<Self, ModelError> {
        let executable = executable.into();
        let model = model.into();
        if !executable.is_file() || !model.is_file() || port == 0 {
            return Err(ModelError::NotConfigured);
        }
        Ok(Self {
            executable,
            model,
            port,
            threads: threads.clamp(1, 4),
        })
    }

    /// Load explicit local paths and optionally verify the executable and weights
    /// against a manifest rooted at SWARAI_WHISPER_INTEGRITY_ROOT.
    pub fn from_env_checked() -> Result<Option<Self>, ModelError> {
        let executable = std::env::var_os("SWARAI_WHISPER_SERVER_BIN").map(PathBuf::from);
        let model = std::env::var_os("SWARAI_WHISPER_MODEL").map(PathBuf::from);
        if executable.is_none() && model.is_none() {
            if std::env::var_os("SWARAI_WHISPER_MANIFEST").is_some() {
                return Err(ModelError::InvalidConfiguration(
                    "SWARAI_WHISPER_MANIFEST requires Whisper STT to be configured".into(),
                ));
            }
            return Ok(None);
        }
        let executable = executable.ok_or_else(|| ModelError::InvalidConfiguration(
            "SWARAI_WHISPER_SERVER_BIN is required when Whisper STT is enabled".into()
        ))?;
        let model = model.ok_or_else(|| ModelError::InvalidConfiguration(
            "SWARAI_WHISPER_MODEL is required when Whisper STT is enabled".into()
        ))?;
        let port = parse_bounded_env("SWARAI_WHISPER_PORT", 18080, 1, u16::MAX as u64)? as u16;
        let threads = parse_bounded_env("SWARAI_WHISPER_THREADS", 2, 1, 4)? as usize;
        let config = Self::new(executable, model, port, threads)?;

        if let Some(manifest) = std::env::var_os("SWARAI_WHISPER_MANIFEST") {
            let root = std::env::var_os("SWARAI_WHISPER_INTEGRITY_ROOT")
                .map(PathBuf::from)
                .ok_or_else(|| ModelError::InvalidConfiguration(
                    "SWARAI_WHISPER_INTEGRITY_ROOT is required with SWARAI_WHISPER_MANIFEST".into()
                ))?;
            let verified = verify_file_manifest(&root, &PathBuf::from(manifest), "SWARAI_WHISPER_MANIFEST")?;
            require_manifest_entry(&verified, &root, "executable", &config.executable)?;
            require_manifest_entry(&verified, &root, "model", &config.model)?;
        }
        Ok(Some(config))
    }

    /// Backwards-compatible optional loader; application code should use the checked loader.
    pub fn from_env() -> Option<Self> {
        Self::from_env_checked().ok().flatten()
    }

    /// Construct an argument-safe command. No shell is involved and the host
    /// cannot be overridden by environment configuration.
    pub fn command(&self) -> Command {
        let mut command = Command::new(&self.executable);
        command
            .arg("--host").arg("127.0.0.1")
            .arg("--port").arg(self.port.to_string())
            .arg("--model").arg(&self.model)
            .arg("--threads").arg(self.threads.to_string())
            .arg("--no-gpu")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit());
        command
    }
}

#[cfg(test)]
mod whisper_server_config_tests {
    use super::*;

    #[test]
    fn server_command_is_loopback_cpu_only_and_argument_safe() {
        let root = std::env::temp_dir().join(format!("swarai-whisper-config-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let binary = root.join("whisper-server");
        let model = root.join("ggml-tiny.bin");
        std::fs::write(&binary, b"placeholder").unwrap();
        std::fs::write(&model, b"placeholder").unwrap();

        let config = WhisperServerConfig::new(&binary, &model, 18081, 3).unwrap();
        let command = config.command();
        let args: Vec<String> = command.get_args().map(|v| v.to_string_lossy().into_owned()).collect();
        assert_eq!(args, vec![
            "--host", "127.0.0.1", "--port", "18081", "--model",
            model.to_str().unwrap(), "--threads", "3", "--no-gpu"
        ]);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn server_config_rejects_missing_model_and_zero_port() {
        let root = std::env::temp_dir().join(format!("swarai-whisper-invalid-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let binary = root.join("whisper-server");
        std::fs::write(&binary, b"placeholder").unwrap();
        assert!(WhisperServerConfig::new(&binary, root.join("missing.bin"), 18080, 2).is_err());
        let model = root.join("model.bin");
        std::fs::write(&model, b"placeholder").unwrap();
        assert!(WhisperServerConfig::new(&binary, &model, 0, 2).is_err());
        let _ = std::fs::remove_dir_all(root);
    }
}


#[cfg(test)]
mod bounded_worker_protocol_tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn reads_newline_delimited_worker_message() {
        let mut input = Cursor::new(b"{\"ready\":true}\n".to_vec());
        assert_eq!(read_bounded_worker_line(&mut input).unwrap().as_deref(), Some("{\"ready\":true}\n"));
        assert_eq!(read_bounded_worker_line(&mut input).unwrap(), None);
    }

    #[test]
    fn rejects_worker_message_over_one_mib() {
        let mut input = Cursor::new(vec![b'x'; MAX_WORKER_RESPONSE_BYTES + 1]);
        let error = read_bounded_worker_line(&mut input).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn rejects_non_utf8_worker_message() {
        let mut input = Cursor::new(vec![0xff, b'\n']);
        let error = read_bounded_worker_line(&mut input).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    }
}


/// Owns one local Whisper.cpp server process. A successful start means the
/// TCP listener is accepting connections; it does not verify model quality
/// or prove that an inference request has completed.
pub struct WhisperServer {
    child: Child,
    address: SocketAddr,
}

impl WhisperServer {
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Start the configured CPU server and wait for its loopback listener.
    /// Refuses an already-listening port to avoid attaching to an unrelated
    /// process that happens to use the configured port.
    pub fn start(config: &WhisperServerConfig, timeout: Duration) -> Result<Self, ModelError> {
        let timeout = timeout.clamp(Duration::from_secs(1), Duration::from_secs(600));
        let address = SocketAddr::from(([127, 0, 0, 1], config.port));
        if TcpStream::connect_timeout(&address, Duration::from_millis(100)).is_ok() {
            return Err(ModelError::ProcessFailed(
                "configured Whisper port is already occupied".into(),
            ));
        }

        let mut child = config.command().spawn()?;
        let deadline = Instant::now() + timeout;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    return Err(ModelError::ProcessFailed(format!(
                        "Whisper server exited during startup: {status}"
                    )));
                }
                Ok(None) => {}
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(ModelError::ProcessStart(error));
                }
            }

            if TcpStream::connect_timeout(&address, Duration::from_millis(100)).is_ok() {
                return Ok(Self { child, address });
            }

            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(ModelError::Timeout(timeout.as_secs()));
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}

impl Drop for WhisperServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}


#[cfg(test)]
mod whisper_response_body_tests {
    use super::*;

    #[test]
    fn rejects_oversized_http_response_before_json_parse() {
        let body = vec![b' '; MAX_WHISPER_RESPONSE_BYTES + 1];
        assert!(matches!(
            parse_whisper_verbose_json_bytes(&body),
            Err(ModelError::InvalidResponse)
        ));
    }

    #[test]
    fn rejects_non_utf8_http_response() {
        assert!(matches!(
            parse_whisper_verbose_json_bytes(&[0xff, 0xfe]),
            Err(ModelError::InvalidResponse)
        ));
    }

    #[test]
    fn accepts_bounded_valid_verbose_json() {
        let body = br#"{"text":"Namaste","language":"en","duration":1.0,"segments":[{"start":0.0,"end":1.0,"text":"Namaste"}]}"#;
        let result = parse_whisper_verbose_json_bytes(body).unwrap();
        assert_eq!(result.text, "Namaste");
        assert_eq!(result.duration_ms, Some(1000));
    }
}


/// Blocking HTTP transport for one supervised local whisper.cpp server.
/// The server process is retained for the lifetime of this adapter.
pub struct WhisperRecognizer {
    _server: Mutex<WhisperServer>,
    client: reqwest::blocking::Client,
    endpoint: String,
}

impl WhisperRecognizer {
    /// Start a private CPU-only Whisper server and prepare a bounded client.
    pub fn start(
        config: &WhisperServerConfig,
        startup_timeout: Duration,
        request_timeout: Duration,
    ) -> Result<Self, ModelError> {
        let server = WhisperServer::start(config, startup_timeout)?;
        let endpoint = format!("http://{}/inference", server.address());
        let client = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(request_timeout)
            .build()
            .map_err(|error| ModelError::ProcessFailed(format!("HTTP client setup failed: {error}")))?;
        let recognizer = Self {
            _server: Mutex::new(server),
            client,
            endpoint,
        };

        // A loopback listener only proves that the HTTP socket is open. Run a
        // tiny, valid PCM silence probe so startup also verifies that the model
        // is loaded and the real multipart inference path returns valid JSON.
        // Empty transcription text is acceptable for silence; HTTP/schema
        // failures are not. The normal request timeout bounds this probe.
        let probe = whisper_readiness_audio();
        recognizer
            .recognize(&probe, &swarai_core::RecognitionOptions::default())
            .map_err(|error| ModelError::ProcessFailed(format!(
                "Whisper inference readiness probe failed: {error}"
            )))?;
        Ok(recognizer)
    }
}

fn whisper_readiness_audio() -> Vec<u8> {
    // 1 second, 16 kHz, mono, signed 16-bit PCM silence.
    const SAMPLE_RATE: u32 = 16_000;
    const DATA_BYTES: u32 = SAMPLE_RATE * 2;
    let mut wav = Vec::with_capacity(44 + DATA_BYTES as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + DATA_BYTES).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&DATA_BYTES.to_le_bytes());
    wav.resize(44 + DATA_BYTES as usize, 0);
    wav
}

impl swarai_core::SpeechRecognizer for WhisperRecognizer {
    fn recognize(
        &self,
        audio: &[u8],
        options: &swarai_core::RecognitionOptions,
    ) -> Result<swarai_core::Transcription, swarai_core::SwarError> {
        const MAX_AUDIO_BYTES: usize = 25 * 1024 * 1024;
        const MAX_AUDIO_DURATION_MS: u64 = 10 * 60 * 1000;
        swarai_core::validate_pcm_wav(audio, MAX_AUDIO_BYTES, MAX_AUDIO_DURATION_MS)?;

        let language = whisper_language_parameter(options.language);
        let mut form = reqwest::blocking::multipart::Form::new()
            .part(
                "file",
                reqwest::blocking::multipart::Part::bytes(audio.to_vec())
                    .file_name("audio.wav")
                    .mime_str("audio/wav")
                    .map_err(|error| swarai_core::SwarError::Inference(error.to_string()))?,
            )
            .text("response_format", "verbose_json")
            .text("language", language.to_owned());
        if let Some(prompt) = options.prompt.as_ref() {
            if prompt.chars().count() > 500 {
                return Err(swarai_core::SwarError::InvalidRequest(
                    "recognition prompt exceeds 500 characters".into(),
                ));
            }
            form = form.text("prompt", prompt.clone());
        }

        let response = self.client.post(&self.endpoint).multipart(form).send()
            .map_err(|error| swarai_core::SwarError::Inference(format!("Whisper request failed: {error}")))?;
        if !response.status().is_success() {
            return Err(swarai_core::SwarError::Inference(format!(
                "Whisper returned HTTP {}", response.status()
            )));
        }

        use std::io::Read;
        let mut body = Vec::with_capacity(16 * 1024);
        response.take((MAX_WHISPER_RESPONSE_BYTES + 1) as u64)
            .read_to_end(&mut body)
            .map_err(|error| swarai_core::SwarError::Inference(format!("Whisper response read failed: {error}")))?;
        if body.len() > MAX_WHISPER_RESPONSE_BYTES {
            return Err(swarai_core::SwarError::Inference(
                "Whisper response exceeded 1 MiB".into()
            ));
        }

        parse_whisper_verbose_json_bytes(&body)
            .map_err(|error| swarai_core::SwarError::Inference(error.to_string()))
    }
}


fn whisper_language_parameter(mode: swarai_core::LanguageMode) -> &'static str {
    match mode {
        swarai_core::LanguageMode::Auto | swarai_core::LanguageMode::HinglishIn => "auto",
        swarai_core::LanguageMode::HindiIn => "hi",
        swarai_core::LanguageMode::EnglishIn => "en",
    }
}

#[cfg(test)]
mod whisper_readiness_probe_tests {
    use super::*;

    #[test]
    fn readiness_audio_is_one_second_of_valid_pcm_silence() {
        let audio = whisper_readiness_audio();
        let metadata = swarai_core::validate_pcm_wav(&audio, 1024 * 1024, 2000).unwrap();
        assert_eq!(metadata.sample_rate_hz, 16_000);
        assert_eq!(metadata.channels, 1);
        assert_eq!(metadata.bits_per_sample, 16);
        assert_eq!(metadata.duration_ms, 1_000);
        assert!(audio[44..].iter().all(|sample| *sample == 0));
    }
}

#[cfg(test)]
mod whisper_language_mapping_tests {
    use super::*;
    #[test]
    fn maps_language_modes_explicitly() {
        assert_eq!(whisper_language_parameter(swarai_core::LanguageMode::Auto), "auto");
        assert_eq!(whisper_language_parameter(swarai_core::LanguageMode::HindiIn), "hi");
        assert_eq!(whisper_language_parameter(swarai_core::LanguageMode::EnglishIn), "en");
        assert_eq!(whisper_language_parameter(swarai_core::LanguageMode::HinglishIn), "auto");
    }
}

#[cfg(test)]
mod mithi_configuration_tests {
    use super::*;

    #[test]
    fn rejects_invalid_tts_numeric_configuration() {
        assert!(parse_bounded_value("bad", 2, 1, 4).is_err());
        assert!(parse_bounded_value("0", 2, 1, 4).is_err());
        assert!(parse_bounded_value("5", 2, 1, 4).is_err());
        assert_eq!(parse_bounded_value("3", 2, 1, 4).unwrap(), 3);
        assert_eq!(parse_bounded_value("", 2, 1, 4).unwrap(), 2);
    }

    #[test]
    fn rejects_missing_model_entrypoint_and_worker_script() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("swarai-config-test-{}-{nonce}", std::process::id()));
        let model = root.join("model");
        let worker = root.join("worker.py");
        std::fs::create_dir_all(&model).unwrap();
        assert!(validate_mithi_paths(&model, &worker).is_err());
        std::fs::write(model.join("run.py"), "# model entrypoint").unwrap();
        assert!(validate_mithi_paths(&model, &worker).is_err());
        std::fs::write(&worker, "# worker").unwrap();
        assert!(validate_mithi_paths(&model, &worker).is_ok());
        std::fs::remove_dir_all(root).unwrap();
    }
}
