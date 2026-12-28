# Flash preview: full paragraphs versus sentence requests

The same three fictional paragraphs from the [longer-script check](TTS_FLASH_PARAGRAPHS.md) were rendered in four paired comparisons: one pair per preview voice, with two mixed-script Hinglish pairs. The sentence split retained all original text and punctuation; joined evaluation audio has a 150 ms gap between requests. Two pairs ran paragraph first, two sentence first. A short request per language warmed the model first. All four unsplit WAVs matched the earlier run byte for byte.

| Mode and preview voice | One complete WAV | Separate requests, complete joined WAV | First sentence WAV |
|---|---:|---:|---:|
| Hindi · Ahana | 32.23 s | 17.06 s | 2.94 s |
| Mixed Hinglish · Vaidehi | 27.80 s | 16.06 s | 2.90 s |
| Indian English · Anirban | 24.06 s | 13.67 s | 0.76 s |
| Mixed Hinglish · Nakul | 29.15 s | 16.01 s | 3.12 s |

Complete generation took **42–47% less time** with separate requests in this four-pair development test. These are Rust loopback download timings on AMD EPYC 9V74 at two worker threads, not factory i5 measurements. The first sentence is a complete, separate WAV, not first-audio latency in a stream. Playback pace was unchanged.

**Do not enable automatic splitting from this evidence.** For Vaidehi’s split Hinglish, offline Tiny read “don't forget to accept the box,” reversing the intended refusal, and Swift rendered “seal” as “CL,” whereas Swift read “seal” correctly in the unsplit take. This is a readback error signal, not proof of what a person heard. Anirban’s split English made Swift return words rather than punctuation, but “seal” became “sale”; Tiny kept the intended line in both. Hindi and the second Hinglish pair did not establish an exact full-clause pass across both decoders. Use blind human listening before making a runtime change; an additional narrowly scoped check can compare the problematic instruction with a manually authored affirmative condition. Do not rewrite arbitrary user text.

To reproduce with the pinned [local preview](FLASH_LOCAL_PREVIEW.md), two threads and FFmpeg:

```bash
python tools/probe_flash_sentence_pairs.py --port 8787 --out flash-sentence-review
```

[Evidence JSON](evidence/tts_flash_sentence_pairs.json) includes exact inputs, request and WAV timings, pinned offline recognizers and full transcripts. No audio, model, runtime change, production approval or milestone advance is included.

Follow-up: the [isolated closing-sentence check](TTS_FLASH_SEAL_WORDING.md) regenerated the exact same final WAV for Vaidehi. Tiny preserved the refusal when decoded on its own, so the joined-result reversal is a decoder/context finding, not proof the synthesizer said the opposite. Native listening is still needed.
