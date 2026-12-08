# SwarAI — Voice Intelligence Engine

**आवाज़ जो आपकी भाषा समझे।**  
*An India-first, Rust-native voice platform.*

SwarAI is our own lightweight voice technology platform for building, serving and managing natural multilingual voices. It is designed for Hindi, Indian English and Hinglish first, with automatic language switching and a modular path to additional Indian languages.

It is an independent product—not a wrapper around a single speech API and not a clone of another vendor's interface.

## Product principles

- **Resource-first:** small runtime, lazy model loading, bounded memory, CPU-first operation and optional GPU acceleration.
- **Rust-native:** Rust owns the API, orchestration, streaming, audio pipeline, model lifecycle and observability.
- **Model-independent:** speech models are replaceable adapters; no model vendor is hard-wired into the product.
- **India-first:** evaluate real Hindi, Indian English and code-switched Hinglish conversations.
- **Self-hostable:** Windows, Linux and macOS are first-class deployment targets.
- **API-first:** REST and WebSocket interfaces for applications and voice agents.
- **Consent-first:** voice cloning requires explicit speaker permission, provenance and auditable usage controls.

## Initial scope

1. Text-to-speech (TTS), including incremental audio streaming.
2. Speech-to-text (STT), including Hindi-English code-switching.
3. Voice profiles and consent-based voice cloning.
4. Voice design controls: speaking rate, style, emotion and pronunciation where supported by the selected model.
5. Automatic language identification and Hindi/English/Hinglish routing.
6. Developer API, API keys, usage metering and a lightweight studio UI.
7. Integration adapter for our Independent AI Agent Platform, Pipecat, VoiceLink and WACRM.

## Architecture at a glance

```text
Studio / Client SDK / Voice Agents
              |
       REST + WebSocket
              |
       SwarAI Rust API
              |
  Session + Streaming Orchestrator
       /        |         \\
    TTS       STT       Voice Profiles
     |         |              |
  Model adapters / inference backends
              |
      Audio DSP + codecs
```

Rust is the product runtime. Neural inference may use ONNX Runtime, Candle, or a model-specific backend behind stable Rust traits. A model's language coverage, licence, memory use and latency must be verified independently before it becomes a supported engine.

## Resource policy

SwarAI will not load every model into memory. The runtime will:
- load a model only when requested;
- unload idle models under configurable memory pressure;
- support quantized model variants when quality remains acceptable;
- stream chunks instead of buffering full utterances;
- reuse audio buffers and bound queues;
- expose CPU, RAM, model-load time, real-time factor and first-audio latency metrics.

**Quality target:** benchmark against ElevenLabs on our target Indian-language tasks. We will publish measured results, not claim parity without evidence.

## Repository layout

Current workspace:
```text
crates/
  swarai-core/       Shared domain types and engine traits
  swarai-api/        Initial Axum health API
docs/
  ARCHITECTURE.md
  VOICE_REQUIREMENTS.md
  MODEL_EVALUATION.md
  PRODUCT_IDENTITY.md
  DECISIONS.md
  ROADMAP.md
  FACTORY_SERVER_DEPLOYMENT.md
```

Planned crates (added as their interfaces and tests are ready): `swarai-audio`, `swarai-models`, and `swarai-runtime`.

## Quick start

Requires a stable Rust toolchain.

```bash
cargo run -p swarai-api
```

The initial health endpoint is available at `http://127.0.0.1:8787/health`. Set `SWARAI_BIND` to change the bind address.

## Deployment

See [Factory Server Deployment](docs/FACTORY_SERVER_DEPLOYMENT.md) for the Ubuntu Server profile targeting the i5-7500U / 12 GB RAM host. It defines a staged 1 → 2 → 3 call benchmark and explicitly treats concurrency as unvalidated until load tests pass.

## Development status

The repository contains the product specification, a Rust workspace, shared core types and an initial Axum health API. Model selection is deliberately gated on reproducible benchmarks for Hindi, Indian English and Hinglish. The first cross-platform CI run is the compile/test gate. **STT/TTS inference and the Pipecat adapter are not implemented yet.**

See [Architecture](docs/ARCHITECTURE.md), [Voice Requirements](docs/VOICE_REQUIREMENTS.md), [Model Evaluation](docs/MODEL_EVALUATION.md) and [Roadmap](docs/ROADMAP.md).

## Safety and licensing

Every model, model weight, dataset, voice sample and third-party dependency must have its licence and permitted commercial use reviewed separately. Voice cloning must only be enabled for voices with documented consent. Automated calling deployments must comply with applicable telecom, privacy and consent requirements.

## Project

Maintained by **Virencq**. Product name: **SwarAI Voice Intelligence Engine**.
