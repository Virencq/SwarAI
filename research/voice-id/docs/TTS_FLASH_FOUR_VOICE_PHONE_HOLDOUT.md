# Mithi v2 Flash — four-voice phone holdout

**Result: keep Flash as the lead test candidate, not a production selection.**
The owner found the original Ahana dispatch clip natural enough but a little slow; a one-clip 1.08× playback comparison is awaiting feedback. This experiment does not alter pace or text.

- Ran each original line in the [16-line fixed holdout](../tests/fixtures/tts_phone_meaning_holdout.json) with Ahana, Vaidehi, Anirban and Nakul, in Hindi mode. The [pinned Flash manifest](../tests/fixtures/tts_mithi_flash_assets.json) verified exact sizes and hashes before importing the upstream runtime. Same seed 101, CPU, Torch 2.8.0+cpu, two intra-op and one inter-op thread. No prompt-specific fixing.
- All 64 full-band and G.711 hashes reproduced exactly through the new `--phone-holdout` entry point. All phone WAVs were non-silent and distinct. The 8 kHz audio was separately hash-checked before dual offline readback using [the calibrated phone procedure](TTS_HINGLISH_JUDGE_DISAGREEMENT.md).
- In mixed script, both judges preserved the use/avoid, before/after and 15,000/50,000 contrasts across all voices. Some surrounding words changed (e.g., “site” versus “side” in one voice). Exact H479/H749 both held in both judges only for Nakul; keeping the digits is not enough to pass an alphanumeric code.
- In Roman script, neither judge reliably preserved before/after on any voice. The negation returned as `mat` or similar sounds, but surrounding terms degraded; some amounts and reference codes were unclear. This is diagnostic readback, not native evidence. It does not certify an individual voice, accent, full sentence, or pipeline.
- Cloud CPU only (EPYC 9V74): warm 1.89–4.99 s to produce 2.75–6.45 s of audio, median real-time factor 0.66, peak synthesis-process RSS ~1.35 GiB. No factory i5, concurrency or first-audio claim.

Factory test for the voice-quality milestone, from a checkout of this branch with the pinned Flash pack and its CPU environment already installed:

```sh
HF_HUB_OFFLINE=1 TRANSFORMERS_OFFLINE=1 OMP_NUM_THREADS=2 MKL_NUM_THREADS=2 \
python tools/tts_mithi_flash_probe.py --assets /path/to/pinned-flash --phone-holdout --out ./flash-phone-review
```

This writes WAVs and a JSON report locally; it does not start GitHub Actions or change model settings in the app. Test one voice at a time before concurrency testing. For native review, hide the script first and record the action, order, amount and code heard, then rate naturalness and voice distinction. Do not advance on automated transcripts only.

[Per-clip hashes, timing and exact readback](evidence/tts_flash_four_voice_phone_holdout.json).

## Leading-zero part-code holdout

On 13 December, the pinned CPU Flash preview generated 12 mixed-script takes for the unseen synthetic code `B017`: four voices each for the compact code, `B zero one seven`, and a separate “Letter B for Bombay. Digits zero, one, seven” line. Every 24 kHz WAV and 8 kHz G.711 phone copy was validated and hashed. Counts below require a clearly identified B and all three ordered digits, including zero.

| Wording | Swift | Whisper Tiny | Both | Generated audio duration |
| --- | ---: | ---: | ---: | --- |
| Compact | 0/4 | 2/4 | 0/4 | 3.73–4.03 s |
| Spoken digits | 3/4 | 4/4 | 3/4 | 2.95–3.38 s |
| Explicit letter cue and digits | 4/4 | 1/4 | 1/4 | 5.90–6.80 s |

Spoken digits are the best of these three versions to put in front of a native listener first. Swift read Anirban's initial as “bhi”, so do not count that as an exact B. The more verbose third wording was longer and did not strengthen agreement. These are decoder readbacks for one code, not proof of what a person hears and not time-to-synthesize measurements. Do not change default wording or automatically transform part codes on this evidence. [Exact inputs, hashes, decoders and readbacks](evidence/tts_flash_leading_zero_code.json).
