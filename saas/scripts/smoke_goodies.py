#!/usr/bin/env python3
"""Opt-in checks for the SaaS audio additions; never print API credentials."""
import argparse
import json
import os
import urllib.error
import urllib.request
import urllib.parse
import uuid


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base-url", default="http://127.0.0.1:8787")
    parser.add_argument("--voice", default="charvi")
    parser.add_argument("--live", action="store_true", help="Actually synthesize sample audio.")
    args = parser.parse_args()
    parsed = urllib.parse.urlparse(args.base_url)
    if parsed.scheme not in ("http", "https") or (parsed.scheme == "http" and parsed.hostname not in ("localhost", "127.0.0.1", "::1")):
        parser.error("Use HTTPS for remote servers.")
    base = args.base_url.rstrip("/")
    key = os.environ.get("SWARAI_SMOKE_API_KEY") or os.environ.get("SWARAI_OPERATOR_API_KEY")
    auth = {"Authorization": "Bearer " + key} if key else {}

    def post(path, body):
        req = urllib.request.Request(base + path, data=json.dumps(body).encode(), method="POST",
                                     headers={**auth, "Content-Type": "application/json"})
        try:
            with urllib.request.urlopen(req, timeout=180) as response:
                return response.status, response.headers, response.read()
        except urllib.error.HTTPError as exc:
            return exc.code, exc.headers, exc.read()

    with urllib.request.urlopen(base + "/health", timeout=10) as response:
        health = json.load(response)
    assert health["status"] == "ok", health["status"]
    assert "tts_cache_budget_bytes" in health, "Wrong API profile or outdated deployment"
    print("PASS SaaS health and cache schema")

    voice_path = urllib.parse.quote(args.voice, safe="")
    path = "/v1/text-to-speech/" + voice_path
    status, _, _ = post(path + "?output_format=mp3_44100_128", {"text": "hello"})
    assert status == 400, f"Expected 400 for unsupported format, got {status}; check API key and scope"
    print("PASS compatibility format validation")

    if not args.live:
        return
    assert health["tts_configured"], "Configure TTS first"
    assert key, "Set SWARAI_SMOKE_API_KEY to an existing scoped speech API key"
    # Avoid a previous cached entry by using a unique short non-sensitive sample.
    text = "Test phrase " + str(uuid.uuid4().int % 1000000)
    body = {"text": text, "language": "en", "cache": True}
    status, headers, first = post(path, body)
    assert status == 200 and first.startswith(b"RIFF"), f"WAV failed: HTTP {status}"
    if health["tts_cache_budget_bytes"] > 0:
        assert headers.get("x-swarai-cache") == "MISS", "Expected first synthesis cache miss"
        status, headers, second = post(path, body)
        assert status == 200 and second == first and headers.get("x-swarai-cache") == "HIT", "Cache reuse failed"
        print("PASS authenticated repeat synthesis cache hit")
    status, headers, audio = post(path + "?output_format=ulaw_8000", {"text": "Hello", "language": "en"})
    assert status == 200 and headers.get("Content-Type", "").split(";")[0] == "audio/basic" and audio, f"G.711 failed: HTTP {status}"
    print("PASS 8 kHz G.711 compatibility output")


if __name__ == "__main__":
    main()
