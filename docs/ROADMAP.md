# SwarAI Roadmap

## Phase 0 — Foundation
- [x] Establish product identity and technical principles.
- [x] Define Rust-first modular architecture.
- [x] Define India-first language and consent requirements.
- [x] Create Rust workspace, shared core types and initial Axum health endpoint.
- [ ] Add CI for Windows, Linux and macOS.

## Phase 1 — Lightweight speech MVP
- [ ] Add model manifest and capability registry.
- [ ] Integrate one compact TTS candidate.
- [ ] Integrate one Hindi-capable STT candidate.
- [ ] Add offline text-to-speech and transcription CLI.
- [ ] Add benchmark harness for RAM, CPU, latency and quality.
- [ ] Publish model installation instructions.

## Phase 2 — Streaming runtime
- [ ] Add Axum REST and WebSocket APIs.
- [ ] Implement bounded audio queues and backpressure.
- [ ] Add VAD, segmentation and audio resampling.
- [ ] Add model load/unload and memory limits.
- [ ] Add automatic Hindi / Indian English / Hinglish routing.

## Phase 3 — Voice Studio
- [ ] Voice library and voice profile management.
- [ ] Consent-based voice cloning workflow.
- [ ] Speech preview and pronunciation dictionary.
- [ ] Style, speed and emotion controls where supported.
- [ ] Usage metrics and API key management.

## Phase 4 — Agent and SaaS integration
- [ ] Pipecat adapter.
- [ ] VoiceLink transport integration.
- [ ] Independent AI Agent Platform integration.
- [ ] Tenant isolation, quotas and billing hooks.
- [ ] Production load, security and telecom compliance testing.

## Release gates

Each phase requires tests, documentation and measured performance. No phase is complete because a screen or endpoint exists; the end-to-end workflow must work on supported operating systems.
