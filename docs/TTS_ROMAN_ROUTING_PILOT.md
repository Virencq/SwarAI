# Roman Hinglish: conservative word-routing pilot

**Milestone 1 remains open.** The Flash audit showed that a Roman Hinglish
sentence in Hindi mode still sends all Latin words to the English
pronunciation path. This experiment labels candidate Hindi words while
leaving every original token untouched. It makes no change to SwarAI's
runtime, voice roster, or API.

## Held-out word routing

We evaluated [COMI-LINGUA](https://github.com/lingo-iitgn/COMI-LINGUA/tree/f02e16a1a513cdf29cfaf20b19c007dd89d8083a)
(CC BY 4.0, [Sheth et al., EMNLP 2025](https://aclanthology.org/2025.findings-emnlp.422/)).
The experiment uses rows with both Hindi and English labels and no
Devanagari. A Latin word received a reference label only if at least two
annotators agreed on its position, text and language. The machine-predicted
column was ignored. Case, punctuation, links and mentions were ignored for
cross-split duplicate checks; 596 evaluation rows matched training rows.
There may still be other near duplicates.

| Rule | Correctly routes Hindi | Incorrectly routes English |
| --- | ---: | ---: |
| Keep all Latin words | 0 / 2,574 | 0 / 1,077 |
| Word-majority baseline | 2,257 / 2,574 | 50 / 1,077 |
| Conservative: ≥3 Hindi training occurrences and ≥95% Hindi | 1,998 / 2,574 | 3 / 1,077 |

The conservative route protects more English while leaving 22.4% of
Hindi reference words untouched. Its results are from 204 unique held-out
rows, not a production accuracy estimate. The code retains unknown words,
acronyms and mixed-case terms. Explicit checks retained ₹1,25,000, UPI,
NW-51, OT-750, WhatsApp, an email address and a URL even when the
test dictionary deliberately favored Hindi.

## One speech comparison

We rendered the original warranty/quotation line and a second version
where only the six detected Hindi words were manually written in
Devanagari. Language and voice settings stayed the
same, and warranty, details, email and quotation stayed in Latin script.
At 8 kHz G.711, local Whisper-small more clearly recovered the Hindi
request (“कर दीजे” and “भेज दीजे”) from the routed version. This supports the
routing hypothesis for that line. It does not validate the accent,
naturalness or an automatic transliteration algorithm.

## Reproduce

Download the two LID CSVs from the pinned COMI-LINGUA revision. Resolve
the LFS object for training; do not use the pointer file. Match the hashes
in the [evidence](evidence/tts_roman_routing_pilot.json). No corpus data,
word-count table or audio is bundled.

```sh
python tools/tts_roman_routing_probe.py \
  --train LID_train.csv --held-out LID_test.csv --out routing.json
```

The routing report repeated byte-for-byte. The speech evidence records the
explicit spelling map, the Flash settings and paired file digests. Render
both logged texts with `model.synthesize(text, lang="hi", voice="ahana",
seed=101)` using the same [pinned Flash setup and telephone conversion](TTS_FLASH_PHONE_PILOT.md).
Before considering production, evaluate a general transliteration method
on unseen variants and measure the complete speech output with native
listeners. Keep a safe fallback when language or pronunciation is uncertain.
