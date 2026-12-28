# Kokoro Rust Integration Spike Assessment

Status: **preferred pilot path; not yet integrated or approved for production**

## What is now confirmed

- The Kokoro v1.0 ONNX voice inventory contains four Hindi assets:
  - Female: `hf_alpha`, `hf_beta`
  - Male: `hm_omega`, `hm_psi`
- The upstream Rust library is an offline Rust implementation and documents Linux, Windows and macOS support with CPU fallback.
- The smallest documented ONNX artifact is `model_quantized.onnx`, approximately 92 MB. The fp16/int8 variant is approximately 160 MB and fp32 approximately 325 MB.
- Voice packs are separate files. The Rust API accepts a single voice file or a directory of voice files.
- The model weights are Apache-2.0 according to the upstream Rust README and ONNX Community model card. Keep source notices and independently audit every runtime/G2P dependency and voice artifact before redistribution.

## Important runtime design detail

The upstream `KokoroTts` owns one shared ONNX `Session` and a map of voice embeddings. Its constructor can load a directory of voice packs or a single voice file. Each voice pack is approximately 522 KB in the current Hugging Face listing, so loading the four Hindi embeddings into one shared session is roughly a 2 MB asset cost, not four model copies.

For SwarAI, the preferred first implementation is therefore:
- one quantized ONNX model session;
- only the four Hindi voice embeddings installed;
- all four small embeddings loaded once into the shared session map;
- one serialized inference slot on the factory CPU host initially;
- explicit voice-ID allowlist mapping from SwarAI product IDs to upstream IDs.

This keeps the large model resident only once. Loading four tiny voice embeddings is an acceptable initial trade-off unless target-host measurement shows a meaningful memory penalty. Do not instantiate four `KokoroTts` objects, because that risks four independent ONNX sessions.

## Integration risks that must be resolved

1. **CPU-only build profile:** the current upstream `kokoro-en` Cargo manifest declares ONNX Runtime CoreML, CUDA and DirectML features in its dependency configuration. The library defaults also enable `g2p-espeak`, which brings a bundled eSpeak/CMake native build path. The project documents a `--no-default-features` / Misaki-only build option, but that alone does not prove the ONNX Runtime build is stripped to CPU-only. Audit the exact `ort` feature graph and binary/shared-library outputs before selecting this dependency unchanged.
2. **Hindi G2P:** the upstream library explicitly says it is only battle-tested with English. Hindi assets exist, but Hindi G2P, Devanagari input, Indian-English pronunciation and Hinglish code-switching remain unverified.
3. **Emotion:** the documented public voice control includes speed; no verified user-facing emotion conditioning API has been established. SwarAI must implement shared, lightweight prosody controls only where the backend can support them without claiming model-native emotion.
4. **Concurrency:** the upstream model session is mutex-protected. Start with one synthesis slot and benchmark sustained latency before raising concurrency.
5. **Version pinning:** pin an exact upstream commit or crate version and record model/voice checksums. Do not use an unpinned Git branch in production.

## Pilot implementation sequence

1. Create an isolated, optional Kokoro adapter behind a SwarAI feature flag; keep Mithi available during evaluation.
2. First make the CPU-only dependency/build profile explicit. Do not enable GPU provider libraries on the factory server.
3. Load one model session and the four Hindi voice assets; map the four SwarAI product IDs to the upstream IDs.
4. Add deterministic Hindi, Indian English and Hinglish G2P audit output and a Neway pronunciation lexicon.
5. Generate the committed `tests/fixtures/tts_pilot_corpus.json` for all four voices.
6. Compare listening scores and record exact model/voice checksums.
7. Benchmark on the actual i5-7500U / 12 GB Ubuntu host: startup, RSS, CPU, first-audio latency, real-time factor, and one/two/three-call sustained behaviour.
8. Adopt only if language quality, licensing, CPU-only deployment and product voice distinction pass.

## Decision

Proceed with Kokoro as the first technical pilot because it has four real Hindi speaker assets and a plausible single-session/small-voice-pack architecture. Do **not** call it production-ready yet. The CPU-only dependency profile and Hindi/Hinglish G2P are the two immediate engineering gates. No hardware performance result is available at this stage.

## Upstream references

- https://github.com/pguso/kokoro
- https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX
- https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX/tree/main/voices
- https://developers.google.cn/edge/mediapipe/solutions/audio/text_to_speech
