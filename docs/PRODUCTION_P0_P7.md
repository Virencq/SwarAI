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

## Implementation progress — 2026-12-16

- P6 security / P7 deployment: f9b0855 adds optional fail-closed startup (`SWARAI_REQUIRE_AUTH=true` requires a validated operator key and persistent identity DB), validates credentials before engine startup, applies security headers to middleware errors and adds `GET /ready` (HTTP 503 until both engine adapters are configured and SQLite responds to SELECT 1). Readiness is not a live inference or quality test.
- P3/P4 runtime / P6 voice policy: 734c188 bounds realtime connections with `SWARAI_SESSION_MAX_SECS` (default 1800, range 60–7200) and `SWARAI_SESSION_IDLE_SECS` (default 60, range 10–300; reset by 640-byte PCM messages). Realtime Charvi synthesis now checks the enabled registry when identity is configured.
- For authenticated local staging, set `SWARAI_REQUIRE_AUTH=true`, `SWARAI_IDENTITY_DB` to a persistent writable path, and `SWARAI_OPERATOR_API_KEY` to a securely generated URL-safe secret of 32–256 characters. Keep the listener on loopback. Do not publish through a reverse proxy until remote authentication, browser realtime authentication, tenant isolation, quotas and security acceptance are complete.
- Verification pending: compile and test locally; exercise missing/invalid credentials, readiness with unavailable dependencies, idle and absolute websocket expiry, and disabled voice behavior. No GitHub Actions intentionally requested; commits use [skip ci]. No milestone promoted to complete.

- P1/P4: bd84f95 adds validated realtime voice and reply language selection through `GET /v1/realtime?voice=satvik&language=auto`. The selected voice is retained throughout the session; current catalog still contains two preview voices.
- P5/P6: 244519d adds authenticated `POST /v1/realtime/ticket`, requiring the realtime scope (or operator authorization) and explicit allowed local browser origin. The ticket expires after 20 seconds, is consumed once, stored hashed in a bounded in-memory registry, and offered as `swarai.ticket.<ticket>` alongside the `swarai.v1` WebSocket subprotocol. Never log credential headers. Native clients continue using Bearer authorization. Ticket revocation after issuance and active-session revocation remain release gates.
- 607b89e connects the Studio's page-memory API key and voice/language controls to the existing speech, transcription, catalog and realtime endpoints. A full Studio key requires speech:write, transcription:write and realtime:connect scopes. Local preview remains available without a key only when server authentication is not configured.
- Verification pending: local compilation, browser and native upgrade tests, ticket replay/expiry, invalid origin and wrong scope, voice registry changes and selected voice across interruption. No claim of four approved voices, streaming STT or public production readiness.

- P2/P4: 26b658e and 532df75 expose read-only bounded VAD audio; 3487327 adds optional snapshot-based partial STT (`partial=true`) and cancellable final admission with a 10-second CPU-permit wait. Preview is disabled by default, starts at 2 seconds of buffered audio, runs at most three times per turn with at least two seconds of additional audio between attempts, and never queues a partial job when the CPU is busy. Late partial results are suppressed after endpointing; only final transcripts drive the LLM. Running blocking inference cannot be forcibly cancelled; it retains its permit until completion. c560874 adds the Studio opt-in and draft/final transcript display. This is repeated bounded WAV recognition, not a native incremental decoder. Measure CPU, STT quality, final latency and concurrent calls before enabling previews for production.

- P3: 21ebe4a, 81422e7 and 59c6aad add bounded adaptive energy-based VAD and wire validated deployment settings into every realtime session. `SWARAI_VAD_ADAPTIVE=true` (default; false restores fixed-threshold behavior); `SWARAI_VAD_RMS=300` (1–32767); `SWARAI_VAD_ONSET_FRAMES=3` (2–10, 40–200 ms); `SWARAI_VAD_END_FRAMES=25` (10–75, 200–1500 ms). Frames are 20 ms. The idle noise estimate is a constant-memory integer EWMA; learning freezes during speech and candidate onset. Adaptive threshold is capped at twice the configured RMS. This does not remove noise from audio, cannot reliably learn suddenly loud noise above the current threshold, and is not neural VAD, server-side echo cancellation or AGC. Keep default endpointing until measured Hindi/Hinglish conversational tests demonstrate a better latency/accuracy tradeoff. Synthetic unit tests added; compilation and acoustic evaluation pending.

- P3 transport: 584d0cc and 114c9cd replace the exact-rate browser requirement with streaming area-average downsampling from native 16–192 kHz to fixed 16 kHz mono PCM16LE. Integer phase is retained across worklet blocks; each WebSocket frame remains 640 bytes/20 ms. Capture credit exhaustion now terminates explicitly rather than silently dropping PCM. Browser requests echo cancellation, noise suppression and auto gain control; actual availability/effect depends on device/browser. aaff94c adds dependency-free tests (`node --test tests/realtime_capture.test.cjs`) covering 16/44.1/48/96/192 kHz duration, PCM encoding, overload and unsupported rate. Area averaging is a lightweight anti-aliasing baseline, not a high-quality bandlimited telephony resampler. Native SIP/RTP jitter buffering, packet loss concealment and server DSP remain open. Local browser and regression execution pending; no CI manually triggered.
