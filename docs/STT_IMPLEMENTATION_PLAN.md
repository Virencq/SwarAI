# SwarAI STT implementation plan

Status: provider-neutral Rust contract implemented; no inference backend selected or integrated yet.

## 1. First benchmark candidate

Use `ggml-org/whisper.cpp` with the multilingual Whisper `tiny` and `base` checkpoints.

Upstream currently documents approximate runtime memory of 273 MB for tiny and 388 MB for base (not a measurement on our CPU). The model catalogue also lists quantized tiny-q5_1 at 31 MiB and base-q5_1 at 57 MiB on disk; compare their recognition quality before choosing a production default. The original multilingual tiny/base checkpoints are 75/142 MiB on disk.\n\nWhy it is the first candidate:
- CPU-only inference and integer quantization are supported by the upstream runtime.
- Upstream supports Windows, Linux and macOS.
- Hindi is a supported language in multilingual Whisper checkpoints.
- Upstream runtime and original Whisper code/weights declare MIT licensing.
- Tiny/base have a relatively modest disk and memory footprint compared with larger checkpoints.

Do not use `tiny.en` or `base.en` for Hindi. The `.en` checkpoints are English-only. Hindi-English code-switching quality is not established by the language list and must be measured independently.

## 2. Proposed runtime boundary

Keep the public API and orchestration in Rust:
1. Axum receives an audio upload and validates size, media type and duration.
2. Rust normalizes metadata and passes a bounded audio file/stream to the selected recognizer adapter.
3. The recognizer returns the shared `Transcription` contract in `swarai-core`.
4. Rust returns a stable JSON response; raw audio and transcript content are not logged by default.

The provider-neutral contract currently consists of:
- `RecognitionOptions`: language mode, optional prompt and timestamp preference.
- `Transcription`: full text, detected language, segments, duration and model identifier.
- `TranscriptSegment`: start/end milliseconds, text, optional language and optional confidence.
- `SpeechRecognizer`: synchronous inference boundary. CPU-bound implementations must be called from Tokio's blocking executor.

## 3. Backend integration decision

Preferred first implementation: a supervised, persistent `whisper.cpp` runtime with one model loaded for repeated requests. Evaluate two implementation paths before committing:
- `whisper-server` managed as a child process with a loopback-only listener and strict lifecycle/readiness supervision.
- A small native C ABI shim around the upstream C API, called by Rust and built per supported target.

Do not start one CLI process per transcription: repeated model loading is wasteful on the i5 CPU. Do not expose the inference listener on a public interface. The Rust API must remain the only externally reachable service.

Choose the integration path only after verifying current upstream interfaces, Windows build feasibility and packaging. Pin an upstream release/commit; do not track a floating branch in production.

## 4. Audio ingress validation (implemented)

The shared Rust core now exposes `validate_pcm_wav`. It checks the RIFF/WAVE container, walks chunk boundaries safely, validates PCM format metadata, and rejects unsupported or oversized inputs before inference.

Current accepted format:
- Uncompressed PCM (format code 1), signed 16-bit samples.
- Mono or stereo.
- 8–48 kHz sample rate.
- Caller-supplied maximum byte size and duration.
- Rejects truncated chunks, inconsistent byte-rate/block-align metadata, duplicate format/data chunks and empty/over-duration audio.

This is a deliberately narrow first contract. MP3, M4A, float WAV, multichannel and streaming frames are not accepted. API ingress must call this validator before dispatching to a model worker.

## 5. Initial API contract

Target endpoint: `POST /v1/audio/transcriptions`.

Initial accepted input:
- WAV PCM 16-bit mono or stereo, 16 kHz preferred.
- A documented maximum upload size and maximum duration.
- Optional language mode: `auto`, `hindi_in`, `english_in`, `hinglish_in`.
- Optional prompt/context hint and timestamp preference.

Reject malformed, oversized and unsupported audio with structured errors. Avoid implicit conversion through an unbounded temporary file. Add MP3/M4A/telephone codecs only after selecting and packaging a cross-platform decoder.

## 6. Language policy

- Hindi: allow explicit Hindi mode and automatic detection.
- Indian English: allow explicit English mode; evaluate Indian names, accents and product vocabulary.
- Hinglish: retain mixed-script/code-switched text; do not force translation or rewrite Hindi into English.
- Auto: report the provider's detected language honestly. If segment-level language identification is unavailable, do not fabricate per-segment labels.
- Confidence is optional. Never synthesize confidence values when the backend does not expose calibrated confidence.

## 7. Benchmark gate

Build a small consented evaluation set with representative:
- Hindi speech in Devanagari.
- Indian English with regional accents.
- Hinglish with both Devanagari and Latin-script words.
- Telephone-bandwidth audio, background noise and realistic speaking rates.
- Factory product names, model numbers, dimensions, amounts and dates.

Measure on the actual i5-7500U / 12 GB CPU-only server:
- model load time and peak RSS;
- real-time factor and end-to-end latency;
- CPU utilization and temperature/throttling;
- word error rate for English/Hinglish and character error rate for Hindi;
- proper-noun, number and code-switch preservation.

Benchmark tiny and base under the same conditions. Do not claim real-time performance until the sustained workload proves it. Do not use non-consensual recordings.

## 8. Commercial release gate

Before bundling or redistributing:
- Pin the whisper.cpp revision and exact model checkpoint.
- Retain MIT notices and verify converted model provenance/checksums.
- Audit ggml and all build/runtime dependencies.
- Document third-party notices and model installation instructions.
- Verify the intended commercial distribution model with the exact pinned artefacts.

The current decision is **benchmark candidate only**, not production approval.
