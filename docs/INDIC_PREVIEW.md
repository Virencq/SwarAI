# Indic Tiny local TTS preview

Experimental Indian English and Hindi voices on ONNX CPU. Stable voice IDs:
Charvi (female), Satvik (male). Same authenticated API, database, Studio,
and bounded persistent worker. One TTS language model is loaded at a time;
switching language may incur reload latency. No PyTorch or external inference.
Not a native Hinglish voice: test mixed-language input separately.

## Windows
Stop any running SwarAI instance. In the repository root:

```powershell
.\tools\install-indic.ps1
$env:SWARAI_TTS_ENGINE = 'indic'
$env:SWARAI_STT_ENGINE = 'omnilingual'
$env:SWARAI_SHERPA_STT_DIR = Join-Path $PWD 'models\omnilingual'
.\Start-SwarAI.ps1 -RequireSTT
```

Installer downloads the two pinned model packs, verifies the ONNX files,
and synthesizes four WAV samples in models/indic-tiny/samples before startup.
If Sherpa Omnilingual has not already been installed, run
` .\tools\install-sherpa.ps1 -STT omnilingual -SkipTTS ` first.
Check /health and select Charvi or Satvik in Studio. Once accepted, restart with
-SaveConfiguration. Do not change AgentOS yet.

Rollback: stop SwarAI, set SWARAI_TTS_ENGINE to kokoro and start again.
Whisper and Mithi are not deleted. All customer data remains in existing storage.

## Licensing and test gates
The pinned weights and runtime are from:
- https://huggingface.co/sulabhkatiyar/indic-tiny-tts-english/tree/c2b1dd7607a2198483a7373a4d861e6663cc1c7c
- https://huggingface.co/sulabhkatiyar/indic-tiny-tts-hindi/tree/0ec944736087f6815201c3efc6403e58b24ae091

Respect the downloaded model, runtime, vocoder and training-data attribution
and license notices. English model card says speaker consent for voice-model
release is not documented; commercial deployment is blocked pending separate
voice-rights review. Local technical evaluation only.

Compare voice naturalness, Indian accent, medical vocabulary, temperature,
numbers and Hindi/English switching. Measure warm synthesis, cold start,
memory, actual telephone quality and ASR latency before replacing AgentOS
Whisper or making Indic the default. No claim of production readiness.
