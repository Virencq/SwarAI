# SwarAI real-time voice framework
Goal: a Rust-first alternative to Pipecat for conversational audio, not a Python API clone. Retain existing speech endpoints and browser Studio. AgentsOS owns agent configuration, workflows, CRM and telephony business logic; SwarAI owns the media pipeline and inference orchestration.

## Implementation sequence
- P0: typed frames, bounded stage queues, turn generation and cancellation signal. This commit implements the core edge primitives only.
- P1: session runtime, stage lifecycle, shutdown, fair shared CPU budget, interruption-aware playout.
- P2: bidirectional PCM WebSocket transport, resampling, VAD and endpointing; WebRTC and telephony adapters separately.
- P3: streaming STT, LLM token stream/tool interface, sentence chunking and streaming TTS adapters. Distinguish native streaming from buffered inference.
- P4: browser conversation test, AgentsOS adapter and authenticated session API.
- P5: metrics, integration tests, latency/load tests on the target CPU and documentation.
- P6: wider provider adapters, parallel processors, recording/transcripts, advanced turn strategies and optional multimodal support.
- P7: portability and operational hardening.

## Constraints
CPU-only Intel i5-7500U-class / 12 GB RAM Ubuntu server, initially 1–3 calls subject to measurement. Hindi, Indian English, Hinglish; 2 male and 2 female voices; shared model instances; bounded queues; no Docker or required Python orchestration. Existing model workers may remain optional until equivalent native inference is verified. Preserve existing APIs and main; no CI run requested.

## Semantics
Use one TurnClock per session. Audio frames are mono PCM16, at most 200 ms; queue capacity 1–64. Producers must retain original turn identity for all derived output. Interruptions invalidate older frames and notify watchers independently of queues. Each processor must select on cancellation and release resources; transports must flush buffered output and gate playout. A generation check is not an atomic external side-effect guarantee. Do not claim live interruption or full Pipecat parity until transport and provider integration tests pass.

## Tracking and incremental implementation
GitHub issues #4 through #11 track P0–P7 individually. P0 primitives committed in a74e59c0; P1 partial: REST speech and recognition share a single inference permit. P2 partial: dependency-free energy VAD for 16 kHz mono PCM, 20 ms frames, 200 ms pre-roll, 60 ms onset, 500 ms end silence, 15 s hard utterance bound. The detector is not yet wired to a live transport. Build and runtime verification pending. Existing TTS worker remains Python-based; native orchestration does not imply native inference.
