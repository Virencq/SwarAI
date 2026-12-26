# SwarAI Roadmap

## Phase 0 — Foundation
- [x] Establish product identity and technical principles.
- [x] Define Rust-first modular architecture.
- [x] Define India-first language and consent requirements.
- [x] Create Rust workspace, shared core types and initial Axum health endpoint.
- [x] Add CI for Windows, Linux and macOS.

## Phase 1 — Lightweight speech MVP
- [x] Add isolated model adapter crate.
- [x] Add experimental Mithi Tiny CPU TTS adapter.
- [x] Add bounded REST endpoint for WAV synthesis.
- [x] Add model installation and licensing documentation.
- [ ] Verify Rust CI on Windows, Linux and macOS after the model adapter changes.
- [x] Replace per-request CLI startup with a supervised persistent warm TTS worker and readiness handshake.
- [ ] Install model and run an end-to-end synthesis test on the factory server.
- [x] Define a provider-neutral Rust STT contract and normalized transcript schema.
- [x] Add bounded PCM WAV ingress validation with malformed-file and duration-limit test cases.
- [x] Add raw-WAV transcription HTTP contract with language/prompt headers, request limits, health capability flag and explicit unconfigured-provider response.
- [x] Integrate supervised loopback `whisper-server` behind the Rust `SpeechRecognizer` contract (response normalization, defensive parser bounds, loopback CPU-only launch configuration, child-process lifecycle, bounded HTTP inference client and trait implementation implemented; startup also performs a bounded real inference/schema probe).
- [x] Add automatic Hinglish segmentation and language routing (pure-Rust script + lexical router).
- [x] Add offline STT evaluation CLI (`tools/evaluate_stt.py`).
- [x] Add TTS latency/cache/TTFA/RSS benchmark harness (`tools/benchmark_tts.py`).
- [ ] Publish reproducible benchmark results and model pack checksums on target hardware.

## Phase 2 — Streaming runtime
- [x] Add REST chunked streaming (`POST /v1/text-to-speech/{voice_id}/stream`) and WebSocket streaming APIs (`WS /v1/text-to-speech/{voice_id}/stream-input`, `WS /v1/realtime`).
- [x] Implement bounded audio queues, singleflight coalescing, LRU+TTL cache, and optional queue wait backpressure.
- [x] Add silence trimming, resampling (8/16/22.05/24 kHz), click-free concatenation, and ITU-T G.711 μ-law 8 kHz codec in pure Rust.
- [ ] Add automatic model idle-unload and memory-pressure thresholds.
- [x] Add automatic Hindi / Indian English / Hinglish routing.

## Phase 3 — Voice Studio
- [x] Voice library and voice profile management (`/v1/voices`, Studio UI).
- [x] Consent-based voice cloning workflow, private reference WAV persistence (`0600`), revocation deletion, and pluggable zero-shot worker adapter (`runtime/clone_worker.py`, `SWARAI_CLONE_DIR`).
- [x] Speech preview, session history/replay, in-browser PCM/μ-law playback, WebSocket tester, and pronunciation dictionaries.
- [x] Speed and pitch DSP controls; ElevenLabs-compatible stability/similarity/style parameters stored & validated.
- [x] Usage metrics (`/v1/usage`, `/metrics`, `/v1/user/subscription`) and optional constant-time API key auth (`SWARAI_API_KEYS`).

## Phase 4 — Agent and SaaS integration
- [ ] Pipecat adapter.
- [ ] VoiceLink transport integration.
- [ ] Independent AI Agent Platform integration.
- [ ] Tenant isolation, quotas and billing hooks.
- [ ] Production load, security and telecom compliance testing.

## Release gates

Each phase requires tests, documentation and measured performance. No phase is complete because a screen or endpoint exists; the end-to-end workflow must work on supported operating systems. The factory i5-7500U / 12 GB CPU-only server is the first target. Start with one synthesis/call and only increase concurrency after measurements.

- [x] Add byte-oriented Whisper response parser with pre-deserialization size and UTF-8 checks (HTTP streaming cap still required).
