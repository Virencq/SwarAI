# Model and dependency licence register

Last reviewed: 2026-12-08. This is an engineering register, not legal advice. Re-check the exact model revision, weights, tokenizer, dataset and dependencies before redistribution or paid deployment.

| Candidate | Intended role | Declared terms | Decision |
|---|---|---|---|
| Oomni/Mithi Tiny | Initial Hindi/English TTS adapter | Apache-2.0; upstream says commercial use is allowed with attribution | Experimental adapter accepted; keep licence and attribution; evaluate Python dependency licences separately |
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
