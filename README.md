# SwarAI — Voice Intelligence Engine

**आवाज़ जो आपकी भाषा समझे।**  
*An India-first, Rust-native voice platform.*

SwarAI is our lightweight voice technology platform for building, serving and managing natural multilingual voices. It is designed for Hindi, Indian English and Hinglish first, with automatic language switching and a modular path to additional Indian languages.

It is an independent product—not a wrapper around a single speech API and not a clone of another vendor's interface.

## Product principles

- **Resource-first:** small runtime, lazy model loading, bounded memory, CPU-first operation and optional GPU acceleration.
- **Rust-native:** Rust owns the API, orchestration, streaming, audio pipeline, model lifecycle and observability. Model adapters may run in isolated processes where required.
- **Model-independent:** speech models are replaceable adapters; no model vendor is hard-wired into the product.
- **India-first:** evaluate real Hindi, Indian English and code-switched Hinglish conversations.
- **Self-hostable:** Windows, Linux and macOS are first-class deployment targets.
- **API-first:** REST and WebSocket interfaces for applications and voice agents.
- **Consent-first:** voice cloning requires explicit speaker permission, provenance and auditable usage controls.

## Current implementation

- The Rust API serves the browser-only Studio at `/`. The Studio uses the four-slot product API, displays whether the model is configured, and does not substitute legacy voices. Playback speed previews do not modify the downloaded WAV.
- Rust workspace with shared core types and Axum API.
- Experimental Mithi Tiny process adapter for local CPU TTS.
- Provider-neutral Rust speech-recognition contract plus an optional Whisper.cpp process adapter and HTTP inference client. The Axum application initializes this backend when both executable and model paths are configured; actual model inference and recognition quality remain unverified.
- Deterministic transcript-language routing in `swarai-core` for Devanagari Hindi, English, mixed-script Hinglish and a conservative Roman-Hindi vocabulary. This is post-STT text classification, not acoustic language identification.
- POST /v1/audio/speech returns WAV audio for Hindi (hi) or English (en), with charvi and satvik voices.
- One synthesis at a time by default, with a bounded text length and configurable CPU thread count.
- Model weights are installed separately; the API does not silently download them.

The TTS adapter is not yet a finished voice product. Mithi Tiny is compact and commercially permissive under its declared Apache-2.0 model licence, but has flatter prosody than larger systems, limited voices, no native Hinglish mode and no published MOS evaluation. Peak RAM, latency and real-time factor remain unmeasured on the factory server.

## Initial product scope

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
       /        |         \
    TTS       STT       Voice Profiles
     |         |              |
  Model adapters / inference backends
              |
      Audio DSP + codecs
```

## Quick start

Requires a stable Rust toolchain. For the experimental TTS model pack and Python environment, follow docs/MODEL_PACK_MITHI_TINY.md.

```bash
cargo run -p swarai-api
```

Open the Studio at http://127.0.0.1:8787/. The health endpoint is available at http://127.0.0.1:8787/health. Set SWARAI_BIND to change the bind address. Without SWARAI_MITHI_DIR, the speech endpoint reports that TTS is not configured.

## API

POST /v1/audio/speech returns a WAV file. Supported language values are currently hi and en; supported voices are charvi and satvik.

POST /v1/audio/transcriptions accepts a raw PCM WAV body (16-bit, mono/stereo, 8–48 kHz, maximum 25 MiB / 10 minutes). Use `X-SwarAI-Language: auto|hindi_in|english_in|hinglish_in` and optional `X-SwarAI-Prompt` headers. The endpoint validates audio and request options. It returns `503 stt_not_configured` when no Whisper backend is configured; when configured, it dispatches inference through the local adapter. See [docs/AUDIO_API.md](docs/AUDIO_API.md) for the full contract.

## Deployment

See docs/FACTORY_SERVER_DEPLOYMENT.md for the Ubuntu Server profile targeting the i5-7500U / 12 GB RAM host. It defines a staged 1 → 2 → 3 call benchmark and explicitly treats concurrency as unvalidated until load tests pass.

## Licensing

See docs/MODEL_LICENSE_REGISTER.md and docs/MODEL_PACK_MITHI_TINY.md. Model weights, voice datasets, tokenizers and third-party dependencies are reviewed separately. Do not use Piper Hindi voice packs in a paid product without resolving their non-commercial dataset terms. Automated voice deployments must disclose AI-generated speech where required and comply with applicable telecom, privacy and consent requirements.

## Development status

SwarAI now has an experimental offline TTS adapter and an optional Whisper.cpp STT adapter behind a bounded WAV API. Actual inference, Hindi/Indian-English/Hinglish quality, real-time streaming, robust model lifecycle recovery, authentication, API keys, metering, Studio UI, Pipecat adapter, security hardening and target-host benchmarks remain open.

See docs/ARCHITECTURE.md, docs/AUDIO_API.md, docs/VOICE_REQUIREMENTS.md, docs/MODEL_EVALUATION.md, docs/ROADMAP.md, docs/STT_IMPLEMENTATION_PLAN.md and docs/MODEL_LICENSE_REGISTER.md.

## Project

Maintained by **Virencq**. Product name: **SwarAI Voice Intelligence Engine**.
