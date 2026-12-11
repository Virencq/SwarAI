# Milestone 1: speaking structured amounts and tags

**Decision:** typed amounts have a promising narrow improvement. Do not adopt a general number or ID rewrite, and do not select the model. Spell-out recovered both new amounts in both readback systems; no variant clearly recovered both exact tags. No Rust, browser, STT or deployment changes.

## Method

A matched comparison using the same checksummed multilingual Pocket TTS checkpoint and diagnostic reference as the [Pocket test](TTS_MULTILINGUAL_POCKET_PHONE_PROBE.md). CPU, 24 kHz output, seed 0 per clip, temperature 0.3, one decode step, no quantization changes. Four new inputs outside the previous phone holdout used fixed templates. Only the explicitly typed field changed: direct raw input, Hindi words, or English words. No free-text substitutions. Currency strings and tags were supplied as separate test values; this does not test a parser or justify rewriting text such as versions, dates or account numbers. Used G.711 and the existing [Shruti and Swift setups](TTS_HINGLISH_JUDGE_DISAGREEMENT.md). All 12 clip hashes verified. No human listening.

## Readback

A pass here means both recognizers recovered the exact typed field's meaning, not the whole line. Both required the amount plus currency, or the tag's letter plus ordered digits. A clear pronunciation written in another script or as digits is equivalent; an ambiguous letter (e.g. the Hindi word “भी”) isn't credited.

| Field | Direct raw input | Hindi spell-out | English spell-out |
| --- | --- | --- | --- |
| INR 28,500 and INR 82,500 | 0/2 | 2/2 | 2/2 |
| B204 and B240 | 0/2 | 0/2; digits recovered in order but the B reads as “भी” | 1/2; B240 recovered, B204 read with P |

Context still needs checking. Some versions blur “insurance top-up” or omit “warranty claim” on readback. This makes the Hindi amount wording worth testing in a native review, but not safe to promote as a general frontend rule. The exact mixed-script and Roman holdouts remain unchanged. For a subsequent ID experiment, keep tags structured and use a new contrast to test whether a spoken letter cue fixes the letter without changing digits or context; don't tune on these clips.

[Exact inputs, both transcripts and clip SHA-256s](evidence/tts_typed_field_phone_probe.json).

## Follow-up: cue words for the first letter

A fresh, matched test compared a bare spoken letter with a cue such as “P as in Papa.” Kept the digits and the rest of the template unchanged. Tested P607/B607 (mixed-script repair line) and T670/D670 (Roman return line), so both within-template contrasts differed only by letter. Same pinned Pocket setup and phone readback as above. All eight phone hashes were verified; no runtime changes.

| Phone readback criterion | Bare letter | Cue |
| --- | --- | --- |
| Letter unambiguous in both transcripts | 1/4 (P alone) | 4/4 by the matching cue word, not necessarily by the isolated letter |
| Exact full tag unambiguous in both transcripts | 0/4 | 0/4 |

Shruti preserved the ordered digits in all four cue clips. Swift emitted an extra or wrong digit, or an ambiguous numeral sequence, on every cue clip (e.g. D670 as `D as in delta 0670`). The cue makes the intended letter recoverable in this automatic comparison, but it did not establish usable full-tag accuracy. Neither recognizer’s output proves what a person hears. Do not strip leading zeroes or use the exact same strategy on customers’ real identifiers. No general rewrite or model choice; continue with native listening or a materially different candidate rather than more edits to these examples.

[Exact cue inputs, both transcripts and phone hashes](evidence/tts_tag_cue_phone_probe.json).
