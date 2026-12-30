# SwarAI — Voice Intelligence Engine

**आवाज़ जो आपकी भाषा समझे।**  
*An India-first, Rust-native voice platform.*

SwarAI is our lightweight voice technology platform for building, serving and managing natural multilingual voices. It is designed for Hindi, Indian English and Hinglish first, with automatic language switching and a modular path to additional Indian languages.

It is an independent product—not a wrapper around a single speech API and not a clone of another vendor's interface.

## Main branch: choose the service profile

All ongoing development belongs on `main`. The two previously divergent APIs are kept as separate Cargo workspaces so that the existing modular API is not replaced by incompatible SaaS routes or authentication.

| Profile | Start | Purpose |
|---|---|---|
| SaaS / AgentOS | `./Start-SwarAI.ps1 -RequireSTT` (Windows PowerShell) | Kitten Pico TTS and Faster-Whisper Small INT8 STT, persistent customer keys, registration, admin, utterance-based realtime and optional WebRTC |
| Modular API | `cargo run -p swarai-api` | Existing modular API, caching, voice cloning and compatible streaming endpoints |
| Voice ID research | See [research/voice-id/README.md](research/voice-id/README.md) | Experimental speech and pronunciation evaluation, not a production service |

The Windows SaaS launcher defaults to Kitten Pico (English/Hindi INT4 ONNX). Install and verify it once with `./tools/install-kitten.ps1`; see [Kitten Pico setup](docs/KITTEN_PICO.md).

**Windows production install:** run `tools/install-kitten.ps1` and `tools/install-faster-whisper.ps1` once, then `Start-SwarAI.ps1 -RequireSTT`. The production launcher no longer selects the legacy Mithi, Kokoro, Indic, whisper.cpp, Zipformer or Omnilingual engines. Existing accounts, secrets, locally installed model packs, and the independent modular workspace are retained. The existing AgentsOS STT service is not managed by this launcher.

Only run one service on port 8787 at a time. The root Windows startup script builds `saas/Cargo.toml` while retaining the original project-local models, worker paths and LOCALAPPDATA state. For SaaS API details use [saas/README.md](saas/README.md); for its live smoke checks use `python saas/scripts/smoke_api.py --help`. The root documentation below describes the modular API.

See [docs/BRANCH_CONSOLIDATION.md](docs/BRANCH_CONSOLIDATION.md) for the branch map, limitations and local verification commands.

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
- Experimental Mithi Tiny process adapter for local CPU TTS, pluggable persistent zero-shot voice-cloning worker (`runtime/clone_worker.py` via `SWARAI_CLONE_DIR`), and optional supervised loopback Whisper.cpp HTTP adapter for STT.
- Model weights are installed separately; the API does not silently download them.
- Single-file, zero-build **SwarAI Studio** UI served at `/` with tabs for TTS (with session history/replay and in-browser PCM/μ-law playback), Realtime WS streaming tester, STT, Voices & Consent Cloning, Pronunciation Dictionaries, and live Models & Metrics telemetry.
- Dependency-free evaluation and benchmark tooling: TTS latency/cache/TTFA benchmark (`tools/benchmark_tts.py`) and offline STT evaluation CLI (`tools/evaluate_stt.py`).

### Current reality check (pre-production)

- **Mithi Tiny (CPU baseline):** compact and commercially permissive under its declared Apache-2.0 model licence, but has flatter prosody, limited voices, no native Hinglish weights, and no published MOS evaluation.
- **Voice cloning (`SWARAI_CLONE_DIR`):** the Rust supervision adapter, consent/SHA-256 provenance tracking, `0600` sample storage (`SWARAI_DATA_DIR/voice_samples/`), and immediate sample revocation on delete are implemented, but no concrete `clone_engine.py` model pack is bundled yet. Profiles use `neural_zero_shot` only when both `SWARAI_CLONE_DIR` and `SWARAI_DATA_DIR` are configured with a stored sample; otherwise they use `cloning_backend: "dsp_profile"`.
- **Audio DSP:** `apply_pitch_and_speed()` currently uses playback-rate resampling (pitch changes alter duration) and 8 kHz μ-law downsampling has no anti-aliasing filter yet. See [docs/LAUNCH_AND_LICENSING_PLAN.md](docs/LAUNCH_AND_LICENSING_PLAN.md) for the full audit and 14-day sellable demo plan.
- **Benchmarks:** peak RAM, TTFA, latency, and real-time factor remain unmeasured on target hardware.

## Initial product scope

1. Text-to-speech (TTS), including incremental audio streaming.
2. Speech-to-text (STT), including Hindi-English code-switching.
3. Voice profiles and consent-based voice cloning.
4. Voice design controls: speaking rate, style, emotion and pronunciation where supported by the selected model.
5. Automatic language identification and Hindi/English/Hinglish routing.
6. Developer API, API keys, usage metering and a lightweight studio UI.
7. Integration adapters for **Orbito**, **AgentsOS**, **WACRM**, Pipecat, and VoiceLink.

## Architecture at a glance

```text
Studio / Orbito / WACRM / AgentsOS / Voice Agents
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

Requires a stable Rust toolchain. For the experimental TTS model pack and Python environment, follow [docs/MODEL_PACK_MITHI_TINY.md](docs/MODEL_PACK_MITHI_TINY.md).

```bash
cargo run -p swarai-api
```

The health endpoint is available at `http://127.0.0.1:8787/health`. Set `SWARAI_BIND` to change the bind address. Without `SWARAI_MITHI_DIR`, the speech endpoint reports that TTS is not configured.

## API

See [docs/AUDIO_API.md](docs/AUDIO_API.md) for the complete REST, streaming, WebSocket, auth, error-envelope, and environment-variable contract.

## Deployment

See [docs/FACTORY_SERVER_DEPLOYMENT.md](docs/FACTORY_SERVER_DEPLOYMENT.md) for the Ubuntu Server profile targeting the i5-7500U / 12 GB RAM host. It defines a staged 1 → 2 → 3 call benchmark and explicitly treats concurrency as unvalidated until load tests pass.

## Licensing & launch strategy

No repository `LICENSE` file has been added yet while SwarAI remains private. See [docs/LAUNCH_AND_LICENSING_PLAN.md](docs/LAUNCH_AND_LICENSING_PLAN.md) for the recommended **open-core split** (Apache-2.0 runtime + proprietary multi-tenant cloud/enterprise layer), pipeline audit, and monetization plan.

See [docs/MODEL_LICENSE_REGISTER.md](docs/MODEL_LICENSE_REGISTER.md) and [docs/MODEL_PACK_MITHI_TINY.md](docs/MODEL_PACK_MITHI_TINY.md) for third-party weight terms. Model weights, voice datasets, tokenizers and third-party dependencies are reviewed separately. Do not use Piper Hindi voice packs or non-commercial cloning models (e.g., XTTS-v2 CPML) in a paid product without resolving commercial rights. Automated voice deployments must disclose AI-generated speech where required and comply with applicable telecom, privacy and consent requirements.

## Development status

SwarAI exposes the full voice-platform API surface (TTS, sentence streaming, WebSocket stream-input, STT raw + multipart, voices, consent profiles, sample revocation, pronunciation dictionaries, models, auth, caching, metrics, and Studio UI). A concrete `clone_engine.py` model pack, anti-aliased telephony resampling, real-model Hindi/Indian-English/Hinglish quality evaluations, Pipecat adapter, multi-tenant PostgreSQL persistence, TLS termination, and target-host benchmarks remain open.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), [docs/AUDIO_API.md](docs/AUDIO_API.md), [docs/LAUNCH_AND_LICENSING_PLAN.md](docs/LAUNCH_AND_LICENSING_PLAN.md), [docs/VOICE_REQUIREMENTS.md](docs/VOICE_REQUIREMENTS.md), [docs/MODEL_EVALUATION.md](docs/MODEL_EVALUATION.md), [docs/ROADMAP.md](docs/ROADMAP.md), [docs/STT_IMPLEMENTATION_PLAN.md](docs/STT_IMPLEMENTATION_PLAN.md) and [docs/MODEL_LICENSE_REGISTER.md](docs/MODEL_LICENSE_REGISTER.md).

## Project

Maintained by **Virencq**. Product name: **SwarAI Voice Intelligence Engine**.
