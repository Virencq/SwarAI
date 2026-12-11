# Hinglish dispatch holdout

**Milestone 1 remains open.** The spelling that helped one quotation line did not clear a second line on the same Supertonic F1 preset. The independent recognizer did not recover the complete dispatch instruction on any rendering; in particular, do not trust the model to preserve the meaning of “before dispatch” yet.

The [holdout fixture](../tests/fixtures/tts_dispatch_holdout.json) was set before rendering. It is one new Neway line, not an 80-clip batch. The [raw evidence](evidence/tts_dispatch_holdout.json) contains four renderings, plus narrowband versions with 300–3400 Hz filtering and 8 kHz G.711 μ-law encoding.

| Input / mode | Full-band automatic readback | Narrowband automatic readback |
| --- | --- | --- |
| Roman / language-agnostic | “se pehle” and the final verb did not read back cleanly | The same two parts remained unclear |
| Mixed / language-agnostic | “before” was rendered as “people” in readback | The same phrase remained unclear |
| Mixed / Hindi | “before” and the final verb did not read back cleanly | The recognizer returned “from this patch”, not “before dispatch” |
| Spoken-spelling / Hindi | The closer “se pelly” was still not a clean result | “se behle” was recognizable, but key terms and the final verb were distorted in readback |

These are recognizer outputs, not proof of the model's exact phonetic errors. The simulated codec does not model carrier echo, packet loss, speaker volume or live conversational pace. Local cloud CPU timings are not a factory-server result. No production normalization, voice model, runtime dependency or UI behavior changes.

## Reproduce

Use the separately acquired and verified [TTS pilot assets](TTS_CPU_PILOT.md). The optional narrowband export needs FFmpeg. The output directory must not already exist.

```sh
python tools/tts_hinglish_gate.py --workdir ~/swar-pilot \
  --fixture tests/fixtures/tts_dispatch_holdout.json \
  --out ~/swar-pilot/dispatch-holdout --telephone
```

The renderer verifies the asset manifest before initializing a CPU session, then writes the original and optional telephone versions and a JSON report. It does not download models, run a recognizer, launch GitHub Actions or alter product text. The evidence used multilingual faster-whisper-base locally in CPU int8 with beam size 5, both auto language and explicit Hindi, on 16 kHz PCM decoded from each WAV. Use native listening before any acceptance decision.
