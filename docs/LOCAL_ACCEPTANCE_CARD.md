# SwarAI local test card

**Status: Milestone 1 is open (0 of 7 passed).** This is a browser-only preview powered by the Rust API and the pinned local Flash worker. It is not a production voice selection, telephone service or deployment.

## Start

Use branch `feat/voice-id-api-boundary` and follow [the Flash setup for Ubuntu or Windows](FLASH_LOCAL_PREVIEW.md). With its model path and Python 3.12 environment configured:

```sh
cargo run --release --locked -p swarai-api
```

Open <http://127.0.0.1:8787/>. It must say **Local Flash preview · Not for production**. Keep the endpoint on loopback. If model loading fails, run the [asset check](FLASH_LOCAL_PREVIEW.md#check-an-existing-model-folder-before-starting); if it passes, run the [runtime check](FLASH_LOCAL_PREVIEW.md#if-assets-pass-but-the-preview-still-wont-start) with the same Python executable as the server.

## First test: voice pace versus waiting

1. Select **Try Hinglish**, then Ahana. Generate once, and write down **WAV ready in … s**. Repeat the same request once and write down that time too. The first request includes model load; the repeat is warm. This is time to download a complete WAV, not live-call latency.
2. Play the same WAV at **1.00×** and **1.08×**. Pick the easier pace to understand. Playback speed does not change the generated WAV.
3. Without looking at the text, ask another listener whether the battery check happens **before or after dispatch**. Note any unclear words rather than guessing.
4. Try Vaidehi, Anirban and Nakul on the same line to compare voice distinction. For a follow-up without repeated prompts, use the [different-line listening pack](FLASH_LOCAL_PREVIEW.md#different-line-meaning-check).

If generation stalls, **Stop waiting** frees this browser without clearing
your script or the last take for that script. It does not stop work on the
server. Nothing is retried automatically; use **Generate speech** to start a
new attempt if needed.

For a repeatable wait measurement instead of writing down browser times, use the [optional same-request timing check](FLASH_LOCAL_PREVIEW.md#compare-startup-and-the-same-request-again) after restarting the API. It uses two requests for the same Hindi line and does not generate a listening pack. Share `repeat-first.json` if you want to report both waits and the CPU/OS recorded by that check.

If reporting results, the useful details are: exact CPU model and OS, first and repeat wait, chosen pace, and the exact word, amount, code or instruction the listener could not distinguish. Run the test on the factory host itself, not on a separate Windows desktop, if you want the factory timing. Do not share internal customer scripts or audio.

To report just the CPU name, run `grep -m1 '^model name' /proc/cpuinfo` on Ubuntu, or `(Get-CimInstance Win32_Processor).Name` in PowerShell. Intel's [Core i5-7500 desktop](https://www.intel.com/content/www/us/en/products/sku/97123/intel-core-i57500-processor-6m-cache-up-to-3-80-ghz/specifications.html) and [Core i7-7500U mobile](https://www.intel.com/content/www/us/en/products/sku/95451/intel-core-i77500u-processor-4m-cache-up-to-3-50-ghz/specifications.html) are different CPUs; the name keeps their timing results separate. This does not assume which processor the factory host uses.

## Short blind check: two phone-quality clips

If you have time for only one listening check, start the Flash preview above. With FFmpeg installed and from the repository root, run:

```sh
python3 tools/pack_flash_dispatch_pair.py --out ./flash-dispatch-listen
```

On Windows substitute `py -3.12` for `python3`. Open `flash-dispatch-listen/listen.html` locally. Have the listener write what each clip asks them to do and choose which was clearer, without opening `key.json`. **Save listening notes** downloads a small JSON with their answers and the pack ID. Nothing is uploaded or scored. Match the ID to your private key before reviewing the notes. This checks one instruction on Ahana in two manually written variants. It does not approve a voice, measure factory latency, or replace the four-voice checks above.

`python3 tools/pack_flash_dispatch_pair.py --pace --out ./flash-pace-listen` instead compares the same Ahana take at 1.00× and at a pitch-preserving 1.08× before phone conversion. This needs only one synthesis request. The listener sees A/B only; the key records the pace and source hash. This checks pace preference at phone quality, not inference latency or the browser's playback-rate algorithm. In the development replay, the two phone copies were 2.850 s and 2.652 s from the same source waveform, and both played in offline mobile Chromium. No human preference was recorded.

That command defaults to Hinglish. Add `--pace-language hindi_in` or
`--pace-language english_in` and use a new output folder for Hindi or Indian
English. Each pack asks the listener to hear one instruction at two paces.
Have them save the notes before checking `key.json`, and record pace preference
separately from whether they heard that the battery check comes **before**
dispatch. Do not combine answers across packs or treat a clearer pace as
proof of faster generation.
The [three-language development check](evidence/tts_flash_pace_locales.json)
verified offline mobile playback and note downloads using synthetic answers.

### Check opposite shipment instructions

To repeat the [seal instruction diagnostic](TTS_FLASH_SEAL_WORDING.md#accept-versus-do-not-accept-two-voice-phone-check) with a listener instead of a speech recognizer, generate a separate phone-quality Ahana pair:

```sh
python3 tools/pack_flash_dispatch_pair.py --seal --out ./flash-seal-listen
```

Ask the listener to write the seal condition and what action they heard for each clip before opening the key. Score the condition and action separately for A and B: a missing or reversed condition/action is not a pass, even when the clip sounds clear. Keep the pack and notes local. This uses two different fixed scripts and does not test pace or change production wording.

### Check a quoted price and GST

For an Indian English quote, use the two versions identified in the [phone-audio diagnostic](TTS_FLASH_DATE_AMOUNT_HOLDOUT.md#gst-contrast-in-a-full-indian-english-quotation):

```sh
python3 tools/pack_flash_dispatch_pair.py --gst --out ./flash-gst-listen
```

Use the same local preview and FFmpeg. Ask the listener to write the exact rupee amount and whether GST is already included or added later for each clip. Check both parts separately against `key.json` only after the listener saves their notes. The clips use one candidate voice and the same fictional amount; this checks comprehension, not voice approval. It does not change how SwarAI reads tax wording.

## Optional: match voices across languages without seeing their names

The [12-clip naturalness form](FLASH_LOCAL_PREVIEW.md#different-line-meaning-check)
asks whether the four candidates sound distinct within each language. Its
playback counter shows how many clips played from start to finish. If you
skipped ahead on a clip, replay it from the start before saving notes. The
counter checks browser playback coverage, not whether anyone listened or
understood. Offline mobile Chromium blocked export after seeking to the end
of each clip, then exported and paired synthetic notes after all 12 real
clips played in full. This shorter matching check asks whether a listener recognizes
the same voice in a **different** language. In each of four rounds, A and B
are two same-gender candidates reading the same line, and X is one of those
voices reading another line in Hindi, Indian English or mixed-script Hinglish.

With the local Flash preview running and FFmpeg installed:

```sh
python3 tools/smoke_flash_preview.py --port 8787 --out ./flash-match-smoke
python3 tools/pack_flash_voice_match.py --smoke ./flash-match-smoke --out ./flash-voice-match
```

Use the actual API port, or `py -3.12` in place of `python3` on Windows. To compare voice identity with fewer volume clues, add `--match-levels` to the second command and choose a new output directory. It reduces louder phone clips to the quietest active-frame level without boosting or changing pitch, playback speed or duration. This is a digital level control, not proof of equal perceived loudness. It affects only the offline comparison.
Open `flash-voice-match/listen.html` locally. Play A, B and X through the end. Choose A, B or
**Unsure** without opening `key.json`. The sheet only downloads answers after
each player reaches the end; that is not evidence a human listened. Save the answers, then join the
downloaded JSON to the private key locally:

```sh
python3 tools/review_flash_listening.py --voice-match --key ./flash-voice-match/key.json --results ./flash-voice-matches.json --out ./flash-voice-match-review.json
```

Use the actual download path for `--results`. The tool rejects a different
pack or missing rounds, and keeps **Unsure** separate from a mismatch. Start
with `by_voice_pair` in the private report: it lists the two male and two
female candidates separately, so successful matches on one pair don't hide
confusion on the other. `key_level_matching` records the optional setting
declared by the key, not a measurement of perceived loudness. The report does
not approve a voice. A guess or an unsure answer is not evidence that
the voices can be distinguished.
The tool refuses the different-line corpus for this check because it would
give A and B different lines. No files are uploaded. Four rounds screen for
voice confusion; they don't establish naturalness, voice rights, or production acceptance.

Both forms allow reuse of the same voice/language clip in different rounds,
but reject identical phone audio assigned to different voice/language
combinations, even if the clips never occur in the same round. A repeated
clip must keep the same source and phone hashes in the key. These checks
do not tell us whether two speakers sound distinct to a listener.

For a longer check, add **`--full`** to `pack_flash_voice_match.py` and choose
a new output directory. Its 12 shuffled rounds test all four voices in each
of Hindi → Indian English, Indian English → Hinglish, and Hinglish → Hindi.
In newly generated sheets, the correct answers are split equally between A
and B within each gender. The full sheet also balances them within each
language pair, so always choosing one side cannot look like distinguishing
either pair of voices. The same review
command supports both versions; use only the key that came with the listener's
sheet. Repeated clips are part of the comparison, not independent listening
samples. Check each pairing separately instead of using the total as approval.

### Check that length and width stay in order

In the pinned preview, compact dimension pairs such as `1.5 × 2.5 mm` and
`1.5 x 2.5 mm` can lose the unit; `1.5*2.5 mm` can lose the separator.
Studio and its Flash API ask the author to
name length and width and spell out the unit (`millimeters` or `मिलीमीटर`).
They do not rewrite the numbers. This applies to the affected short pair
notation, not to production TTS or ordinary single measurements.

After starting the local Flash preview, run:

```sh
python3 tools/pack_flash_dispatch_pair.py --dimensions --out ./flash-dimensions-listen
```

Use the actual port with `--port` if needed. Play the two clips in
`listen.html` without opening the key. Ask the listener to write the
length, width and unit for **each** clip. The values swap axes between
clips, so recognizing two numbers is not enough. Keep the answer key
private until the listener saves their notes, then match the pair ID
and score each of the three fields independently. The
[automatic readback](evidence/tts_flash_hinglish_two_dimensions.json)
motivated this check but did not establish what a person hears. This
pair uses Ahana and does not change synthesis, rewrite inputs or approve a voice.
The development rehearsal generated both through the local Flash API, verified
their 8 kHz phone-quality playback in offline mobile Chromium, and downloaded
notes tied to the same pair ID. The test entries were fixtures, not human answers.

### Check similar-sounding place names

Without showing the text, ask a listener to write the city and state they hear.
Use fictional shipment lines, not a customer address. In a
[30-clip phone-band check](evidence/tts_flash_city_pairs.json), both automatic
readbacks recovered the stated region when Ahana also spoke it, but read
**Bhiwandi** as **Bhiwani** in the English example even with “Maharashtra”
present. A correct state does not count as a correct city. Confirm both
independently. These are automated readbacks, not human listening results.
The preview does not rewrite place names.

A [12-clip English follow-up](evidence/tts_flash_city_clarifier.json) added a
manual cue such as “D as in Delta”. Both automatic readbacks recognized the
cue word in four of four clips, but got the city right in only three. The
median clip grew from 2.85 to 7.14 seconds. Do not add the cue to every prompt.
Use it as a candidate for a blind listener to compare if the city is unclear;
if name and cue disagree, confirm the destination rather than guessing.

## What the build does and does not prove

| Status | Evidence and limit |
| --- | --- |
| Runs locally | Four **candidate** voices: Ahana and Vaidehi (female), Anirban and Nakul (male). The development build generated WAVs for Hindi (Devanagari), Indian English (Latin) and mixed-script Hinglish. |
| Not accepted | Roman-only Hinglish is not supported. Critical [amounts, order and identifiers](TTS_FLASH_FOUR_VOICE_PHONE_HOLDOUT.md) and [delivery charges](TTS_FLASH_DEALER_PAYMENTS.md) require native listening. Automatic decoders disagree on some clips; their results are not human ratings. In the [AC/DC phone-audio check](evidence/tts_flash_voltage_current.json), confirm the voltage, unit and current type separately; hearing AC versus DC is not enough to verify the number. In the [left/right diagnostic](evidence/tts_flash_side_contrast.json), short mixed-script lines using just one English side label kept the intended side in both offline recognizers. Listen for which side is accepted, which is excluded, and whether “only” is heard; do not score direction alone as a pass. In a separate [half-turn diagnostic](evidence/tts_flash_rotation_amount.json), one recognizer rendered both initial Hinglish angles as temperatures. Adding rotation context recovered 360 degrees in the follow-up, but it still rendered 180 as Celsius. Listen for the rotation unit and the part name, not just the number. |
| Not verified on the target | No production speed, memory or concurrent-call claim on the Intel i5-7500U/12 GB machine. Windows setup steps are documented, not verified by a native synthesis run. |
| Not cleared for release | Preset-specific commercial voice provenance and distribution conditions remain open; see the [asset review](TTS_FLASH_ASSET_REVIEW.md). Do not use the preview for real calls or redistribute bundled weights. |
| Later gates | STT/microphone, CPU/RAM and latency targets, emotion, real-time streaming, Agent Platform and production deployment have no release sign-off. Existing controls are not proof that those workflows work. |

Use [issue #3](https://github.com/Virencq/SwarAI/issues/3) for the full gate list and current evidence.

### Development rehearsals

All 12 comparison WAVs were generated from a fresh server. The hashes differed from a previous development run, but the audio format and frame counts matched and the largest difference was 4 counts on the 16-bit PCM scale. Use hashes to check files from the same pack, not as a cross-machine acceptance test. The offline listening pack was generated, not rated by a human. On this development Xeon session, the first complete WAV took 12.774 s and the next 11 had a 3.890 s median. These numbers are not an i5 benchmark or a release threshold. [Replay evidence](evidence/flash_local_acceptance_card_smoke.json).


The December 14 [release-profile rehearsal](evidence/flash_sprint_candidate_rehearsal.json) passed all 58 Rust tests and returned 12 real Flash WAVs through a fresh local API. On an AMD EPYC development machine with two worker threads, the first complete WAV took 9.756 s; the median of the next 11 was 2.631 s. The separate lifetime peaks were about 3.7 MiB for the API and 1.10 GiB for the worker. Chromium fixture checks passed at 320, 390 and 1440 px. These timings are not phone latency or i5 results; browser fixtures do not verify STT or a physical microphone. No milestone or model decision changed.

The four-voice listening pack converts the exact source WAV bytes checked against the test report. It refuses silent phone audio or byte-identical phone clips within a language set, so neither is presented as a distinct voice. Different bytes still do not prove the voices sound distinct; the blind native listening check is required.

The preview rejects a generated WAV whose sample frames are all identical, instead of offering a silent file for download. A worker fixture returned a well-formed silent WAV, then recovered on a fresh worker. This catches constant samples only; it does not judge the naturalness, loudness or meaning of a real recording, and it does not change what microphone recordings the STT endpoint accepts.

Studio checks the generated WAV's internal chunk lengths and PCM format
before showing **Audio ready**. If a response claims to be WAV but its
audio chunk is missing, incomplete or unsupported, the last valid take
for the same inputs remains available. An ordinary browser fixture verifies
this recovery. The header check does not grade voice quality or change the
microphone input workflow.

### Keep playback level consistent when judging voices

The [digital level check](evidence/flash_listening_levels.json) used 24 real
Flash WAVs (the comparison and different-line delivery sets) and their
offline phone-band copies. There were no full-scale samples in either
format. Across each same-script language group, the whole-clip phone
RMS spread was at most 1.5 dB. That is a check for large digital level
differences in these files, not perceived loudness, speaker quality or
the level on a real phone route. Keep the same comfortable playback
volume when comparing; don't normalize individual clips or change the
preview's gain based on this result.

To repeat the measurement on a new smoke directory, run
`python3 tools/audit_flash_audio_levels.py --smoke ./flash-local-review --out ./flash-levels.json`.
The report contains hashes and measurements only; it does not contain audio
or approve any voice.

### Confirm invalid dates before generating

Flash can read an impossible numeric date as separate digits and “slash” or
“minus.” Test **31/02/2027** in English or **२९/०२/२०२७** in a mixed-script
delivery line: Studio explains the issue and preserves the script; the local
Flash API returns `flash_preview_invalid_numeric_date`. Confirm the intended
date rather than accepting an automatic correction. **29/02/2028** is a valid
leap-day control, as is **2028-02-29**. The narrow check covers standalone
day/month/four-digit-year and ISO year-month-day forms, not part IDs, URLs,
two-part ratios or every date format. The [pinned frontend traces and API/WAV
checks](evidence/tts_flash_numeric_date_guard.json) are development evidence,
not a human listening result or a production voice selection.

### Check a full callback number without seeing either answer

Start the local Flash preview, then run:

```sh
python3 tools/pack_flash_dispatch_pair.py --callback --out ./flash-callback-listen
```

With FFmpeg available, open `flash-callback-listen/listen.html` locally.
The two Ahana clips use fictional, nonworking numbers and swap the last two
digits. Do not dial them. Write the full number, including the plus sign and
country code, immediately after hearing each clip. Save your notes before
opening `key.json` and match the pack IDs. Ignore spaces or grouping marks
when comparing answers, but do not accept a missing plus, omitted digits or
reordered digits. If part of the number is unclear, mark it unclear. No
files are uploaded. This is a narrow listening check, not phone-readiness
or voice approval. See the [offline decoder comparison](TTS_FLASH_REFERENCE_CODES.md#leading-zeros-in-a-telephone-extension).

### Check the actual Studio-to-Flash round trip

With the local Flash preview already running, use this optional browser check
from the repository root. It needs Python Playwright and Chromium; if you have
an existing Chromium binary, set `SWARAI_CHROMIUM` to its path.

```sh
python3 tools/smoke_studio_live.py --port 8787 --width 390
python3 tools/smoke_studio_live.py --port 8787 --width 1440
```

The check sends one fixed sample per language through the real browser and
Flash endpoint, verifies the selected candidate, plays the result at 1.08×,
and checks that the WAV download is byte-for-byte the original response.
Changing to Roman-only Hinglish removes the old take and disables generation.
No requests are allowed outside the loopback preview. The default checks
three candidate/language combinations. To check every candidate with each
language and confirm each same-script WAV differs from the other candidates:

```sh
python3 tools/smoke_studio_live.py --port 8787 --width 390 --all-voices
```

The full run makes 12 actual synthesis requests. Different WAV hashes
show the presets do not all return the same file; this is not a speaker
identity or human listening test. The [development results](evidence/flash_studio_voice_matrix.json)
do not verify Windows, physical sound hardware, voice quality, factory CPU
performance or production readiness.
