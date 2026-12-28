# SwarAI Architecture

## 1. Goals

SwarAI is a lightweight, cross-platform voice platform with a Rust-owned runtime. It serves speech capabilities to desktop applications, web clients and telephone agents.

Non-goals for the first milestone:
- training a foundation speech model from scratch;
- bundling every model in the installer;
- requiring Docker, WSL or Python for normal production operation;
- claiming ElevenLabs-equivalent quality before comparative testing.

## 2. Runtime design

### Rust control plane

- Tokio: async scheduling and task supervision.
- Axum: HTTP and WebSocket endpoints.
- Serde: configuration and API types.
- Tracing: structured logs and spans.
- SQLite for single-node development; PostgreSQL adapter for hosted multi-tenant deployments.

### Audio data plane

Use bounded channels and explicit backpressure. Audio is represented internally with a documented sample format, sample rate, channel count and timestamp. Avoid unnecessary copies; use reusable buffers and stream partial output as soon as valid audio is available.

### Inference boundary

Define stable traits rather than binding business logic to one model:

- `SpeechSynthesizer`: provider-neutral synchronous text/language/voice -> validated WAV boundary is implemented in `swarai-core`; the current Mithi adapter implements it. Streaming audio chunks and richer synthesis options remain future work.
- `SpeechRecognizer`: audio input -> normalized transcription result. The provider-neutral Rust contract is implemented in `swarai-core`; streaming partials remain future work.
- `VoiceEmbedder`: optional speaker representation for supported cloning workflows.
- `LanguageDetector`: language/script hints and confidence.
- `ModelProvider`: model metadata, capabilities, load/unload and health.

Inference implementations can use ONNX Runtime, Candle, or an isolated external runtime where a model cannot yet run reliably in Rust. The public application remains Rust-first.

## 3. Model lifecycle

1. Read model manifest and verify checksum/licence metadata.
2. Check platform, backend and memory requirements.
3. Load on demand.
4. Warm up and report readiness.
5. Serve bounded concurrent sessions.
6. Track idle time and memory pressure.
7. Unload safely when configured thresholds are reached.

Do not download model weights silently at runtime. The operator selects and installs approved model packs.

## 4. Language strategy

Initial language modes:
- `hi-IN`: Hindi.
- `en-IN`: Indian English.
- `hi-en-IN`: Hindi-English code-switching (Hinglish).

Auto mode detects the language per utterance or segment and may switch within a conversation. Do not assume script alone determines spoken language. Preserve names, product terms, numbers and technical vocabulary.

## 5. Streaming path

Client audio -> WebSocket ingress -> VAD/segmentation -> STT partials -> application/agent response -> sentence/phrase segmentation -> TTS -> encoded audio chunks -> client.

For telephone use, add a transport adapter for the existing Pipecat/VoiceLink stack. Keep telephony signalling outside the core synthesizer and recognizer.

## 6. API outline

- `GET /health`
- `GET /v1/models`
- `GET /v1/voices`
- `POST /v1/audio/speech`
- `POST /v1/audio/transcriptions`
- `POST /v1/voices` (consent and provenance required)
- `WS /v1/realtime`

API compatibility should be documented and versioned. Do not claim drop-in ElevenLabs compatibility until endpoint semantics and behaviour are implemented and tested.

## 7. Deployment

Supported targets: Windows x64, Linux x64 and macOS. Keep OS-specific audio capture/playback behind adapters. Server deployments should support headless operation.

No mandatory Docker or WSL dependency. Optional packaging may be added later.

## 8. Observability

Record:
- time to first audio;
- real-time factor;
- end-to-end latency;
- CPU and peak resident memory;
- model load and unload duration;
- dropped frames and queue depth;
- language detection confidence;
- per-model quality and error metrics.

Never log raw voice recordings or transcripts by default. Retention and diagnostics must be configurable.
