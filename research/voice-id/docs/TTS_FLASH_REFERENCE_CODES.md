# Flash: reference-code phone check

This is a TTS evaluation, not a runtime change or STT acceptance test. The pinned Flash preview remains experimental and is not enabled by default.

## Method

The [previous phone holdout](TTS_FLASH_FOUR_VOICE_PHONE_HOLDOUT.md) recovered both full H codes in both offline readbacks only for Nakul. This test asks whether writing the code as a separate, deliberate phrase helps. It compares three script forms across all four candidates and four codes:

- **Plain:** `Demo booking के लिए reference code एच चार सात नौ है।`
- **Paused:** `Demo booking के लिए reference code है: एच, चार, सात, नौ।`
- **Clarified:** `Demo booking के लिए reference code है: एच, जैसे Hotel, फिर चार, सात, नौ।`

The other codes are H749, P806 and P860. The two P codes introduce an unseen initial and a zero that changes position. The paused form changes the sentence ending as well as adding commas, so the diagnostic does not isolate the effect of punctuation.

The 48 WAVs were rendered through the actual local Flash preview, neutral settings and seed 101, and converted to G.711 μ-law, 8 kHz mono, 300–3,400 Hz. All eight plain H phone SHA-256 hashes matched the corresponding earlier, direct-model holdout WAVs. The phone files were hash-checked before separate offline decoding by Shruti and Oriserve Swift (same settings as the previous holdout). This is readback evidence only: the existing human controls checked English terms, not code accuracy.

A pass requires **both** transcripts to recover the letter and all three digits in the correct order. Standard representations such as `एच` / `H` and `चार` / `four` are accepted; missing, reordered or extra digits fail. A separate score accepts a clearly recognized cue word instead of an absent letter in the clarified variant; it is not a literal code pass. A contradictory recognized letter still fails.

## Results

| Script | H479 | H749 | P806 | P860 | Both judges, exact code |
| --- | ---: | ---: | ---: | ---: | ---: |
| Plain | 2/4 | 1/4 | 1/4 | 2/4 | 6/16 |
| Paused | 2/4 | 3/4 | 1/4 | 2/4 | 8/16 |
| Clarified | 4/4 | 3/4 | 1/4 | 4/4 | 12/16 |

The cue-only rule added no passes. Clarified Ahana was the only voice with all four codes recovered by both judges. For H749, Swift wrote `saath` on clarified Vaidehi, not unambiguous `saat`. For P806, Swift recovered all clarified takes, but Shruti wrote `art` instead of `आठ` on the other three voices. Both disagreements need listening rather than an assumption that the audio dropped a digit.

**Decision:** retain the clarified script as an Ahana listening candidate. Do not ship it as a general pronunciation fix or route identifiers with the preview. Both the letter and digit order must survive independently on every production voice.

## Replay

Start the [local Flash preview](FLASH_LOCAL_PREVIEW.md) and use FFmpeg on the same machine:

```sh
python3 tools/probe_flash_codes.py --out ./flash-code-review
```

This writes full-band and phone WAVs and a manifest with exact input and digests. For a listen-through, conceal the file names and script until after the listener writes down the code. The [checked-in transcripts and hashes](evidence/tts_flash_reference_codes.json) can be rescored with:

```sh
python3 tools/score_flash_codes.py docs/evidence/tts_flash_reference_codes.json
```

No suggestion here auto-edits inputs or adds a production code-reading path. Roman Hinglish and factory hardware acceptance remain separate open requirements.

## Hindi versus English digits in the same Hinglish script

A focused follow-up compared the same `पी, जैसे Papa` prefix and the three digits for P806 and P860, with either Hindi or English number words. Vaidehi and Anirban produced eight real WAVs through the pinned Flash preview and Rust API. All clips were converted to 8 kHz G.711 μ-law with the same 300–3,400 Hz filter. Both offline decoders transcribed the same bytes in Hindi mode. The decoders here are Swift and Whisper Tiny, not the earlier Swift/Shruti pair, so this is not a direct rerun of the prior score.

| Digit wording | Swift exact | Whisper Tiny exact | Both exact |
| --- | ---: | ---: | ---: |
| Hindi (`आठ, शून्य, छह` / `आठ, छह, शून्य`) | 4/4 | 0/4 | 0/4 |
| English (`eight, zero, six` / `eight, six, zero`) | 3/4 | 1/4 | 1/4 |

Strict scoring requires the exact P prefix and all three cardinal digits in order; an extra letter, ordinal-style reading or the cue word alone is not proof. On English-digit P806, Swift dropped the leading eight for Anirban; Whisper Tiny retained fragments but did not produce an unambiguous full code for either voice. Only English-digit P860 on Anirban passed both.

Keep the English-digit wording as a native listening comparison, not an automatic rewrite. This small two-voice diagnostic does not select a model or establish quality. [Prompts, hashes, transcripts and exact-score decisions](evidence/tts_flash_p_code_digit_language.json).

## Leading zeros in a telephone extension

This diagnostic isolates an all-numeric extension rather than the letter in
B017. The pinned frontend retains both zeros in `0068` and inserts pauses
between digits. The short control `68` reads as a cardinal number, not the
same sequence. Do not remove the zeros to make the text “cleaner.”

Ahana and Nakul rendered the compact and worded extension in Indian English
and mixed-script Hinglish. The same mixed phrase was also tested with English
instead of Hindi digit words. A separate English call-back line used a
[reserved fictional number](https://www.nanpa.com/numbering/555-line-numbers).
No number was called. The API rendered twelve real PCM WAVs at neutral
preview settings; we converted each to 8 kHz mono G.711 μ-law with a 300–3,400
Hz band and independently decoded the same hash-checked audio with Swift and
Whisper Tiny. Exact strings in a decoder transcript are evidence only for
this diagnostic, not an assertion about what a person hears.

| Input | Swift exact | Whisper Tiny exact | Both exact |
| --- | ---: | ---: | ---: |
| Indian English extension, compact | 2/2 | 2/2 | 2/2 |
| Indian English extension, digit words | 2/2 | 2/2 | 2/2 |
| Hinglish extension, compact | 2/2 | 0/2 | 0/2 |
| Hinglish extension, Hindi digit words | 2/2 | 0/2 | 0/2 |
| Hinglish extension, English digit words | 2/2 | 0/2 | 0/2 |
| English callback, full number with plus | 0/2 | 1/2 | 0/2 |

In these two English voices, manually spelling the extension cut the audio
from 4.10/3.73 s to 2.95 s without changing the exact readbacks. That is clip
duration, not inference speed. In Hinglish, writing out either set of digit
words did not resolve the decoder disagreement. Swift recovered the plus
but changed the full callback number on both clips. Tiny kept all digits on
Ahana and omitted a repeated five on Nakul (the earlier score was corrected
against the unchanged transcript). Neither decoder is a native listener.
Keep the shorter English wording as a listening candidate, not a default
rewrite, and do not use the short extension result to certify full callback
numbers. The [exact scripts,
phoneme traces, digests and readbacks](evidence/tts_flash_extension_callback.json)
allow separate review of every case. No production defaults changed.

For a human check of the full number rather than another decoder score, use
the [blind callback pair](LOCAL_ACCEPTANCE_CARD.md#check-a-full-callback-number-without-seeing-either-answer).
It includes a held-out swapped tail and does not show the numbers or expected
order to the listener. Keep the keys and notes local; there is no automated
pass or production change.

## Full callback numbers: digit groups versus compact notation

The callback check above uses two fictional numbers with tails `0106` and
`0160`. The earlier recognizers disagreed on the compact number, even though
the frontend trace retained every digit. This follow-up compared the same
two numbers with three manually written formats: compact digits, digit
words grouped by commas, and the same words grouped into sentences.
Ahana and Nakul each rendered all six inputs in Indian English through the
local Flash API. It used a pinned model and the existing preview settings;
no model or runtime defaults changed, and no number was dialed.

The two offline recognizers independently read the same 8 kHz G.711
phone-band WAV (300–3,400 Hz). Exact scoring requires a spoken plus sign
and every digit, in order. Spaces and group separators do not change the
score, but omissions, extra digits or ambiguous words do. The comparison
does not isolate language-model effects from what a person hears.

| Format | Swift exact | Whisper Tiny exact | Both |
| --- | ---: | ---: | ---: |
| Compact digits | 0/4 | 2/4 | 0/4 |
| Digit words with commas | 0/4 | 3/4 | 0/4 |
| Digit words as short sentences | 0/4 | 2/4 | 0/4 |

The worded clips lasted **5.63–5.98 s**, versus **7.85–8.40 s** for the
compact input. That is audio length, not response time. The compact `0106`
WAVs and their phone copies were byte-identical to the earlier run for both
voices, and both recognizers reproduced the earlier transcripts exactly.
Whisper Tiny omitted a repeated five on Nakul in both copies; this
follow-up corrected an incorrect pass in the earlier score. The small
one-clip readback advantage for commas is insufficient to choose a default.

Keep digit groups as a shorter option to compare by listening; do not rely
on the preview to read full numbers for real callers. See the [exact scripts,
clip digests and both readbacks](evidence/tts_flash_callback_grouping.json).
No human result or voice approval is claimed.
