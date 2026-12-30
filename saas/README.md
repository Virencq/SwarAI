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

## Supported Windows speech profile

Install once from the repository root using PowerShell and Python 3.12:

```powershell
.\tools\install-kitten.ps1
.\tools\install-faster-whisper.ps1
.\Start-SwarAI.ps1 -RequireSTT
```

The production launcher starts a persistent Kitten Pico INT4 worker and one Faster-Whisper Small INT8 worker under the Rust API. Speech recognition uses automatic language detection on each submitted utterance, or explicit Hindi / English, with vocabulary hints and timestamped segments. CPU threads default to two, beam size to one, and VAD filters silence. It is not native incremental decoding; realtime uses the existing utterance endpointing pipeline. Model quality and latency must be validated on representative calls.

Faster-Whisper 1.2.1 and the multilingual Systran/faster-whisper-small model are MIT-licensed upstream. The installer downloads the model once; startup loads it offline. The stored model weights are not necessarily INT8 on disk; inference uses INT8. No HTTP STT port or separate server is created. The existing AgentsOS port 8178 is untouched.

Previous saved engine choices are no longer read by the production Windows launcher. Legacy model code and installed assets remain for compatibility / recovery, but legacy engines, native Zipformer streaming and separate diarization are not loaded. Optional WebRTC bridging remains available when configured. Existing identity database and encrypted credentials are reused. To reclaim disk space from retired default-location packs, run `tools/clean-legacy-speech.ps1` for a preview, then use `-Apply` only if you no longer need direct legacy adapters or the modular model packs. Stop all processes using those packs first. The cleanup excludes generic Python environments, Kitten/Faster-Whisper, source code and customer credentials. The older implementation details below describe historical/direct adapter usage, not the supported Windows production profile.

## Current implementation

- Rust workspace with shared core types and Axum API.
- Experimental Mithi Tiny process adapter for local CPU TTS.
- Provider-neutral Rust speech-recognition contract plus an optional Whisper.cpp process adapter and HTTP inference client. The Axum application initializes this backend when both executable and model paths are configured; actual model inference and recognition quality remain unverified.
- POST /v1/audio/speech returns WAV audio for Hindi (hi) or English (en), with charvi and satvik voices.
- One synthesis at a time by default, with a bounded text length and configurable CPU thread count.
- Model weights are installed separately; the API does not silently download them.
- A lightweight browser-based Studio is served at `/` by the Rust API; it provides TTS generation, WAV transcription upload and engine configuration status without a separate frontend build.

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

The health endpoint is available at http://127.0.0.1:8787/health. Set SWARAI_BIND to change the bind address. Without SWARAI_MITHI_DIR, the speech endpoint reports that TTS is not configured.

## Windows daily startup

From the repository root, after the local speech models and Rust/Python dependencies have been installed:

```powershell
.\Start-SwarAI.ps1 -SaveConfiguration
```

Use this first command once to retain your effective configuration. On subsequent PC boots, double-click `Start-SwarAI.cmd` or run:

```powershell
.\Start-SwarAI.ps1
```

Keep the startup console open. Use Ctrl+C to stop the foreground server before updating or changing configuration; the launcher does not kill unrelated processes or automatically pull code. The Rust API hosts both dashboards and Studio and prewarms the two managed speech workers. No separate frontend, database server or Node.js process is needed.

Use another terminal to inspect service configuration and the readiness endpoint:

```powershell
.\Start-SwarAI.ps1 -Status
```

For a voice-agent deployment where STT is mandatory, use `.\Start-SwarAI.ps1 -RequireSTT`; it refuses to start without the STT executable and model. The usual launcher reports missing STT as a warning and permits TTS-only testing. Whisper initialization and its inference probe are performed by the Rust server. TTS readiness still requires an actual speech generation test. An optional external LLM endpoint is not started by SwarAI.

Existing project-local Whisper installations under `whisper\` are discovered automatically when exactly one whisper-server.exe and ggml-base-q5_1.bin are present. For other installations, set SWARAI_WHISPER_SERVER_BIN and SWARAI_WHISPER_MODEL to the actual executable and weights before running with -SaveConfiguration. Python, TTS model paths, Whisper settings, identity path and optional LLM settings can be retained in `%LOCALAPPDATA%\SwarAI\startup.json`; explicit process environment values take precedence. The optional LLM API key is saved separately with Windows DPAPI when -SaveConfiguration is used. Never embed credentials in the LLM endpoint URL. Keep the original Windows user profile, identity database and existing protected secret files; do not delete them to restart the application. Saved config is local to this Windows user and is not committed.

Administrator creation and operator recovery remain available with `.\Start-SwarAI.ps1 -ConfigureAdmin` and `.\Start-SwarAI.ps1 -OperatorKeyOnly` respectively. Do not recreate existing accounts. The original `tools/start-saas.ps1` is still supported.

## Authenticated local preview (Windows)

With the Mithi Tiny model and the existing Python environment installed, run from the repository root:

```powershell
Set-ExecutionPolicy -Scope Process -ExecutionPolicy RemoteSigned
.\tools\start-saas.ps1
```

The launcher binds only to `127.0.0.1:8787`, enables browser registration and scoped API authorization, and creates a persistent identity database under `%LOCALAPPDATA%\SwarAI` by default. It generates a random operator key and protects it using Windows DPAPI for the current Windows user. Do not commit, publish, or share this key. To retrieve it locally, run `.\tools\start-saas.ps1 -OperatorKeyOnly` in another terminal.

- Customer sign-in and registration: http://127.0.0.1:8787/ (or /developers).
- Admin dashboard: http://127.0.0.1:8787/admin (separate administrator email and password; operator key remains available for local recovery).
- Studio: http://127.0.0.1:8787/studio (apply a scoped customer API key to make speech requests).
- Voice administration: http://127.0.0.1:8787/admin/voices.

Create a separate administrator account once, with the server stopped:

```powershell
.\tools\start-saas.ps1 -ConfigureAdmin
```

Use a new administrator email (not an existing customer email) and a password of at least 12 characters. The CLI creates a privileged account in the configured identity database; public registration never grants administrator privileges. Then start the server normally and sign in at /admin. The administrator workspace includes customer records, organization and key management, activation, voice settings and runtime diagnostics.

Customer and administrator password sessions now survive a reload of the same browser tab. Each is stored separately in browser sessionStorage and validated against the server when restored; the server's existing 12-hour expiration and explicit logout still apply. The selected customer workspace and dashboard section are restored. Operator recovery keys, generated API key secrets and verification codes are not persisted in browser storage. This is a local preview session design; production hardening (including HttpOnly cookie sessions or equivalent) remains a release gate.

Register an email, organization and password (12 characters minimum). In Admin, issue a verification code for the pending account and securely deliver it to the mailbox owner. Confirm the code on the customer page, sign in, and create a scoped API key. New keys issued with the Windows launcher can be copied again from the API keys list. Older hash-only keys remain valid but cannot be recovered; create a replacement once and update any integrations before revoking the old key. The launcher stores a separate DPAPI-protected recovery master secret in `%LOCALAPPDATA%\SwarAI\key-recovery.dpapi`. The database stores only credential hashes; authorized copying reconstructs a new-format key using HMAC and checks its original hash. Preserve the recovery secret and its Windows DPAPI context with the database; losing the secret prevents copying previously issued keys. Linux deployments must provision and securely retain a separate random 32-byte secret as 64 hex characters in `SWARAI_KEY_RECOVERY_SECRET`. Without it, newly issued keys remain one-time-copy only. Protect the recovery secret as a master credential. Customer role, workspace status, expiry and revocation are checked on every copy request. For a local test, the same operator may verify their own account. No automatic email sending or password reset is provided yet.

Whisper is configured separately; the launcher preserves existing STT environment variables but does not download the executable or model. Use the exact loopback origin shown above, rather than mixing `localhost` and `127.0.0.1`.

Authenticated local smoke checks: root redirects to /developers; browser config enables registration; unauthenticated speech fails with HTTP 401; a verified customer can create and revoke a scoped key; the customer key is denied access to operator endpoints; the operator dashboard loads with the operator key. Repeat after restart to confirm persistent accounts. These checks must be performed on the target machine.

This is a local authenticated preview, not a public SaaS release. Never expose this port directly to the Internet.

## API

POST /v1/audio/speech returns a WAV file. Supported language values are currently hi and en; supported voices are charvi and satvik.

POST /v1/audio/transcriptions accepts a raw PCM WAV body (16-bit, mono/stereo, 8–48 kHz, maximum 25 MiB / 10 minutes). Use `X-SwarAI-Language: auto|hindi_in|english_in|hinglish_in` and optional `X-SwarAI-Prompt` headers. The endpoint validates audio and request options. It returns `503 stt_not_configured` when no Whisper backend is configured; when configured, it dispatches inference through the local adapter. See [docs/AUDIO_API.md](docs/AUDIO_API.md) for the full contract.

## Deployment

See docs/FACTORY_SERVER_DEPLOYMENT.md for the Ubuntu Server profile targeting the i5-7500U / 12 GB RAM host. It defines a staged 1 → 2 → 3 call benchmark and explicitly treats concurrency as unvalidated until load tests pass.

## Licensing

See docs/MODEL_LICENSE_REGISTER.md and docs/MODEL_PACK_MITHI_TINY.md. Model weights, voice datasets, tokenizers and third-party dependencies are reviewed separately. Do not use Piper Hindi voice packs in a paid product without resolving their non-commercial dataset terms. Automated voice deployments must disclose AI-generated speech where required and comply with applicable telecom, privacy and consent requirements.

## Development status

SwarAI includes a local authenticated preview with persistent SQLite identity, registration with manual verification, customer API key lifecycle, an operator dashboard, and speech Studio. The preview also includes a realtime pipeline and optional Whisper.cpp backend. These implementations still require runtime acceptance on the target host. Automatic verification delivery, password recovery, commercial billing and metering, remote deployment security, integration and voice quality/concurrency benchmarks remain open. See docs/SAAS_ACCEPTANCE.md for release gates.

See docs/ARCHITECTURE.md, docs/AUDIO_API.md, docs/VOICE_REQUIREMENTS.md, docs/MODEL_EVALUATION.md, docs/ROADMAP.md, docs/STT_IMPLEMENTATION_PLAN.md and docs/MODEL_LICENSE_REGISTER.md.

## Project

Maintained by **Virencq**. Product name: **SwarAI Voice Intelligence Engine**.

## Optional Sherpa-ONNX speech engines

See [Sherpa preview setup and acceptance](docs/SHERPA_PREVIEW.md) for opt-in Kokoro INT8 and Zipformer/Omnilingual STT, existing-engine rollback and local tests.

## Indian English and Hindi voice preview

See [Indic Tiny ONNX local evaluation](docs/INDIC_PREVIEW.md). The existing engines remain available for rollback.

## Audio API compatibility and lifecycle

The active preview provides multipart WAV transcription, WAV/PCM speech, configured-model discovery, HTTP timing and opt-in idle TTS offloading. See [Audio API](docs/AUDIO_API.md). The HTTP paths are final-only; realtime partial recognition remains a separate WebSocket feature.

## Single-model multilingual phone profile

For AgentOS, use the optional CPU-first **Mithi Edge + Sherpa Omnilingual**
profile. It keeps one TTS checkpoint and one selected STT checkpoint
resident; Kokoro remains available for rollback. Eleven upstream-supported
speech languages, mixed-script routing, bounded PCM streaming, cancellation,
model discovery and per-language metrics are implemented. Actual voice
quality, target-host latency and CPU/RAM require tests with model weights.
See [install, API, benchmark and rollback](docs/MULTILINGUAL_TTS.md).

## Integrated audio and API improvements

The original SaaS Studio now supports an explicit speed override on supported
voices (0.85–1.15) and optional in-memory audio reuse. No customer database or
credentials are changed.

- `POST /v1/audio/speech`: existing WAV and PCM contracts; additionally
  `response_format: "ulaw"` produces 8 kHz G.711 mu-law (`audio/basic`).
  PCM downsampling uses a fourth-order Butterworth anti-aliasing prefilter.
- Set `cache: true` to opt into repeat-request reuse for completed,
  authenticated non-streaming synthesis. Cache keys include organization,
  voice, engine, routed text, speed and format. Anonymous requests and default
  requests are not cached. The byte budget defaults to 16 MiB and lifetime
  to 120 seconds; configure `SWARAI_TTS_CACHE_MIB` (0 disables) and
  `SWARAI_TTS_CACHE_TTL_SECS`. Audio is not persisted. Expired entries are
  periodically removed. A response may show `x-swarai-cache: MISS`, `HIT`, or
  `COALESCED`. Leave caching off for sensitive text.
- Compatibility subset (SwarAI's existing Bearer authentication and scopes):
  `POST /v1/text-to-speech/{voice_id}` with optional `output_format` query
  (`wav`, `pcm_8000`, `pcm_16000`, `pcm_24000`, `ulaw_8000`),
  `POST /v1/text-to-speech/{voice_id}/stream` with PCM formats only,
  and `POST /v1/speech-to-text` for the existing WAV transcription contract.
  Model IDs remain SwarAI IDs; this is not full ElevenLabs SDK parity
  (no MP3, custom voice IDs, or alternate authentication header).
- Health reports cache entry count, used bytes and configured budget.

These paths use the same selected TTS/STT engine and tenant authorization as
the native API. Rust compilation and live model regression must be performed
on the deployment host; this update was checked with the available Python and
browser JavaScript regressions and static source checks. Voice cloning and
per-tenant pronunciation dictionary storage remain in the separate modular
implementation pending integration.

For deployment verification, set `SWARAI_SMOKE_API_KEY` to an existing
speech-scoped key in the local shell (do not commit it), then run
`python saas/scripts/smoke_goodies.py --live` from the repository root.
Omit `--live` to check the API configuration without synthesis.
