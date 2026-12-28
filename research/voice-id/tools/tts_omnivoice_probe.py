"""Offline CPU quality comparator for the official OmniVoice checkpoint."""

import argparse
import hashlib
import json
import os
import resource
import shutil
import subprocess
import time
from pathlib import Path

MODEL_REVISION = "3fc979d1cd72492cd679c5ac2611e0d7ac047ba1"
RUNTIME_REVISION = "e3c7218c3b4ed7271d712a47f88085bda802bada"
VOICE = "female, young adult, moderate pitch, indian accent"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--assets", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()
    if args.out.exists():
        parser.error("Output directory must not already exist.")
    if not shutil.which("ffmpeg"):
        parser.error("FFmpeg is required for the paired phone-band WAVs.")
    os.environ["HF_HUB_OFFLINE"] = "1"
    os.environ["TRANSFORMERS_OFFLINE"] = "1"
    fixtures = Path(__file__).resolve().parent.parent / "tests" / "fixtures"
    manifest = json.loads((fixtures / "tts_omnivoice_assets.json").read_bytes())
    if manifest["id"] != "k2-fsa/OmniVoice" or manifest["revision"] != MODEL_REVISION:
        raise ValueError("Unexpected model identity or revision.")
    for name, size, digest in manifest["files"]:
        path = args.assets / name
        if Path(name).is_absolute() or ".." in Path(name).parts or path.stat().st_size != size:
            raise ValueError(f"Invalid asset: {name}")
        with path.open("rb") as f:
            if hashlib.file_digest(f, "sha256").hexdigest() != digest:
                raise ValueError(f"Invalid digest: {name}")

    import numpy as np
    import soundfile as sf
    import torch
    import transformers
    from omnivoice import OmniVoice

    torch.set_num_threads(2)
    torch.set_num_interop_threads(1)
    dispatch = json.loads((fixtures / "tts_dispatch_holdout.json").read_bytes())["variants"]
    cases = (
        ("dispatch-roman", "hi", dispatch["roman"]),
        ("dispatch-mixed", "hi", dispatch["mixed"]),
        ("amount-date", "en", "The warranty starts on 21 March. The balance is ₹1,25,000."),
    )
    started = time.monotonic()
    model = OmniVoice.from_pretrained(
        str(args.assets.resolve()), device_map="cpu", dtype=torch.float32,
        local_files_only=True, load_asr=False,
    )
    report = {
        "model_revision": MODEL_REVISION, "runtime_revision": RUNTIME_REVISION,
        "torch": torch.__version__, "transformers": transformers.__version__,
        "load_s": round(time.monotonic() - started, 3), "threads": 2,
        "settings": {"dtype": "float32", "device": "cpu", "voice_instruct": VOICE,
                     "seed": 101, "num_step": 16, "normalize_text": False},
        "rows": [],
    }
    print("Loaded CPU model and codec", flush=True)
    args.out.mkdir(parents=True)
    for label, language, text in cases:
        torch.manual_seed(101)
        started = time.monotonic()
        audio, = model.generate(
            text=text, language=language, instruct=VOICE, num_step=16, normalize_text=False,
        )
        elapsed = time.monotonic() - started
        sr = model.sampling_rate
        if sr != 24000 or len(audio) < sr or not np.isfinite(audio).all() or np.max(np.abs(audio)) <= 0.001:
            raise ValueError(f"Invalid output for {label}")
        full = args.out / f"{label}.wav"
        phone = args.out / f"{label}-g711.wav"
        sf.write(full, audio, sr, subtype="PCM_16")
        subprocess.run([
            "ffmpeg", "-nostdin", "-v", "error", "-i", str(full), "-ac", "1", "-ar", "8000",
            "-af", "highpass=f=300,lowpass=f=3400", "-c:a", "pcm_mulaw", str(phone),
        ], check=True)
        row = {"id": label, "language": language, "text": text,
               "time_s": round(elapsed, 3), "duration_s": round(len(audio) / sr, 3),
               "rtf": round(elapsed * sr / len(audio), 3),
               "files": {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in (full, phone)}}
        report["rows"].append(row)
        print(json.dumps(row, ensure_ascii=False), flush=True)
    report["peak_rss_mib"] = round(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1024, 1)
    (args.out / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()

