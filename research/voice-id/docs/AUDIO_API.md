# Audio API Contract

This document describes the first bounded, non-streaming HTTP API surface. It is an integration contract, not a claim that speech recognition is already operational.

## Health

`GET /health`

Returns service version and whether TTS/STT adapters are configured: `tts_product_ready` is true only when the configured provider explicitly implements the four-voice product synthesis contract. A legacy adapter may be configured while product synthesis remains unavailable. `tts_flash_preview_configured` separately reports preview configuration; it is not a successful inference or a production-readiness signal. The worker loads and verifies assets on the first accepted request.

```json
{
  "status": "ok",
  "service": "swarai-api",
  "version": "0.1.0",
  "tts_configured": false,
  "tts_product_ready": false,
  "tts_flash_preview_configured": false,
  "stt_configured": false
}
```


## Transcript language detection

`POST /v1/language/detect`

JSON request:

```json
{ "text": "नमस्ते, how are you?" }
```

Returns a best-effort transcript-level label (`hi-IN`, `en-IN`, `hi-en-IN`, or `und`) and mixed-script spans. This endpoint analyses text after recognition; it does not identify language directly from audio. Roman-Hindi detection uses a small conservative vocabulary and must not be treated as a general-purpose Hinglish classifier.

## Text to speech

`POST /v1/audio/speech`

JSON request:

```json
{
  "text": "नमस्ते, आप कैसे हैं?",
  "voice": "f1_female_natural",
  "language": "hindi_in",
  "style": {
    "style": "friendly",
    "intensity": 65,
    "pitch_semitones": 0,
    "pace_percent": 100,
    "pause_ms": 150,
    "emphasis": 20
  }
}
```

The `voice` field accepts exactly `m1_male_natural`, `m2_male_professional`, `f1_female_natural`, or `f2_female_professional`. The `language` field accepts `auto`, `hindi_in`, `english_in`, or `hinglish_in`. The optional `style` object defaults to neutral settings; style values are shared controls, not separate emotion models. Pitch is -12 to +12 semitones, pace is 50–200 percent, pause is 0–2000 ms, and intensity/emphasis are 0–100.

A successful response is a WAV byte stream with `Content-Type: audio/wav`. The current Mithi Tiny adapter is legacy-only: it accepts upstream `hi`/`en` and `satvik`/`charvi`, and does not implement the product synthesis contract. It therefore returns `501 voice_not_supported` through this route rather than silently substituting a product voice or ignoring style controls.

## Local Flash preview

`POST /v1/audio/speech/flash-preview`

This endpoint is a test harness, not part of the production contract. Enable it only via the [local setup](FLASH_LOCAL_PREVIEW.md). It uses the same voice identifiers, but only default neutral settings (omit `style`). Set an explicit language and use Devanagari for Hindi, Latin letters for Indian English, and both scripts for Hinglish. It rejects Roman-only Hinglish in Hinglish mode and does not rewrite user text.

```json
{
  "text": "Please dispatch से पहले battery backup check कर लीजिए।",
  "voice": "f1_female_natural",
  "language": "hinglish_in"
}
```

- Returns `audio/wav` on success (24 kHz mono PCM).
- Requires a loopback bind and direct localhost access. Do not proxy it publicly. It rejects a non-loopback host or a cross-origin request.
- Limits text to 300 characters, request body to 8 KiB, and simultaneous requests to one.
- Returns `404 flash_preview_disabled` when not configured, `403 flash_preview_local_only` for a nonlocal request, `400` for unsupported input, and `501 voice_not_supported` for non-default controls. A busy worker returns `429 tts_busy`. A worker error returns `502 tts_failed`.
- `tts_product_ready` stays false in this mode. Do not point the AI Agent Platform or live calls at this endpoint.

## Speech to text

`POST /v1/audio/transcriptions`

Send the audio file as the raw request body, not multipart:

- `Content-Type: audio/wav` (also accepts `audio/x-wav`)
- `X-SwarAI-Language: auto` (optional; values: `auto`, `hindi_in`, `english_in`, `hinglish_in`)
- `X-SwarAI-Prompt:` optional domain vocabulary/context hint, maximum 500 characters

Accepted audio is uncompressed PCM WAV, 16-bit, mono or stereo, 8–48 kHz, no larger than 25 MiB and no longer than 10 minutes. Compressed WAV, float WAV and other containers are rejected. The API applies a request-body limit before processing.

Successful response shape:

```json
{
  "text": "नमस्ते, how are you?",
  "language": "hi-en",
  "segments": [
    {
      "start_ms": 0,
      "end_ms": 1250,
      "text": "नमस्ते, how are you?",
      "language": "hi-en",
      "confidence": null
    }
  ],
  "duration_ms": 1250,
  "model": "provider-id"
}
```

The segment language, confidence, duration and model fields may be null when the provider cannot supply them. Timestamps are milliseconds relative to the audio start.

### Error responses

Errors use a stable JSON envelope:

```json
{ "error": "stt_not_configured", "message": "..." }
```

| HTTP status | Error | Meaning |
|---|---|---|
| 400 | `invalid_audio`, `invalid_language`, `prompt_too_long`, `invalid_synthesis_options`, `invalid_synthesis_request` | Request content or options failed validation |
| 413 | framework body-limit response | Request exceeded the route limit (25 MiB for STT, 8 KiB for Flash preview) |
| 415 | `unsupported_audio_type` | Content-Type is not WAV |
| 429 | `stt_busy` | Single local STT slot is occupied |
| 503 | `stt_not_configured` | No recognizer adapter is installed |
| 501 | `voice_not_supported` | Configured TTS provider does not implement the requested product voice or controls |
| 502 | `stt_failed`, `tts_failed` | Speech backend failed |

The STT route returns `503 stt_not_configured` when Whisper is not configured. If either `SWARAI_WHISPER_SERVER_BIN` or `SWARAI_WHISPER_MODEL` is supplied, startup requires both paths to be valid, starts the supervised local server and registers the HTTP recognizer. A successful `/health` response with `stt_configured: true` confirms that the adapter started, the local listener became available, and a one-second PCM-silence request completed through the real multipart inference endpoint with a valid `verbose_json` response. It is a model-load/inference-path readiness check, not a recognition-quality test. Hindi/Indian-English/Hinglish quality, target-host performance, pinned model provenance and licence review remain release gates.

## Operational defaults

- Bind address: `127.0.0.1:8787`; set `SWARAI_BIND` to expose another interface.
- One TTS slot and one STT slot initially, appropriate as a conservative starting point for the factory CPU host.
- STT execution is dispatched to Tokio's blocking pool when Whisper is configured.
- Keep the API behind a trusted reverse proxy for remote access. Authentication, API keys, tenant quotas and TLS termination are not implemented yet.
- Do not expose the unauthenticated development API directly to the public internet.
