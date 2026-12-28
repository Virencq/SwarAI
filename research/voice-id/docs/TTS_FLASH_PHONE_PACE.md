# Flash phone-band pace comparison: 1.00× vs 1.08×

**Decision: retain the original pace by default.** Keep 1.08× available as a browser listening option, not the default pace for generated audio. The listener’s preference and model approval remain open.

This diagnostic used the same 16 mixed-script full-band WAVs from the [homograph test](TTS_FLASH_HOMOGRAPHS.md): four instructions, each with Ahana, Vaidehi, Anirban and Nakul. It verified both the original WAV and original phone clip digests, then applied FFmpeg’s pitch-preserving `atempo=1.08` to each full-band WAV before the same 8 kHz G.711 phone conversion. No speech model was rerun, no browser playback algorithm was measured, and the original input and voices were kept fixed.

The adjusted audio was 7.1–7.6% shorter (median 7.2%). The two offline recognizers behaved differently:

- **Two spare pads:** Swift returned `do spare pads` for all four voices at both speeds. Shruti returned the Hindi count `दो` at 1.00× for all four, but read `दोस्त पर` in the faster Nakul take. That is a cross-judge disagreement, not proof the voice said the wrong count.
- **Main switch and backup prohibition:** Both reads retained the switch action and the backup prohibition at both speeds. Faster Swift removed repeated `main` and `Ab` readings in several takes.
- **Floor mat and power condition:** Both speeds preserved the power condition; `floor`/ `flow` and `mat`/ `match` still varied in some takes. The change did not systematically fix English terms.
- **One unit for dispatch:** Both judges retained the count at both speeds. Swift changed Ahana’s English `Door reserve` to `Do reserve`, but Shruti’s first word remained `दूर`.

These are diagnostic transcripts, not a native listening pass, an inference-speed measurement, or a Roman Hinglish fix. A human deciding pace should hear pairs without being told which is faster and restate the quantities and instructions before rating naturalness.

## Reproduce

First render the [homograph test](TTS_FLASH_HOMOGRAPHS.md) with the same pinned assets. Then use FFmpeg/FFprobe (tested 7.1.6) and the same local Shruti and Swift runtimes:

```sh
python tools/score_flash_pace.py --source ./flash-homographs \
  --baseline docs/evidence/tts_flash_homographs.json \
  --shruti /path/to/shruti/onnx --swift /path/to/swift-ct2 --out ./flash-pace
```

[Per-voice audio hashes, durations and exact transcripts](evidence/tts_flash_pace.json).
