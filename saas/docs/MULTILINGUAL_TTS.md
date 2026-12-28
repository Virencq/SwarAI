# Single-model multilingual phone profile

## Design and scope

The opt-in `mithi-edge` selection loads one Mithi v1 Edge CPU checkpoint and
uses the same process, Charvi/Satvik voice ID and weights across languages.
The API's language router is deterministic Unicode-script logic, not a separate
ML language-ID model. The existing Kokoro, Mithi Tiny and Indic selections
remain available for startup rollback. No alternate Kokoro voice worker is
permitted in the Edge selection; Omnilingual STT is selected separately, and
a parallel native English Zipformer STT worker is disabled/rejected.

| Language | Edge route | Verification |
|---|---|---|
| English, Hindi, Bengali, Gujarati, Kannada, Malayalam, Marathi, Odia, Punjabi, Tamil, Telugu | Supported by upstream, adapter/routing implemented | Model weights and target-host voice quality/latency require validation |
| Hinglish and other regional + English mixtures | Same model and voice, native/Latin script spans synthesized in order | Not native code-switch generation; listen for discontinuities |
| Assamese, Bodo, Dogri, Kashmiri, Konkani, Maithili, Manipuri, Nepali, Sanskrit, Santali, Sindhi, Urdu | Explicit unsupported-language error | Planned; no additional model loaded |

Roman-only regional writing requires the native script; normal English text
is accepted. Auto-detection uses script and limited common Marathi/Hindi
cues. Devanagari and Bengali scripts are shared, so AgentOS should pass
an explicit known language when available. An explicit unsupported code or
unrecognized alphabet is never defaulted to English. Roman-only languages
without distinctive cues cannot be reliably distinguished from English.
The caller may switch the requested language on every HTTP request without
service restart.

Sources reviewed: [Mithi v1 Edge](https://huggingface.co/Oomni/mithi-v1-edge)
declares Apache-2.0, 47.6M parameters, approximately 39 MB weights and
all 11 listed languages with 10 voices. SwarAI intentionally exposes two
stable voices only. Mithi Tiny has smaller weights but quality tradeoffs.
[IndicF5](https://huggingface.co/ai4bharat/IndicF5) declares MIT and covers
Assamese but not English, requires permitted reference audio and is gated.
[Indic-Speak](https://huggingface.co/bodhan-ai/indic-speak) has broader
coverage but a multi-billion-parameter model and different terms; it is
not selected for the factory CPU. Published weight sizes are not process
RAM or throughput. Retain upstream license and attribution; review each
dependency and voice provenance before commercial release.

## Native Windows installation

Install 64-bit Python 3.12 (recommended) or 3.11 first. Misaki 0.9.4 is incompatible with Python 3.13. Check installed interpreters with `py -0p`. The installer chooses 3.12 before 3.11, validates the existing virtual environment, and preserves an incompatible `.venv-edge` directory under a timestamped backup name before recreating it. Once the new install succeeds, the backup can be deleted to reclaim space. Optional `-PythonExe C:\path\to\python.exe` selects an explicit compatible interpreter for creating the environment.

Both installers use a shared CPU-only PyTorch 2.9.1 constraint. Newer unpinned builds can fail during English tokenizer setup with `AttributeError: module 'torch.jit' has no attribute 'script'` because spaCy's curated-transformers dependency needs that API. If this occurs in an otherwise compatible environment, pull the updated installer and rerun it; it replaces the incompatible PyTorch package without deleting the virtual environment or model files. The installer verifies TorchScript, spaCy import, dependency consistency, and tokenizer loading before model validation. The CPU wheel is available for the supported Python versions on Windows and Linux x86-64; other architectures are not covered by this pin.

Stop the running SwarAI console with Ctrl+C. From the repository root:

```powershell
.\tools\install-edge.ps1
.\tools\install-sherpa.ps1 -STT omnilingual -SkipTTS
$env:SWARAI_TTS_ENGINE = 'mithi-edge'
$env:SWARAI_STT_ENGINE = 'omnilingual'
$env:SWARAI_KOKORO_BETA_ENABLED = 'false'
$env:SWARAI_SHERPA_STT_DIR = Join-Path $PWD 'models\omnilingual'
.\Start-SwarAI.ps1 -RequireSTT
```

If Omnilingual is already installed, skip its install command. Edge model
installation is explicit; installer resolves a repository revision, records
the SHA and individual artifact hashes, then generates 22 real WAV samples
(two voices in 11 languages) before persisting its manifest. Use
`-Revision <reviewed commit SHA>` to reproduce an installation. Listen to
`models/mithi-edge/samples`, especially phone-number, medical, quantity,
currency and mixed-language readback. Preserve your existing database,
operator key, and startup settings. After acceptance, stop and launch
with `-RequireSTT -SaveConfiguration` to persist the profile.

## Linux CPU setup

Install Python 3.12 or 3.11 and its venv package before running the installer.

```bash
bash tools/install-edge.sh
python3 -m venv .venv-sherpa
.venv-sherpa/bin/pip install sherpa-onnx numpy huggingface_hub
.venv-sherpa/bin/python -c 'from huggingface_hub import snapshot_download; snapshot_download("csukuangfj/sherpa-onnx-omnilingual-asr-1600-languages-300M-ctc-int8-2025-11-12",local_dir="models/omnilingual",allow_patterns=["model.int8.onnx","tokens.txt","LICENSE","README.md"])'
export SWARAI_TTS_ENGINE=mithi-edge SWARAI_STT_ENGINE=omnilingual
export SWARAI_EDGE_DIR="$PWD/models/mithi-edge"
export SWARAI_EDGE_PYTHON="$PWD/.venv-edge/bin/python"
export SWARAI_EDGE_MANIFEST="$SWARAI_EDGE_DIR/swarai-manifest.json"
export SWARAI_EDGE_WORKER="$PWD/runtime/mithi_edge_worker.py"
export SWARAI_SHERPA_STT_DIR="$PWD/models/omnilingual"
export SWARAI_SHERPA_PYTHON="$PWD/.venv-sherpa/bin/python"
export SWARAI_SHERPA_WORKER="$PWD/runtime/sherpa_worker.py"
export SWARAI_KOKORO_BETA_ENABLED=false SWARAI_TTS_IDLE_SECS=0
unset SWARAI_NATIVE_STT_DIR
cargo run --release -p swarai-api
```

Keep existing auth configuration in production. The API binds to loopback;
do not expose it directly to public networks. Both workers default to two
CPU threads; actual concurrency is bounded by one speech slot per stage.
Optional native streaming English STT is not the Omnilingual decoder;
Omnilingual remains utterance-based. Its transcript language metadata is
a heuristic based on text, not an acoustic language probability.

## AgentOS HTTP compatibility

Continue using speech-scoped bearer keys, the same `swarai-tts` model ID
and `POST /v1/audio/speech`. Example:

```json
{
  "model": "swarai-tts",
  "voice": "charvi",
  "language": "ta",
  "input": "வணக்கம், உங்களுக்கு எந்த வகையான OT table வேண்டும்?",
  "response_format": "pcm",
  "sample_rate": 8000,
  "stream": true
}
```

`stream` is optional and defaults to false. WAV remains compatible; PCM
is signed 16-bit little-endian mono (8–48 kHz). Incremental PCM uses short
phrase/span synthesis plus bounded HTTP backpressure, not native streaming
inside Mithi. The server waits for first audio before returning 200; a
subsequent model failure terminates the stream. Client should not buffer
the entire body before playback. Stop playback and close the HTTP response
immediately on barge-in; a cancelled active inference reaps its worker
within the cancellation polling interval plus OS cleanup, which may
require one cold reload next time. Successful normal language switches
never reload the model. No text/audio from calls is cached across tenants.

Pass language from the current utterance, not a fixed English session.
If the recognizer cannot disambiguate the script, ask or use session
preference. In the AgentOS system prompt include:

> Answer in the customer's latest language. Keep Indian regional words in
> their native script and English product names in Latin script. Never
> translate every reply to English. For shared-script languages, send the
> caller's explicit preferred language to TTS. If unsupported, ask which
> available language the customer prefers. Keep turns brief and natural.

This repository does not modify the separate AgentOS client; enable PCM
stream consumption and the language parameter in that client's adapter.

Discover `GET /v1/audio/languages`, `GET /v1/audio/models`, `GET /v1/voices`,
`GET /health` and `GET /ready`. Language/model/voice, inference timing and
status are logged without customer text. Operator-only
`GET /v1/metrics/tts` contains bounded per-language elapsed/first-audio
windows. TTF audio in server metrics means bytes produced, not sound
played at the customer handset.

## Acceptance and benchmark

```powershell
$env:SWARAI_API_KEY = 'your speech-scoped key'
python tools/benchmark_multilingual_tts.py --repeats 3 --out edge-phone-results.json
python tools/benchmark_multilingual_tts.py --languages en --wav --out edge-en-results.json
```

Run the same English WAV benchmark with Kokoro selected before switching
to compare speed and listen for English quality regression. No paid API is
used. Compare median/p95 client first byte and total latency, real-time
factor, errors, process + child RSS and CPU under 1, 2, 3 call workloads.
The sub-500ms first-audio target remains an acceptance criterion, not a
measured claim. The tests in this repository exercise model reuse and
protocol with fake model modules; they do not measure naturalness, actual
model latency, RAM, CPU, or target hardware call capacity.

## Rollback

Stop service, set `SWARAI_TTS_ENGINE=kokoro` and restart with the existing
Kokoro model. No account, model pack, API key or identity database is
removed. Kokoro remains English-only in the script-aware speech API.
