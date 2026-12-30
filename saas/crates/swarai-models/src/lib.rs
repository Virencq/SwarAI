//! Persistent model adapters used by the SwarAI runtime.
//!
//! Mithi Tiny is hosted in one isolated Python process. Model weights are
//! loaded once per worker and reused for sequential requests.

use std::{
    io::{BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{mpsc, Arc, Mutex, atomic::{AtomicBool, Ordering}},
    net::{SocketAddr, TcpStream},
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use swarai_core::SpeechRecognizer;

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
    #[error("failed to start the speech worker: {0}")]
    ProcessStart(#[from] std::io::Error),
    #[error("Speech worker failed: {0}")]
    ProcessFailed(String),
    #[error("Speech worker request timed out after {0} seconds")]
    Timeout(u64),
    #[error("Speech synthesis cancelled")]
    Cancelled,
    #[error("Speech worker returned an invalid response")]
    InvalidResponse,
    #[error("Speech runtime did not produce a WAV file")]
    MissingOutput,
}

#[derive(Debug, Serialize)]
struct WorkerRequest<'a> {
    text: &'a str,
    language: &'a str,
    voice: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    speed: Option<f32>,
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
    #[serde(default)]
    text: String,
    #[serde(default, rename = "final")]
    final_result: bool,
    #[serde(default)]
    data: serde_json::Value,
}

struct Worker {
    child: Child,
    input: ChildStdin,
    responses: mpsc::Receiver<Result<String, String>>,
    timeout: Duration,
    timeout_secs: u64,
    last_completed: Instant,
    mode: Option<String>,
}

impl Worker {
    fn start(
        python: &PathBuf,
        script: &PathBuf,
        model_dir: &PathBuf,
        threads: usize,
        timeout_secs: u64,
        mode: Option<&str>,
    ) -> Result<Self, ModelError> {
        Self::start_cancellable(python, script, model_dir, threads, timeout_secs, mode, None)
    }

    fn start_cancellable(
        python: &PathBuf, script: &PathBuf, model_dir: &PathBuf, threads: usize,
        timeout_secs: u64, mode: Option<&str>, cancel: Option<&AtomicBool>,
    ) -> Result<Self, ModelError> {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) { return Err(ModelError::Cancelled); }
        if !script.is_file() || (mode.is_none() && !model_dir.join("run.py").is_file()) {
            return Err(ModelError::NotConfigured);
        }
        let mut command = Command::new(python);
        command.arg(script).arg(model_dir).arg(threads.to_string());
        if let Some(mode) = mode { command.arg(mode); }
        let mut child = command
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
            last_completed: Instant::now(),
            mode: mode.map(str::to_owned),
        };
        // Model loading can be slow on the factory CPU. Do not accept requests
        // until the worker confirms that the model is loaded and ready.
        // Treat every failed readiness handshake as a failed child lifecycle.
        // Child does not kill itself when dropped, so explicitly reap it on all
        // error paths (including malformed JSON and an early worker exit).
        let readiness = (|| {
            let handshake = worker.receive(cancel)?;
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
        worker.last_completed = Instant::now();
        Ok(worker)
    }

    fn receive(&mut self, cancel: Option<&AtomicBool>) -> Result<String, ModelError> {
        let deadline = Instant::now() + self.timeout;
        loop {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                return Err(ModelError::Cancelled);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                let _ = self.child.kill();
                let _ = self.child.wait();
                return Err(ModelError::Timeout(self.timeout_secs));
            }
            let wait = if cancel.is_some() { remaining.min(Duration::from_millis(25)) } else { remaining };
            match self.responses.recv_timeout(wait) {
                Ok(Ok(line)) => return Ok(line),
                Ok(Err(error)) => return Err(ModelError::ProcessFailed(error)),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(ModelError::ProcessFailed("worker response reader stopped".into()));
                }
            }
        }
    }

    fn request(&mut self, request: &impl Serialize) -> Result<WorkerResponse, ModelError> {
        self.request_cancellable(request, None)
    }

    fn request_cancellable(&mut self, request: &impl Serialize, cancel: Option<&AtomicBool>) -> Result<WorkerResponse, ModelError> {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) { return Err(ModelError::Cancelled); }
        if let Some(status) = self.child.try_wait()? {
            return Err(ModelError::ProcessFailed(format!("worker exited: {status}")));
        }
        let line = serde_json::to_vec(request).map_err(|e| ModelError::ProcessFailed(e.to_string()))?;
        self.input.write_all(&line)?;
        self.input.write_all(b"\n")?;
        self.input.flush()?;
        let response_line = self.receive(cancel)?;
        let response: WorkerResponse =
            serde_json::from_str(&response_line).map_err(|_| ModelError::InvalidResponse)?;
        if !response.ok {
            return Err(ModelError::ProcessFailed(response.error));
        }
        self.last_completed = Instant::now();
        Ok(response)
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
pub struct MithiTiny {
    model_dir: PathBuf,
    mode: Option<&'static str>,
    python: PathBuf,
    worker_script: PathBuf,
    threads: usize,
    timeout_secs: u64,
    worker: Arc<Mutex<Option<Worker>>>,
    kokoro_beta: Option<SherpaConfig>,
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

        Ok(Some(Self {
            model_dir,
            mode: None,
            python,
            worker_script,
            threads,
            timeout_secs,
            worker: Arc::new(Mutex::new(None)),
            kokoro_beta: None,
        }))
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
        Self {
            model_dir: model_dir.into(),
            mode: None,
            python: python.into(),
            worker_script: worker_script.into(),
            threads: threads.clamp(1, 4),
            timeout_secs: 120,
            worker: Arc::new(Mutex::new(None)),
            kokoro_beta: None,
        }
    }

    /// Select a configured TTS backend without removing the legacy Mithi pack.
    pub fn selected_from_env() -> Result<Option<Self>, ModelError> {
        let mut selected = match std::env::var("SWARAI_TTS_ENGINE").as_deref() {
            Ok("kitten-pico") => {
                let model_dir = std::env::var_os("SWARAI_KITTEN_DIR").map(PathBuf::from)
                    .filter(|p| p.join("ready-int4").is_file())
                    .ok_or_else(|| ModelError::InvalidConfiguration("Install Kitten Pico first (SWARAI_KITTEN_DIR)".into()))?;
                let python = std::env::var_os("SWARAI_KITTEN_PYTHON").map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from(if cfg!(windows) { ".venv-kitten/Scripts/python.exe" } else { ".venv-kitten/bin/python" }));
                let worker_script = std::env::var_os("SWARAI_KITTEN_WORKER").map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("runtime/kitten_worker.py"));
                if !python.is_file() || !worker_script.is_file() {
                    return Err(ModelError::InvalidConfiguration("Missing Kitten Pico runtime".into()));
                }
                Ok(Some(Self { model_dir, python, worker_script,
                    threads: parse_bounded_env("SWARAI_TTS_THREADS", 2, 1, 4)? as usize,
                    timeout_secs: parse_bounded_env("SWARAI_TTS_TIMEOUT_SECS", 120, 5, 600)?,
                    mode: Some("kitten-pico"), worker: Arc::new(Mutex::new(None)), kokoro_beta: None }))
            }
            Ok("kokoro") => {
                let cfg = SherpaConfig::kokoro_from_env()?;
                Ok(Some(Self { model_dir: cfg.model_dir, python: cfg.python, worker_script: cfg.script,
                    threads: cfg.threads, timeout_secs: cfg.timeout, mode: Some("kokoro"), worker: Arc::new(Mutex::new(None)), kokoro_beta: None }))
            }
            Ok("indic") => {
                let cfg = SherpaConfig::from_env("SWARAI_INDIC_DIR", "indic", "SWARAI_TTS_THREADS", "SWARAI_TTS_TIMEOUT_SECS")?;
                for lang in ["en", "hi"] {
                    for file in ["config.json", "indic_tiny_tts/__init__.py", "onnx/text_encoder.onnx", "onnx/flow_decoder.onnx", "onnx/vocoder.onnx"] {
                        if !cfg.model_dir.join(lang).join(file).is_file() {
                            return Err(ModelError::InvalidConfiguration(format!("Indic model pack is missing {lang}/{file}")));
                        }
                    }
                }
                Ok(Some(Self { model_dir: cfg.model_dir, python: cfg.python, worker_script: cfg.script,
                    threads: cfg.threads, timeout_secs: cfg.timeout, mode: Some("indic"), worker: Arc::new(Mutex::new(None)), kokoro_beta: None }))
            }
            Ok("mithi-edge") => Self::edge_from_env().map(Some),
            Ok("mithi") | Err(std::env::VarError::NotPresent) => Self::from_env_checked(),
            _ => Err(ModelError::InvalidConfiguration("SWARAI_TTS_ENGINE must be kitten-pico, mithi-edge, mithi, kokoro or indic".into())),
        }?;
        match std::env::var("SWARAI_KOKORO_BETA_ENABLED").as_deref() {
            Ok("true") => {
                let engine = selected.as_mut().ok_or(ModelError::NotConfigured)?;
                if matches!(engine.mode, Some("mithi-edge" | "kitten-pico")) {
                    return Err(ModelError::InvalidConfiguration("Selected profile disallows alternate Kokoro; set SWARAI_KOKORO_BETA_ENABLED=false".into()));
                }
                if engine.mode != Some("kokoro") {
                    engine.kokoro_beta = Some(SherpaConfig::kokoro_from_env()?);
                }
            }
            Ok("false") | Err(std::env::VarError::NotPresent) => {},
            _ => return Err(ModelError::InvalidConfiguration("SWARAI_KOKORO_BETA_ENABLED must be true or false".into())),
        }
        Ok(selected)
    }

    /// Edge is the sole active TTS model when selected. The legacy engines
    /// remain selectable at startup; no alternate worker is attached.
    fn edge_from_env() -> Result<Self, ModelError> {
        let required = |name: &str| std::env::var_os(name).map(PathBuf::from)
            .ok_or_else(|| ModelError::InvalidConfiguration(format!("{name} is required")));
        let model_dir = required("SWARAI_EDGE_DIR")?;
        let python = required("SWARAI_EDGE_PYTHON")?;
        let manifest = required("SWARAI_EDGE_MANIFEST")?;
        let worker_script = std::env::var_os("SWARAI_EDGE_WORKER").map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("runtime/mithi_edge_worker.py"));
        if !model_dir.is_dir() || !python.is_file() || !worker_script.is_file() {
            return Err(ModelError::InvalidConfiguration("Invalid Mithi Edge runtime path".into()));
        }
        let verified = verify_file_manifest(&model_dir, &manifest, "SWARAI_EDGE_MANIFEST")?;
        for file in ["run.py", "config.json", "LICENSE"] {
            if !verified.contains(file) {
                return Err(ModelError::InvalidConfiguration(format!("Edge manifest missing {file}")));
            }
        }
        if !verified.iter().any(|file| file.ends_with(".safetensors")) {
            return Err(ModelError::InvalidConfiguration("Edge manifest contains no model weights".into()));
        }
        let threads = parse_bounded_env("SWARAI_TTS_THREADS", 2, 1, 4)? as usize;
        let timeout_secs = parse_bounded_env("SWARAI_TTS_TIMEOUT_SECS", 120, 5, 600)?;
        Ok(Self { model_dir, mode: Some("mithi-edge"), python, worker_script, threads, timeout_secs,
            worker: Arc::new(Mutex::new(None)), kokoro_beta: None })
    }

    pub fn supported_languages(&self, voice: &str) -> &'static [&'static str] {
        match self.voice_engine(voice) {
            "mithi-edge" => swarai_core::language::EDGE_LANGUAGES,
            "kokoro" => &["en"], // Kokoro checkpoint is not Hindi-trained.
            _ => &["hi", "en"],
        }
    }

    pub fn supports_language(&self, language: &str, voice: &str) -> bool {
        // Preserve the old direct Kokoro adapter contract; the API explicitly
        // rejects unsupported multilingual routes before invoking it.
        if self.voice_engine(voice) == "kokoro" { return matches!(language, "hi" | "en"); }
        self.supported_languages(voice).contains(&language)
    }

    pub fn engine_name(&self) -> &'static str { self.mode.unwrap_or("mithi") }

    /// None means an active request currently holds the worker lock.
    pub fn worker_loaded(&self) -> Option<bool> {
        self.worker.try_lock().ok().and_then(|mut guard| {
            match guard.as_mut() {
                None => Some(false),
                Some(worker) => worker.child.try_wait().ok().map(|status| status.is_none()),
            }
        })
    }

    /// Reap the idle process, retaining the configuration for the next lazy load.
    /// Drop under the worker lock so a concurrent request cannot launch a second model.
    pub fn unload_if_idle(&self, timeout: Duration) -> bool {
        if timeout.is_zero() { return false; }
        let Ok(mut guard) = self.worker.try_lock() else { return false; };
        if guard.as_ref().is_some_and(|worker| worker.last_completed.elapsed() >= timeout) {
            *guard = None;
            true
        } else { false }
    }

    pub fn supports_voice(&self, voice: &str) -> bool {
        matches!(voice, "charvi" | "satvik") || (matches!(self.mode, Some("kokoro" | "kitten-pico")) && matches!(voice, "kokoro_beta" | "kokoro_psi"))
            || (voice == "kokoro_beta" && self.kokoro_beta.is_some())
    }

    pub fn voice_engine(&self, voice: &str) -> &'static str {
        if voice == "kokoro_beta" && self.kokoro_beta.is_some() { "kokoro" } else { self.engine_name() }
    }

    pub fn supports_speed(&self, voice: &str) -> bool {
        matches!(self.voice_engine(voice), "indic" | "kokoro" | "kitten-pico")
    }

    /// Synthesize one utterance and return a 24 kHz mono WAV byte stream.
    pub fn synthesize_wav(
        &self,
        text: &str,
        language: &str,
        voice: &str,
    ) -> Result<Vec<u8>, ModelError> {
        self.synthesize_wav_at_speed(text, language, voice, 1.0)
    }

    pub fn synthesize_wav_at_speed(&self, text: &str, language: &str, voice: &str, speed: f32) -> Result<Vec<u8>, ModelError> {
        self.synthesize_wav_cancellable(text, language, voice, speed, None)
    }

    pub fn synthesize_wav_cancellable(&self, text: &str, language: &str, voice: &str, speed: f32, cancel: Option<&AtomicBool>) -> Result<Vec<u8>, ModelError> {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) { return Err(ModelError::Cancelled); }
        if !(0.85..=1.15).contains(&speed) || (speed != 1.0 && !self.supports_speed(voice)) {
            return Err(ModelError::InvalidConfiguration("Voice does not support the requested speed".into()));
        }
        if text.trim().is_empty() || text.chars().count() > 4000 {
            return Err(ModelError::InvalidText);
        }
        if !self.supports_language(language, voice) {
            return Err(ModelError::InvalidLanguage(language.to_owned()));
        }
        if !self.supports_voice(voice) {
            return Err(ModelError::InvalidVoice(voice.to_owned()));
        }

        // Select the optional Kokoro voice without retaining a second worker.
        let alternate = self.kokoro_beta.as_ref().filter(|_| voice == "kokoro_beta");
        let (python, script, model_dir, threads, timeout, mode) = match alternate {
            Some(cfg) => (&cfg.python, &cfg.script, &cfg.model_dir, cfg.threads, cfg.timeout, Some(cfg.mode)),
            None => (&self.python, &self.worker_script, &self.model_dir, self.threads, self.timeout_secs, self.mode),
        };
        let (output_dir, output_path) = create_output_location()?;
        let request = WorkerRequest {
            text,
            language,
            voice,
            speed: (speed != 1.0).then_some(speed),
            output_path: output_path.to_string_lossy().into_owned(),
        };

        let result = (|| {
            let mut guard = self.worker.lock().map_err(|_| ModelError::ProcessFailed("worker lock poisoned".into()))?;
            if let Some(worker) = guard.as_mut() {
                if worker.mode.as_deref() != mode || worker.child.try_wait()?.is_some() {
                    *guard = None;
                }
            }
            if guard.is_none() {
                *guard = Some(Worker::start_cancellable(
                    python, script, model_dir, threads, timeout, mode, cancel,
                )?);
            }
            let result = guard.as_mut().expect("worker initialized").request_cancellable(&request, cancel).map(|_| ());
            if result.is_err() { *guard = None; } // reap while holding the lock
            result
        })();

        if let Err(error) = result {
            let _ = std::fs::remove_dir_all(&output_dir);
            return Err(error);
        }

        let audio = std::fs::metadata(&output_path).and_then(|meta| {
            if meta.len() > 25 * 1024 * 1024 {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "oversize TTS output"));
            }
            std::fs::read(&output_path)
        });
        let _ = std::fs::remove_dir_all(&output_dir);
        let audio = audio.map_err(|_| ModelError::MissingOutput)?;
        validate_tts_wav(&audio)?;
        Ok(audio)
    }
}

static NEXT_OUTPUT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Allocate a dedicated per-request directory rather than a predictable shared file.
fn create_output_location() -> Result<(PathBuf, PathBuf), ModelError> {
    for _ in 0..32 {
        let sequence = NEXT_OUTPUT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!("swarai-tts-{}-{sequence}", std::process::id()));
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)] { use std::os::unix::fs::DirBuilderExt; builder.mode(0o700); }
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

    #[test]
    fn optional_beta_keeps_primary_voice_routing() {
        let mut engine = MithiTiny::new("primary", "python", "worker.py", 2);
        engine.mode = Some("indic");
        assert!(!engine.supports_voice("kokoro_beta"));
        engine.kokoro_beta = Some(SherpaConfig { model_dir: "kokoro".into(), python: "python".into(), script: "worker.py".into(), mode: "kokoro", threads: 2, timeout: 120 });
        assert_eq!(engine.voice_engine("charvi"), "indic");
        assert_eq!(engine.voice_engine("kokoro_beta"), "kokoro");
        assert!(engine.supports_voice("kokoro_beta"));
        assert!(!engine.supports_voice("kokoro_psi"));
        assert_eq!(engine.engine_name(), "indic");
        assert_eq!(engine.worker_loaded(), Some(false));
    }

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
    fn idle_unload_does_not_start_a_worker_or_wait_for_busy_lock() {
        let model = MithiTiny::new(".", "python3", "missing-worker.py", 2);
        assert_eq!(model.worker_loaded(), Some(false));
        assert!(!model.unload_if_idle(Duration::from_secs(1)));
        let _busy = model.worker.lock().unwrap();
        assert_eq!(model.worker_loaded(), None);
        assert!(!model.unload_if_idle(Duration::from_secs(1)));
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
    swarai_core::validate_pcm_wav(audio, 25 * 1024 * 1024, 10 * 60 * 1000)
        .map(|_| ())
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
        bytes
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
    parse_whisper_response(body, false)
}

fn parse_whisper_response(body: &str, clip_padding: bool) -> Result<swarai_core::Transcription, ModelError> {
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
                || (duration > 0.0 && s.end > duration + if clip_padding { 30.0 } else { 0.05 })
                || s.text.len() > 32_000
        })
    {
        return Err(ModelError::InvalidResponse);
    }

    let duration_ms = parsed.duration.map(|seconds| (seconds * 1000.0).round() as u64);
    let segments = parsed.segments.into_iter().filter_map(|segment| {
        // Whisper can report timestamps in its padded analysis window on
        // short clips, especially silence. Never expose times beyond audio.
        if clip_padding && parsed.duration.is_some() && segment.start >= duration {
            return None;
        }
        let end = if clip_padding && parsed.duration.is_some() { segment.end.min(duration) } else { segment.end };
        Some(swarai_core::TranscriptSegment {
            start_ms: (segment.start * 1000.0).round() as u64,
            end_ms: (end * 1000.0).round() as u64,
            text: segment.text,
            // Whisper reports a language code, not a regional accent. Do not
            // mislabel generic English as Indian English or infer Hinglish.
            language: parsed.language.clone(),
            confidence: None,
        })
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
    fn clips_whisper_padding_on_short_audio_but_rejects_extreme_timestamps() {
        let json = r#"{"text":" test","language":"english","duration":1.0,"segments":[{"start":0.0,"end":2.0,"text":" test"},{"start":2.0,"end":3.0,"text":" padding"}]}"#;
        assert!(parse_whisper_verbose_json(json).is_err());
        let result = parse_whisper_response(json, true).unwrap();
        assert_eq!(result.segments.len(), 1);
        assert_eq!(result.segments[0].end_ms, 1000);
        assert!(parse_whisper_response(r#"{"text":"bad","duration":1,"segments":[{"start":0,"end":32,"text":"bad"}]}"#, true).is_err());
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
            .text("language", language.to_owned())
            .text("no_language_probabilities", "true");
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

        let json = std::str::from_utf8(&body)
            .map_err(|_| swarai_core::SwarError::Inference("Whisper response is not UTF-8".into()))?;
        parse_whisper_response(json, true)
            .map_err(|_| swarai_core::SwarError::Inference("Whisper verbose JSON schema or timestamp validation failed".into()))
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

/// The optional Sherpa adapter reuses the bounded persistent process protocol.
/// Its Python wheel is a thin native ONNX binding, not a Torch model runtime.
#[derive(Clone)]
struct SherpaConfig {
    model_dir: PathBuf,
    python: PathBuf,
    script: PathBuf,
    mode: &'static str,
    threads: usize,
    timeout: u64,
}

impl SherpaConfig {
    fn kokoro_from_env() -> Result<Self, ModelError> {
        let cfg = SherpaConfig::from_env("SWARAI_KOKORO_DIR", "kokoro", "SWARAI_TTS_THREADS", "SWARAI_TTS_TIMEOUT_SECS")?;
        for file in ["model.int8.onnx", "voices.bin", "tokens.txt", "lexicon-us-en.txt", "lexicon-zh.txt"] {
            if !cfg.model_dir.join(file).is_file() { return Err(ModelError::InvalidConfiguration(format!("Kokoro model pack is missing {file}"))); }
        }
        for dir in ["dict", "espeak-ng-data"] {
            if !cfg.model_dir.join(dir).is_dir() { return Err(ModelError::InvalidConfiguration(format!("Kokoro model pack is missing {dir}"))); }
        }
        Ok(cfg)
    }

    fn from_env(dir_var: &str, mode: &'static str, threads_var: &str, timeout_var: &str) -> Result<Self, ModelError> {
        let model_dir = std::env::var_os(dir_var).map(PathBuf::from)
            .filter(|p| p.is_dir()).ok_or_else(|| ModelError::InvalidConfiguration(format!("{dir_var} must name a local model directory")))?;
        let script = std::env::var_os("SWARAI_SHERPA_WORKER").map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("runtime/sherpa_worker.py"));
        if !script.is_file() { return Err(ModelError::InvalidConfiguration("Missing Sherpa worker script".into())); }
        let python = std::env::var_os("SWARAI_SHERPA_PYTHON").map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(if cfg!(windows) { "python.exe" } else { "python3" }));
        Ok(Self { model_dir, python, script, mode,
            threads: parse_bounded_env(threads_var, 2, 1, 4)? as usize,
            timeout: parse_bounded_env(timeout_var, 120, 5, 600)? })
    }

    fn start(&self) -> Result<Worker, ModelError> {
        Worker::start(&self.python, &self.script, &self.model_dir, self.threads, self.timeout, Some(self.mode))
    }
}

pub struct SherpaRecognizer {
    config: SherpaConfig,
    worker: Mutex<Option<Worker>>,
}

impl SherpaRecognizer {
    pub fn from_env(mode: &'static str) -> Result<Self, ModelError> {
        let config = SherpaConfig::from_env("SWARAI_SHERPA_STT_DIR", mode, "SWARAI_SHERPA_THREADS", "SWARAI_SHERPA_TIMEOUT_SECS")?;
        let worker = config.start()?;
        let recognizer = Self { config, worker: Mutex::new(Some(worker)) };
        recognizer.recognize(&whisper_readiness_audio(), &swarai_core::RecognitionOptions::default())
            .map_err(|error| ModelError::ProcessFailed(format!("Sherpa inference readiness failed: {error}")))?;
        Ok(recognizer)
    }
}

impl SpeechRecognizer for SherpaRecognizer {
    fn recognize(&self, audio: &[u8], options: &swarai_core::RecognitionOptions) -> Result<swarai_core::Transcription, swarai_core::SwarError> {
        use swarai_core::{LanguageMode, SwarError, Transcription};
        let metadata = swarai_core::validate_pcm_wav(audio, 25 * 1024 * 1024, 600_000)?;
        if self.config.mode == "zipformer" && matches!(options.language, LanguageMode::HindiIn | LanguageMode::HinglishIn) {
            return Err(SwarError::UnsupportedCapability("English Zipformer does not support Hindi/Hinglish; select omnilingual or Whisper".into()));
        }
        let err = |e: ModelError| SwarError::Inference(e.to_string());
        let (dir, path) = create_output_location().map_err(err)?;
        let result = (|| {
            std::fs::write(&path, audio).map_err(|e| SwarError::Inference(e.to_string()))?;
            let req = serde_json::json!({"input_path":path});
            let mut worker = self.worker.lock().map_err(|_| SwarError::Inference("Sherpa worker lock poisoned".into()))?;
            if worker.is_none() { *worker = Some(self.config.start().map_err(err)?); }
            match worker.as_mut().expect("worker initialized").request(&req) {
                Ok(response) => Ok(response.text),
                Err(e) => { *worker = None; Err(err(e)) }
            }
        })();
        let _ = std::fs::remove_dir_all(dir);
        let text = result?;
        let language = if self.config.mode == "zipformer" { Some("en".into()) }
            else { swarai_core::language::transcript_language(&text).map(str::to_owned) };
        Ok(Transcription { text, segments: Vec::new(), language,
            duration_ms: Some(metadata.duration_ms), model: Some(format!("sherpa-{}", self.config.mode)) })
    }
}


/// One native Zipformer decoder stream. The caller serializes updates and owns
/// the session lifetime; dropping this value reaps its isolated worker.
pub struct NativeSttStream {
    worker: Worker,
}

impl NativeSttStream {
    pub fn start() -> Result<Self, ModelError> {
        let cfg = SherpaConfig::from_env("SWARAI_NATIVE_STT_DIR", "zipformer-stream", "SWARAI_SHERPA_THREADS", "SWARAI_SHERPA_TIMEOUT_SECS")?;
        Ok(Self { worker: cfg.start()? })
    }

    pub fn update(&mut self, pcm: Option<&[i16]>) -> Result<(String, bool), ModelError> {
        let request = match pcm {
            Some(pcm) if !pcm.is_empty() && pcm.len() <= 3200 => serde_json::json!({"op":"audio","pcm":pcm}),
            Some(_) => return Err(ModelError::InvalidConfiguration("Invalid native STT chunk".into())),
            None => serde_json::json!({"op":"commit"}),
        };
        let response = self.worker.request(&request)?;
        Ok((response.text, response.final_result))
    }
}

pub fn diarize_pcm_wav(wav: &[u8]) -> Result<serde_json::Value, ModelError> {
    let metadata = swarai_core::validate_pcm_wav(wav, 25 * 1024 * 1024, 600_000)
        .map_err(|e| ModelError::InvalidConfiguration(e.to_string()))?;
    if metadata.sample_rate_hz != 16000 || metadata.channels != 1 {
        return Err(ModelError::InvalidConfiguration("Diarization needs 16 kHz mono WAV".into()));
    }
    let cfg = SherpaConfig::from_env("SWARAI_DIARIZATION_DIR", "diarization", "SWARAI_SHERPA_THREADS", "SWARAI_SHERPA_TIMEOUT_SECS")?;
    let (dir, path) = create_output_location()?;
    let result = (|| {
        std::fs::write(&path, wav)?;
        let mut worker = cfg.start()?;
        let response = worker.request(&serde_json::json!({"input_path":path}))?;
        if !response.data.is_object() { return Err(ModelError::InvalidResponse); }
        Ok(response.data)
    })();
    let _ = std::fs::remove_dir_all(dir);
    result
}

/** Resident CPU-only Faster-Whisper worker, using the same supervised transport as TTS. */
pub struct FasterWhisperRecognizer {
    model_dir: PathBuf,
    python: PathBuf,
    script: PathBuf,
    threads: usize,
    timeout: u64,
    worker: Mutex<Option<Worker>>,
}

impl FasterWhisperRecognizer {
    pub fn from_env() -> Result<Self, ModelError> {
        let model_dir = std::env::var_os("SWARAI_FASTER_WHISPER_DIR").map(PathBuf::from)
            .ok_or_else(|| ModelError::InvalidConfiguration("Install Faster-Whisper (SWARAI_FASTER_WHISPER_DIR)".into()))?;
        if !model_dir.join("ready-int8").is_file() {
            return Err(ModelError::InvalidConfiguration("Faster-Whisper Small INT8 is not installed".into()));
        }
        let python = std::env::var_os("SWARAI_FASTER_WHISPER_PYTHON").map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(if cfg!(windows) { ".venv-faster-whisper/Scripts/python.exe" } else { ".venv-faster-whisper/bin/python" }));
        let script = std::env::var_os("SWARAI_FASTER_WHISPER_WORKER").map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("runtime/faster_whisper_worker.py"));
        if !python.is_file() || !script.is_file() {
            return Err(ModelError::InvalidConfiguration("Missing Faster-Whisper worker or Python runtime".into()));
        }
        let recognizer = Self {
            model_dir, python, script,
            threads: parse_bounded_env("SWARAI_FASTER_WHISPER_THREADS", 2, 1, 4)? as usize,
            timeout: parse_bounded_env("SWARAI_FASTER_WHISPER_TIMEOUT_SECS", 120, 5, 600)?,
            worker: Mutex::new(None),
        };
        recognizer.recognize(&whisper_readiness_audio(), &swarai_core::RecognitionOptions::default())
            .map_err(|err| ModelError::ProcessFailed(format!("Faster-Whisper inference readiness failed: {err}")))?;
        Ok(recognizer)
    }

    fn start(&self) -> Result<Worker, ModelError> {
        Worker::start(&self.python, &self.script, &self.model_dir, self.threads, self.timeout, Some("faster-whisper"))
    }
}

impl SpeechRecognizer for FasterWhisperRecognizer {
    fn recognize(&self, audio: &[u8], options: &swarai_core::RecognitionOptions) -> Result<swarai_core::Transcription, swarai_core::SwarError> {
        use swarai_core::SwarError;
        let meta = swarai_core::validate_pcm_wav(audio, 25 * 1024 * 1024, 600_000)?;
        if options.prompt.as_ref().is_some_and(|p| p.chars().count() > 500) {
            return Err(SwarError::InvalidRequest("recognition prompt exceeds 500 characters".into()));
        }
        let err = |e: ModelError| SwarError::Inference(e.to_string());
        let (dir, path) = create_output_location().map_err(err)?;
        let result = (|| {
            std::fs::write(&path, audio).map_err(|_| SwarError::Inference("Could not stage recognition audio".into()))?;
            let req = serde_json::json!({"input_path":path, "language":whisper_language_parameter(options.language), "prompt":options.prompt.as_deref()});
            let mut worker = self.worker.lock().map_err(|_| SwarError::Inference("STT worker lock poisoned".into()))?;
            if worker.is_none() { *worker = Some(self.start().map_err(err)?); }
            let response = match worker.as_mut().expect("worker initialized").request(&req) {
                Ok(response) => response,
                Err(e) => { *worker = None; return Err(err(e)); }
            };
            match parse_faster_whisper_result(&response.data, meta.duration_ms) {
                Ok(transcript) => Ok(transcript),
                Err(e) => { *worker = None; Err(err(e)) }
            }
        })();
        let _ = std::fs::remove_dir_all(dir);
        result
    }
}

fn parse_faster_whisper_result(data: &serde_json::Value, duration_ms: u64) -> Result<swarai_core::Transcription, ModelError> {
    let mut transcript = parse_whisper_response(&data.to_string(), true)?;
    transcript.model = Some("faster-whisper-small-int8".into());
    transcript.duration_ms = Some(duration_ms);
    transcript.segments.retain(|s| s.start_ms < duration_ms);
    for segment in &mut transcript.segments { segment.end_ms = segment.end_ms.min(duration_ms); }
    Ok(transcript)
}

#[test]
fn faster_whisper_result_keeps_language_and_bounds_timestamps() {
    let result = parse_faster_whisper_result(&serde_json::json!({
        "text":"Namaste","language":"hi","duration":1.1,
        "segments":[{"start":0.0,"end":1.1,"text":"Namaste"}]
    }), 1000).unwrap();
    assert_eq!(result.model.as_deref(), Some("faster-whisper-small-int8"));
    assert_eq!(result.language.as_deref(), Some("hi"));
    assert_eq!(result.duration_ms, Some(1000));
    assert_eq!(result.segments[0].end_ms, 1000);
    assert!(parse_faster_whisper_result(&serde_json::json!({"unexpected":true}), 1000).is_err());
}
