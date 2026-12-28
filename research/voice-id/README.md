# SwarAI — Voice Intelligence Engine

**आवाज़ जो आपकी भाषा समझे।**  
*An India-first, Rust-native voice platform.*

SwarAI is our lightweight voice technology platform for building, serving and managing natural multilingual voices. It targets Hindi, Indian English and Hinglish. Automatic language switching is a goal, not a verified feature of this build.

It is an independent product—not a wrapper around a single speech API and not a clone of another vendor's interface.

## Product principles

- **Resource-first:** small runtime, lazy model loading, bounded memory, CPU-first operation and optional GPU acceleration.
- **Rust-native:** Rust owns the API, orchestration, streaming, audio pipeline, model lifecycle and observability. Model adapters may run in isolated processes where required.
- **Model-independent:** speech models are replaceable adapters; no model vendor is hard-wired into the product.
- **India-first:** evaluate real Hindi, Indian English and code-switched Hinglish conversations.
- **Self-hostable:** Ubuntu CPU-only is the first release target; desktop operating systems have not been validated for this preview.
- **API-first:** bounded REST endpoints exist now; real-time streaming is a later milestone.
- **Consent-first:** voice cloning requires explicit speaker permission, provenance and auditable usage controls.

## Current development build

- The Rust API serves browser-only Studio at `/`; there is no separate frontend build.
- The [local Flash preview](docs/FLASH_LOCAL_PREVIEW.md) generates WAVs from four candidate voices: Ahana, Vaidehi, Anirban and Nakul. It must be enabled explicitly, stays on loopback, and keeps the production endpoint disabled. It accepts Devanagari Hindi, Latin-script Indian English and mixed-script Hinglish. Roman-only Hinglish and automatic rewriting are not supported by the preview.
- An optional Whisper.cpp adapter accepts PCM WAV. Real recognition and microphone acceptance remain open.
- Model weights are installed separately and are never downloaded by the API. Browser playback speed does not change the downloaded WAV.

Production voices, native listening on the full corpus, factory CPU performance, and the remaining stages are tracked in the [release issue](https://github.com/Virencq/SwarAI/issues/3). The preview is not a production selection.

## Planned architecture

The streaming orchestrator and agent integration shown here are not verified in this build.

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

## Run Studio locally

From the repository root with stable Rust:

```bash
cargo run --locked -p swarai-api
```

Open [Studio](http://127.0.0.1:8787/) or check [API health](http://127.0.0.1:8787/health). This starts the browser interface without an inference model by default. Follow the [Flash setup and local smoke test](docs/FLASH_LOCAL_PREVIEW.md) for the exact model, CPU dependencies and listening test. [.env.example](.env.example) documents the preview settings; Cargo does not automatically read `.env`.

## Audio API

- `POST /v1/audio/speech` defines the four-voice production contract. No available provider on this branch satisfies it.
- `POST /v1/audio/speech/flash-preview` returns a local test WAV only when Flash is configured. Preview mode does not set production readiness.
- `POST /v1/audio/transcriptions` accepts 16-bit PCM WAV. It requires a configured local STT adapter.

See [API requests, limits and errors](docs/AUDIO_API.md).

## Deployment

See docs/FACTORY_SERVER_DEPLOYMENT.md for the Ubuntu Server profile targeting the i5-7500U / 12 GB RAM host. It defines a staged 1 → 2 → 3 call benchmark and explicitly treats concurrency as unvalidated until load tests pass.

## Licensing

See docs/MODEL_LICENSE_REGISTER.md and docs/MODEL_PACK_MITHI_TINY.md. Model weights, voice datasets, tokenizers and third-party dependencies are reviewed separately. Do not use Piper Hindi voice packs in a paid product without resolving their non-commercial dataset terms. Automated voice deployments must disclose AI-generated speech where required and comply with applicable telecom, privacy and consent requirements.

## Development status

See [what runs now and what is still pending](docs/ROADMAP.md#current-release-status). The [release issue](https://github.com/Virencq/SwarAI/issues/3) tracks acceptance. Follow the [asset and dependency review](docs/TTS_FLASH_ASSET_REVIEW.md) before considering redistribution.

## Project

Maintained by **Virencq**. Product name: **SwarAI Voice Intelligence Engine**.
