"""Generate a private, two-clip Ahana listening comparison on local Flash."""

import argparse
import base64
import hashlib
import json
from pathlib import Path
import secrets
import shutil
import subprocess
from tempfile import TemporaryDirectory

from pack_flash_listening import phone_audio
from smoke_flash_preview import validated_preview_wav


SCRIPTS = (
    ("latin", "Battery backup check से पहले dispatch मत करिए।"),
    ("devanagari", "Battery backup check से पहले डिस्पैच मत करिए।"),
)


def pack(port, out):
    if out.exists():
        raise ValueError("Choose a new output directory")
    pairs = list(SCRIPTS)
    secrets.SystemRandom().shuffle(pairs)
    labels, key = [], []
    with TemporaryDirectory(prefix="swarai-dispatch-") as tmp:
        for label, (variant, script) in zip("AB", pairs, strict=True):
            wav, duration, _ = validated_preview_wav(
                f"http://127.0.0.1:{port}", "/v1/audio/speech/flash-preview",
                {"text": script, "voice": "f1_female_natural", "language": "hinglish_in"}, f"Clip {label}",
            )
            source = Path(tmp) / f"{label}.wav"
            source.write_bytes(wav)
            phone = phone_audio(source)
            audio = base64.b64encode(phone).decode("ascii")
            labels.append(f'<section><h2>Clip {label}</h2><audio controls preload="metadata" '
                          f'aria-label="Clip {label}" src="data:audio/wav;base64,{audio}"></audio></section>')
            key.append({"clip": label, "variant": variant, "script": script, "duration_s": duration,
                        "full_wav_sha256": hashlib.sha256(wav).hexdigest(),
                        "phone_wav_sha256": hashlib.sha256(phone).hexdigest()})

    if len({row["phone_wav_sha256"] for row in key}) != 2:
        raise ValueError("Both inputs returned the same phone audio; do not present them as two different takes")
    page = """<!doctype html>
<html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Two voice clips</title>
<style>body{margin:24px auto;padding:0 16px;max-width:40rem;font:18px system-ui}audio{width:100%}</style>
<main><h1>Two voice clips</h1>
<p>Listen once to each phone-quality clip. Write the instruction you heard for each one.
If something is unclear, write that instead of guessing.</p>
""" + "\n".join(labels) + """
<p>Which clip was easier to understand, A, B, or about the same?</p>
</main></html>
"""
    out.mkdir(parents=True, exist_ok=False)
    (out / "listen.html").write_text(page, encoding="utf-8")
    (out / "key.json").write_text(json.dumps({
        "voice": "Ahana", "scope": "manual listening only",
        "meaning": "Do not dispatch before checking the battery backup.", "clips": key,
    }, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8787, help="Running Flash preview port on 127.0.0.1")
    parser.add_argument("--out", type=Path, required=True, help="New local output directory")
    args = parser.parse_args()
    if not 1 <= args.port <= 65535:
        parser.error("--port must be between 1 and 65535")
    if not shutil.which("ffmpeg"):
        parser.error("Install FFmpeg to make the phone-quality copies")
    try:
        pack(args.port, args.out)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        parser.exit(1, f"Listening pair failed: {error}\n")
    print(f"Open {args.out / 'listen.html'} locally. Keep the answer key separate.")


if __name__ == "__main__":
    main()
