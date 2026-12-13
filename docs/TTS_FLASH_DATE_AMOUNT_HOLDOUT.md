# Flash: installation-date and amount holdout

A new mixed-script Hinglish line paired an installation date (12 January) with a total of ₹18,500. Through the release Rust API on a development CPU, all four Flash preview presets synthesized both presentations of the same information: numerals plus the Latin word «January», and an explicitly spelled date and amount. All eight WAVs passed format checks and were converted to 8 kHz mono G.711 μ-law. The [evidence](evidence/tts_flash_date_amount_holdout.json) records the exact inputs, model pins, timings, hashes and offline recognizer transcripts.

Swift read back the installation, date and exact total on three of four takes for **each** presentation. The written presentation failed that check for Ahana; the spelled presentation failed it for Vaidehi. Anirban and Nakul passed on both. Whisper Tiny did not unambiguously recover both the date and amount on any take; artifacts such as «8-8 hazar 500» were not counted as ₹18,500. There was no two-recognizer pass. These scores are manual checks of recognizer output, not independent human listening or proof of a model pronunciation fault. There is no evidence here for a default rewrite or a production voice decision.

A suitable next listening check is to play these eight phone-band clips blind and ask for the exact date and total, not a general intelligibility rating. Keep the preview controls, inputs and two-thread default unchanged. This does not establish Roman Hinglish support, voice rights, Windows behavior, or speed on the factory i5.

## Identical wording, separate requests

A follow-up generated the same spelled wording together and as two separate requests. The date retained mixed-script Hinglish mode; the amount sentence used Hindi mode because it contains only Devanagari. Both modes route to the same Flash Hindi synthesis setting. All four joined WAVs matched the earlier spelled-input SHA-256 hashes. Each result was again converted to 8 kHz mono G.711 and decoded independently by the same two pinned recognizers.

Swift now distinguished the ₹18,500 amount on 4/4 isolated takes versus 3/4 joined takes. Vaidehi's isolated amount is the one change in the exact-readback outcome. Whisper Tiny still recovered no unambiguous complete amount on any isolated take, and two short outputs produced repetitive number transcripts. That disagreement is not evidence that listeners hear a wrong or right amount; no automatic splitting or default text rewrite is justified. Treat this as a narrow candidate for blind listening only.

At two threads, the sum of the two complete request times was about 4–10% lower in the three warm voice comparisons on development CPU. Ahana's joined run was the first cold request and was excluded from that comparison. These are complete WAV wall times, not streaming or native hardware results. [Exact inputs, timings and readbacks](evidence/tts_flash_date_amount_isolated.json).
