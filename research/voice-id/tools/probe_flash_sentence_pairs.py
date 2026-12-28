"""Compare complete-paragraph Flash renders with exact-text sentence requests."""
import argparse
import hashlib
import io
import json
from pathlib import Path
import re
import subprocess
import time
import wave

from probe_flash_paragraphs import CASES
from smoke_flash_preview import LINES, VOICES, request, wav_seconds

PAIRS = (
    ("hindi_in", VOICES[0], ("full", "split")),
    ("hinglish_in", VOICES[1], ("split", "full")),
    ("english_in", VOICES[2], ("full", "split")),
    ("hinglish_in", VOICES[3], ("split", "full")),
)
# Match whitespace following the sentence endings used by these exact fixtures.
# Not a general-purpose tokenizer or a change to Flash's own frontend.
BOUNDARY = re.compile(r"(?<=[.!?।]) ")
RATE = 24000
GAP_FRAMES = 3600


def join_wavs(wavs):
    output = io.BytesIO()
    with wave.open(output, "wb") as dst:
        dst.setparams((1, 2, RATE, 0, "NONE", "not compressed"))
        for i, data in enumerate(wavs):
            if i:
                dst.writeframesraw(bytes(GAP_FRAMES * 2))
            with wave.open(io.BytesIO(data), "rb") as src:
                dst.writeframesraw(src.readframes(src.getnframes()))
    return output.getvalue()


def fetch(base, language, voice, text):
    started = time.monotonic()
    status, mime, wav = request(base, "/v1/audio/speech/flash-preview", {
        "language": language, "voice": voice, "text": text,
    })
    elapsed = time.monotonic() - started
    if (status, mime) != (200, "audio/wav"):
        raise RuntimeError((language, voice, status))
    duration = wav_seconds(wav)
    return wav, {"request_s": round(elapsed, 3), "duration_s": round(duration, 3),
                 "wav_sha256": hashlib.sha256(wav).hexdigest()}


def render(out, port):
    out.mkdir(parents=True, exist_ok=False)
    base = f"http://127.0.0.1:{port}"
    status, _, raw = request(base, "/health")
    health = json.loads(raw)
    if status != 200 or health.get("tts_flash_preview_configured") is not True or health.get("tts_product_ready") is not False:
        raise RuntimeError("Expected local Flash preview, not production TTS")
    for language, line in LINES.items():
        fetch(base, language, VOICES[0], line)

    rows = []
    for lang, voice, order in PAIRS:
        text, closing_cue = CASES[lang]
        pieces = BOUNDARY.split(text)
        if len(pieces) < 2 or " ".join(pieces) != text:
            raise ValueError("Sentence requests must preserve the exact original text")
        for kind in order:
            started = time.monotonic()
            results = [fetch(base, lang, voice, s) for s in (pieces if kind == "split" else [text])]
            full = join_wavs([w for w, _ in results]) if kind == "split" else results[0][0]
            elapsed = time.monotonic() - started
            name = f"{lang}-{voice}-{kind}"
            wav_file, phone = out / f"{name}.wav", out / f"{name}-phone.wav"
            wav_file.write_bytes(full)
            subprocess.run(["ffmpeg", "-v", "error", "-nostdin", "-i", str(wav_file), "-ac", "1",
                            "-ar", "8000", "-c:a", "pcm_mulaw", "-f", "wav", str(phone)], check=True)
            rows.append(dict(language=lang, voice=voice, kind=kind, order=order, name=name,
                             first_wav_s=results[0][1]["request_s"], request_s=round(elapsed, 3),
                             duration_s=round(wav_seconds(full), 3), inputs=pieces if kind == "split" else [text],
                             requests=[record for _,record in results], closing_cue=closing_cue,
                             wav_sha256=hashlib.sha256(full).hexdigest(),
                             phone_sha256=hashlib.sha256(phone.read_bytes()).hexdigest()))
            print(name, f"{elapsed:.2f}s total, {rows[-1]['first_wav_s']:.2f}s first WAV", flush=True)
    (out / "render.json").write_text(json.dumps({"clips": rows}, ensure_ascii=False, indent=2) + "\n",
                                     encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--port", default=8787, type=int)
    args = parser.parse_args()
    render(args.out, args.port)
