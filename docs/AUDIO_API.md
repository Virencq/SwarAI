# Audio API Contract

This document describes the first bounded, non-streaming HTTP API surface. It is an integration contract, not a claim that speech recognition is already operational.

## Health

`GET /health`

Returns service version and whether TTS/STT adapters are configured:

```json
{
  "status": "ok",
  "service": "swarai-api",
  "version": "0.1.0",
  "tts_configured": false,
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
  "language": "hi",
  "voice": "charvi"
}
```

A successful response is a WAV byte stream with `Content-Type: audio/wav`. The current experimental Mithi Tiny adapter accepts `hi` or `en` and voices `satvik` or `charvi`.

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
| 400 | `invalid_audio`, `invalid_language`, `prompt_too_long` | Request content or options failed validation |
| 413 | framework body-limit response | Request exceeded 25 MiB |
| 415 | `unsupported_audio_type` | Content-Type is not WAV |
| 429 | `stt_busy` | Single local STT slot is occupied |
| 503 | `stt_not_configured` | No recognizer adapter is installed |
| 502 | `stt_failed` | Recognition backend failed |

The STT route returns `503 stt_not_configured` when Whisper is not configured. If either `SWARAI_WHISPER_SERVER_BIN` or `SWARAI_WHISPER_MODEL` is supplied, startup requires both paths to be valid, starts the supervised local server and registers the HTTP recognizer. A successful `/health` response with `stt_configured: true` confirms that the adapter started, the local listener became available, and a one-second PCM-silence request completed through the real multipart inference endpoint with a valid `verbose_json` response. It is a model-load/inference-path readiness check, not a recognition-quality test. Hindi/Indian-English/Hinglish quality, target-host performance, pinned model provenance and licence review remain release gates.

## Operational defaults

- Bind address: `127.0.0.1:8787`; set `SWARAI_BIND` to expose another interface.
- One TTS slot and one STT slot initially, appropriate as a conservative starting point for the factory CPU host.
- STT execution is dispatched to Tokio's blocking pool when Whisper is configured.
- Keep the API behind a trusted reverse proxy for remote access. Authentication, API keys, tenant quotas and TLS termination are not implemented yet.
- Do not expose the unauthenticated development API directly to the public internet.
