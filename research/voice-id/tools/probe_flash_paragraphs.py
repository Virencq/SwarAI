"""Capture twelve development-only Flash paragraph WAVs and phone-band copies.

Start the pinned local Flash preview first. FFmpeg is required ONLY for the
phone-band diagnostic copies, not for synthesis or the normal Studio UI.
"""
import argparse
import hashlib
import io
import json
from pathlib import Path
import platform
import re
import subprocess
import time
import wave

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


def compare_sentences(out, port, language=None):
    """Compare complete WAV retrieval; never split user text or change Studio."""
    base = f"http://127.0.0.1:{port}"
    status, _, raw = request(base, "/health")
    health = json.loads(raw)
    if status != 200 or health.get("tts_flash_preview_configured") is not True or health.get("tts_product_ready") is not False:
        raise RuntimeError("Expected local Flash preview, not production TTS")
    out.mkdir(parents=True, exist_ok=False)
    voice = "f1_female_natural"

    def fetch(text, locale):
        start = time.monotonic()
        status, mime, data = request(base, "/v1/audio/speech/flash-preview", {
            "language": locale, "voice": voice, "text": text,
        })
        elapsed = time.monotonic() - start
        if (status, mime) != (200, "audio/wav") or wav_seconds(data) <= 0:
            raise RuntimeError(f"Preview did not return a playable {locale} WAV: HTTP {status}")
        return data, round(elapsed, 3)

    def joined_wave(parts):
        target = io.BytesIO()
        with wave.open(target, "wb") as output:
            output.setparams((1, 2, 24000, 0, "NONE", "not compressed"))
            for i, data in enumerate(parts):
                with wave.open(io.BytesIO(data), "rb") as source:
                    if (source.getnchannels(), source.getsampwidth(), source.getframerate(), source.getcomptype()) != (1, 2, 24000, "NONE"):
                        raise RuntimeError("Expected uncompressed 24 kHz mono 16-bit preview audio")
                    if i:
                        output.writeframes(bytes(9600))  # 200 ms at 24 kHz, 16-bit mono.
                    output.writeframes(source.readframes(source.getnframes()))
        return target.getvalue()

    fetch("The delivery note is ready.", "english_in")
    pairs, clips = [], []
    for i, (locale, (text, closing_cue)) in enumerate(CASES.items()):
        if language and locale != language:
            continue
        parts = re.split(r"(?<=[.।]) ", text)
        if len(parts) < 2 or " ".join(parts) != text:
            raise RuntimeError(f"Sentence split would alter the {locale} reference")
        split_first = i % 2 == 1
        if not split_first:
            full, whole_s = fetch(text, locale)
        split = [fetch(part, locale) for part in parts]
        if split_first:
            full, whole_s = fetch(text, locale)
        waves, times = zip(*split)
        for j, data in enumerate(waves, 1):
            (out / f"{locale}-part-{j}.wav").write_bytes(data)
        split_s = round(sum(times), 3)
        pairs.append(dict(language=locale, whole_request_s=whole_s, split_total_request_s=split_s,
                          split_first_sentence_s=times[0], closing_expected=closing_cue,
                          split_parts=parts, split_seconds=times,
                          split_sha256=[hashlib.sha256(w).hexdigest() for w in waves],
                          order="split then whole" if split_first else "whole then split"))
        for variant, data, script in (("whole", full, text), ("joined", joined_wave(waves), text),
                                      ("closing", waves[-1], parts[-1])):
            name = f"{locale}-{variant}"
            wav, phone = out / f"{name}.wav", out / f"{name}-phone.wav"
            wav.write_bytes(data)
            subprocess.run(["ffmpeg", "-v", "error", "-nostdin", "-i", str(wav), "-ac", "1",
                            "-ar", "8000", "-c:a", "pcm_mulaw", str(phone)], check=True)
            clips.append(dict(name=name, language=locale, variant=variant, text=script,
                              duration_s=round(wav_seconds(data), 3),
                              full_sha256=hashlib.sha256(data).hexdigest(),
                              phone_sha256=hashlib.sha256(phone.read_bytes()).hexdigest()))
        print(f"{locale}: whole {whole_s:.3f}s; first sentence {times[0]:.3f}s; all separate requests {split_s:.3f}s")
    report = dict(voice="Ahana", join_silence_ms=200, operating_system=platform.system(),
                  platform_architecture=platform.machine(), pairs=pairs, clips=clips,
                  scope="Each timing is one local complete WAV request; no human listening or streaming result.")
    (out / "render.json").write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")



if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--port", default=8787, type=int)
    parser.add_argument("--compare-sentences", action="store_true", help="compare one Ahana take with separate sentence WAVs")
    parser.add_argument("--language", choices=tuple(CASES), help="limit the optional sentence comparison to one language")
    args = parser.parse_args()
    if args.language and not args.compare_sentences:
        parser.error("--language requires --compare-sentences")
    if args.compare_sentences:
        compare_sentences(args.out, args.port, args.language)
    else:
        render(args.out, args.port)
