# SwarAI production acceptance tracker

Integration branch: feat/realtime-voice-pipeline. Preserve main. This tracker supersedes milestone numbering in REALTIME_PIPELINE.md; existing issues #4–11 remain historical work references.

## Branch audit (2026-12-15)
Compared against main: realtime pipeline +2/-0; voice-id API +224/-18; production runtime +34/-18; model acquisition +16/-18; shared CPU +7/-5; Windows fixes +1/-18. Selectively port reviewed changes; do not blindly merge divergent histories.

| Milestone | Status | Acceptance gate |
|---|---|---|
| P0 | Partial | Complete source, dependency, model and license inventory; reconcile branches and record architecture |
| P1 | Partial | Four approved voices, Hindi/Indian English/Hinglish, true streaming, cancellation, pronunciation, prosody, consent cloning, cache and formats |
| P2 | Partial | Streaming partial/final STT, acoustic language detection, confidence, timestamps, vocabulary, diarization and telephone quality |
| P3 | Partial | Bounded full-duplex audio, VAD, endpointing, AEC, noise suppression, AGC, resampling, jitter, loss handling, mixing and interruption |
| P4 | Partial | Concurrent session pipeline, streaming LLM/tools/TTS, cancellation, fallback, retry, dynamic configuration and metrics |
| P5 | Open | Versioned OpenAI-compatible and streaming APIs, SDKs, WebRTC/SIP/RTP and carrier adapters, AgentsOS end-to-end integration, recording/storage |
| P6 | Open | Functional dashboard, tenant isolation, RBAC, keys, quotas, metering, entitlements, audit, branding and privacy |
| P7 | Open | Native Linux installer, systemd, HTTPS, migrations, backup/restore, rollback, security and measured stability |

## Evidence and limitations
Existing REALTIME_PIPELINE.md records bounded frame primitives, shared inference permit and energy VAD, not a live pipeline. Voice-id branch ROADMAP.md documents supervised WAV TTS and Whisper adapter; LOCAL_ACCEPTANCE_CARD.md reports preview acceptance 0/7. Four Flash candidates are not approved production voices. No new compilation or hardware test performed during this audit. Review exact model and dependency licenses before distribution.

## Performance gates
CPU-only factory Ubuntu host, 12 GB RAM, confirm exact CPU SKU, 1–3 calls. Measure P50/P95/P99, real-time factor, CPU, RSS and stable concurrency. Targets: STT partial 150–300 ms, first TTS audio 200–400 ms, interruption <150 ms, end-to-end <1 s including LLM. No mandatory Docker, paid API or GitHub Actions. Keep business workflows in AgentsOS. Do not mark complete without reproducible evidence.

## Next work
Inspect pipeline.rs, vad.rs and API integration; reconcile shared CPU limits and provider interfaces; implement and test session runtime before transport integration. Port speech improvements with explicit regression and licensing review.
