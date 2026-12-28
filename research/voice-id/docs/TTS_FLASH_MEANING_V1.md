# Flash phone-band distinct-prompt check: real model run

**Milestone 1 remains open.** The pinned Mithi v2 Flash worker generated all 12 distinct `meaning-v1` prompts with the four candidate voices on the development CPU. All full-band WAVs were complete, non-silent 24 kHz mono PCM and converted to 8 kHz G.711 μ-law phone-band audio. All 12 embedded clips decoded in Chromium at 390 px. No audio or model weights are in this commit.

## Mixed-script phone readback

The local Swift CT2 INT8 recognizer read the four mixed-script G.711 clips, converted back to PCM for playback and resampled to 16 kHz mono for recognition. One recognizer is a diagnostic, not proof that a speaker mispronounced a word or that a listener would hear it that way. No English/Hindi judge pass, human ratings or speaker-identity conclusions were obtained.

| Voice | Key readback finding |
| --- | --- |
| Ahana | The readback retained the ordering cue “ke baad” (after), but returned “bas patch” where dispatch was expected. |
| Vaidehi | The quantity and do-not-remove cue survived; the object color came back as “Mila” rather than “neela.” |
| Anirban | Both amounts and the negation were recovered; “Service fee” came back as “Service bhi.” |
| Nakul | Both number sequences, 479 and 749, came back in the correct order, but the H prefix read back as “age” twice. This is not an exact identifier pass. |

Do not enable automatic rewriting or advance the production roster from these samples. Native listeners still need to judge exact meaning, naturalness and accent. Every voice reads only one prompt per language here; use the same-line comparison pack when comparing voices. Roman-only input, factory i5 performance and commercial rights are still open.

## Method and evidence

See the [per-clip evidence and SHA-256 digests](evidence/tts_flash_meaning_v1.json). The worker was invoked directly with the same voice/language mapping as the Rust preview (Hindi and mixed-script via `hi`, Indian English via `en`), using the [pinned model assets](../tests/fixtures/tts_mithi_flash_assets.json), seed 101, two intra-op threads and one inter-op thread. Linux development CPU: AMD EPYC 9V74; Python 3.12; CPU Torch 2.8.0; FFmpeg 7.1.6. Swift used the [prior pinned CT2 readback model](TTS_HINGLISH_JUDGE_DISAGREEMENT.md), CPU INT8, two threads, Hindi decode, beam 5, no prompt or preceding context.

The first runner initialization took 4.15 seconds; the 12 worker-only synthesis+file-write calls took 1.92–3.45 seconds (median 2.62 seconds for 2.65–4.33 seconds of audio; median real-time factor 0.712). These are not Rust API or streaming latency, or measurements on the factory i5. For the user-facing test, follow the [different-line local check](FLASH_LOCAL_PREVIEW.md#different-line-meaning-check).

A second separately started worker produced identical full-band and phone PCM hashes on all 12 clips. Its median worker real-time factor was 0.840; the speed measurements vary even when the output does not.
