#!/usr/bin/env python3
"""Dependency-free smoke checks for a running SwarAI API.

Usage:
  python3 scripts/smoke_api.py [--base-url URL]
  python3 scripts/smoke_api.py --live-tts
  python3 scripts/smoke_api.py --audio sample.wav

Default checks cover health and deterministic validation responses. Live model
inference is opt-in so routine checks never trigger expensive CPU inference.
"""
from __future__ import annotations

import argparse
import io
import json
import sys
import urllib.error
import urllib.request
import wave
from pathlib import Path


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="SwarAI API smoke checks")
    parser.add_argument("--base-url", default="http://127.0.0.1:8787")
    parser.add_argument(
        "--audio", type=Path,
        help="WAV fixture for an actual STT inference request (requires configured STT)",
    )
    parser.add_argument(
        "--live-tts", action="store_true",
        help="Generate short Hindi and English samples with both configured voices",
    )
    return parser.parse_args()


ARGS = parse_args()
BASE = ARGS.base_url.rstrip("/")


def request(path: str, method: str = "GET", data: bytes | None = None,
            content_type: str | None = None) -> tuple[int, dict | bytes]:
    headers = {}
    if content_type:
        headers["Content-Type"] = content_type
    req = urllib.request.Request(BASE + path, data=data, headers=headers, method=method)
    try:
        response = urllib.request.urlopen(req, timeout=180 if path.startswith("/v1/") else 10)
    except urllib.error.HTTPError as error:
        response = error
    with response:
        payload = response.read()
        kind = response.headers.get("Content-Type", "").lower()
        if "application/json" in kind:
            try:
                return response.status, json.loads(payload)
            except json.JSONDecodeError as error:
                raise AssertionError(f"{path}: invalid JSON response") from error
        return response.status, payload


def require_status(label: str, actual: int, expected: int) -> None:
    if actual != expected:
        raise AssertionError(f"{label}: expected HTTP {expected}, received {actual}")
    print(f"PASS {label}: HTTP {actual}")


def pcm_wav() -> bytes:
    buffer = io.BytesIO()
    with wave.open(buffer, "wb") as audio:
        audio.setnchannels(1)
        audio.setsampwidth(2)
        audio.setframerate(16000)
        audio.writeframes(b"\\x00\\x00" * 1600)
    return buffer.getvalue()


def check_live_tts(health: dict) -> None:
    if health.get("tts_configured") is not True:
        raise AssertionError("--live-tts requires health.tts_configured=true")
    samples = (
        ("hi", "charvi", "नमस्ते, आप कैसे हैं?"),
        ("hi", "satvik", "नमस्ते, आज मौसम अच्छा है।"),
        ("en", "charvi", "Hello, how are you today?"),
        ("en", "satvik", "This is an Indian English speech test."),
    )
    for language, voice, text in samples:
        status, payload = request(
            "/v1/audio/speech", "POST",
            json.dumps({"text": text, "language": language, "voice": voice},
                       ensure_ascii=False).encode("utf-8"),
            "application/json",
        )
        require_status(f"live TTS {language}/{voice}", status, 200)
        if not isinstance(payload, bytes) or len(payload) <= 44:
            raise AssertionError(f"live TTS {language}/{voice}: empty or invalid audio body")
        if payload[:4] != b"RIFF" or payload[8:12] != b"WAVE":
            raise AssertionError(f"live TTS {language}/{voice}: response is not a RIFF/WAVE file")
        print(f"PASS live TTS WAV: {len(payload)} bytes")


def check_live_stt(audio_path: Path, health: dict) -> None:
    if health.get("stt_configured") is not True:
        raise AssertionError("--audio requires health.stt_configured=true")
    audio = audio_path.read_bytes()
    if len(audio) > 25 * 1024 * 1024:
        raise AssertionError("STT fixture exceeds the 25 MiB API limit")
    with wave.open(io.BytesIO(audio), "rb") as wav:
        if wav.getcomptype() != "NONE" or wav.getsampwidth() != 2:
            raise AssertionError("STT fixture must be uncompressed 16-bit PCM WAV")
    status, result = request(
        "/v1/audio/transcriptions", "POST", audio, "audio/wav"
    )
    require_status("live STT inference", status, 200)
    if not isinstance(result, dict) or not isinstance(result.get("text"), str):
        raise AssertionError("STT response must contain a text string")
    if not isinstance(result.get("segments"), list):
        raise AssertionError("STT response must contain a segments array")
    print(f"PASS live STT response: {len(result['text'])} transcript characters, "
          f"{len(result['segments'])} segments")
    if result.get("language"):
        print(f"STT reported language: {result['language']}")


def main() -> int:
    status, health = request("/health")
    require_status("health endpoint", status, 200)
    if not isinstance(health, dict):
        raise AssertionError("health endpoint did not return a JSON object")
    for key in ("status", "version", "tts_configured", "stt_configured"):
        if key not in health:
            raise AssertionError(f"health response is missing {key!r}")
    if health["status"] != "ok":
        raise AssertionError(f"unexpected health status: {health['status']!r}")
    print("PASS health response schema")

    status, result = request(
        "/v1/audio/transcriptions", "POST", b"not-wav", "application/octet-stream"
    )
    require_status("reject non-WAV content type", status, 415)
    if not isinstance(result, dict) or result.get("error") != "unsupported_audio_type":
        raise AssertionError("unexpected non-WAV error envelope")

    status, result = request(
        "/v1/audio/transcriptions", "POST", b"not-a-valid-wave-file", "audio/wav"
    )
    require_status("reject malformed WAV", status, 400)
    if not isinstance(result, dict) or result.get("error") != "invalid_audio":
        raise AssertionError("unexpected malformed-WAV error envelope")

    for label, body, expected_error in (
        ("reject empty TTS text", {"text": "   ", "language": "hi", "voice": "charvi"}, "invalid_text"),
        ("reject unsupported TTS language", {"text": "hello", "language": "fr", "voice": "charvi"}, "invalid_language"),
        ("reject unsupported TTS voice", {"text": "hello", "language": "en", "voice": "unknown"}, "invalid_voice"),
    ):
        status, result = request(
            "/v1/audio/speech", "POST", json.dumps(body).encode(), "application/json"
        )
        require_status(label, status, 400)
        if not isinstance(result, dict) or result.get("error") != expected_error:
            raise AssertionError(f"{label}: unexpected error envelope")

    if health["tts_configured"] is False and not ARGS.live_tts:
        status, result = request(
            "/v1/audio/speech", "POST",
            json.dumps({"text": "test", "language": "hi", "voice": "charvi"}).encode(),
            "application/json",
        )
        require_status("unconfigured TTS response", status, 503)
        if not isinstance(result, dict) or result.get("error") != "tts_not_configured":
            raise AssertionError("unexpected unconfigured-TTS error envelope")

    if health["stt_configured"] is False and ARGS.audio is None:
        status, result = request(
            "/v1/audio/transcriptions", "POST", pcm_wav(), "audio/wav"
        )
        require_status("unconfigured STT response", status, 503)
        if not isinstance(result, dict) or result.get("error") != "stt_not_configured":
            raise AssertionError("unexpected unconfigured-STT error envelope")

    status, _ = request("/favicon.ico")
    require_status("favicon endpoint", status, 204)

    status, models = request("/v1/models")
    require_status("models endpoint", status, 200)
    if not isinstance(models, list) or len(models) < 3:
        raise AssertionError("models endpoint must return at least 3 model entries")

    status, voices = request("/v1/voices")
    require_status("voices endpoint", status, 200)
    if not isinstance(voices, dict) or not isinstance(voices.get("voices"), list):
        raise AssertionError("voices endpoint must return a voices array")

    status, consent_err = request(
        "/v1/voices", "POST",
        json.dumps({"name": "NoConsent", "speaker_name": "Test", "consent_confirmed": False}).encode(),
        "application/json",
    )
    require_status("reject voice clone without consent", status, 400)
    if not isinstance(consent_err, dict) or consent_err.get("error") != "invalid_voice_request":
        raise AssertionError("unexpected missing-consent error envelope")

    status, dicts = request("/v1/pronunciation-dictionaries")
    require_status("pronunciation dictionaries endpoint", status, 200)
    if not isinstance(dicts, dict) or not isinstance(dicts.get("pronunciation_dictionaries"), list):
        raise AssertionError("dictionaries endpoint must return pronunciation_dictionaries array")

    status, usage = request("/v1/usage")
    require_status("usage endpoint", status, 200)
    if not isinstance(usage, dict) or "tts_cache_hit_ratio" not in usage:
        raise AssertionError("usage endpoint missing telemetry fields")

    status, sub = request("/v1/user/subscription")
    require_status("subscription endpoint", status, 200)
    if not isinstance(sub, dict) or sub.get("tier") != "self_hosted":
        raise AssertionError("unexpected subscription payload")

    status, prom = request("/metrics")
    require_status("prometheus metrics endpoint", status, 200)
    if not isinstance(prom, bytes) or b"swarai_tts_requests_total" not in prom:
        raise AssertionError("prometheus metrics output missing expected counter")

    if ARGS.live_tts:
        check_live_tts(health)
    if ARGS.audio is not None:
        check_live_stt(ARGS.audio, health)

    print("Smoke checks completed. Live inference ran only for explicitly requested checks.")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (AssertionError, OSError, TimeoutError, wave.Error) as error:
        print(f"FAIL: {error}", file=sys.stderr)
        raise SystemExit(1)
