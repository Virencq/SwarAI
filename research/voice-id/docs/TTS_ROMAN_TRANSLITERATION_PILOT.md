# Automatic Roman Hindi spelling: not ready to ship

**Milestone 1 remains open.** The prior spelling comparison used a manual
map for one sentence. This run froze the existing conservative word router
and evaluated [AksharaLP-1M-v2](https://huggingface.co/sourojitdotcom/AksharaLP-1M-v2/tree/610c0fc730e20b4219badaeb5c4c716ee22f84b7)
as an automatic Roman-to-Devanagari converter. Only words classified as
Hindi are candidates for replacement. The author publishes Apache 2.0
weights/code and a NOTICE with third-party attribution.

The [small call-oriented fixture](../tests/fixtures/tts_roman_xlit_holdout.json)
has one earlier dispatch regression, new spelling variants, two lines
with negation, and checks for raw amounts, model codes, dates, brands,
email and a URL. It is a synthetic targeted regression set, not a
representative benchmark. Spelling is scored against the accepted
forms in the fixture; spelling differences are not all audible errors,
but missed or altered negation blocks promotion.

## Result

| Method | Accepted Hindi word spellings | Critical-word failures | Non-target tokens changed |
| --- | ---: | ---: | ---: |
| Core, independent words | 30 / 46 | 4 / 5 | 0 / 53 |
| Dictionary, independent words | 29 / 46 | 3 / 5 | 0 / 53 |
| Dictionary with context, fixed English slots | 38 / 46 | 2 / 5 | 0 / 53 |

Context kept non-target tokens fixed rather than relying on the vendor's
full-sentence classifier. It recovered the entire dispatch regression and
the full “if payment has not arrived, don't dispatch yet” sentence.
But it changed `mat` to `मात` instead of `मत` in the separate packing
instruction and left `bhejiye` unconverted in the balance instruction.
No configuration cleared the critical-word check. Leave automatic
Roman spelling out of production.

In the cloud diagnostic, the ~0.67 MB core loaded in ~42 ms and decoded
a word in ~69 ms median. The optional pack adds ~15.6 MB; with context the
load took ~8.5 s, and the median for these ten sentences was ~453 ms.
Those are not factory or inference end-to-end timings.

[Case evidence](evidence/tts_roman_transliteration_pilot.json) records exact
changes and timings. Keep amounts, dates and codes protected through a
separate speech-readback gate; unchanged source tokens do not establish
that a TTS voice reads them correctly. A paired Flash Ahana phone test of
the correctly normalized no-payment line recovered both negative Hindi
phrases, but Whisper still altered “payment” and “dispatch.” The automatic
readback alone cannot verify what a caller would hear.

## Reproduce

Download and verify the files in the [asset lock](../tests/fixtures/tts_roman_xlit_assets.json)
at the pinned revision. Use the same [COMI-LINGUA training CSV](TTS_ROMAN_ROUTING_PILOT.md)
as the word-routing pilot. The diagnostic uses Python 3.12 and local Node
24.24.0; it makes no network request at inference.

```sh
python tools/tts_roman_xlit_probe.py --assets ~/aksharalp --train LID_train.csv --out core.json
python tools/tts_roman_xlit_probe.py --assets ~/aksharalp --train LID_train.csv --out dict.json --dict
python tools/tts_roman_xlit_probe.py --assets ~/aksharalp --train LID_train.csv --out context.json --dict --context
```

No model weights, corpus data, third-party code or dictionary were
bundled with the project. The diagnostic does not modify the browser,
Rust backend, production voice roster or API.
