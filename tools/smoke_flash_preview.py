"""Smoke-test real local Flash synthesis. Start the server as in docs/FLASH_LOCAL_PREVIEW.md."""

import argparse
import hashlib
import io
import json
from pathlib import Path
import time
from urllib.error import HTTPError
from urllib.request import Request, urlopen
import wave

VOICES = (
    "f1_female_natural", "f2_female_professional",
    "m1_male_natural", "m2_male_professional",
)
LINES = {
    "hindi_in": "नमस्ते, आपका ऑर्डर कल भेजा जाएगा।",
    "english_in": "Your quotation is ready. The battery backup is included.",
    "hinglish_in": "Please dispatch से पहले battery backup check कर लीजिए।",
}


def request(base, path, payload=None):
    data = json.dumps(payload).encode() if payload is not None else None
    headers = {"Content-Type": "application/json"} if data is not None else {}
    try:
        with urlopen(Request(base + path, data, headers), timeout=250) as response:
            return response.status, response.headers.get_content_type(), response.read()
    except HTTPError as error:
        with error:
            return error.code, error.headers.get_content_type(), error.read()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8787, help="Local server port")
    parser.add_argument("--out", type=Path, required=True, help="New output directory")
    args = parser.parse_args()
    base = f"http://127.0.0.1:{args.port}"
    product = "/v1/audio/speech"
    preview = f"{product}/flash-preview"
    status, _, data = request(base, "/health")
    assert status == 200
    health = json.loads(data)
    assert health["tts_flash_preview_configured"] is True
    assert health["tts_product_ready"] is False
    assert health["tts_configured"] is False
    payload = {"voice": VOICES[0], "language": "hindi_in", "text": LINES["hindi_in"]}
    assert request(base, product, payload)[0] == 503
    for override, expected in [
        ({"language": "auto"}, 400),
        ({"language": "hinglish_in", "text": "Please dispatch se pehle check kar lijiye."}, 400),
        ({"text": "न" * 301}, 400),
        ({"style": {"pace_percent": 108}}, 501),
    ]:
        assert request(base, preview, {**payload, **override})[0] == expected, override

    args.out.mkdir(parents=True, exist_ok=False)
    samples = []
    for language, text in LINES.items():
        digests = set()
        for voice in VOICES:
            started = time.monotonic()
            status, content_type, wav = request(base, preview, {"text": text, "voice": voice, "language": language})
            elapsed = time.monotonic() - started
            assert status == 200 and content_type == "audio/wav", (status, wav[:1000])
            with wave.open(io.BytesIO(wav)) as sound:
                assert (sound.getnchannels(), sound.getsampwidth(), sound.getframerate()) == (1, 2, 24000)
                seconds = sound.getnframes() / sound.getframerate()
                assert seconds > 0 and any(sound.readframes(sound.getnframes()))
            digest = hashlib.sha256(wav).hexdigest()
            digests.add(digest)
            name = f"{language}-{voice}.wav"
            (args.out / name).write_bytes(wav)
            record = {"file": name, "sha256": digest, "duration_s": round(seconds, 3),
                      "request_s": round(elapsed, 3), "rtf": round(elapsed / seconds, 3)}
            samples.append(record)
            print(record, flush=True)
        # Different waveforms do not prove perceptually distinct voices.
        assert len(digests) == len(VOICES), language
    (args.out / "report.json").write_text(json.dumps(samples, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
