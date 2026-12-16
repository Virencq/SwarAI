# Flash phone-band quantity clarification test

**Keep the default pace and production status unchanged.** These are three human-written alternatives for one mixed-script instruction, not a rewrite policy or a general Hindi/Hinglish claim.

The [pace comparison](TTS_FLASH_PHONE_PACE.md) found that one recognizer lost the two-pad count on Nakul at 1.08×. The new test renders three variants of that instruction with each of the four voices, at 1.00× and with pitch-preserving 1.08× FFmpeg processing before 8 kHz G.711 conversion. It verifies the hashes of the 12 full-band and 24 phone WAVs and reads the phones with two offline decoders.

A **count hit** is an isolated “two”, “do”, “दो”, or digit 2 in both transcripts. A **count + prohibition cue** also requires a separate “mat” or “मत” followed by a token beginning with “hat” or “हट” in both transcripts. This stricter cue does not certify the object or naturalness, and can miss recognizer spellings such as “matmut”.

| Phrasing | Count at 1.00× | Count at 1.08× | Count + prohibition cue at 1.00× | Count + prohibition cue at 1.08× |
| --- | ---: | ---: | ---: | ---: |
| Original: “दो spare pads” (prior pinned clips) | 4/4 | 3/4 | 3/4 | 2/4 |
| “exactly two spare pads” | 4/4 | 4/4 | 2/4 | 4/4 |
| “spare pads रखना, कुल दो” | 3/4 | 3/4 | 1/4 | 2/4 |
| “spare pads रखना, दो pieces” | 4/4 | 4/4 | 2/4 | 4/4 |

The English count and Hindi-plus-unit variants are useful candidates for blind listening on this line. Both retained the isolated count when sped up, but at the default pace the prohibition cue was less consistent than the original. Both recognizers still confused words such as “floor” and “flow” or “pads” and “paths”. Do not market or implement these as an automatic fix. No native listening, user preference or factory-server result was obtained.

[24 exact paired transcripts and WAV hashes](evidence/tts_flash_quantity.json).

## Reproduce

Use the pinned Flash preview assets, a CPU Python environment, and the same two offline recognizers and FFmpeg 7.1.6 as the [homograph test](TTS_FLASH_HOMOGRAPHS.md). Run in the offline recognizer environment, passing the separate Flash interpreter:

```sh
python tools/probe_flash_quantity.py --engine-python /path/to/flash-venv/bin/python \
  --assets /path/to/flash --shruti /path/to/shruti/onnx \
  --swift /path/to/swift-ct2 --out ./flash-quantity
```

## Compact range punctuation, not just the endpoints

Eight actual Flash HTTP renders on Ahana tested a fictional order for a range
of 15 to 50 pads in Indian English and mixed-script Hinglish. In both modes
`15-50` produced the **same WAV bytes as `15 50`**. The en-dash `15–50` and
the explicit phrasing (`15 to 50` or `15 से 50`) produced matching WAVs with
the range cue. Both offline decoders lost the range on the compact ASCII
hyphen. Both recovered the English range with explicit wording, but the item
was misheard. For Hinglish, Swift retained the range while Tiny did not
reliably do so. [Prompts, SHA-256 hashes and raw readbacks](evidence/tts_flash_compact_quantity_ranges.json).

Studio and the Flash-preview API now ask for explicit wording for a standalone
ASCII hyphen between two short positive integers (one to three digits) in
Indian English or mixed-script Hinglish. If it is a numeric reference, say
“dash” instead. Nothing is changed automatically. Dates, longer or embedded
codes, the en dash, Hindi mode and other number patterns are outside this
guard; that does not approve their pronunciation. Use short, explicitly
worded ranges and listen before use. This check does not select a production
voice or validate the factory CPU.

## Fifty versus fifteen millilitres in Indian English

Eight real Ahana Flash previews tested a fictional sample container at the
same phone-band settings. Moving the amount to the start did not fix the
fifty/fifteen confusion. Both offline decoders recovered the amount and unit
from “filled to the fifty millilitre line” and its fifteen counterpart. That
wording is a listening candidate **only when the container has a marked fill
line**; it is not a substitute for a statement about capacity. Repeating the
digits is not reliable: one decoder recovered “50 millilitres” but then
transcribed “five, zero” as “05”.

[Prompts, phone WAV hashes and both readbacks](evidence/tts_flash_volume_quantity_context.json).
There is no automatic rewrite, human sign-off, approval for measurement-critical
use, or proof for the other voices and languages.

## A minimum versus a maximum order of five cartons

Twelve Ahana clips compared “minimum/maximum” labels with explicit “or more/or
fewer” language in Indian English, Hindi and Hinglish. With Indian English,
both offline readbacks kept the count and bound on all four clips, but only the
minimum-label clip kept the unit in both transcripts. The Hindi readbacks
disagreed on all four complete targets. In Hinglish, both kept the count and
bound with the labels but not the explicit alternatives; only the minimum
label kept “cartons” in both. Some readbacks substituted “gardens”, “cartoons”
or “patterns”. These substitutions are evidence to listen for, not proof of
what a person would hear.

[Exact prompts, full/phone WAV hashes and readbacks](evidence/tts_flash_order_bounds.json).
Do not automatically replace a bound or a unit. This is one voice on one
fictional order quantity, not human acceptance or clearance for use in orders.
