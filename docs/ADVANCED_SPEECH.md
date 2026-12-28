# Advanced speech (local CPU preview)

Native streaming English recognition, offline speaker diarization, and WebRTC
are independent opt-in capabilities. The current Indic Tiny TTS and configured
multilingual STT remain unchanged.

## Windows installation

Stop the running server (Ctrl+C in its console). From the repository root:

```powershell
git pull --ff-only
.\tools\install-advanced.ps1
$env:SWARAI_NATIVE_STT_DIR = Join-Path $PWD 'models\zipformer'
$env:SWARAI_DIARIZATION_DIR = Join-Path $PWD 'models\diarization'
$env:SWARAI_WEBRTC_ENABLED = 'true'
.\Start-SwarAI.ps1 -RequireSTT -SaveConfiguration
```

The installer downloads pinned models, checks the embedding hash, exercises
native decoding and diarization, and creates an isolated WebRTC environment.
Review downloaded model licenses before redistribution/commercial deployment.
Use a supported 64-bit Python with wheels available for these dependencies.

## Interfaces

- GET /v1/audio/capabilities: configuration status, not benchmark results.
- WS /v1/realtime/stt: bearer key with realtime:connect scope;
  subprotocol swarai.v1. Wait for ready. Send binary mono signed little-endian
  16 kHz PCM chunks (2–6400 bytes, even size). Partial and final transcript
  events contain text. Send the text message commit to finalize an utterance.
  Endpoint detection can finalize automatically. This uses a persistent
  online Zipformer decoder rather than repeatedly decoding the full utterance.
- POST /v1/audio/diarization: bearer key with transcription:write scope and
  Content-Type audio/wav. Send raw PCM16 WAV, up to the existing duration and
  size limits. Returns duration (seconds), speaker_count, and segments
  with speaker, start and end (seconds). Speaker labels are anonymous
  clusters within one recording, not identities or transcript word labels.
- POST /v1/realtime/webrtc: bearer key with realtime:connect scope.
  JSON offer {sdp, type:"offer", mode:"native_stt" or "conversation"}.
  Returns an SDP answer. The data channel swarai carries transcript/control
  messages; conversation mode returns synthesized audio on a media track.
  Try http://127.0.0.1:8787/webrtc with a scoped key and microphone permission.

Native English streaming is independent of existing utterance-based
multilingual conversation STT. Diarization is offline, not live speaker
identification. One native stream and one local WebRTC peer are admitted at a
time. Inference uses the existing CPU budget. WebRTC uses host candidates only
and a private, bearer-authenticated loopback bridge (port 8788); no STUN/TURN,
public remote signaling, or network deployment is configured. Runtime
latency, model accuracy, Windows installation and end-to-end media flow must
be measured on the actual host. No GitHub Actions run is required.
