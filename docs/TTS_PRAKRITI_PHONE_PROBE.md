# Milestone 1: Prakriti v1 phone probe

**Decision:** not ready to select. Prakriti has distinct fine-tuned weights and a different Hindi frontend, not just a renamed Kokoro export. It shows useful mixed-script results, but neither the Roman sequence contrast nor the exact codes passed the two-recognizer comparison. This is a quality diagnostic, not native listening.

- Tested [Prakriti v1 at `a04d488`](https://huggingface.co/anand-k-maurya/prakriti-v1/tree/a04d488eff0090b42cd3ed453d63db54ad08d91c) (82M Kokoro fine-tune; declares Apache-2.0). Verified all fetched Git blob and LFS hashes, including the 327,115,200-byte safetensors `753dde4aafea09fefb96c82f28a73bb75198e0e5058b25cd3cb42deaf25f2f98`. The publisher attributes two voices to Rasa (CC BY 4.0) and eight to speech from [Maya 2 Native](https://huggingface.co/maya-research/maya2-native)'s built-in synthetic personas. Do not treat names shared with Flash as evidence of independent speaker identities or count both sets together.
- Offline CPU, Kokoro 0.9.4, Misaki 0.9.4, Torch 2.8.0+cpu, two intra-op threads and one inter-op thread, neutral style and seed 0. Ahana ran all 16 unchanged [phone holdout](../tests/fixtures/tts_phone_meaning_holdout.json) inputs (blob `7c55ae39becb6f5f322706dcfe7f43f1aef23e54`); Rasa_F ran the four service-lift lines to compare the studio- and teacher-derived styles. Checked exact phonemes against vocabulary: zero out-of-vocabulary characters in these inputs. The Roman frontend still yielded different phones for the decision words (e.g. `pehle` → `pˈAəl` versus `पहले` → `pˈʌhleː`).
- G.711, Shruti and Swift using the [prior configuration](TTS_HINGLISH_JUDGE_DISAGREEMENT.md). All 20 clips non-silent with distinct verified phone hashes. Cloud EPYC 9V74 only: 1.17–2.83 s wall time for 3.35–6.03 s of WAV; median RTF 0.40; synthesis process peak RSS 2,056,696 KiB (~1.96 GiB). No i5, concurrency, first-audio or native-listening measurement.

| Holdout | Readback result |
| --- | --- |
| Service lift, mixed | Both recognizers distinguished use from avoid for Ahana and Rasa_F. A second offline decode of the original Rasa_F G.711 files (both SHA-256 hashes matched the evidence) reproduced `मत` in Shruti and `mat` in Swift on the negative line, and neither on the positive line. This doesn’t replace native listening. |
| Service lift, Roman | The action was present, but the rest of the wording degraded in both voices. Shruti retained Roman `mat`; Swift returned `math`, so don't claim both verified the negative. |
| Before/after | Both recovered the mixed-script contrast with Ahana; neither gave a reliable Roman contrast. |
| Amounts | Both values recovered in mixed script; Swift read both values in Roman, Shruti did not. |
| Reference codes | No exact full code recovered in both judges. For mixed H479, Swift read the H but Shruti read “at.” Roman codes were unclear. |

Different weights and a richer lexicon did not remove the raw Roman and exact-code blockers. No model, voices, or runtime were promoted. Preserve the holdout; an independently useful next step is a native review or a materially different, credible four-voice candidate.

[Exact inputs, phonemes, transcripts, timings and phone hashes](evidence/tts_prakriti_phone_probe.json).
