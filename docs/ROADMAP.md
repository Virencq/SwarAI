# SwarAI Roadmap

## Current release status

**0 of 7 milestones accepted. This is not a testing-only backlog.** Reviewed against development commit `31d9b1a` on 16 December 2026. The separate phase checklist below is historical engineering backlog, not a release score.

| Release gate | What runs now | What remains |
|---|---|---|
| 1. Production TTS | Browser Studio and the pinned CPU Flash preview produce test WAVs in Hindi, Indian English and mixed-script Hinglish. Four presets are candidates. | Validate meaning and naturalness with listeners, confirm the two male and two female voices sound distinct, verify preset-specific usage rights and factory CPU behavior, and qualify an adapter for the production endpoint. Roman-only Hinglish remains unsupported in this preview. |
| 2. STT and microphone | A bounded WAV endpoint, an optional local Whisper.cpp adapter and a browser microphone path exist. | Complete and verify the actual microphone-to-text workflow on the target host, including permission and missing-device recovery and multilingual transcription quality. |
| 3. CPU, RAM and latency | Development complete-WAV timing and resource checks exist. | Tune and measure on the actual factory CPU; no claim of one-to-three concurrent calls. |
| 4. Emotional delivery | There are bounded style types; Studio playback speed changes listening speed only. | Implement and verify model-supported expressive output. |
| 5. Real-time streaming | Requests return a complete WAV. | Implement and verify streaming audio, cancellation and backpressure. |
| 6. AgentsOS integration | SwarAI exposes HTTP preview and optional transcription endpoints. | Connect a supported voice path and verify a conversation end to end. |
| 7. Production deployment | There is a factory deployment plan. | Test the actual install, restart, recovery, access controls and rollback. No hosted release is approved. |

**Next:** use the [local acceptance card](LOCAL_ACCEPTANCE_CARD.md) for a private listening comparison and the exact factory CPU model and timing. The [asset review](TTS_FLASH_ASSET_REVIEW.md) records why commercial approval is separate. Continue in order and use local tests only; do not trigger GitHub Actions.

## Phase 0 — Foundation
- [x] Establish product identity and technical principles.
- [x] Define Rust-first modular architecture.
- [x] Define India-first language and consent requirements.
- [x] Create Rust workspace, shared core types and initial Axum health endpoint.
- [x] Add CI for Windows, Linux and macOS.

## Phase 1 — Lightweight speech MVP
- [x] Add isolated model adapter crate.
- [x] Add provider-neutral Rust TTS trait and route the API through it (Mithi is the current adapter; future Kokoro integration remains optional).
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
- [x] Add deterministic transcript-level Hindi / English / mixed-script Hinglish detection and mixed-script segmentation in the Rust core (not acoustic language identification).
- [ ] Add acoustic/utterance-level language identification and confidence-aware Hinglish routing.
- [ ] Add offline transcription CLI.
- [x] Add standard-library TTS HTTP benchmark harness for cold-start latency, warm latency and WAV real-time factor (Hindi/English baseline cases; harness not executed).
- [ ] Measure service CPU, peak RSS, native-speaker quality and 1–3-call capacity on the factory host.
- [x] Add fixed 18-utterance Hindi / Indian English / Hinglish TTS evaluation corpus and listening rubric.
- [x] Confirm four distinct Hindi Kokoro voice assets (two female, two male) and record provisional product mapping.
- [x] Document Kokoro Rust integration architecture and identify CPU-only build and Hindi G2P as blocking pilot gates.
- [ ] Pin Kokoro source/model/voice revisions and verify all redistributed asset and dependency licences.
- [x] Remove floating Mithi `main` downloads from factory deployment instructions; require an owner-reviewed full model revision before download. This is a documentation safeguard, not proof that the revision or all dependency licences have been verified.
- [ ] Establish a CPU-only ONNX Runtime build profile without unused CUDA, DirectML or CoreML provider baggage.
- [ ] Implement optional Kokoro adapter with one shared model session and four Hindi voice embeddings.
- [ ] Validate Hindi, Indian English and Hinglish G2P; add Neway pronunciation lexicon where needed.
- [ ] Generate all 72 corpus outputs (18 utterances × 4 voices) and complete native-speaker listening review.
- [ ] Publish reproducible benchmark results and model pack checksums.

## Phase 2 — Streaming runtime
- [ ] Add REST and WebSocket streaming APIs.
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

Each phase requires tests, documentation and measured performance. No phase is complete because a screen or endpoint exists; the end-to-end workflow must work on supported operating systems. The factory i5-7500U / 12 GB CPU-only server is the first target. Start with one synthesis/call and only increase concurrency after measurements.

- [x] Add byte-oriented Whisper response parser with pre-deserialization size and UTF-8 checks (HTTP streaming cap still required).


- [x] Add stable four-voice product identifiers and shared bounded prosody types to the Rust core. The HTTP synthesis route, adapter mapping and actual rendering of style controls remain pending.
- [x] Enforce the shared style intensity and emphasis 0–100 limits in Rust core validation; tests added but not executed.


- [x] Add strict Rust parsing for the four public product voice identifiers; legacy upstream speaker names are rejected at the product boundary (tests added, not executed).


- [x] Define the provider-neutral HTTP synthesis request using product VoiceId, LanguageMode and shared SpeechStyle; providers fail closed when they cannot honor the contract. Mithi remains legacy-only until a verified four-voice provider is integrated (tests added, not executed).
- [x] Expose `tts_product_ready` separately from adapter configuration in `/health`; legacy adapters default to not product-ready until they explicitly opt in.
