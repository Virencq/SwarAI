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
