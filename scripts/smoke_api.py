#!/usr/bin/env python3
"""Dependency-free contract smoke checks for a running SwarAI API.

Usage:
  python3 scripts/smoke_api.py [http://127.0.0.1:8787]

This deliberately does not synthesize speech or run model inference. It checks
health and deterministic request-validation/configuration responses only.
"""
from __future__ import annotations

import json
import sys
import urllib.error
import urllib.request
import wave
import io

BASE = (sys.argv[1] if len(sys.argv) > 1 else "http://127.0.0.1:8787").rstrip("/")


def request(path: str, method: str = "GET", data: bytes | None = None,
            content_type: str | None = None) -> tuple[int, dict | bytes]:
    headers = {}
    if content_type:
        headers["Content-Type"] = content_type
    req = urllib.request.Request(BASE + path, data=data, headers=headers, method=method)
    try:
        response = urllib.request.urlopen(req, timeout=10)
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
        audio.writeframes(b"\x00\x00" * 1600)
    return buffer.getvalue()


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

    # TTS input validation is independent of model availability.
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

    if health["tts_configured"] is False:
        status, result = request(
            "/v1/audio/speech", "POST",
            json.dumps({"text": "test", "language": "hi", "voice": "charvi"}).encode(),
            "application/json",
        )
        require_status("unconfigured TTS response", status, 503)
        if not isinstance(result, dict) or result.get("error") != "tts_not_configured":
            raise AssertionError("unexpected unconfigured-TTS error envelope")

    if health["stt_configured"] is False:
        status, result = request(
            "/v1/audio/transcriptions", "POST", pcm_wav(), "audio/wav"
        )
        require_status("unconfigured STT response", status, 503)
        if not isinstance(result, dict) or result.get("error") != "stt_not_configured":
            raise AssertionError("unexpected unconfigured-STT error envelope")

    print("Smoke checks completed. No model inference or quality evaluation was performed.")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (AssertionError, OSError, TimeoutError) as error:
        print(f"FAIL: {error}", file=sys.stderr)
        raise SystemExit(1)
