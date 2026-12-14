# Flash: installation-date and amount holdout

A new mixed-script Hinglish line paired an installation date (12 January) with a total of ₹18,500. Through the release Rust API on a development CPU, all four Flash preview presets synthesized both presentations of the same information: numerals plus the Latin word «January», and an explicitly spelled date and amount. All eight WAVs passed format checks and were converted to 8 kHz mono G.711 μ-law. The [evidence](evidence/tts_flash_date_amount_holdout.json) records the exact inputs, model pins, timings, hashes and offline recognizer transcripts.

Swift read back the installation, date and exact total on three of four takes for **each** presentation. The written presentation failed that check for Ahana; the spelled presentation failed it for Vaidehi. Anirban and Nakul passed on both. Whisper Tiny did not unambiguously recover both the date and amount on any take; artifacts such as «8-8 hazar 500» were not counted as ₹18,500. There was no two-recognizer pass. These scores are manual checks of recognizer output, not independent human listening or proof of a model pronunciation fault. There is no evidence here for a default rewrite or a production voice decision.

A suitable next listening check is to play these eight phone-band clips blind and ask for the exact date and total, not a general intelligibility rating. Keep the preview controls, inputs and two-thread default unchanged. This does not establish Roman Hinglish support, voice rights, Windows behavior, or speed on the factory i5.

## Identical wording, separate requests

A follow-up generated the same spelled wording together and as two separate requests. The date retained mixed-script Hinglish mode; the amount sentence used Hindi mode because it contains only Devanagari. Both modes route to the same Flash Hindi synthesis setting. All four joined WAVs matched the earlier spelled-input SHA-256 hashes. Each result was again converted to 8 kHz mono G.711 and decoded independently by the same two pinned recognizers.

Swift now distinguished the ₹18,500 amount on 4/4 isolated takes versus 3/4 joined takes. Vaidehi's isolated amount is the one change in the exact-readback outcome. Whisper Tiny still recovered no unambiguous complete amount on any isolated take, and two short outputs produced repetitive number transcripts. That disagreement is not evidence that listeners hear a wrong or right amount; no automatic splitting or default text rewrite is justified. Treat this as a narrow candidate for blind listening only.

At two threads, the sum of the two complete request times was about 4–10% lower in the three warm voice comparisons on development CPU. Ahana's joined run was the first cold request and was excluded from that comparison. These are complete WAV wall times, not streaming or native hardware results. [Exact inputs, timings and readbacks](evidence/tts_flash_date_amount_isolated.json).

## Decimal and unit wording

A separate fictional line tested a **2.5 mm versus 25 mm** contrast in mixed-script Hinglish. “Thickness 2.5 mm है, 25 mm नहीं।” already expands the values correctly at the pinned Flash frontend: it sends `दो दशमलव पाँच` and `पच्चीस` to Hindi pronunciation. It expands `mm` to `एम एम`, which Swift rendered as “MLM” or “ma’am” rather than a unit on all four phone-band takes. Swift recovered both numbers, the negation and recognizable forms of *millimetre* on all four takes where the unit was written in full. It still varied on the word “Thickness.” Whisper Tiny did not recover the full contrast in either version.

The same Arabic numerals with **millimetre** written in full normalized to the same string and phonemes as the fully spelled version. The two resulting WAVs matched byte for byte for each of the four voices, both before and after G.711 conversion. This isolates the observed difference to spelling out the unit **for this line**, not a need to rewrite numerals. There is no two-recognizer pass or human sign-off, and this is not a general pronunciation or formatting rule.

To repeat, use the existing [Flash local preview](FLASH_LOCAL_PREVIEW.md) and send the three exact lines in the [evidence file](evidence/tts_flash_unit_spelling.json) to `/v1/audio/speech/flash-preview` in `hinglish_in`, with the four existing voice slots. The evidence records the confirmed frontend trace, 12 validated 24 kHz PCM WAV and 8 kHz G.711 hashes, pinned offline decoders and transcripts. Ask a blind listener for the actual measurement, the rejected measurement and the unit. No speed comparison, automatic rewrite, default change or production selection was made.

## Indian English lakh and GST wording

A fictional quotation of ₹2,45,000 excluding GST exposed a different issue. The pinned English frontend normalized the grouped digits to “two lakh forty five thousand rupees”. Writing “two lakh forty-five thousand rupees” instead produced exactly the same phonemes, full-band WAV and 8 kHz G.711 WAV for each of the four presets. Removing the Indian grouping commas also produced the same text and phonemes at the frontend; that extra spelling was not rendered into audio. The matching mixed-script variants were traced separately at the frontend only.

Both offline recognizers usually rendered “lakh” as “lock” or “log”, or lost its magnitude entirely. All eight lakh-form takes retained “excluding GST”, but neither spelling passed the exact-amount check. These are decoder observations, not evidence that a native listener hears the wrong amount. Do not assume writing out “lakh” in English fixes the pronunciation.

The frontend also produced identical phonemes for “Say lakh again.” and “Say lock again.” in English mode, independently of any speech recognition. In the mixed-script quote its Devanagari `लाख` kept a different Hindi phoneme sequence; we did not synthesize or certify that alternative here.

Spelling the same amount as “two hundred and forty-five thousand rupees” let both decoders recover ₹2,45,000 on all four presets. Swift changed “excluding” to “including” on Vaidehi’s take, while Whisper Tiny retained “excluding”. Only three presets therefore preserved the amount and the tax clause in both readbacks. That is a candidate for native listening, not an automatic conversion or an acceptance result. The [12-take evidence](evidence/tts_flash_lakh_readback.json) includes the exact inputs, frontend trace, hashes and raw transcripts. No production or runtime defaults changed.

## Isolated Indian English GST contrast

A follow-up removed the quotation amount so only the tax obligation differed. All four Flash voices read these four short sentences through the release Rust preview API in Indian English. Both pinned local recognizers independently decoded the same 8 kHz G.711 phone-band copy of each take.

| Input | Expected | Swift | Whisper Tiny | Both correct |
| --- | --- | ---: | ---: | ---: |
| The price includes GST. | Included | 4/4 | 4/4 | 4/4 |
| The price excludes GST. | Added separately | 1/4 | 4/4 | 1/4 |
| GST is already in the price. | Included | 4/4 | 4/4 | 4/4 |
| GST will be added to the price. | Added separately | 4/4 | 4/4 | 4/4 |

After ignoring capitalization and punctuation, each output either matched the full sentence or changed the tax obligation. Swift read **excludes** as **includes** on Ahana, Vaidehi and Nakul; Whisper Tiny retained **excludes** on all three. There was full agreement on the explicit-wording pair across all four voices. That pair ran about 0.08–0.25 s longer per clip than its corresponding short wording, an **audio-duration** comparison, not inference latency. No human listening or general correctness claim follows from decoder agreement.

Use the explicit pair as a manual blind-listening candidate. Ask whether GST is already included or will be added; then test the same distinction in a full quotation with an amount. Do not automatically change a tax clause, and do not use these evaluation clips in real calls. [Exact inputs, hashes, durations and transcripts](evidence/tts_flash_gst_polarity.json). No default, runtime, production roster, or milestone changed.

## GST contrast in a full Indian English quotation

Rechecked the isolated result with ₹18,750 in a fictional quotation. Four versions were synthesized with all four candidates through the local Rust preview (two CPU threads, Flash seed 101, no real calls). The four exact scripts and both independent readbacks of the same 8 kHz G.711 audio are in the [16-take evidence](evidence/tts_flash_gst_with_amount.json).

| Expected tax wording | Swift: amount + tax | Whisper Tiny: amount + tax | Both |
| --- | ---: | ---: | ---: |
| “and includes GST” | 4/4 | 4/4 | 4/4 |
| “and excludes GST” | 0/4 | 4/4 | 0/4 |
| “GST is already in the price” | 4/4 | 3/4 | 3/4 |
| “GST will be added to the price” | 4/4 | 4/4 | 4/4 |

Swift reversed “excludes” on Ahana, Vaidehi and Nakul and returned the malformed “and exclusive GST” on Anirban; none was counted as an unambiguous instruction. Both decoders kept the intended tax direction in all eight explicit-clause takes. For Ahana's explicit **included** take, Whisper Tiny returned “18700 and 50” rather than a single clear amount, so this was not a joint pass. Swift also heard “court” instead of “quote” consistently on both female presets; the table scores only the amount and tax, not the full sentence.

The explicit **added** wording remains the stronger native-listening candidate in this one quotation. Ask listeners for the exact amount and whether GST is already included or added; do not show the script first. This was not a human listening test, a reason to rewrite commercial terms, or a change in any release gate.

## Fifteen versus fifty pads, in Hindi and Indian English

The release Rust preview rendered this quantity contrast using the same two candidates (Ahana and Anirban) in both languages. Two pinned local recognizers read the identical 8 kHz G.711 version of each of eight takes. The check required both the correct quantity and **pads**, not a price or merely a plausible number.

| Language | Swift | Whisper Tiny | Both |
| --- | ---: | ---: | ---: |
| Hindi | 4/4 | 0/4 | 0/4 |
| Indian English | 4/4 | 4/4 | 4/4 |

In Hindi, Whisper Tiny read the fifteen-pad order as a price and rendered fifty as “5-4”. Swift retained both counts and the unit in all four Hindi takes. That disagreement is not proof of a pronunciation error or of human intelligibility. Audition both quantities and ask for both the number and its unit without showing the script. Do not infer that an English result transfers to Hindi, other voices or other quantities.

[Exact inputs, hashes and recognizer output](evidence/tts_flash_quantity_15_50.json). Development CPU, two threads, no calls or native listening. No inference setting, model selection or release gate changed.

### Hindi quantity wording follow-up

Keeping the Hindi 15/50 pad contrast and the same voices, compared “पैड की कुल संख्या … है।” with “कुल … पैड भेजिए।” through the release Rust API and the same two pinned phone-band recognizers. The original order wording had 0/4 joint matches for quantity plus item. The explicit count wording also had **0/4** jointly (Swift 4/4); the short send request had **1/4** jointly (Swift 3/4). Only Anirban at fifty retained both a clear quantity and pads in both readbacks. Swift read the fifty-pad Ahana request as “pair” instead of “pad”.

The request changes from stating the order quantity to instructing someone to send it, so it is **not** an interchangeable rewrite. Score only matches for count plus item, not the action or politeness. These results do not support a default rewrite or a broader voice decision. [Eight exact scripts, hashes, transcripts and strict scoring](evidence/tts_flash_quantity_hindi_wording.json). No native listening, runtime changes or gate credit.


## Mixed-script follow-up: two lakh forty-five thousand

Ahana and Nakul read the same fictional Hinglish quote with `₹2,45,000` and with `दो लाख पैंतालीस हज़ार रुपये`, keeping the same separate-GST sentence. The pinned Flash frontend normalized both to the same visible text, but kept different Hindi phonemes for the `ज`/nukta `ज़` in the amount. The four full-band and telephone WAVs were distinct.

Swift recovered both the exact amount and separately added GST in all four 8 kHz G.711 takes. Whisper Tiny preserved “2 lakh” but garbled the remainder or tax wording, so none passed the strict combined check. This is not proof that the voice spoke the amount incorrectly. Ask a blind listener for the exact rupee amount and whether GST is already included. The [four-take evidence](evidence/tts_flash_lakh_mixed_script.json) records the exact prompts and raw readbacks. No automatic rewrite, voice decision or milestone change.

## A tenfold quote contrast: ₹1,50,000 versus ₹15,00,000

All four candidates read both amounts in Indian English, as decimal-lakh
shorthand, Indian-grouped numerals and manually expanded English. The
[24-take evidence](evidence/tts_flash_lakh_factor_ten.json) contains the
exact prompts, pinned decoder settings, audio digests and transcripts.
Both offline recognizers received the same 8 kHz phone-band copy of
each take. The check below counts exact amounts and rupees, not
the accuracy of the whole sentence.

| Input amount | Expected INR | Swift | Whisper Tiny | Both |
| --- | ---: | ---: | ---: | ---: |
| ₹1.5 lakh | 150,000 | 4/4 | 0/4 | 0/4 |
| ₹15 lakh | 1,500,000 | 2/4 | 2/4 | 2/4 |
| ₹1,50,000 | 150,000 | 0/4 | 0/4 | 0/4 |
| ₹15,00,000 | 1,500,000 | 2/4 | 2/4 | 2/4 |
| one hundred and fifty thousand rupees | 150,000 | 3/4 | 4/4 | 3/4 |
| one million five hundred thousand rupees | 1,500,000 | 0/4 | 4/4 | 0/4 |

The upper shorthand and grouped numeral produced byte-identical full
and phone-band WAVs, per voice, so those rows are not eight independent
takes. For the lower amount, both recognizers read the grouped
form's unit as “lock”; spelling it out with “thousand” helped both
recognizers on three voices. This did not generalize: for the upper
spelled form Swift wrote “1 500000” on all four takes. That may
represent the intended total, but the split digits were not accepted
as exact. On Nakul’s lower spelled take, Swift returned 1,000,000,000
while Tiny returned 150,000.

To repeat speech generation, send the exact scripts in the evidence to
the [local Flash preview](FLASH_LOCAL_PREVIEW.md) in `english_in`.
For a blind human check, use the same audio bandwidth, shuffle the clips,
and ask for the exact amount and currency without showing the text.
The decoders can mishear the model; this is not a verified pronunciation
fault or a reason to change numbers automatically. No defaults,
approved voice, or milestone changed.

### A pickup at the end of Friday

In this fictional dispatch test, the intended pickup is at the midnight
**after Friday**, not the midnight before it. The pinned Flash front end sent
`24:00` and `२४:००` to its invalid-time fallback, which spoke separate digits:
“two four zero zero” or “दो चार शून्य शून्य”. A successful WAV did not verify
that the model said a usable time.

The [four-voice evidence](evidence/tts_flash_friday_midnight.json) records 16
actual Flash requests: two phrasings each in Indian English and mixed-script
Hinglish, all four candidates, with SHA-256 checks on both source and 8 kHz
G.711 copies. In Indian English both recognizers recovered “midnight at the end
of Friday” on all four spoken-out clips. On the clock-format clips Tiny wrote
“2400” on all four while Swift split the digits; neither explicitly decoded
the day boundary. With the spoken-out Hinglish text, Swift recovered the
Friday-ending and midnight cue on all four, but did not reliably preserve
“Pickup”. Tiny produced phonetic variants and one repeated ending, not a
clean second confirmation of the full instruction.

To reproduce the fallback recordings, use the tested revision in the report.
The current Flash preview rejects a standalone `24:00` (including
Devanagari digits) before inference, and asks the author to spell out
which day ends. It does not edit the script, or block different clock
values and longer timecodes under this rule. Use the exact `text`,
`language` and voice slot for the spoken-out scripts on the current
local preview. For a native blind check, ask for the activity,
day and time, and whether the pickup is before or after Friday's daytime
hours. Do not use this diagnostic to rewrite dates automatically. No human
rating, production approval or milestone change is claimed.

## Hindi half-lakh prices: idiomatic versus expanded

In a local holdout, all four Flash candidates read an otherwise identical
fictional Hindi quote with four amount phrases:

| Exact amount | Idiomatic Hindi | Expanded Hindi |
| --- | --- | --- |
| ₹150,000 | डेढ़ लाख | एक लाख पचास हज़ार |
| ₹250,000 | ढाई लाख | दो लाख पचास हज़ार |

This produced 16 real WAVs. The pinned Hindi frontend produced distinct
pronunciations for the two idiomatic amounts; it did not collapse them into one
pronunciation. After offline phone conversion, Swift preserved the exact
amount on all 8 idiomatic and all 8 expanded clips. Whisper Tiny did not
give an unambiguous `डेढ़ लाख` on any of its four takes; it gave recognizable
`ढाई लाख` variants on some takes. None of its eight expanded transcripts
unambiguously preserved the full amount; two ₹250,000 takes returned
`2500`. Here an amount counts only if the transcript preserves the value
and scale without inferring a missing word or correcting a number.

The [raw evidence](evidence/tts_flash_hindi_half_lakh.json) records each
fictional line, its WAV and phone-copy hashes, and both model readbacks.
To rehearse the test, start [the local preview](FLASH_LOCAL_PREVIEW.md),
select Hindi and synthesize each exact line with each candidate. Use
`ffmpeg -i input.wav -af 'highpass=f=300,lowpass=f=3400' -ac 1 -ar 8000 -c:a pcm_mulaw phone.wav`
to make the same phone-band copy offline. Keep exact amounts hidden from
the listener until they have written down what they heard.

This is decoder disagreement, not evidence that a phone listener heard a
wrong price. Expansion did not close the disagreement, so there is no
automatic rewrite, new rejection rule, or production recommendation.

## Hinglish length and width: the unit and the axes are separate

A fictional gasket example compared the same ordered pair, **1.5 mm and
2.5 mm**, in three wordings across all four Flash candidates. The compact
version used `1.5 × 2.5 mm`. The second changed only the unit to
`मिलीमीटर`. The third named length and width separately, with the unit
after each decimal. These are listening examples, not part specifications.

The pinned frontend read the sign as **गुणा** in both compact variants.
With `mm`, its pronunciation ended in a single `m` sound before the
sentence ending. Spelling out the unit produced the Hindi millimetre
pronunciation without changing the sign. The fully written version named
both axes and no longer used multiplication.

| Wording | Swift: both values in order and the correct unit | Whisper Tiny: both values in order and the correct unit |
| --- | --- | --- |
| Sign and `mm` | 0/4; the two values were recognizable but not the unit | 0/4 |
| Same sign, `मिलीमीटर` | 4/4; still says multiplication | 0/4; the unit is recognizable but the values are not read as clear decimals |
| Separate length and width, unit twice | 4/4; recognizably named both axes | 0/4; the unit is recognizable but the values are not read as clear decimals |

The [12-clip evidence](evidence/tts_flash_hinglish_two_dimensions.json)
records the exact scripts, phonemes, WAV integrity hashes and both offline
readbacks after the same phone-band conversion. Roman-only form was blocked
by the preview API rather than silently rerouted. For blind listening,
compare the first and third scripts without showing the text: ask for the
exact **length, width, and unit**. The written-out version is a manual
candidate, not a change in defaults, a human pass, or a production decision.

## Calendar checks now include two-digit years

Ahana produced identical WAVs for `06/07/27` and `06/07/2027` in each
tested mode. Reversing day and month to `07/06/27` produced a different WAV
and the frontend expanded it as 7 June, not 6 July. The recognizers
disagreed on parts of the year and wording, especially in Hinglish. The
previous preview accepted impossible `31/02/27` and generated speech with
individual digits and slashes instead of an actual date. See
[the ten WAV checksums, frontend traces and phone-band readbacks](evidence/tts_flash_two_digit_dates.json).

The preview API and Studio now ask users to confirm impossible standalone
slash dates with a two-digit year, using the pinned model's century rule
for calendar validation. Valid two-digit slash dates remain allowed; nothing
is rewritten. Use an explicit month and four-digit year when the intended
date could be ambiguous, and have a person listen for the exact date. This
does not establish voice quality, date comprehension, or production safety.

## Decimal rupees and paise

The [Ahana paise check](evidence/tts_flash_paise.json) compared ₹250.05
with ₹250.50 in Indian English, Hindi and mixed-script Hinglish. The
pinned frontend expanded those to five and fifty paise respectively.
The 8 kHz phone copies preserved the distinction in both automatic
readbacks for Indian English, allowing phonetic spelling of “paise.”
Swift recovered it in Hindi and Hinglish; Tiny did not consistently
recover the amount and unit. Spelling out ₹250.05 also did not establish
Hindi or Hinglish intelligibility across both recognizers. In Hindi and
Hinglish, the two digit scripts for ₹250.05 produced identical WAVs
within each locale. These are synthetic test lines, not a human result
or clearance to read financial amounts to customers.

The same frontend split a malformed rupee token such as `₹250.05.50`
into an amount and an extra number, and the original API still returned
a WAV. The preview now asks the author to confirm the amount and use
one decimal point. This also catches the tested Devanagari-digit form;
it does not edit the value or reject an ordinary sentence period after
the amount. Valid controls in both scripts retained byte-identical
WAVs. No production defaults, voice approval or milestone changed.
