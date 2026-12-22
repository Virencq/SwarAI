# Adaptive conversational delivery (preview)

A CPU-only controller adjusts response delivery from explicit
English, Hindi and Hinglish conversational cues. It is not emotion
recognition and does not infer feelings, age, gender, or speaker identities.
No ML model, additional inference request, audio log, or sentiment database
is added. Audio amplitude is measured locally for a small pace adjustment
only when explicit text supports a calm response; loudness alone never
selects a style. Audio gain and noise can affect the estimate.

## Enable

Stop the server; from the repository root:

```powershell
git pull --ff-only
$env:SWARAI_ADAPTIVE_DELIVERY = 'true'
.\Start-SwarAI.ps1 -RequireSTT -SaveConfiguration
```

The existing voice selection is unchanged. Kokoro and Indic Tiny support
native speed control. Mithi remains at 1.0x if selected. Adaptation occurs
at the end of an utterance, not during individual phonemes. Each new turn
resets delivery; interruption invalidates queued audio. The existing
LLM gets a short trusted style instruction with its single streaming request.

Try WebRTC conversation mode at http://127.0.0.1:8787/webrtc or the existing
realtime WebSocket. Delivery events contain turn, style, speed and voice.
Native STT-only mode remains transcription-only. The capability endpoint
reports whether the feature is enabled. Example cues: "please repeat",
"I'm in a hurry", "this is unacceptable", "समझ नहीं आया".
No external services are used by the controller itself.

For external callers (including independently integrated AgentsOS TTS),
POST /v1/audio/speech accepts optional `speed` (0.85–1.15, native Kokoro
or Indic only) or `delivery_context` (previous customer transcript,
max 16000 UTF-8 bytes). When enabled, context determines a recommended
speed; explicit speed takes precedence. TTS does not retain context
across requests. The response reports applied speed in
X-SwarAI-Speech-Speed. External LLM text generation remains the client's
responsibility.

Disable by setting SWARAI_ADAPTIVE_DELIVERY=false and restarting.
This is a deterministic preview, not a validated emotion classifier or
expressive TTS model. Compare quality, first-audio latency, speech pace
and interrupted turns on actual calls before enabling widely.

## Explicit delivery presets

Automatic delivery is enabled by default. Set SWARAI_ADAPTIVE_DELIVERY=false
to disable automatic selection and LLM instructions. Explicit speech presets
remain available via the optional delivery_style field: neutral, calm, clear,
concise, warm, or empathetic. Studio also exposes this selector. An explicit
speed overrides the preset, which overrides automatic context selection.
Kokoro and Indic apply the preset as a native speed adjustment. Voices without
speed support retain their normal pace. These presets do not add trained
emotional intonation. No extra model or inference request is needed.
