"""Offline single-line Supertonic pronunciation check, not a runtime adapter."""

import argparse
import hashlib
import json
import shutil
import subprocess
import time
import wave
from pathlib import Path

import numpy as np

from tts_local_ab import supertonic, verify_assets


RENDERINGS = (("roman", "na"), ("mixed", "na"), ("mixed", "hi"), ("spoken", "hi"))


def render(workdir, fixture, manifest, out, telephone):
    verify_assets(workdir, "super", manifest)
    if not isinstance(fixture.get("id"), str) or not fixture["id"].strip():
        raise ValueError("Fixture must provide a nonempty id.")
    variants = fixture.get("variants", {})
    if not isinstance(variants, dict) or not all(
        isinstance(variants.get(k), str) and variants[k].strip()
        for k in ("roman", "mixed", "spoken")
    ):
        raise ValueError("Fixture must provide three nonempty pronunciation variants.")
    ffmpeg = shutil.which("ffmpeg") if telephone else None
    if telephone and not ffmpeg:
        raise RuntimeError("FFmpeg is required for --telephone.")
    out.mkdir(parents=True, exist_ok=False)
    speak = supertonic(workdir / "super", workdir / "super_helper.py", 5)
    runs = []
    for variant, mode in RENDERINGS:
        started = time.perf_counter()
        rate, samples, _ = speak({"text": variants[variant]}, "F1", mode)
        elapsed = time.perf_counter() - started
        if (
            samples.size < rate * 0.1
            or not np.isfinite(samples).all()
            or np.max(np.abs(samples)) < 0.001
        ):
            raise ValueError(f"Invalid or silent output for {variant}/{mode}")
        wav = out / f"{variant}-{mode}.wav"
        with wave.open(str(wav), "wb") as writer:
            writer.setparams((1, 2, rate, 0, "NONE", "not compressed"))
            writer.writeframes((np.clip(samples, -1, 1) * 32767).astype("<i2").tobytes())
        item = {
            "variant": variant, "mode": mode, "text": variants[variant],
            "wav": wav.name, "sha256": hashlib.sha256(wav.read_bytes()).hexdigest(),
            "audio_seconds": round(samples.size / rate, 3),
            "synthesis_seconds": round(elapsed, 3),
        }
        if ffmpeg:
            narrow = out / f"{variant}-{mode}-g711.wav"
            subprocess.run([
                ffmpeg, "-nostdin", "-v", "error", "-i", str(wav), "-ac", "1",
                "-ar", "8000", "-af", "highpass=f=300,lowpass=f=3400",
                "-c:a", "pcm_mulaw", str(narrow),
            ], check=True)
            item["telephone_wav"] = narrow.name
            item["telephone_sha256"] = hashlib.sha256(narrow.read_bytes()).hexdigest()
        runs.append(item)
    report = {
        "status": "pilot_only", "fixture_id": fixture["id"], "voice": "F1", "steps": 5,
        "supertonic_revision": manifest["models"]["super"]["revision"],
        "device": "CPUExecutionProvider", "runs": runs,
    }
    (out / "report.json").write_text(
        json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--workdir", type=Path, required=True)
    parser.add_argument("--fixture", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--telephone", action="store_true")
    args = parser.parse_args()
    root = Path(__file__).resolve().parent.parent
    fixture = json.loads(args.fixture.read_bytes())
    manifest = json.loads((root / "tests/fixtures/tts_local_ab_assets.json").read_bytes())
    render(args.workdir.resolve(), fixture, manifest, args.out.resolve(), args.telephone)


if __name__ == "__main__":
    main()

