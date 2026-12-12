# Flash phone test: ambiguous Roman Hinglish words

**Milestone 1 remains open.** This test compares raw Roman input with manually written mixed-script input. It uses the pinned Flash worker on a local development CPU, not the browser route (which still rejects Roman-only Hinglish). Nothing rewrites user input automatically.

Four independent instructions put English and Hindi readings of `do`, `mat`, and `main` in context. The same pair of scripts was rendered with Ahana, Vaidehi, Anirban and Nakul: 32 takes. Both recognizers read the same hash-verified files after 300–3,400 Hz band limiting and 8 kHz G.711 µ-law encoding. Read the [32 paired transcripts and audio digests](evidence/tts_flash_homographs.json); phonetic spelling differences and recognizer errors are not automatically synthesis errors.

- **Do not move the floor mat until power is off.** Mixed input materially improved recovery of `jab tak` in Shruti, but several English words still varied across voices and judges.
- **Leave the floor mat in place; keep two spare pads.** Swift returned `do spare pads` for 4/4 mixed-script renders and 1/4 raw Roman renders. Shruti wrote `दो` for all four mixed renders; it still did not reliably return the whole instruction, including the English object and plural pads.
- **Reserve the main unit; keep one unit for dispatch.** The amount generally came through both scripts; English `Do` still became `Door` on one mixed-script voice. An English prefix does not make every rendering reliable.
- **I’ll turn off the main switch; don’t turn off the backup.** Shruti recovered both clauses on all four mixed-script renders, except for harmless `of/off` spelling in one transcript; the verb in the first clause was malformed on all four Roman renders. Swift also recovered the intended phrases in mixed script but sometimes doubled `main` or wrote `Ab` instead of `Aap`. Listen blind before treating either as a pass.

**Decision:** Keep mixed-script entry available for the test build. Do not enable automatic rewriting or claim a Roman-only fix. These are warning cases, not a representative benchmark or a replacement for native/factory testing.

## Reproduce locally

Use the [pinned Flash assets and CPU setup](FLASH_LOCAL_PREVIEW.md), FFmpeg, and local Shruti Hindi int4 plus Swift CT2 int8 from the [calibrated readback setup](TTS_HINGLISH_JUDGE_DISAGREEMENT.md). No server, cloud inference or user data is used.

```sh
python tools/probe_flash_homographs.py --assets /path/to/flash --out ./flash-homographs
python tools/read_flash_homographs.py --shruti /path/to/shruti/onnx \
  --swift /path/to/swift-ct2 --out ./flash-homographs
```

Run the second command in the offline recognizer environment. Model and worker checks use the existing Flash manifest. Seed 101, two Torch intra-op threads and one inter-op thread; no changes to pace or voice styles. Swift CT2 revision `8f50a88487a1d5ceb9e7b977cf86fa5049038c96`, model.bin SHA-256 `223a6e80ea056a01a7bf748a44e7a1c11ab79601ce5f84720365aac38565b87f`. The JSON stores the input lines and both transcripts without subjective scores.
