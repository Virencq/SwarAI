# OmniVoice: non-production quality reference

**Do not deploy these assets.** The [pinned checkpoint](https://huggingface.co/k2-fsa/OmniVoice/tree/3fc979d1cd72492cd679c5ac2611e0d7ac047ba1)
says its weights are CC BY-NC despite Apache 2.0 for the source code. The
bundled [Higgs codec](https://huggingface.co/k2-fsa/OmniVoice/blob/3fc979d1cd72492cd679c5ac2611e0d7ac047ba1/audio_tokenizer/LICENSE)
also carries separate terms. This is a small internal comparison, not a
commercial candidate or a proposed new SwarAI dependency. The first planned
reference, [Indic Parler-TTS](https://huggingface.co/ai4bharat/indic-parler-tts/tree/660bc53c64ae83150613264111708a0465211237),
required account access (the official file endpoint returned HTTP 401).
No account terms were accepted or mirrors used.

This comparison uses unmodified Roman and mixed-script Neway dispatch text
and the same English amount/date prompt as the Flash audit. The one voice
uses a generic Indian-accent style prompt, not any person's recordings. It
does not establish repeatable voice identity or test the required four voices.

## Reproduce on a research machine

Use the [asset lock](../tests/fixtures/tts_omnivoice_assets.json) and the pinned
[official runtime source](https://github.com/k2-fsa/OmniVoice/tree/e3c7218c3b4ed7271d712a47f88085bda802bada).
The GitHub source archive SHA-256 was
`e164fed77fa457736c6c9355028c1ed9a33ab60a6322fb58d8a768904ef4ff21`.
This Linux run used Python 3.12, CPU Torch and torchaudio 2.8.0, Transformers
5.3.0, NumPy 2.3.5, librosa 0.11.0, SoundFile 0.13.1, and FFmpeg. Use a
separate offline research environment; there are no changes to the Rust
backend or browser front end.

```sh
OMP_NUM_THREADS=2 MKL_NUM_THREADS=2 \
  python tools/tts_omnivoice_probe.py --assets ~/omni-assets --out ~/omni-trial
```

The probe verifies the local model and codec files before loading and disables
model downloads and the optional ASR model. It times full-buffer generation,
not first playable audio.

## Result

On the two-thread AMD EPYC cloud worker, 3.26–5.04 seconds of speech took
33.37–42.30 seconds to generate (`RTF 8.39–10.24`; lower is faster).
The model and codec files together were ~3.26 GB; the Python process
peaked at ~2.56 GiB RSS. This official FP32 path is not suitable for live
calls on the tested setup regardless of the speech result. These are not
factory i5 measurements and do not characterize other quantizations.
A faster export would not remove the published non-commercial restriction.

Checksums and phone-band transcripts are in the
[comparison evidence](evidence/tts_omnivoice_reference.json).
Do not use automatic transcription to certify accent, naturalness, or
voice identity. No production voice or model is selected.
 Both dispatch readbacks
repeated the final syllable instead of preserving the full instruction. The
English readback changed the date, currency, and amount. Optional text
normalization was off; this does not assess its effect.
