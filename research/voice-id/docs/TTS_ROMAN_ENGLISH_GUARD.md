# Roman Hinglish: an English dictionary is not a safe routing gate

**Decision: do not apply automatic Roman-to-Devanagari rewriting in the Flash preview.** The dictionary guard reduces one kind of mistake but does not reliably resolve words with both Hindi and English meanings. The preview still takes human-authored mixed script only when Hinglish is selected.

## Comparison

Reused the original frozen COMI-LINGUA word baseline and the [pinned contextual word tagger](TTS_ROMAN_CONTEXTUAL_ROUTING.md). The guard uses membership in the four English pronunciation dictionaries from Misaki 0.9.4, already a Flash dependency. This test uses only their keys, never their pronunciation data, and does not bundle a dictionary. It runs no speech inference.

- **Baseline:** conservative COMI-LINGUA word counts.
- **Context:** route an eligible token at contextual Hindi/Urdu score ≥0.95.
- **Dictionary rescue:** keep baseline routes; add high-score contextual ones only for words not found in English dictionaries.
- **Homograph check:** additionally require context to confirm English dictionary hits and two distinct non-English baseline hits in the sentence before allowing any routing.

All four policies use the same shape guard for numbers, identifiers, internal capitals, links and email. Reused the previous [call-text set](../tests/fixtures/tts_roman_xlit_holdout.json), then added an [independent synthetic call set](../tests/fixtures/tts_roman_guard_holdout.json), including two English-only controls, a code-switched floor-mat instruction, and Hindi `do` for “two.” The policies were fixed before scoring the new lines. Counts are token occurrences, not unique words. These sets are not representative benchmarks.

| Set and policy | Hindi routed | Other tokens wrongly routed | Critical Hindi missed |
| --- | ---: | ---: | ---: |
| Earlier, baseline | 39/46 | 0/53 | 1/5 |
| Earlier, context | 41/46 | 9/53 | 0/5 |
| Earlier, dictionary rescue | 43/46 | 1/53 | 0/5 |
| Earlier, homograph check | 43/46 | 1/53 | 0/5 |
| New, baseline | 53/60 | 3/76 | 4/20 |
| New, context | 53/60 | 12/76 | 2/20 |
| New, dictionary rescue | 57/60 | 3/76 | 1/20 |
| New, homograph check | 51/60 | 1/76 | 4/20 |

The rescue guards ordinary English such as `battery` and `invoice` where the previous contextual-only pass would have routed them. It still flags `proforma`, which is absent from the dictionaries, and inherits the baseline's misrouting of `mat` and `main` in English. The stricter policy preserves `main power` and the standalone English `floor mat`, but still wrongly routes `mat` in the mixed-language floor-mat sentence and misses negation in other lines. All policies miss Hindi `do` in the new unit-count case. No protected identifier or address was routed.

This verifies **routing labels, not pronunciation**. No input text was modified, no audio was generated, nothing was added to inference, and no release gate passed.

## Reproduce

Use verified contextual model assets from the previous diagnostic, the COMI-LINGUA training CSV, the Misaki 0.9.4 `misaki/data` directory and a CPU Python environment with NumPy 2.3.5, ONNX Runtime 1.23.2 and Tokenizers 0.22.2. The probe verifies every input asset SHA-256 before loading.

```sh
python tools/probe_roman_guard.py \
  --wordlid /path/to/pinned-wordlid --misaki-data /path/to/misaki/data \
  --train /path/to/LID_train.csv --out roman-guard.json
```

Both offline runs returned byte-identical [token-level evidence](evidence/tts_roman_english_guard.json).

### Do not rely on Roman “nahi karna” or “karna mat”

The prior preview accepted both phrases in mixed-script shipment instructions.
In the [local phone-audio rehearsal](evidence/tts_flash_roman_karna_guard.json),
one automatic readback fused “karna mat”, and the judges disagreed on another
Roman instruction. These results do not establish what a listener would hear
or that either line reversed the instruction.

The Flash preview now asks for Devanagari instead of the
tested adjacent Roman phrases, or for an Indian English restatement. For example, use **नहीं करना** or **करना मत**.
It leaves script text unchanged. The spoken Devanagari control and an English
sentence about a packing mat kept identical WAV bytes. The rule does not
cover every Roman Hindi phrasing and does not approve a production voice.
