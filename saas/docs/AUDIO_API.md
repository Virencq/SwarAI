# Audio API Contract

This document describes the bounded local HTTP audio API. HTTP transcription and default speech return final results; optional phrase-chunked PCM speech streams audio, and the separate realtime WebSocket supports provisional transcripts. See the active model catalog, and test inference on the target host.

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

A successful response is a WAV byte stream with `Content-Type: audio/wav`. Select `hi` or `en` and a voice from `/v1/voices`; model availability depends on configuration. `charvi` and `satvik` are stable voice IDs.

## Speech to text

`POST /v1/audio/transcriptions`

For the legacy Studio contract, send the audio file as a raw request body:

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

The STT route returns `503 stt_not_configured` when no recognizer is configured. Whisper.cpp, Sherpa Zipformer and Sherpa Omnilingual are selectable. If either `SWARAI_WHISPER_SERVER_BIN` or `SWARAI_WHISPER_MODEL` is supplied, startup requires both paths to be valid, starts the supervised local server and registers the HTTP recognizer. A successful `/health` response with `stt_configured: true` confirms that the adapter started, the local listener became available, and a one-second PCM-silence request completed through the real multipart inference endpoint with a valid `verbose_json` response. It is a model-load/inference-path readiness check, not a recognition-quality test. Hindi/Indian-English/Hinglish quality, target-host performance, pinned model provenance and licence review remain release gates.

## Operational defaults

- Bind address: `127.0.0.1:8787`; set `SWARAI_BIND` to expose another interface.
- One shared inference slot initially, appropriate as a conservative starting point for the factory CPU host.
- STT execution is dispatched to Tokio's blocking pool when Whisper is configured.
- The authenticated local preview supports scoped API keys and customer sessions. Remote deployment and public exposure remain blocked pending security acceptance.
- Do not expose the unauthenticated development API directly to the public internet.

## OpenAI-style client compatibility (local preview)

The model IDs refer to the configured local engines, not the corresponding OpenAI
hosted models. Use bearer keys with the appropriate scope. The legacy raw WAV
contract above remains unchanged.

| Endpoint | Purpose |
|---|---|
| GET /v1/models | OpenAI-style list of configured logical models |
| GET /v1/models/{id} | Retrieve configured model, 404 if unavailable |
| GET /v1/audio/models | Engine, accepted languages/formats and TTS worker status |
| GET /v1/audio/voices | Alias of /v1/voices, respecting administrator voice settings |

Both speech-scoped and transcription-scoped API keys can read model discovery.
Speech-scoped keys can read voices; discovery does not grant inference privileges.
A null worker status means unknown/busy, not a claim that models are loaded.
Model installation stays explicit and local; no inference API downloads arbitrary
weights or runs untrusted model code.

### TTS

```json
{"model":"swarai-tts","input":"Thank you for calling Neway.","voice":"charvi","response_format":"pcm","sample_rate":8000,"language":"en"}
```

Use WAV or headerless signed 16-bit little-endian mono PCM (default 24 kHz,
optional 8–48 kHz). Speed depends on the selected voice. Omitting language
uses script detection; mixed scripts use per-span synthesis, not native
Hinglish. See the multilingual extension below.

### Transcription

```powershell
curl.exe -s http://127.0.0.1:8787/v1/audio/transcriptions -H "Authorization: Bearer $env:SWARAI_API_KEY" -F "file=@call.wav" -F "model=swarai-stt" -F "language=en" -F "response_format=verbose_json" -F "timestamp_granularities[]=segment"
```

Multipart accepts only valid PCM WAV (entire HTTP body limited to 25 MiB,
including multipart overhead). Supported response formats: JSON (retains legacy
fields), plain text, verbose JSON (duration and available segment boundaries
in seconds). Unsupported word-level timestamps and streaming HTTP requests
are rejected. No missing segments, language, confidence, or token timing
are invented. The verbose response is a subset of OpenAI's schema; strict
clients requiring confidence/token metadata should use ordinary JSON instead.
Use the realtime WebSocket for provisional transcripts, noting Omnilingual's
utterance-based recognition is not native streaming.

### Runtime performance
Successful TTS and STT HTTP responses include a Server-Timing header with
inference dispatch-to-response milliseconds; it includes cold model load and
blocking-pool scheduling. The administrator latency endpoint additionally
records bounded HTTP STT/TTS timing windows separately from realtime metrics.

TTS is kept warm by default. Set SWARAI_TTS_IDLE_SECS=300 to release the
idle TTS process after approximately five minutes, then lazily reload on the
next request. Set 0 to disable offloading and avoid cold-start delays on calls.
An active inference is never interrupted. STT model unloading is not yet
implemented. Use Start-SwarAI.ps1 -SaveConfiguration only after testing.

## Multilingual phone extension

The selectable `mithi-edge` profile adds 11 configured languages and
native/Latin mixed-script routing with one resident TTS model. Omitted
language now invokes script detection; explicit languages can use ISO or
common aliases, and unsupported languages fail rather than falling back.
Optional `"stream":true` with `"response_format":"pcm"` streams bounded
phrase audio at the requested sample rate. WAV and non-stream PCM remain
available. See [multilingual deployment, errors, benchmarks and AgentOS
compatibility](MULTILINGUAL_TTS.md) for limits and verified status.
