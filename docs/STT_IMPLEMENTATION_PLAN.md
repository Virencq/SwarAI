# SwarAI STT implementation plan

Status: provider-neutral Rust contract, optional Whisper.cpp process supervisor, bounded HTTP inference client and Axum application activation are implemented in source. Build, runtime inference, model-pack licensing and target-host quality/performance remain unverified.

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

Preferred first implementation: supervise the upstream `whisper-server` as a persistent child process with one multilingual model loaded for repeated requests. The official server exposes `POST /inference` using multipart `file` and supports JSON responses, language selection (`auto` or a language code), prompts and timestamps. This avoids writing and maintaining a C ABI bridge in the first iteration. Evaluate the native C API only if the HTTP subprocess boundary proves inadequate:
- `whisper-server` managed as a child process with a loopback-only listener and strict lifecycle/readiness supervision.
- A small native C ABI shim around the upstream C API, called by Rust and built per supported target.

Do not start one CLI process per transcription: repeated model loading is wasteful on the i5 CPU. Bind the inference server explicitly to `127.0.0.1`, use an OS-assigned or configured private port, and never expose its unauthenticated upload endpoint publicly. The Rust API must remain the only externally reachable service. Do not enable the upstream `--convert` option initially; it introduces an FFmpeg dependency and a larger upload-decoding attack surface. Accept validated PCM WAV only in the first release.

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


## 9. Verified upstream integration interface

The current upstream server documentation describes:
- `whisper-server --host 127.0.0.1 --port PORT --model MODEL --threads N --no-gpu`.
- `POST /inference` with multipart form field `file`; `response_format=json` is supported.
- Optional `language` (including `auto`) and `prompt` form fields.
- `/load` can change the loaded model; SwarAI should not expose or use it for tenant-driven model changes in the initial single-model deployment.
- The upstream server is an example service; its documentation warns to validate uploaded files and not run it with administrative privileges.

Implementation implications:
1. Rust starts the server with an explicit loopback bind and verifies readiness before accepting STT work.
2. Rust makes requests only to the loopback endpoint, with strict connect and total-request deadlines.
3. A single Rust semaphore bounds transcription concurrency to one initially.
4. On child exit, malformed response or timeout, terminate and reap the child; subsequent requests may restart it.
5. Never expose the server port through firewall, reverse proxy or public bind.
6. Parse upstream JSON into the stable `Transcription` schema; only populate language/timestamps actually returned by the selected response format.

Official upstream references:
- https://github.com/ggml-org/whisper.cpp/tree/master/examples/server
- https://github.com/ggml-org/whisper.cpp/blob/master/examples/server/README.md


## 10. Provider response normalization (implemented)

`swarai-models::parse_whisper_verbose_json` now maps the upstream `verbose_json` response into the shared `swarai_core::Transcription` type. It validates finite, non-negative, ordered segment timestamps and preserves provider language codes without relabeling generic English as Indian English or claiming segment-level Hinglish detection. Confidence remains absent because this response mapping does not provide a calibrated confidence value.

This is a parser/adapter milestone only. It does not launch `whisper-server`, upload audio, implement the HTTP client, or expose the transcription API.


## 11. Provider response safety bounds (implemented)

The verbose JSON parser rejects transcript text above 1,000,000 UTF-8 bytes, more than 20,000 segments, language tags above 32 bytes, durations above 24 hours, non-finite/negative/reversed timestamps, and segments extending beyond the reported duration (with a 50 ms rounding tolerance). These are defensive adapter limits, not product upload limits. The HTTP client must separately cap response-body bytes before JSON deserialization.


## 10. Local server launch configuration (implemented)

The model adapter now provides `WhisperServerConfig`:
- Requires explicit existing local paths for the `whisper-server` executable and model file.
- Uses `127.0.0.1` unconditionally; there is no environment override for the bind host.
- Defaults to port 18080 and two CPU threads; thread count is clamped to 1–4.
- Builds an argument vector with `std::process::Command`; it does not invoke a shell.
- Forces `--no-gpu` and discards stdin/stdout while forwarding diagnostics to stderr.
- Does not download binaries or model weights.

Environment:
- `SWARAI_WHISPER_SERVER_BIN`: absolute path to the locally installed server executable.
- `SWARAI_WHISPER_MODEL`: absolute path to the multilingual model file.
- `SWARAI_WHISPER_PORT`: optional local port, default 18080.
- `SWARAI_WHISPER_THREADS`: optional CPU thread count, default 2, accepted range 1–4.

The adapter now also provides a `WhisperServer` process owner. `WhisperServer::start` refuses an already-listening configured port, starts the explicit command, checks for early child exit, waits up to a caller-supplied deadline for the loopback TCP listener, and kills/reaps the child on timeout or drop. The startup deadline is clamped to 1–600 seconds. This is TCP-listener readiness only: it does not prove that model loading is complete or that `/inference` works. The bounded HTTP inference client and `SpeechRecognizer` implementation are present in source; see sections 13–14. They have not been runtime-verified against an installed Whisper binary/model.

Upstream release reference: whisper.cpp v1.9.6 (released 23 November 2026). Pin and audit the exact release and submodule revisions before packaging. The upstream server source documents `--host`, `--port`, `--threads`, `--model` and `--no-gpu`; its upload route accepts multipart field `file` and supports `verbose_json`. No inference call has been made by SwarAI yet.


## 12. Bounded response-body parser (implemented)

swarai-models exposes MAX_WHISPER_RESPONSE_BYTES (1 MiB) and parse_whisper_verbose_json_bytes. The byte-oriented entry point rejects oversized buffers and invalid UTF-8 before invoking JSON deserialization. The existing string parser enforces the same limit for callers that already hold a string.

The future HTTP transport must still enforce the limit while reading from the socket (read no more than limit + 1 bytes); rejecting after an unbounded body has already been buffered is not sufficient by itself. This parser boundary is consumed by the bounded HTTP client described in section 13.


## 13. Bounded HTTP inference transport (implemented; not runtime-verified)

`swarai-models::WhisperRecognizer` owns a `WhisperServer` for its lifetime and uses a blocking reqwest client to POST multipart WAV audio to the private `/inference` endpoint. It requests `verbose_json`, maps SwarAI language modes to Whisper identifiers (Hinglish is sent as `auto`; Whisper's dominant language label is not treated as segment-level code-switch detection), forwards an optional prompt, applies connect and total request timeouts, and reads at most 1 MiB + 1 byte before parsing.

The adapter revalidates PCM WAV input at its own boundary. This is intentionally redundant with API ingress validation because the model adapter is also a public Rust interface. The adapter does not yet restart the child after an inference failure, expose a health/readiness endpoint, or activate itself in the Axum application. The process listener check remains weaker than a model-loaded readiness probe. No actual Whisper server/model has been run by this change.

Commercial packaging remains blocked on pinning the exact whisper.cpp source revision, model file checksum/provenance, and all dependency notices. The reqwest transport dependency must also be included in the release dependency licence inventory.
