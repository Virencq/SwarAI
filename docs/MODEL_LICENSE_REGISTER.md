# Model and dependency licence register

Last reviewed: 2026-12-08. This is an engineering register, not legal advice. Re-check the exact model revision, weights, tokenizer, dataset and dependencies before redistribution or paid deployment.

| Candidate | Intended role | Declared terms | Decision |
|---|---|---|---|
| ggml-org/whisper.cpp + OpenAI Whisper multilingual weights | STT benchmark candidate | MIT for upstream runtime and Whisper code/weights; verify exact converted weight source and third-party build dependencies in pinned release | Candidate approved for local evaluation only; Hindi supported by multilingual checkpoints; Hinglish accuracy unproven |\n| Oomni/Mithi Tiny | Initial Hindi/English TTS adapter | Apache-2.0; upstream says commercial use is allowed with attribution | Experimental adapter accepted; keep licence and attribution; evaluate Python dependency licences separately |
| Supertone/Supertonic 3 | Expressive multilingual TTS alternative | OpenRAIL-M with downstream use restrictions and redistribution obligations | Do not bundle as default; separate legal/product review required |
| Piper hi_IN Pratham | Hindi TTS benchmark reference only | Voice model card identifies CC BY-NC-SA 4.0 training dataset | Excluded from commercial product unless rights holder grants separate permission |
| Piper hi_IN Priyamvada / Rohan | Hindi TTS benchmark reference only | Verify each exact model card and dataset terms independently | Not approved for commercial use until cleared |

## Important distinctions

- A repository's top-level code licence is not automatically the licence for each trained voice.
- The Piper voices repository may show MIT for repository files while an individual voice model card identifies a non-commercial dataset licence. The model's own provenance matters.
- OpenRAIL-M permits some commercial use but is not an unrestricted permissive open-source licence. Its use restrictions must be passed to downstream users when distributing the model.
- Mithi Tiny is the only current first-choice TTS candidate because its model card declares Apache-2.0 and a commercial-use grant. This does not replace a complete dependency and provenance audit.

## Sources

- Mithi Tiny model card and limitations: https://huggingface.co/Oomni/mithi-tiny
- Supertonic 3 model card and OpenRAIL-M: https://huggingface.co/Supertone/supertonic-3
- Piper Pratham model card: https://huggingface.co/rhasspy/piper-voices/blob/main/hi/hi_IN/pratham/medium/MODEL_CARD
- sherpa-onnx Hindi TTS catalogue: https://k2-fsa.github.io/sherpa/onnx/tts/all/Hindi/index.html


## STT candidate review — Whisper.cpp (2026-12-08)

The first CPU-first STT benchmark candidate is `ggml-org/whisper.cpp` with the multilingual `tiny` and `base` checkpoints. The upstream runtime is MIT-licensed, supports CPU-only inference and Windows, Linux and macOS. The OpenAI Whisper project states that both code and model weights are MIT-licensed. Its multilingual checkpoints include Hindi; do not use the English-only `.en` checkpoints for Hindi audio.

Indicative upstream model footprint:
- `tiny`: 75 MiB on disk; approximately 273 MB runtime memory.
- `base`: 142 MiB on disk; approximately 388 MB runtime memory.

These are upstream reference figures, not measurements on the SwarAI factory server. Start with tiny and base; benchmark actual Hindi, Indian English, noisy telephone audio and Hindi-English code-switching before selecting a default. Whisper's multilingual support does not prove high-quality Hinglish recognition. Keep model files pinned by revision and checksum. Audit the exact `whisper.cpp` release, ggml submodule, compiler/runtime dependencies and converted model provenance before redistribution.

Sources:
- https://github.com/ggml-org/whisper.cpp (MIT runtime, CPU and cross-platform support)
- https://github.com/ggml-org/whisper.cpp/blob/master/models/README.md (model sizes and multilingual checkpoint distinction)
- https://github.com/openai/whisper (multilingual recognition, language identification and MIT code/weights)
- https://github.com/openai/whisper/blob/main/model-card.md (model limitations and need for domain-specific evaluation)

## Current STT selection — Faster-Whisper Small

The Windows profile uses Faster-Whisper 1.2.1 with the multilingual Systran/faster-whisper-small CTranslate2 model, CPU INT8 inference. Both upstream projects declare MIT terms; this is not a blanket clearance of transitive packages or a complete redistribution audit. Hindi and English recognition, code switching and latency still require real-audio acceptance tests. Preserve attribution and audit the exact downloaded snapshot and wheels before redistribution.

- https://pypi.org/project/faster-whisper/1.2.1/
- https://github.com/SYSTRAN/faster-whisper
- https://huggingface.co/Systran/faster-whisper-small
