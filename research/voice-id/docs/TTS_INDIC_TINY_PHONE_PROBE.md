# Milestone 1: Indic Tiny TTS Hindi phone probe

Tested a materially different acoustic model and frontend, not another edit to the earlier packing/pickup phrases. The [Hindi model](https://huggingface.co/sulabhkatiyar/indic-tiny-tts-hindi/tree/0ec944736087f6815201c3efc6403e58b24ae091) uses Matcha-style flow matching, Vocos and two Hindi speaker IDs. Pinned 85 upstream files, verified LFS SHA-256 or Git blob hashes before import, and used ONNX Runtime 1.23.2 CPU, two threads, female preset `hi_F`, seed 0, with the publisher's opt-in `romanised=auto`. Acoustic weights are declared CC BY 4.0; Vocos is separately MIT; Roman input tables have separate CC BY-SA 4.0 terms. No vendor files were added to SwarAI.

Rendered each of the 16 [fresh fixture inputs](../tests/fixtures/tts_phone_meaning_holdout.json) without retuning. 24 kHz source and 8 kHz G.711 mu-law clips stayed local. All 32 hashes matched on repeat. Render latency **0.15–0.32 s** for **3.57–6.17 s** of audio on an AMD EPYC 9V74 cloud host; not an Intel i5 measurement. [Raw text, hashes, readback and timing](evidence/tts_indic_tiny_phone_holdout.json).

| Meaning check | Correct in Shruti phone-band automatic readback | Failure |
| --- | ---: | --- |
| Use vs do not use | 4/4 | None in this proxy |
| Before vs after | 4/4 | None in this proxy; the frontend produced different Roman-derived spellings |
| ₹15,000 vs ₹50,000 | 3/4 | Roman ₹15,000 clip read back without an amount |
| H479 vs H749 | 2/4 | Both H749 clips read back as H79 |

These are critical-meaning counts, not whole-utterance word accuracy or native certification. The normalized input retained both intended digit sequences and amount words, so the observed losses do not originate in those text transformations; synthesis and recognizer errors remain unresolved. English business words in this Hindi frontend are rendered through Devanagari, not demonstrated as a native English voice.

The separate [Indian English model](https://huggingface.co/sulabhkatiyar/indic-tiny-tts-english/tree/c2b1dd7607a2198483a7373a4d861e6663cc1c7c) has its own male/female LIMMITS/SYSPIN speakers, while the Hindi model uses Rasa speakers. The ONNX vocoder hash is shared, but that does not make identities shared between checkpoints. No basis to count them as four multilingual product voices. The distinct [bilingual StyleTTS2 Monica release](https://huggingface.co/superU-AI/Style-tts-hindi-monica/tree/9ec8677ab3d5123c60055c1b41338a393f5fe1ee) lists one voice, multi-GB training checkpoints and no license in its model metadata; not run.

**Decision:** Indic Tiny is a useful CPU-only quality comparator, not selected. Keep Milestone 1 open. No runtime changes, no clip sent. Do not retune on this holdout; lack of a suitable roster and native/factory evidence remain gates.
