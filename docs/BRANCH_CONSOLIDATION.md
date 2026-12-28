# Branch consolidation

## Integration layout

- Root workspace: previous main API, including the DSP branch's anti-aliasing and span normalization changes.
- `saas/`: multilingual and realtime work, including SQLite identity, migrations, customer and administrator UI, API keys, workers, and independent smoke tests. The root Windows launcher selects this workspace explicitly without moving local model installations or saved settings.
- `research/voice-id/`: independent voice identity/Flash preview implementation, evidence and tests. Not loaded by either service profile.
- Root tools and tests: additive SaaS worker installers/tests, model manifest verifier and installation script, and production TTS decision documentation/corpus.

The realtime branch is already an ancestor of the multilingual branch. The older Windows-build and shared-CPU branch histories are retained; their older monolithic handlers are not blindly substituted into either newer implementation. Both active profiles have bounded inference controls, but the separate STT/TTS slots are not equivalent to the old shared global slot. A unified server, cross-profile API-key migration, and a shared global CPU scheduler remain future integration work.

## Local validation

Run with the Rust toolchain and dependencies installed:

```sh
cargo test --workspace --locked
cargo test --manifest-path saas/Cargo.toml --workspace
cargo test --manifest-path research/voice-id/Cargo.toml --workspace --locked
python -m unittest discover -s tests -p 'test_*.py'
node --test tests/realtime_capture.test.cjs
```

Use the Windows launcher with `-RequireSTT` and inspect `/health` and `/ready`. Verify saved customer keys, STT/TTS quality and latency on real audio, streaming and an AgentOS test call. The two service profiles differ in authentication and supported endpoints; do not assume cross-profile compatibility. Do not run both on the same port.

No Rust compiler or live speech models were available during this consolidation; local Python and JavaScript regression tests passed on the assembled root. The research browser playback test was blocked by a missing Chromium executable. Rust builds, Windows startup, real speech and live AgentOS integration still require validation. Original branches are retained.
