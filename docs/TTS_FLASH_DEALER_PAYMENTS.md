# Flash phone-band check: delivery charges and advance payment

**Decision: no production selection or automatic text rewriting.** Retain mixed-script Hinglish as the local preview input. Treat payment terms as requiring a blind human meaning check, even when written in mixed script.

Four voices read each of four short call scripts in Roman and mixed script. The English phrases stayed in Latin script in both versions. The quotation pair changes only the inclusion/negation cue; the payment pair contrasts paying an advance before vs after packing.

| Meaning | Roman input | Mixed input |
|---|---|---|
| Delivery charge included | Quotation mein delivery charge shamil hai. | Quotation में delivery charge शामिल है। |
| Delivery charge not included | Quotation mein delivery charge shamil nahin hai. | Quotation में delivery charge शामिल नहीं है। |
| Advance before packing | Packing se pehle advance jama kijiye. | Packing से पहले advance जमा कीजिए। |
| Advance after packing | Packing ke baad advance jama kijiye. | Packing के बाद advance जमा कीजिए। |

- **Payment timing:** Swift retained the expected before/after cue on all eight mixed takes and none of the eight Roman takes; the Roman reads used forms like “pay” or “board.” Tiny still garbled some mixed timing cues. This is a check of recognizable cues, not a full-sentence or human score.
- **Delivery charge:** Swift retained both meanings on all four mixed voices. Tiny did not: on Nakul's mixed **not included** take it returned “delivery charge shamil Yes,” losing the negation. On that exact phone WAV Swift returned “delivery charge shaamil nahin hai.” Tiny marked the negation on all four Roman takes; that does not establish that Roman works for the payment timing pair or that either decoder gives the authoritative reading.
- For listening, ask **Is delivery included?** and **When should the buyer pay the advance?** Keep expected answers hidden and rate meaning separately from how natural the voice sounds. Include the mixed Nakul quote exclusion first if convenient.

The pinned Python worker rendered all **32** complete 24 kHz WAVs using Hindi routing, seed 101 and two CPU threads, followed by 8 kHz G.711 μ-law with a 300–3,400 Hz filter. Both local recognizers decoded the same verified phone WAV hashes. Roman input was sent only to the diagnostic worker; Studio's Roman-only guard remains unchanged. [Exact scripts, hashes and transcripts](evidence/tts_flash_dealer_payments.json). No runtime changes, human ratings, factory i5 results or new milestone credit.

## Follow-up: say the delivery charge is separate

Compared two manual scripts with four voices through the actual Rust preview endpoint, then decoded the eight new phone WAVs and the two byte-identical Nakul quote controls from above. The test distinguishes the **business obligation**, not merely whether a “not” token appears.

- **Separate:** “इस quotation का delivery charge अलग से देना होगा।”
- **Already included:** “इस quotation में delivery charge पहले से शामिल है।”

Swift read both cues on all four voices. Whisper Tiny recovered a recognizable phrase for both sides on **Ahana and Vaidehi**: “alakse denahoga” vs “Pehle Si Shamil” or a close rendering. It recovered the separate cue on Anirban but garbled “already included.” On Nakul it returned a repeated unrelated character for the separate take and a garbled included cue. It reproduced the earlier drop of negation on the exact Nakul control. Using positive wording avoids relying on one negation sound but does not make the pairing reliable on every voice. The repeated characters are a decoder output, not evidence that those sounds were spoken.

For native listening, compare the separate vs included phrasing on Ahana first, with a hidden script; keep Nakul as a separate check, not a default replacement. These are illustrative alternatives and can change the commercial obligation if used out of context. Do not automatically substitute one sentence for another. [Exact data and hashes](evidence/tts_flash_charge_contrast.json). No change to Studio behavior, voice selection or milestone status.

## Follow-up: advance percentage symbols versus words

On Ahana and Nakul, `15%` and `50%` were compared with `पंद्रह प्रतिशत` and `पचास प्रतिशत` in the same mixed-script sentence. The pinned Hindi frontend normalized each pair to identical text and phonemes. The local Rust Flash preview produced byte-identical full and G.711 WAVs within each voice and percentage pair. Spelling out these percentages therefore changed nothing in the audio.

Across the four distinct phone clips, Swift recovered the correct number and percent on all four. Whisper Tiny recovered both 15% clips and returned ambiguous numbers on both 50% clips. This is disagreement between readbacks, not evidence that the model said a different amount. Before using this voice for payment terms, ask a listener who cannot see the script to write down the advance percentage and when the remainder is due. [Scripts, frontend trace, hashes and readbacks](evidence/tts_flash_advance_percent.json). No automatic rewrite, production selection or milestone change.

## Follow-up: distinguish 2.5 crore from 25 crore

In fictional quotations, Ahana read `₹2.5Cr` and `₹25Cr` as well as the corresponding full amounts `₹2,50,00,000` and `₹25,00,00,000`. The exact scripts ran through the pinned local Flash API in Indian English and mixed-script Hinglish. The eight rendered takes made six distinct phone WAVs: within each language both written forms of 25 crore produced identical WAV bytes. Both recognizers decoded the same hash-verified 8 kHz G.711 copies without changing the original WAVs.

- **Indian English:** both recognizers recovered both exact amounts in both forms.
- **Hinglish:** Swift recovered both amounts in both forms. Whisper Tiny misread both versions of 25 crore as 50 crore and did not reliably recover 2.5 crore in either form. Writing the full digits did not resolve this disagreement.
- A listener should write the amount from each unseen clip without a list of choices. Compare the short and full forms of 2.5 crore separately; do not count the two identical 25 crore waveforms as independent listening evidence.

[Exact scripts, audio hashes and both readbacks](evidence/tts_flash_crore_contrast.json). This is evidence for one candidate voice on phone-band copies, not proof of what listeners hear, a new rewrite rule, or acceptance for pricing calls. Studio and the preview API are unchanged.

For a two-clip blind check of the compact mixed-script versions, start the
local Flash preview and run:

```sh
python3 tools/pack_flash_dispatch_pair.py --crore --out ./flash-crore-listen
```

Use `--port` for a nondefault API port, or `py -3.12` in place of `python3`
on Windows. Open only `listen.html` with the listener. Ask for the exact
amount and currency of each clip before revealing the answer key. The
saved notes contain the pair ID; check it against the private `key.json`.
Nothing is uploaded. The two clips check decimal scale, not whether the
full-digit form is better, and do not approve a voice.

## Amounts pasted from formatted quotations

Ahana produced identical audio for `₹12 500` with an ordinary space, a
no-break space (U+00A0), or a narrow no-break space (U+202F). The pinned
frontend split the intended amount into “twelve rupees” followed by “five
hundred,” in Indian English and mixed-script Hinglish. The correctly grouped
`₹12,500` changed the waveform and retained “thousand” in the frontend.
Both offline recognizers recovered the exact Indian English total with
commas; Hinglish recognizers did not agree on an exact full transcript.
The frontend trace also reproduced the split with a thin space (U+2009)
and with several Devanagari digit groups. See the
[actual WAV hashes, pronunciation trace and offline readbacks](evidence/tts_flash_spaced_rupee_grouping.json).

Studio and the Flash preview API now flag these three typographic spaces
when they separate rupee digit groups. Confirm the amount and enter
`₹12,500` or `₹१२,५००`; the script is never rewritten. Spaces immediately
after the rupee sign are not digit separators. An ordinary space can also
split an amount, but is not blocked because it can separate distinct
items. This is a preview safeguard, not a pronunciation or production
sign-off.

## Negative balances and accounting parentheses

Twelve actual HTTP renders on Ahana used a fictional ₹1,250 balance in
Indian English and mixed-script Hinglish. In each mode, an ASCII hyphen
before the rupee sign, a Unicode minus before or after it, and the local
spoken word for minus produced **identical WAV bytes**. A positive balance
and parentheses-only `(₹1,250)` each produced a different WAV. The frontend
treated the parentheses as punctuation, not a negative sign. Neither offline
decoder heard a minus in the parentheses-only cases. Both kept the minus
in the signed cases, but Tiny did not reliably recover the Hinglish digits.
See the [exact prompts, WAV hashes, frontend trace and phone-band readbacks](evidence/tts_flash_signed_balances.json).

For a confirmed negative balance, explicitly say “minus” or “माइनस”.
If it means a credit to the listener, confirm that direction and name it
rather than relying on the ledger's parentheses. Parentheses can also be
ordinary punctuation, so the preview does not guess the business meaning
or rewrite them. No runtime change or human/model acceptance is implied.
