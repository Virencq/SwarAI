"""Capture twelve development-only Flash paragraph WAVs and phone-band copies.

Start the pinned local Flash preview first. FFmpeg is required ONLY for the
phone-band diagnostic copies, not for synthesis or the normal Studio UI.
"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import time

from smoke_flash_preview import VOICES, request, wav_seconds

CASES = {
    "hindi_in": (
        "नमस्ते, आपकी मशीन की जाँच पूरी हो गई है। हमने बिजली का तार बदल दिया है और नया बिल भी तैयार कर दिया है। कृपया डिब्बे के ऊपर अपना नाम और पता साफ अक्षरों में लिखिए। गाड़ी आने पर पहले चालक से उसकी पर्ची माँगिए। डिब्बे की सील खुली हो तो सामान मत लीजिए।",
        "सील खुली हो तो सामान मत लीजिए",
    ),
    "english_in": (
        "Good morning. Your equipment is ready to leave the workshop. We replaced the power cable and checked the spare handle. Please write your name and address on the carton. When the driver arrives, ask for the delivery note before signing. Do not accept the box if the seal is broken.",
        "Do not accept the box if the seal is broken",
    ),
    "hinglish_in": (
        "नमस्ते, आपका equipment workshop में तैयार है। हमने power cable और spare handle check कर लिया है। कृपया अपना नाम और address carton पर साफ लिखिए। Driver आए तो sign करने से पहले delivery note माँगिए। अगर seal टूटी हो तो box accept मत कीजिए।",
        "अगर seal टूटी हो तो box accept मत कीजिए",
    ),
}


def render(out, port):
    out.mkdir(parents=True, exist_ok=False)
    base = f"http://127.0.0.1:{port}"
    status, _, raw = request(base, "/health")
    health = json.loads(raw)
    if status != 200 or health.get("tts_flash_preview_configured") is not True or health.get("tts_product_ready") is not False:
        raise RuntimeError("Expected local Flash preview, not production TTS")
    rows = []
    for language, (text, closing_cue) in CASES.items():
        if not 200 <= len(text) <= 300:
            raise ValueError((language, len(text)))
        for voice in VOICES:
            start = time.monotonic()
            status, mime, wav = request(base, "/v1/audio/speech/flash-preview", {
                "language": language, "voice": voice, "text": text,
            })
            latency = time.monotonic() - start
            if (status, mime) != (200, "audio/wav"):
                raise RuntimeError((language, voice, status))
            duration = wav_seconds(wav)
            name = f"{language}-{voice}"
            file = out / f"{name}.wav"
            file.write_bytes(wav)
            phone = out / f"{name}-phone.wav"
            subprocess.run(["ffmpeg", "-v", "error", "-nostdin", "-i", str(file), "-ac", "1",
                            "-ar", "8000", "-c:a", "pcm_mulaw", "-f", "wav", str(phone)], check=True)
            rows.append(dict(language=language, voice=voice, chars=len(text), name=name,
                             duration_s=round(duration, 3), request_s=round(latency, 3),
                             wav_sha256=hashlib.sha256(wav).hexdigest(),
                             phone_sha256=hashlib.sha256(phone.read_bytes()).hexdigest()))
            print(name, len(text), round(duration, 3), round(latency, 3), flush=True)
    report = {"cases": {k: {"text": a, "closing_cue": b} for k, (a,b) in CASES.items()}, "clips": rows}
    (out / "render.json").write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--port", default=8787, type=int)
    args = parser.parse_args()
    render(args.out, args.port)
