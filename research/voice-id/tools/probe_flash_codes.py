"""Render an identifier contrast through the local Flash preview and G.711."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess

from smoke_flash_preview import VOICES, request

FORMATS = {
    "plain": "Demo booking के लिए reference code {letter} {digits} है।",
    "paused": "Demo booking के लिए reference code है: {letter}, {paused}।",
    "clarified": "Demo booking के लिए reference code है: {letter}, जैसे {word}, फिर {paused}।",
}
CODES = {
    "H479": ("एच", "Hotel", "चार सात नौ"),
    "H749": ("एच", "Hotel", "सात चार नौ"),
    "P806": ("पी", "Papa", "आठ शून्य छह"),
    "P860": ("पी", "Papa", "आठ छह शून्य"),
}


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8787)
    parser.add_argument("--out", type=Path, required=True, help="New output directory")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    base = f"http://127.0.0.1:{args.port}"
    results = []
    for code, (letter, word, digits) in CODES.items():
        for variant, template in FORMATS.items():
            text = template.format(letter=letter, word=word, digits=digits, paused=", ".join(digits.split()))
            for voice in VOICES:
                status, mime, audio = request(base, "/v1/audio/speech/flash-preview", {
                    "text": text, "voice": voice, "language": "hinglish_in",
                })
                if status != 200 or mime != "audio/wav":
                    raise RuntimeError(f"Preview failed: {status}, {audio[:500]!r}")
                name = f"{code}-{variant}-{voice}"
                full = args.out / f"{name}.wav"
                phone = args.out / f"{name}-g711.wav"
                full.write_bytes(audio)
                subprocess.run([
                    "ffmpeg", "-nostdin", "-v", "error", "-i", str(full), "-ac", "1", "-ar", "8000",
                    "-af", "highpass=f=300,lowpass=f=3400", "-c:a", "pcm_mulaw", str(phone),
                ], check=True)
                results.append({
                    "code": code, "variant": variant, "voice": voice, "text": text,
                    "full_wav": full.name, "phone_wav": phone.name,
                    "full_sha256": sha256(full), "phone_sha256": sha256(phone),
                })
                print(name, flush=True)
    (args.out / "render.json").write_text(json.dumps(results, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
