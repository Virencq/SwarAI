# Sherpa-ONNX / Kokoro local test preview

This is an opt-in integration on the existing Rust API and realtime pipeline.
Mithi and Whisper remain the defaults and are not deleted. The preview uses the
Sherpa native CPU library via its small Python binding in persistent supervised
workers. It does not require PyTorch or a separate HTTP inference server.
Models are installed only by an explicitly invoked installer. No external
inference is used. The shared single-inference budget remains unchanged.

## Windows test (stop running SwarAI first)

From the repository root:

```powershell
.\tools\install-sherpa.ps1 -STT zipformer
$env:SWARAI_TTS_ENGINE = 'kokoro'
$env:SWARAI_STT_ENGINE = 'zipformer'
$env:SWARAI_SHERPA_STT_DIR = Join-Path $PWD 'models\zipformer'
.\Start-SwarAI.ps1 -RequireSTT
```

Use Studio, same account and API keys, at http://127.0.0.1:8787/studio.
The health response and admin overview include active engine names. Select any
enabled voice; the stable IDs charvi and satvik map to Kokoro Alpha and Omega
when Kokoro is selected; kokoro_beta and kokoro_psi provide two more candidates.
The official INT8 model pack has a ~114 MB network plus voice table and data.
Hindi synthesis using the Sherpa phonemizer is experimental; compare samples
in both languages. The first request and language switches may be slower.

Zipformer is English-only, not a Hinglish model. Explicit Hindi/Hinglish modes
are rejected with the existing STT error contract. For Hindi/multilingual testing:

```powershell
.\tools\install-sherpa.ps1 -STT omnilingual -SkipTTS
$env:SWARAI_STT_ENGINE = 'omnilingual'
$env:SWARAI_SHERPA_STT_DIR = Join-Path $PWD 'models\omnilingual'
.\Start-SwarAI.ps1 -RequireSTT
```

The 300M INT8 Omnilingual model is heavier and returns final text, not native
streaming or word timestamps. Mixed-language quality is not established.
Rust's existing partial refresh and final turn recognition paths remain in
place. The new STT adapters do not apply request vocabulary hints; Zipformer
can use a trusted operator-provided BPE-tokenized hotwords.txt in its model
directory, using modified beam search rather than greedy search. Do not equate
a valid model import with accuracy or real-time capability.

Rollback without losing customer data:

```powershell
$env:SWARAI_TTS_ENGINE = 'mithi'
$env:SWARAI_STT_ENGINE = 'whisper'
.\Start-SwarAI.ps1
```

When satisfied, use -SaveConfiguration on startup to persist engine selection.
The UI shows active engines; selection is at process startup rather than
live hot-swapping (to avoid loading multiple model weights into RAM).

## Acceptance

Repeat the same call WAV with Whisper, Zipformer and Omnilingual.
Record exact product names, transcription errors, time per audio second,
first response delay, CPU and working set. Start with 2 threads each and
one simultaneous call; test two and three only after single-call acceptance.
The linked model weights and Python wheel have not been exercised by this
patch's automated tests. Real speech accuracy, latency, Hindi TTS and
telephony stability require local tests before making these defaults.
Voice cloning is not part of the Kokoro integration; a separate consent-based
model adapter would be necessary.

## Add Kokoro hf_beta alongside the current TTS engine

Stop SwarAI, then run:

```powershell
.\tools\install-sherpa.ps1 -OnlyTTS
$env:SWARAI_KOKORO_BETA_ENABLED = 'true'
.\Start-SwarAI.ps1 -RequireSTT -SaveConfiguration
```

Keep your existing TTS and STT engine selection. The Studio voice list includes
Kokoro Beta (hf_beta), API voice ID `kokoro_beta` (speaker index 32 in the installed
Kokoro v1.0 pack). Charvi and Satvik continue to use the primary engine.
Only one TTS worker is retained: switching between engines reloads the requested
model, while consecutive requests to the same engine reuse it. Voice quality and
switch latency must be tested locally. Set `SWARAI_KOKORO_BETA_ENABLED=false`
and save configuration to disable the additional voice.
