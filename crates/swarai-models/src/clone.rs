//! Persistent zero-shot voice-cloning worker adapter.
//!
//! Mirrors `MithiTiny`'s process supervision model: explicit readiness
//! handshake, bounded 1 MiB JSON-lines stdout reader, optional SHA-256 model
//! manifest verification, RAM-backed scratch directory on Linux, and strict
//! PCM WAV validation of synthesized output.

use crate::{
    ModelError, create_output_location, default_temp_dir, parse_bounded_env, read_worker_responses,
    validate_tts_wav, verify_file_manifest,
};
use serde::{Deserialize, Serialize};
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};
use swarai_core::{SynthesisOptions, audio};

#[derive(Debug, Serialize)]
struct CloneRequest<'a> {
    text: &'a str,
    language: &'a str,
    reference_wav: String,
    output_path: String,
}

#[derive(Debug, Deserialize)]
struct CloneResponse {
    #[serde(default)]
    ready: bool,
    #[serde(default)]
    ok: bool,
    #[serde(default)]
    error: String,
}

struct CloneWorker {
    child: Child,
    input: ChildStdin,
    responses: mpsc::Receiver<Result<String, String>>,
    timeout: Duration,
    timeout_secs: u64,
}

impl CloneWorker {
    fn start(
        python: &Path,
        script: &Path,
        model_dir: &Path,
        threads: usize,
        timeout_secs: u64,
    ) -> Result<Self, ModelError> {
        if !script.is_file() || !model_dir.join("clone_engine.py").is_file() {
            return Err(ModelError::InvalidConfiguration(
                "voice cloning worker script or clone_engine.py is missing".into(),
            ));
        }

        let mut child = Command::new(python)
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
                return Err(ModelError::ProcessFailed(
                    "clone worker stdin unavailable".into(),
                ));
            }
        };
        let output = match child.stdout.take() {
            Some(output) => output,
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(ModelError::ProcessFailed(
                    "clone worker stdout unavailable".into(),
                ));
            }
        };

        let (sender, responses) = mpsc::channel();
        if let Err(error) = std::thread::Builder::new()
            .name("swarai-clone-reader".into())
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

        let readiness = (|| {
            let line = match worker.responses.recv_timeout(worker.timeout) {
                Ok(Ok(line)) => line,
                Ok(Err(error)) => return Err(ModelError::ProcessFailed(error)),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    return Err(ModelError::Timeout(worker.timeout_secs));
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(ModelError::ProcessFailed(
                        "clone worker exited before readiness".into(),
                    ));
                }
            };
            let parsed: CloneResponse =
                serde_json::from_str(&line).map_err(|_| ModelError::InvalidResponse)?;
            if !parsed.ready {
                return Err(ModelError::ProcessFailed(if parsed.error.is_empty() {
                    "clone worker did not report ready".into()
                } else {
                    parsed.error
                }));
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

    fn synthesize(&mut self, request: &CloneRequest<'_>) -> Result<(), ModelError> {
        if let Some(status) = self.child.try_wait()? {
            return Err(ModelError::ProcessFailed(format!(
                "clone worker exited: {status}"
            )));
        }
        let line =
            serde_json::to_vec(request).map_err(|e| ModelError::ProcessFailed(e.to_string()))?;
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
                return Err(ModelError::ProcessFailed(
                    "clone worker response reader stopped".into(),
                ));
            }
        };
        let response: CloneResponse =
            serde_json::from_str(&response_line).map_err(|_| ModelError::InvalidResponse)?;
        if !response.ok {
            return Err(ModelError::ProcessFailed(response.error));
        }
        Ok(())
    }
}

impl Drop for CloneWorker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Thread-safe handle to a lazily started persistent zero-shot voice-cloning worker.
#[derive(Clone)]
pub struct VoiceCloneEngine {
    model_dir: PathBuf,
    python: PathBuf,
    worker_script: PathBuf,
    temp_dir: PathBuf,
    threads: usize,
    timeout_secs: u64,
    worker: Arc<Mutex<Option<CloneWorker>>>,
}

fn validate_clone_paths(model_dir: &Path, worker_script: &Path) -> Result<(), ModelError> {
    if !model_dir.join("clone_engine.py").is_file() {
        return Err(ModelError::InvalidConfiguration(
            "SWARAI_CLONE_DIR does not contain clone_engine.py".into(),
        ));
    }
    if !worker_script.is_file() {
        return Err(ModelError::InvalidConfiguration(
            "SWARAI_CLONE_SCRIPT must name an existing worker script".into(),
        ));
    }
    Ok(())
}

impl VoiceCloneEngine {
    /// Absence of `SWARAI_CLONE_DIR` disables neural voice cloning cleanly.
    /// Explicit partial or invalid configuration fails startup.
    pub fn from_env_checked() -> Result<Option<Self>, ModelError> {
        let Some(model_dir) = std::env::var_os("SWARAI_CLONE_DIR").map(PathBuf::from) else {
            return Ok(None);
        };
        if model_dir.as_os_str().is_empty() || !model_dir.is_dir() {
            return Err(ModelError::InvalidConfiguration(
                "SWARAI_CLONE_DIR must name an existing directory".into(),
            ));
        }
        let python = std::env::var_os("SWARAI_CLONE_PYTHON")
            .or_else(|| std::env::var_os("SWARAI_PYTHON"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("python3"));
        let worker_script = std::env::var_os("SWARAI_CLONE_SCRIPT")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/opt/swarai/runtime/clone_worker.py"));
        validate_clone_paths(&model_dir, &worker_script)?;
        if let Some(manifest_path) = std::env::var_os("SWARAI_CLONE_MANIFEST") {
            verify_file_manifest(
                &model_dir,
                &PathBuf::from(manifest_path),
                "SWARAI_CLONE_MANIFEST",
            )?;
        }

        let threads = parse_bounded_env("SWARAI_CLONE_THREADS", 2, 1, 8)? as usize;
        let timeout_secs = parse_bounded_env("SWARAI_CLONE_TIMEOUT_SECS", 180, 5, 600)?;

        Ok(Some(Self {
            model_dir,
            python,
            worker_script,
            temp_dir: default_temp_dir(),
            threads,
            timeout_secs,
            worker: Arc::new(Mutex::new(None)),
        }))
    }

    pub fn new(
        model_dir: impl Into<PathBuf>,
        python: impl Into<PathBuf>,
        worker_script: impl Into<PathBuf>,
        threads: usize,
        timeout_secs: u64,
    ) -> Self {
        Self {
            model_dir: model_dir.into(),
            python: python.into(),
            worker_script: worker_script.into(),
            temp_dir: default_temp_dir(),
            threads: threads.clamp(1, 8),
            timeout_secs: timeout_secs.clamp(5, 600),
            worker: Arc::new(Mutex::new(None)),
        }
    }

    /// Synthesize speech conditioned on a consented reference speaker WAV sample.
    pub fn synthesize_cloned(
        &self,
        text: &str,
        reference_wav: &Path,
        options: &SynthesisOptions,
    ) -> Result<Vec<u8>, ModelError> {
        if text.trim().is_empty() || text.chars().count() > 4000 {
            return Err(ModelError::InvalidText);
        }
        if !matches!(options.language.as_str(), "hi" | "en") {
            return Err(ModelError::InvalidLanguage(options.language.clone()));
        }
        if !reference_wav.is_file() {
            return Err(ModelError::InvalidConfiguration(
                "consented reference WAV file is missing".into(),
            ));
        }

        let (output_dir, output_path) = create_output_location(&self.temp_dir)?;
        let request = CloneRequest {
            text,
            language: options.language.as_str(),
            reference_wav: reference_wav.to_string_lossy().into_owned(),
            output_path: output_path.to_string_lossy().into_owned(),
        };

        let result = (|| {
            let mut guard = self
                .worker
                .lock()
                .map_err(|_| ModelError::ProcessFailed("clone worker lock poisoned".into()))?;
            if guard.is_none() {
                *guard = Some(CloneWorker::start(
                    &self.python,
                    &self.worker_script,
                    &self.model_dir,
                    self.threads,
                    self.timeout_secs,
                )?);
            }
            let res = guard
                .as_mut()
                .expect("clone worker initialized")
                .synthesize(&request);
            if res.is_err() {
                *guard = None;
            }
            res
        })();

        if let Err(error) = result {
            let _ = std::fs::remove_dir_all(&output_dir);
            return Err(error);
        }

        let raw = std::fs::read(&output_path);
        let _ = std::fs::remove_dir_all(&output_dir);
        let raw = raw.map_err(|_| ModelError::MissingOutput)?;
        validate_tts_wav(&raw)?;

        let settings = options.settings.clamped();
        audio::transcode_wav(
            &raw,
            options.output_format,
            settings.pitch_semitones,
            settings.speed,
        )
        .map_err(|e| ModelError::ProcessFailed(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_clone_paths_before_starting() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("swarai-clone-cfg-{}-{nonce}", std::process::id()));
        let model = root.join("model");
        let script = root.join("clone_worker.py");
        std::fs::create_dir_all(&model).unwrap();
        assert!(validate_clone_paths(&model, &script).is_err());
        std::fs::write(model.join("clone_engine.py"), "# stub").unwrap();
        assert!(validate_clone_paths(&model, &script).is_err());
        std::fs::write(&script, "# stub").unwrap();
        assert!(validate_clone_paths(&model, &script).is_ok());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn end_to_end_clone_worker_synthesis_and_reuse() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("swarai-clone-e2e-{}-{nonce}", std::process::id()));
        let model = root.join("model");
        std::fs::create_dir_all(&model).unwrap();

        let ref_wav = root.join("ref.wav");
        let silence = audio::encode_wav_i16(&vec![0i16; 2400], 24_000);
        std::fs::write(&ref_wav, &silence).unwrap();

        let marker = root.join("loads.txt");
        let engine_py = format!(
            r#"import struct, wave
class CloneEngine:
    def __init__(self, device, threads):
        with open({marker:?}, "a") as f:
            f.write("load\n")
    def synthesize(self, text, lang, reference_wav):
        return (24000, [500] * 2400)
    def save(self, audio, output_path):
        rate, samples = audio
        with wave.open(output_path, "wb") as w:
            w.setnchannels(1)
            w.setsampwidth(2)
            w.setframerate(rate)
            w.writeframes(struct.pack("<" + "h" * len(samples), *samples))
"#,
            marker = marker.to_string_lossy()
        );
        std::fs::write(model.join("clone_engine.py"), engine_py).unwrap();

        let script =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime/clone_worker.py");
        let engine = VoiceCloneEngine::new(&model, "python3", script, 1, 15);
        let opts = SynthesisOptions {
            language: "hi".into(),
            voice: "cloned".into(),
            settings: swarai_core::VoiceSettings::default(),
            output_format: swarai_core::AudioOutputFormat::Ulaw8000,
        };

        let out1 = engine.synthesize_cloned("नमस्ते", &ref_wav, &opts).unwrap();
        let out2 = engine.synthesize_cloned("नमस्ते", &ref_wav, &opts).unwrap();
        assert_eq!(out1.len(), 800); // 100ms @ 8kHz mu-law
        assert_eq!(out1, out2);
        // Persistent warm worker must load model exactly once across requests.
        assert_eq!(std::fs::read_to_string(&marker).unwrap().lines().count(), 1);
        drop(engine);
        let _ = std::fs::remove_dir_all(root);
    }
}
