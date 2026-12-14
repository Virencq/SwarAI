# Flash preview: longer call-script check

The local Flash preview rendered twelve complete WAVs over the Rust HTTP route on development CPU, not the factory i5. The three fictional delivery paragraphs used Hindi (247 code points), Indian English (280), and mixed-script Hinglish (237). Each includes a closing instruction not to accept a box if its seal is broken. Use the [evidence JSON](evidence/tts_flash_paragraphs.json) for exact prompts, byte hashes, timings and unedited machine readbacks. No quality, licensing, production or hardware gate changed.

- Four presets and two threads, seed 101, AMD EPYC 9V74 cloud CPU, one request at a time. First request including model load: **34.14 s**. The following eleven took **21.65–33.27 s**, median **26.56 s**, to download a complete WAV. Audio was **15.23–17.48 s** long. Warm generation took **1.29–1.95×** the produced audio duration in these cases. This is generation time, not speaking pace or streaming first-audio latency.
- Indian English: Tiny retained the exact closing words in all four files. Swift recovered the exact clause in one, transcribed “seal” as “sale” in two, and returned punctuation only for one. The two engines disagree, so the WAV is not proved truncated in that case.
- Hindi: Swift retained the conditional and “mat lijie” in all four, but rendered the word for seal as “si” in one. Tiny's transcripts distorted the condition repeatedly. Mixed-script Hinglish: Swift kept the negation in four but rendered “seal” as “CL” in three. Tiny did not preserve the exact condition or unambiguous action wording reliably. A recognizer can introduce its own errors; these are clips to listen to, not accepted pronunciations.
- For initial Studio listening, use a short line at a time. Paragraphs are supported by the preview input limit, but this run does not show they are practical for interactive calls. See the [same-text split comparison](#same-words-one-request-versus-separate-sentences) below. No default pace or text processing changed.

## Reproduce locally

Start the pinned [Flash preview](FLASH_LOCAL_PREVIEW.md) at two threads. From the repository root, run:

```bash
python tools/probe_flash_paragraphs.py --port 8787 --out flash-paragraph-review
```

Use a fresh output directory. The probe runs entirely on loopback; FFmpeg produces the diagnostic 8 kHz G.711 mu-law copies. For readback, the evidence records both local model revisions and hashes, forced language, and decoder settings. Treat the generated clips as private review material; no model or voice files are distributed.

## Studio limit: two 300-character mixed-script prompts

At 390 CSS pixels, two fictional packing paragraphs at the exact 300-code-point limit generated on Ahana, opened in the Studio player and downloaded byte-for-byte from the same HTTP response. Appending one extra character disabled **Generate speech**, and the API rejected both 301-code-point requests with HTTP 400.

Both offline recognizers retained the different last instructions to keep the **blue** or **yellow** packing slip in the corresponding 8 kHz G.711 clip. Earlier words were not reliably exact: for example, Swift rendered the word “seal” as “C l”, and the reference wording was ambiguous. This shows that the tested final sentence reached the downloaded audio, not that all meanings were preserved. For roughly 22 seconds of audio, both complete downloads took substantially longer than a conversational turn would allow. See [the precise device, timings, hashes and transcripts](evidence/tts_flash_studio_300_boundary.json). Keep short scripts for initial listening; no automatic splitting, default change, native sign-off or milestone credit.

## Same words, one request versus separate sentences

A [paired local check](evidence/tts_flash_paragraph_split.json) used Ahana and
the same three scripts, with the same punctuation and every sentence retained.
After one warm-up request, each script was read once whole and once as
separate sequential requests. The separate WAVs were joined offline with
200 ms gaps, not in Studio. The closing sentence was also decoded by itself.

| Script | Whole WAV | First separate sentence | Sum of separate requests |
| --- | ---: | ---: | ---: |
| Hindi | 30.05 s | 2.67 s | 15.78 s |
| Indian English | 22.48 s | 0.68 s | 13.55 s |
| Mixed-script Hinglish | 24.75 s | 2.34 s | 11.42 s |

These are single warm pairs on a development AMD EPYC CPU, not repeated
benchmarks, factory timings, or streaming latency. The split made an initial
sentence available sooner and reduced total request time in this run, but
did **not** consistently preserve the closing instruction better. Swift
retained the Hindi and Indian-English condition and action in both whole and
joined clips, and read “seal” as “CL” in both Hinglish clips. Tiny did not
reliably confirm the condition and action across both formats. The standalone
closing clips also produced disagreements. Use a short sentence for an
initial listening check; do not turn on automatic splitting or infer that
critical speech is clearer. No model, runtime code, or milestone changed.

### Repeat the split check on your PC

With the local preview running and FFmpeg on PATH, try the Hinglish script:

```bash
python tools/probe_flash_paragraphs.py --port 8787 --compare-sentences --language hinglish_in --out flash-sentence-local
```

Use the actual API port and a fresh output folder. On Windows, use
`py -3.12` instead of `python` if needed. Omit `--language` to run Hindi,
Indian English, and Hinglish. The command uses fixed fictional scripts,
warms the model, and saves whole, joined and isolated closing WAVs plus
8 kHz phone copies. It records the exact text, audio hashes and individual
request times in `render.json`; it does not score the clips. Compare the
last instruction without looking at the text first. No microphone, carrier,
account credentials or external requests are needed.
