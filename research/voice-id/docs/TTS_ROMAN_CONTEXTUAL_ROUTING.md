# Milestone 1: contextual Roman-Hindi routing screen

**Do not use the contextual tagger to automatically rewrite call text.** It recovered decision words the baseline missed, but it also flagged ordinary English words for transliteration with high confidence. This is a text diagnostic, not a TTS or STT change.

Tested [AltSlate Indic Chat Word-LID Small](https://huggingface.co/altslate/indic-chat-wordlid-small/tree/9861e3596aa63abb197ef5faa6274029305a38c2) (published Apache-2.0 weight terms). Used the pinned 141,991,837-byte dynamic int8 ONNX export, tokenizer and config. Verified upstream Git/LFS hashes, then ran offline on the CPUExecutionProvider (ONNX Runtime 1.23.2; two intra-op, one inter-op thread). No outside code or remote inference was used.

- Used the same 10 [call-text regressions](../tests/fixtures/tts_roman_xlit_holdout.json), unchanged (blob `05b72513c85c4df913a5d357076d6e880116aea8`): 46 target Hindi token occurrences, 53 keep-as-written token occurrences, five critical targets. These are occurrence counts, not vocabulary counts. No tuning on this fixture.
- Whitespace-split input, publisher tokenizer in pretokenized mode, first-subtoken logits only. The argmax policy routes labels `hi` or `ur`; the 0.95 diagnostic routes when their combined softmax mass is at least 0.95. The publisher notes ambiguity between those labels in Latin script; that score is not a calibrated probability of correct call pronunciation. No score threshold was fitted.
- Applied the same no-rewrite eligibility filter to all policies: ASCII letters only after stripping outer punctuation, at least two letters, no all-caps or internal capitals; keep the fixture’s literal names/date words `Neway` and `March`. It leaves 16 tokens protected (including Devanagari already in the input). The baseline uses the existing COMI-LINGUA training word counts and the same conservative routing threshold. We tested the call regression directly, not the vendor’s COMI-LINGUA benchmark.

| Routing policy | Hindi marked for routing | Keep tokens wrongly marked | Critical Hindi tokens missed |
|---|---:|---:|---:|
| Conservative word list | 39/46 | 0/53 | 1/5 |
| Contextual argmax | 44/46 | 15/53 | 0/5 |
| Contextual set score ≥0.95 | 41/46 | 9/53 | 0/5 |

Both contextual policies caught the baseline miss `bhejiye`. Even at 0.95, the contextual model marked “Please,” “battery,” “backup,” “packing” and “invoice” for conversion. The guard excluded `UPI` and `OT-750` even though the model scored both above 0.95. All 99 token scores and route decisions repeated identically in a second offline run. No text was changed and no audio was generated.

Cloud EPYC 9V74 only: warm median 8.3–10.0 ms per short sentence over two runs, measured after tokenization/inference setup but including request tokenization and scoring. Process peak about 440 MiB including the test harness. No i5 numbers. The speed does not outweigh the false rewrites. Keep the conservative baseline diagnostic-only and retain human-authored mixed-script input for controlled comparisons until a candidate demonstrates protection for ordinary English words as well as identifiers.

[Asset hashes, timing and all token decisions](evidence/tts_roman_contextual_routing.json).
