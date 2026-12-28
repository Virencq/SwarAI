# Why writing Hindi in Latin letters does not select Hindi pronunciation

The pinned Flash word-to-sound trace confirms a concrete limitation before audio generation. Passing `hi` to the worker **does not send Roman Hindi to its Hindi pronunciation engine**. In all four Roman diagnostic lines, the whole Latin run went to the English grapheme-to-phoneme engine. In all four mixed-script counterparts, English words still went to English and only the Devanagari runs went to Hindi. The pure Hindi and pure Indian English controls each took the expected single route.

For example, **Packing se pehle advance jama kijiye** sent `se pehle` through English and produced the engine notation `sˈi pˈAᵊl`. **Packing से पहले advance जमा कीजिए** sent `से पहले` through Hindi and produced `seː pˈʌhəlˌeː`. In both versions `Packing` and `advance` retained the same English phonemes. That helps explain why the [phone readback](TTS_FLASH_DEALER_PAYMENTS.md) recovered the ordering cue from mixed script but not the Roman version. It is not a human listening result, and it does not prove all pronunciations that the voice model ultimately renders.

The “Main power on mat kijiye” control illustrates a separate risk: `Main power on` must stay English while Hindi `मत कीजिए` carries the instruction. A blanket rule sending all Latin words through Hindi would not preserve that distinction. In these ten inputs the frontend word and phoneme-group counts matched; this does not establish that the encoder understood meaning or that an automated language classifier is safe.

## Local reproduction

Use the same pinned asset folder and Python environment as the [Flash setup](FLASH_LOCAL_PREVIEW.md):

```sh
python tools/check_flash_frontend_routing.py --assets ./.flash-assets
```

The fixed diagnostic checks the manifest, traces normalization and pronunciation routing, then prints its JSON. It does not instantiate the speech model or generate audio; the voice weights are read only for integrity checks. Two development runs returned [identical traces](evidence/flash_frontend_routing.json). No runtime code, defaults or API behavior changed. Keep Roman-only Hinglish disabled and do not add automatic transliteration based on these cases. Milestone 1 is still open.

## Preview guard for unsupported letters

The pinned development build accepted and generated WAVs for a mixed-script line
containing the Urdu negative `نہ` and an English stock code beginning with a
Cyrillic `А`. The pronunciation trace did not render the negative as a Hindi
negative, and the Cyrillic code did not produce the same phonemes as the
ASCII code. A 200 response in either case was not evidence that the message
was preserved.

The local Flash preview now rejects letters outside ASCII A–Z/a–z and
the Devanagari block before loading the worker. Studio identifies the problem
without changing or deleting the draft. For example, you can explicitly
write `Please dispatch मत करें।` if that is what you mean. Confirm ambiguous
identifiers at the source rather than replacing lookalike characters
automatically. Accented Latin letters are also outside this conservative
preview boundary; spelling a name a different way does not verify its
pronunciation. The guard does not change number or punctuation handling,
Roman-only Hinglish support, or any production API. Human listening and
factory-host verification remain open.

## Write a zero before a fractional decimal point

The pinned pronunciation engine expanded `0.5 mm` to “zero point five
millimeters.” Without the zero, it treated `.5 mm` as sentence punctuation
followed by “five” and an abbreviated unit. The older preview returned a WAV
for both forms. A generated WAV did not establish that the measurement was
spoken correctly.

Studio and the local Flash API now refuse a leading decimal point at a
numeric token boundary, including with Devanagari digits or an explicit
sign. They ask for a leading zero and do not edit the text or change the
audio engine. Normal decimals and Indian-grouped amounts are unchanged.
This is not a full numeric validator: it does not interpret decimal
commas, unusual code punctuation, or every unit spelling. Confirm
important amounts and dimensions by listening before use.

## Spell out negative measurements in millimeters

In the pinned frontend, `-5 mm` and `−5 mm` normalized to “minus five mm”
in Indian English and “माइनस पाँच mm” in mixed-script Hindi. In both
cases the unit was reduced to a single /m/ sound. Writing `minus five
millimeters` or `माइनस पाँच millimeter` kept the full unit in the trace.
The older preview generated audio for the abbreviated and spelled-out
forms; WAV generation by itself did not verify the unit.

The local preview asks for the full wording when a negative integer or
decimal is followed by the standalone lowercase unit `mm`, with or
without a space before the unit. It does not rewrite the draft.
Unsigned and positive measurements, simple ranges and hyphenated
identifiers are unchanged by this check. Do not insert a space after
the minus sign as a workaround: in a tested sentence the frontend
treated the separated sign as punctuation. This is a narrow preview
guard, not a check of every measurement or a listening sign-off.

## Write rupee amounts without one-letter shorthand

The pinned Flash frontend rendered `₹1.5L` in Indian English as
“one point five rupees L,” not 1.5 lakh rupees. In mixed-script Hinglish,
`₹75K` became “पचहत्तर रुपयेK,” without the word for thousand.
The previous API still generated WAVs for both. The checked variants
included a space before the suffix and Devanagari digits. These are
normalization observations, not human pronunciation scores.

The local preview now asks for an explicit amount such as `₹1,50,000`
or `₹75,000` rather than accepting those one-letter rupee suffixes. This
check applies to L/l in all three preview modes and K/k in Hindi and
Hinglish, where that specific failure was traced. It does not intercept
ordinary measurements such as `1.5 L`, complete words like `lakh`, or
the Indian English `₹75K` case that the frontend expanded to “seventy
five thousand rupees.” The Studio leaves the original unchanged and
never guesses a different amount. Grouped numbers still require
listening for important quotes; see the [amount checks](TTS_FLASH_DATE_AMOUNT_HOLDOUT.md).

## Confirm the amount when comma groups are incomplete

A quote containing `₹12,50` went through Flash's `invalid_grouping`
fallback and normalized to individual digits without “rupees.” Both this
English example and the mixed-script `₹1,50,00` example returned a WAV
before the check. The API and Studio now flag incomplete comma groups
inside a contiguous rupee amount and ask the operator to confirm the
original value first. They never turn `₹12,50` into `₹1,250` automatically.

Complete Indian groupings such as `₹1,50,000`, Western groupings such
as `₹1,500,000`, Devanagari digits, and a trailing sentence comma after a
complete amount remain allowed. This check does not establish accuracy
for valid numbers, spaced-out group separators, decimal-comma notation,
or other currencies. Continue to verify important figures by listening.

## Fractional inch measurements

Ten real Rust preview renders on Ahana compared compact and spoken fractions
on fictional spacer instructions. In Indian English, `1/2 inch` and
`half inch` produced identical WAV bytes. Both offline phone-band recognizers
retained the half-inch measurement for all four English variants, including
`½ inch` and `0.5 inch`, though one misheard “spacer.”
In mixed-script Hinglish, Swift recovered the half- and three-quarter-inch
measurements, but Tiny did not consistently preserve the value and unit; on
the decimal clip it returned percentages. Writing `आधा इंच` or
`तीन चौथाई इंच` did not resolve that disagreement. See
[the exact prompts, WAV hashes, frontend trace and phone readbacks](evidence/tts_flash_fractional_inches.json).

No format was blocked or changed. In the preview, prefer explicitly naming
the unit and check critical dimensions by listening, not by trusting a
transcript. These clips do not verify any particular voice or factory PC.

## Do not write Hindi prohibitions in Latin letters in the preview

The older Flash preview generated Ahana WAVs from `Main power on mat kijiye.`
in Indian English and `Packing से पहले main power on mat kijiye।` in Hinglish.
Having other Devanagari words in the second sentence did not change how Flash
routed the Latin phrase. Neither offline phone-band decoder clearly recovered
the Hindi prohibition in the English-mode clip. In Hinglish, the machines
returned different wording. When the author wrote `मत कीजिए`, Swift recovered
the prohibition and timing cue, while Tiny was still unclear. That is not a
native listening result.

The local Studio and its Flash API now ask the author to write the instruction
in Devanagari or restate it in English, instead of synthesizing `mat` followed by
`kijiye`, `keejiye`, `kariye`, `karo` or `karna`. A single English word
`mat`, hyphenated reference codes and words on separate sentences are not
blocked. The Studio preserves the script. Neither route edits text, guesses
the intended action or adds Roman Hinglish support.

Both original request forms now return the specific error before synthesis.
A manually corrected mixed-script instruction, an English instruction and
the ordinary English floor-mat sentence returned byte-identical WAVs before
and after the change. See [the exact fictional lines, audio hashes and
diagnostic readbacks](evidence/tts_flash_roman_prohibition.json). Listening,
commercial voice rights and the factory test remain open.

## Equivalent Devanagari spellings and pasted joiners

In three fixed tests, the pinned Flash preview generated byte-identical WAVs
for each pair of canonically equivalent spellings: `फ़ोन` / `फ़ोन`,
`क़ीमत` / `क़ीमत`, and `ख़ान` / `ख़ान`. The tests included Hindi and
mixed-script Hinglish with three candidate voices. No text was rewritten by
Studio or the API. These are examples, not a guarantee about other names.

A separate Hinglish sentence with an invisible U+200D joiner in
`ऑर्‍डर` was not equivalent. The pinned frontend split the pronunciation
of that word, and Nakul's complete WAV lasted 2.50 s rather than 2.10 s.
Both phone-band recognizers still retained “order” and “ready”,
so this does not establish a meaning error or warrant stripping joiners
from pasted Hindi. Keep the original script and listen to names or unusual
pasted words before relying on them. The [test inputs, traces and hashes](evidence/tts_flash_devanagari_encodings.json)
record this one diagnostic; no preview defaults or release gates changed.

### Availability statements written as `nahi hai`

In two fictional cash-on-delivery examples, the pinned model pronounced
`nahi hai` or `nahin hai` using English letter sounds, including when a
sentence already contained Devanagari. The two phone-band recognizers
returned inconsistent wording for the Roman examples. Both recognized
the plain English “is not available” control. The mixed-script Devanagari
control retained the negation in both readbacks, but one phrased the
object differently. These are diagnostic transcripts, not a listening
sign-off.

The preview now uses the same draft-preserving warning for the exact
two-word forms `nahi hai`, `nahin hai`, `nahi hain` and `nahin hain`.
It does not infer meaning from a single name or reinterpret an identifier.
Studio asks for Devanagari or explicit English and does not edit the
script. See [the source lines, phonemes, phone hashes and readbacks](evidence/tts_flash_roman_availability.json).
Roman Hinglish is still not supported.
