# Audio API Contract

This document describes SwarAI's HTTP and WebSocket API surface, including both the native SwarAI routes and the ElevenLabs-compatible service endpoints. All routes run inside the Rust-owned runtime (`swarai-api`) with optional API key authentication, bounded LRU + TTL synthesis caching, singleflight coalescing, sentence-level streaming, and lock-free usage telemetry.

> **Honesty note:** Acoustic quality of the optional local adapters (Mithi Tiny TTS, Whisper.cpp STT) remains experimental until target-host benchmarks pass. Custom voice profiles created via `POST /v1/voices` currently store explicit speaker consent, sample SHA-256 provenance, and customizable DSP settings layered on a built-in base voice (`cloning_backend: "dsp_profile"`) until a neural speaker-embedding model backend is configured.

## Authentication

Authentication is optional for local loopback development. Set `SWARAI_API_KEYS` (comma-separated) to protect all `/v1/*` and `/metrics` endpoints (`/` and `/health` remain public). Clients may pass:

- `xi-api-key: <key>` (ElevenLabs convention)
- `Authorization: Bearer <key>`
- `?xi_api_key=<key>` or `?api_key=<key>` (for browser WebSocket upgrades)

Keys are verified in constant time.

## Health & Observability

- `GET /health` — service status, version, `tts_configured`, `stt_configured`, `streaming_enabled`, `websocket_enabled`, `auth_enabled`, `tts_concurrency`, `cache_max_mb`, `cache_entries`, `voices_count`, `dictionaries_count`.
- `GET /v1/usage` — JSON telemetry snapshot (TTS/STT request counts, cache hit ratio, coalesced flights, avg latency/TTFA, characters synthesized, audio ms transcribed, active WebSocket sessions, cache memory usage).
- `GET /metrics` — Prometheus text exposition format.
- `GET /v1/user/subscription` — ElevenLabs-compatible self-hosted usage/subscription summary.

## Models

`GET /v1/models` — returns a JSON array describing SwarAI's TTS and STT models, capabilities, supported Indian languages (`hi`, `en`, `hi-en`), configuration status, and licences.

## Voices & Consent-First Voice Profiles

- `GET /v1/voices?category=&search=` — lists built-in (`charvi`, `satvik`, `kavi_deep`) and custom voice profiles.
- `GET /v1/voices/{voice_id}` — returns one voice profile.
- `POST /v1/voices` (alias: `POST /v1/voices/add`) — accepts JSON **or** `multipart/form-data` (`name`, `description`, `base_voice`, `speaker_name`, `consent_confirmed=true`, optional `consent_reference`, optional `files`/`sample` 16-bit PCM WAV which is SHA-256 hashed for provenance without logging raw audio, and optional `settings`/`pitch_semitones`/`speed`). Rejects creation without explicit speaker consent.
- `DELETE /v1/voices/{voice_id}` — removes a custom voice profile (built-in voices are protected).
- `GET /v1/voices/{voice_id}/settings` & `POST /v1/voices/{voice_id}/settings` — read or update default `stability`, `similarity_boost`, `style`, `use_speaker_boost`, `speed` (`0.5..=2.0`), and `pitch_semitones` (`-6.0..=6.0`).

## Pronunciation Dictionaries

- `GET /v1/pronunciation-dictionaries` — lists pronunciation dictionaries (includes `india-defaults` with `GST`, `OTP`, `SwarAI`).
- `POST /v1/pronunciation-dictionaries` — creates a dictionary of alias/phoneme replacement rules (longest-match-first, word-boundary aware for ASCII words).
- `DELETE /v1/pronunciation-dictionaries/{id}` — deletes a dictionary.

## Text to Speech

### SwarAI Native Endpoint

`POST /v1/audio/speech`

```json
{
  "text": "नमस्ते sir! Your order is ready.",
  "language": "auto",
  "voice": "charvi",
  "output_format": "wav_24000",
  "speed": 1.0,
  "pitch_semitones": 0.0,
  "pronunciation_dictionary_id": "india-defaults"
}
```

Accepted `language` values: `hi`, `en`, `auto`, `hinglish` (plus `hi-in`, `en-in`, `hi-en`). Unsupported values such as `fr` return `400 invalid_language`.

### ElevenLabs-Compatible REST Endpoints

- `POST /v1/text-to-speech/{voice_id}?output_format=wav_24000`
  Body: `{ "text": "...", "model_id": "swarai_mithi_tiny_v1", "language_code": "auto", "voice_settings": { ... }, "pronunciation_dictionary_locators": [{ "pronunciation_dictionary_id": "..." }] }`
- `POST /v1/text-to-speech/{voice_id}/stream?output_format=pcm_24000`
  Splits text at Devanagari (`।`, `॥`) and Latin sentence boundaries, checks the LRU cache per chunk, and streams audio chunks incrementally to minimize Time-To-First-Audio (TTFA).

### Supported Output Formats

| Format | Container / Codec | Sample Rate | Notes |
|---|---|---:|---|
| `wav_24000` (default) | RIFF/WAVE 16-bit PCM | 24 kHz | Native Mithi Tiny rate (zero-reencode fast path) |
| `wav_16000` | RIFF/WAVE 16-bit PCM | 16 kHz | VoIP / ASR rate |
| `wav_22050` | RIFF/WAVE 16-bit PCM | 22.05 kHz | Standard web rate |
| `pcm_24000` | Raw 16-bit LE PCM | 24 kHz | Zero-header streaming |
| `pcm_16000` | Raw 16-bit LE PCM | 16 kHz | Zero-header streaming |
| `pcm_8000` | Raw 16-bit LE PCM | 8 kHz | Telephony linear PCM |
| `ulaw_8000` | ITU-T G.711 μ-law | 8 kHz | SIP / VoiceLink telephony (pure Rust, no FFmpeg) |

Response headers include `x-swarai-cache` (`HIT` | `COALESCED` | `MISS`), `x-swarai-latency-ms`, `x-swarai-detected-language`, `x-character-cost`, and `request-id`.

### WebSocket Streaming

- `WS /v1/text-to-speech/{voice_id}/stream-input?output_format=pcm_24000`
  ElevenLabs-compatible bidirectional text-in / base64-audio-out socket. Send `{ "text": "Hello! ", "try_trigger_generation": true }` (or `"flush": true`) and finish with `{ "text": "" }` to receive `{ "audio": null, "isFinal": true }`.
- `WS /v1/realtime`
  SwarAI realtime session socket supporting `ping` and `tts` events.

## Speech to Text

### SwarAI Native Endpoint

`POST /v1/audio/transcriptions` — raw PCM WAV body (`Content-Type: audio/wav` or `audio/x-wav`), optional `X-SwarAI-Language: auto|hindi_in|english_in|hinglish_in` and `X-SwarAI-Prompt` (max 500 chars).

### ElevenLabs Scribe-Compatible Endpoint

`POST /v1/speech-to-text` — accepts **either** raw `audio/wav` **or** `multipart/form-data` (`file`, optional `language_code`, `prompt`). Returns the normalized `Transcription` JSON plus `language_code`.

Accepted audio is uncompressed 16-bit PCM WAV, mono or stereo, 8–48 kHz, max 25 MiB / 10 minutes.

### Error Envelope

```json
{ "error": "stt_not_configured", "message": "..." }
```

| HTTP status | Error | Meaning |
|---|---|---|
| 400 | `invalid_audio`, `invalid_language`, `invalid_voice`, `invalid_text`, `invalid_output_format`, `prompt_too_long`, `invalid_voice_request`, `invalid_dictionary` | Validation error |
| 401 | `unauthorized` | Missing or invalid API key (when `SWARAI_API_KEYS` is set) |
| 404 | `voice_not_found`, `dictionary_not_found` | Resource not found |
| 413 | `payload_too_large` / framework limit | Exceeded size limit |
| 415 | `unsupported_audio_type` | Unsupported media type |
| 429 | `tts_busy`, `stt_busy` | Local worker pool saturated |
| 503 | `tts_not_configured`, `stt_not_configured` | Backend adapter not configured |
| 502 | `tts_failed`, `stt_failed` | Local inference backend error |

## Performance & Configuration Environment Variables

| Variable | Default | Purpose |
|---|---|---|
| `SWARAI_BIND` | `127.0.0.1:8787` | HTTP/WebSocket bind address |
| `SWARAI_API_KEYS` | unset (auth off) | Comma-separated API keys |
| `SWARAI_DATA_DIR` | unset (in-memory) | Directory for atomic JSON persistence of custom voices, settings, and dictionaries |
| `SWARAI_TTS_CONCURRENCY` | `1` (1–4) | Persistent Mithi worker pool size |
| `SWARAI_TTS_THREADS` | `2` (1–4) | CPU threads per Mithi worker |
| `SWARAI_TTS_TIMEOUT_SECS` | `120` (5–600) | Startup/request timeout per TTS job |
| `SWARAI_TTS_QUEUE_WAIT_MS` | `0` (0–60000) | Optional queue wait before returning `429 tts_busy` |
| `SWARAI_TTS_TMP_DIR` | `/dev/shm` on Linux, else OS temp | Scratch directory for worker WAV handoff (RAM-backed on Linux) |
| `SWARAI_TTS_CACHE_MB` | `64` (0–1024) | Bounded LRU + TTL audio cache byte budget (`0` disables) |
| `SWARAI_TTS_CACHE_TTL_SECS` | `3600` (10–86400) | Cache entry TTL |
| `SWARAI_STT_CONCURRENCY` | `1` (1–4) | Concurrent STT requests |
| `SWARAI_CLONE_DIR` | unset (uses `dsp_profile`) | Directory containing `clone_engine.py` for zero-shot neural voice cloning |
| `SWARAI_CLONE_PYTHON` | `SWARAI_PYTHON` or `python3` | Python interpreter for `clone_worker.py` |
| `SWARAI_CLONE_SCRIPT` | `/opt/swarai/runtime/clone_worker.py` | Path to persistent clone worker script |
| `SWARAI_CLONE_MANIFEST` | unset | Optional SHA-256 manifest for clone model directory |
| `SWARAI_CLONE_THREADS` | `2` (1–8) | CPU threads passed to `CloneEngine` |
| `SWARAI_CLONE_TIMEOUT_SECS` | `180` (5–600) | Startup/request deadline for clone worker |
| `SWARAI_CLONE_DEVICE` | `cpu` | Device string passed to `CloneEngine` (`cpu`, `cuda`, etc.) |
| `SWARAI_WHISPER_SERVER_BIN` / `SWARAI_WHISPER_MODEL` | unset | Supervised loopback `whisper-server` executable and weights |
| `SWARAI_WHISPER_STARTUP_TIMEOUT_SECS` / `SWARAI_WHISPER_REQUEST_TIMEOUT_SECS` | `120` / `120` | Whisper startup and request deadlines |
