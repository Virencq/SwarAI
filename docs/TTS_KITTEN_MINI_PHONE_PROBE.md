# Milestone 1: Kitten TTS 2 Mini phone probe

**Decision: do not select.** Kitten Mini has four documented Hindi voice slots in one small graph. The bundled English roster does not include those four names, and the phone readback still corrupts critical details in Hinglish. English with the same four identities and native listening are unverified.

- Evaluated the publisher’s [Kitten TTS 2 Mini int4](https://huggingface.co/KittenML/kitten-tts-2-mini/tree/8e89ae2a718ee4bb893c67d67657e520e6112faf) (47,468,831-byte graph plus 2,089,954-byte Hindi voice pack; the model card declares Apache-2.0 for models, voice packs and bundled G2P). Verified Git/LFS hashes of all fetched assets before loading. This is not the similarly named 1.7B model, which carries separate license terms.
- Tested Priya, Ananya, Arjun and Vikram in Hindi mode. Four different style-pack tensor hashes and different output waveforms are not a native assessment of voice identity. The pinned [client](https://github.com/KittenML/KittenTTS/blob/364849a60c7584da5c4b3bd612df88551076876c/kittenml/kittentts2_tiny/model.py)'s public voice resolver rejects each Hindi name when English is explicitly selected. Do not substitute the separately bundled English voices into the same four slots.
- Ran the [fixed phone holdout](../tests/fixtures/tts_phone_meaning_holdout.json) unchanged: 16 Priya lines and the mixed-script use/avoid pair in the other three voices. Offline CPUExecutionProvider (ONNX Runtime 1.23.2, two intra-op threads, speed 1), upstream Hindi frontend (espeakng-loader 0.2.4; phonemizer-fork 3.3.2). All 22 phone hashes verified, no frontend symbol drops. Eleven of 16 Priya phoneme strings exactly duplicated Prakriti’s Ahana phone input, including both raw Roman order strings; new acoustic weights did not remove the shared frontend problem.
- Cloud EPYC 9V74 warm synthesis took 1.89–3.25 s for 3.78–6.10 s WAVs, median real-time factor 0.50. This is not factory i5, process peak memory, latency to first audio or call-concurrency evidence.

G.711 phone readback with the [same two offline recognizers](TTS_HINGLISH_JUDGE_DISAGREEMENT.md):

| Contrast | Result |
| --- | --- |
| Mixed-script lift | Both judges preserved use versus avoid in all four voices, with errors in surrounding wording or product terms; the Roman Priya wording was much less clear. |
| Before/after | Both recovered the mixed-script contrast. Neither supplied a reliable Roman sentence pair; Swift recovered `baad` but garbled other words. |
| Fee | Both recovered 15,000 and 50,000 in mixed script. On Roman 50,000 Shruti read 50,000 while Swift read 25,000. |
| Reference codes | No exact full code from either judge in either script. On mixed H479 both read an extra “one” instead of H. |

These are recognizer diagnostics, not verified speech errors or native approval. No model, roster, public runtime or milestone was promoted. [Exact inputs, timings, phonemes, transcripts and asset/audio hashes](evidence/tts_kitten_mini_phone_probe.json).
