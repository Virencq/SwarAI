# Scripted-call clause boundary pilot

**Milestone 1 remains open.** This experiment tests whether a pause between
two clauses makes a short Hindi “don't” more reliable when the clauses
contain English product or service terms. It does not rewrite user text
or change SwarAI's speech API.

The short synthetic packing-list and pickup examples each have a positive
and a negative action, differing only by `मत`. Every variant uses the
same pinned Flash Ahana voice and seed. The joined version sends both
clauses to one synthesis call with a comma between them. The split version
renders each clause as a sentence and joins the samples with 180 ms of
silence. This changes both the break and the model's context, so it does
not isolate silence alone.

Phone-band diagnostics use 8 kHz G.711 mono and a 300–3,400 Hz filter.
The comparison checks whether an explicit negative word is present only
when expected. Preservation of the rest of the instruction, human
listening quality and factory performance remain separate gates.

## Result

| Phone readback | Negative word found | No extra negative word in positive clip |
| --- | ---: | ---: |
| Joined | 1 / 2 | 2 / 2 |
| Split | 1 / 2 | 2 / 2 |

Both forms kept `मत बुक` in the pickup case. Both fused the packing-case
`मत भेजिए` into an unclear form in the transcript, including with the
180 ms break before the action clause. The break did not improve this
predeclared polarity check. Some English terms were still distorted, and
these counts are not equivalent to a listener understanding all four
instructions. The eight full WAVs and eight G.711 files reproduced
byte-for-byte. No new clip was sent for review.

Leave the automatic rewrite and segmentation policies unchanged. Do not
use this fixture to justify a live-call rollout.

## Reproduce

Use the same local [Flash assets and environment](TTS_FLASH_PHONE_PILOT.md).

```sh
HF_HUB_OFFLINE=1 TRANSFORMERS_OFFLINE=1 OMP_NUM_THREADS=2 MKL_NUM_THREADS=2 \
  python tools/tts_script_boundary_probe.py --assets ~/mithi-flash --out ~/script-boundary
```

The [evidence](evidence/tts_script_boundary_pilot.json) records both
text forms, digests and automatic readback. No audio is bundled.
