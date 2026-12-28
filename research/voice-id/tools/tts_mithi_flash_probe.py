"""Repeat the offline Mithi Flash diagnostics, not a runtime adapter."""

import argparse
import hashlib
import importlib.util
import json
import shutil
import subprocess
import sys
import time
from pathlib import Path


def checked_module(root, manifest):
    for filename, size, digest in manifest["files"]:
        rel = Path(filename)
        if rel.is_absolute() or ".." in rel.parts:
            raise ValueError(f"Invalid manifest entry: {filename}")
        path = root / rel
        if path.stat().st_size != size:
            raise ValueError(f"Incorrect asset size: {filename}")
        with path.open("rb") as f:
            if hashlib.file_digest(f, "sha256").hexdigest() != digest:
                raise ValueError(f"Incorrect asset digest: {filename}")
    spec = importlib.util.spec_from_file_location("pinned_mithi_flash", root / "run.py")
    if not spec or not spec.loader:
        raise RuntimeError("Verified Mithi module could not be loaded.")
    mod = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = mod
    spec.loader.exec_module(mod)
    return mod


ROSTER_CASES = {
    "en": "Your quotation is ready. The battery backup is included.",
    "hi": "नमस्ते, आपका ऑर्डर कल भेजा जाएगा।",
}
ROSTER_VOICES = ("ahana", "vaidehi", "anirban", "nakul")


def probe_cases(fixtures, cases, roster, holdout=False):
    if holdout:
        spec = json.loads((fixtures / "tts_phone_meaning_holdout.json").read_bytes())
        for pair in spec["pairs"]:
            for script in ("mixed", "roman"):
                for side in ("a", "b"):
                    for voice in ROSTER_VOICES:
                        variant = f"{script}-{side}"
                        yield (
                            pair["id"], variant, "hi", voice, pair[script][side],
                            f"{pair['id']}-{variant}-{voice}",
                        )
        return
    if roster:
        for lang, text in ROSTER_CASES.items():
            for voice in ROSTER_VOICES:
                yield lang, "default", lang, voice, text, f"{lang}-{voice}"
        return
    for case, rel in cases.items():
        fixture = json.loads((fixtures / rel).read_bytes())
        for variant in ("mixed", "spoken"):
            yield fixture["id"], variant, "hi", "ahana", fixture["variants"][variant], f"{case}-{variant}"


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--assets", type=Path, required=True, help="Pinned Mithi Flash directory")
    p.add_argument("--out", type=Path, required=True, help="New diagnostic output directory")
    group = p.add_mutually_exclusive_group()
    group.add_argument("--roster", action="store_true", help="Try two published voices per gender on the same English and Hindi lines.")
    group.add_argument("--phone-holdout", action="store_true", help="Try all four candidate voices on the fixed 16-line mixed-script and Roman holdout.")
    args = p.parse_args()
    ffmpeg = shutil.which("ffmpeg")
    if not ffmpeg:
        p.error("FFmpeg is required for the paired G.711 output.")
    import numpy as np
    import torch

    assets = args.assets.resolve()
    out = args.out.resolve()
    if out.exists():
        p.error("Output directory must not already exist.")
    fixtures = Path(__file__).resolve().parent.parent / "tests" / "fixtures"
    cases = {"quotation": "tts_one_line_quality_gate.json", "dispatch": "tts_dispatch_holdout.json"}
    manifest = json.loads((fixtures / "tts_mithi_flash_assets.json").read_bytes())
    torch.set_num_threads(2)
    torch.set_num_interop_threads(1)
    mod = checked_module(assets, manifest)
    started = time.monotonic()
    model = mod.Mithi(str(assets), device="cpu")
    report = {
        "revision": manifest["revision"], "seed": 101, "threads": 2,
        "probe": ("phone_holdout" if args.phone_holdout else "roster" if args.roster else "hinglish"),
        "qualification": "diagnostic_only",
        "torch": torch.__version__, "device": "cpu",
        "load_seconds": round(time.monotonic() - started, 3),
        "published_preset_count": len(model.voices), "results": [],
    }
    if not args.roster and not args.phone_holdout:
        report["voice"] = "ahana"
    out.mkdir(parents=True, exist_ok=False)
    for case_id, variant, language, voice, message, stem in probe_cases(fixtures, cases, args.roster, args.phone_holdout):
        started = time.monotonic()
        audio = model.synthesize(message, lang=language, voice=voice, seed=101)
        elapsed = time.monotonic() - started
        if mod.SR != 24000 or len(audio) <= mod.SR or not np.isfinite(audio).all() or abs(audio).max() <= 0.001:
            raise ValueError(f"Suspicious audio for {case_id}/{variant}/{voice}")
        full = out / f"{stem}.wav"
        phone = out / f"{stem}-g711.wav"
        model.save(audio, str(full))
        subprocess.run([
            ffmpeg, "-nostdin", "-v", "error", "-i", str(full), "-ac", "1", "-ar", "8000",
            "-af", "highpass=f=300,lowpass=f=3400", "-c:a", "pcm_mulaw", str(phone),
        ], check=True)
        report["results"].append({
            "fixture": case_id, "variant": variant, "language": language, "voice": voice, "text": message,
            "duration_s": round(len(audio) / mod.SR, 3), "time_s": round(elapsed, 3),
            "full_wav_rtf": round(elapsed * mod.SR / len(audio), 3),
            "files": {f.name: hashlib.sha256(f.read_bytes()).hexdigest() for f in (full, phone)},
        })
    (out / "report.json").write_text(
        json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )


if __name__ == "__main__":
    main()
