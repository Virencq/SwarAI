# Flash preview: longer call-script check

The local Flash preview rendered twelve complete WAVs over the Rust HTTP route on development CPU, not the factory i5. The three fictional delivery paragraphs used Hindi (247 code points), Indian English (280), and mixed-script Hinglish (237). Each includes a closing instruction not to accept a box if its seal is broken. Use the [evidence JSON](evidence/tts_flash_paragraphs.json) for exact prompts, byte hashes, timings and unedited machine readbacks. No quality, licensing, production or hardware gate changed.

- Four presets and two threads, seed 101, AMD EPYC 9V74 cloud CPU, one request at a time. First request including model load: **34.14 s**. The following eleven took **21.65–33.27 s**, median **26.56 s**, to download a complete WAV. Audio was **15.23–17.48 s** long. Warm generation took **1.29–1.95×** the produced audio duration in these cases. This is generation time, not speaking pace or streaming first-audio latency.
- Indian English: Tiny retained the exact closing words in all four files. Swift recovered the exact clause in one, transcribed “seal” as “sale” in two, and returned punctuation only for one. The two engines disagree, so the WAV is not proved truncated in that case.
- Hindi: Swift retained the conditional and “mat lijie” in all four, but rendered the word for seal as “si” in one. Tiny's transcripts distorted the condition repeatedly. Mixed-script Hinglish: Swift kept the negation in four but rendered “seal” as “CL” in three. Tiny did not preserve the exact condition or unambiguous action wording reliably. A recognizer can introduce its own errors; these are clips to listen to, not accepted pronunciations.
- For initial Studio listening, use a short line at a time. Paragraphs are supported by the preview input limit, but this run does not show they are practical for interactive calls. Next compare the **same** paragraphs rendered as separate sentence requests versus one full request; preserve the words and keep changes out of the live path until both timing and the closing meaning improve. No default pace or text processing changed.

## Reproduce locally

Start the pinned [Flash preview](FLASH_LOCAL_PREVIEW.md) at two threads. From the repository root, run:

```bash
python tools/probe_flash_paragraphs.py --port 8787 --out flash-paragraph-review
```

Use a fresh output directory. The probe runs entirely on loopback; FFmpeg produces the diagnostic 8 kHz G.711 mu-law copies. For readback, the evidence records both local model revisions and hashes, forced language, and decoder settings. Treat the generated clips as private review material; no model or voice files are distributed.

## Studio limit: two 300-character mixed-script prompts

At 390 CSS pixels, two fictional packing paragraphs at the exact 300-code-point limit generated on Ahana, opened in the Studio player and downloaded byte-for-byte from the same HTTP response. Appending one extra character disabled **Generate speech**, and the API rejected both 301-code-point requests with HTTP 400.

Both offline recognizers retained the different last instructions to keep the **blue** or **yellow** packing slip in the corresponding 8 kHz G.711 clip. Earlier words were not reliably exact: for example, Swift rendered the word “seal” as “C l”, and the reference wording was ambiguous. This shows that the tested final sentence reached the downloaded audio, not that all meanings were preserved. For roughly 22 seconds of audio, both complete downloads took substantially longer than a conversational turn would allow. See [the precise device, timings, hashes and transcripts](evidence/tts_flash_studio_300_boundary.json). Keep short scripts for initial listening; no automatic splitting, default change, native sign-off or milestone credit.
