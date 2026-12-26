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

- Rust workspace with shared core types (`swarai-core`), model adapters (`swarai-models`), and Axum REST/WebSocket API (`swarai-api`).
- ElevenLabs-compatible and SwarAI-native API surface:
  - Models (`GET /v1/models`)
  - Voices & consent-first custom profiles (`GET/POST/DELETE /v1/voices`, `POST /v1/voices/add`, `GET/POST /v1/voices/{voice_id}/settings`)
  - Pronunciation dictionaries (`GET/POST/DELETE /v1/pronunciation-dictionaries`)
  - TTS with sentence-level streaming and multi-format output (`POST /v1/audio/speech`, `POST /v1/text-to-speech/{voice_id}`, `POST /v1/text-to-speech/{voice_id}/stream`, `WS /v1/text-to-speech/{voice_id}/stream-input`, `WS /v1/realtime`)
  - STT (`POST /v1/audio/transcriptions` raw WAV, `POST /v1/speech-to-text` raw WAV or multipart/form-data)
  - Optional constant-time API key auth (`SWARAI_API_KEYS`), usage & subscription telemetry (`GET /v1/usage`, `GET /v1/user/subscription`, `GET /metrics`)
- Efficiency features built in pure Rust (zero FFmpeg requirement):
  - Bounded byte-budget LRU + TTL synthesis cache with zero-copy `Bytes` hits and singleflight coalescing
  - Devanagari/Latin sentence chunking for low Time-To-First-Audio (TTFA) streaming
  - Automatic Hindi / Indian English / Hinglish language detection and mixed-script span routing
  - Pure-Rust PCM WAV, linear resampling (8/16/22.05/24 kHz), pitch/speed DSP, silence trimming, click-free concatenation, and ITU-T G.711 μ-law 8 kHz telephony output
  - Configurable persistent Mithi Tiny worker pool (`SWARAI_TTS_CONCURRENCY`), optional RAM-backed scratch dir (`/dev/shm` default on Linux), optional queue wait (`SWARAI_TTS_QUEUE_WAIT_MS`), and thin-LTO release profile
- Experimental Mithi Tiny process adapter for local CPU TTS and optional supervised loopback Whisper.cpp HTTP adapter for STT.
- Model weights are installed separately; the API does not silently download them.
- Single-file, zero-build **SwarAI Studio** UI served at `/` with tabs for TTS, STT, Voices & Consent Cloning, Pronunciation Dictionaries, and live Models & Metrics telemetry.

The TTS adapter is not yet a finished voice product. Mithi Tiny is compact and commercially permissive under its declared Apache-2.0 model licence, but has flatter prosody than larger systems, limited voices, no native Hinglish model weights, and no published MOS evaluation. Custom voice profiles currently apply DSP settings layered on built-in voices with explicit consent and SHA-256 sample provenance (`cloning_backend: "dsp_profile"`) until a neural speaker-embedding backend is configured. Peak RAM, latency and real-time factor remain unmeasured on the factory server.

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

The health endpoint is available at http://127.0.0.1:8787/health. Set SWARAI_BIND to change the bind address. Without SWARAI_MITHI_DIR, the speech endpoint reports that TTS is not configured.

## API

See [docs/AUDIO_API.md](docs/AUDIO_API.md) for the complete REST, streaming, WebSocket, auth, error-envelope, and environment-variable contract.

## Deployment

See docs/FACTORY_SERVER_DEPLOYMENT.md for the Ubuntu Server profile targeting the i5-7500U / 12 GB RAM host. It defines a staged 1 → 2 → 3 call benchmark and explicitly treats concurrency as unvalidated until load tests pass.

## Licensing

See docs/MODEL_LICENSE_REGISTER.md and docs/MODEL_PACK_MITHI_TINY.md. Model weights, voice datasets, tokenizers and third-party dependencies are reviewed separately. Do not use Piper Hindi voice packs in a paid product without resolving their non-commercial dataset terms. Automated voice deployments must disclose AI-generated speech where required and comply with applicable telecom, privacy and consent requirements.

## Development status

SwarAI now exposes the full voice-platform API surface (TTS, sentence streaming, WebSocket stream-input, STT raw + multipart, voices, consent profiles, pronunciation dictionaries, models, auth, caching, metrics, and Studio UI). Neural zero-shot voice cloning weights, real-model Hindi/Indian-English/Hinglish quality evaluations, Pipecat adapter, multi-tenant PostgreSQL persistence, TLS termination, and target-host benchmarks remain open.

See docs/ARCHITECTURE.md, docs/AUDIO_API.md, docs/VOICE_REQUIREMENTS.md, docs/MODEL_EVALUATION.md, docs/ROADMAP.md, docs/STT_IMPLEMENTATION_PLAN.md and docs/MODEL_LICENSE_REGISTER.md.

## Project

Maintained by **Virencq**. Product name: **SwarAI Voice Intelligence Engine**.
