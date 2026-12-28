# Same phones, two speech paths

**Milestone 1 remains open.** This test holds the initial pronunciation
sequence constant and asks whether a different lightweight synthesis path
helps. It uses two newly authored mixed-script sentences that differ
only by **मत**, changing “send” to “do not send.” Warranty card, verify
and spare kit stay in Latin script. The sentences are test data, not
business instructions.

The pinned Mithi Flash frontend produced the phone strings for both
sentences. The probe confirmed that Flash Ahana consumed the expected
phones and gave the same initial token IDs to Kokoro int8 with hf_alpha.
No phone was dropped to fit the second model. The models can still
differ internally in predicted tokens, duration, prosody and waveform;
the two voice presets are also different. This holds the input phones
fixed, not every variable. Neither English pronunciation nor naturalness
is certified by this procedure.

Both paths ran with two CPU inference threads. The four full WAVs are
24 kHz mono PCM, with paired 8 kHz G.711 WAVs filtered to telephone band.
No browser or Rust runtime changes and no new third-party service.

## Result

- Flash readback kept a separate negation-like word in the negative
  version only, but rendered it as `मद` instead of `मत`.
- Kokoro readback fused it with “kit” in both the full and phone-band
  negative versions. Neither negative recording gave a clean critical
  word in this diagnostic. Both pronunciations also distorted parts of
  “warranty card” or “spare kit” in full-band readback; the phone codec
  alone does not explain the differences.
- On the same two-thread cloud run, Flash took 2.02–2.43 seconds to
  synthesize 3.08–3.60 seconds of speech. Kokoro took 4.82–5.09 seconds
  for 4.33–4.68 seconds. These buffered timings are not factory-server
  performance or first-playable-audio measurements.
- All eight files reproduced byte-for-byte. No claim about what native
  listeners would hear, and no new listening sample was sent.

This comparison does not justify replacing Flash with Kokoro or advancing
the release. For scripted calls, check natural phrasing that places
negation away from the borrowed business noun; do not rewrite open-ended
caller text based on this probe.

## Reproduce

Use the existing [Flash assets](TTS_FLASH_PHONE_PILOT.md) and
[Kokoro assets](TTS_CPU_PILOT.md) from their pinned manifests. Use the
Flash test environment with ONNX Runtime 1.23.2 installed separately for
this diagnostic. The Kokoro directory must be named `kokoro`.

```sh
HF_HUB_OFFLINE=1 TRANSFORMERS_OFFLINE=1 OMP_NUM_THREADS=2 MKL_NUM_THREADS=2 \
  python tools/tts_shared_phones_probe.py \
  --flash ~/mithi-flash --kokoro ~/kokoro --out ~/shared-phones
```

[Checked evidence](evidence/tts_shared_phones_pilot.json) contains the exact
phones, token IDs, digests, and readbacks. The readback used Whisper-small
as a diagnostic, not as a native listener. No audio is bundled.
