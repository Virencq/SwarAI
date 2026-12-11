"""Offline scripted-call segmentation diagnostic for the pinned Flash pilot."""

import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import time

from tts_mithi_flash_probe import checked_module

# Synthetic pairs: the action phrases differ only by मत.
SCRIPTS = {
    "packing": ("पहले packing list देख लीजिए", "spare kit अभी", "भेजिए"),
    "pickup": ("पहले return label जाँच लीजिए", "pickup अभी", "बुक कीजिए"),
}
PAUSE_MS = 180
SEED = 101
VOICE = "ahana"
SAMPLE_RATE = 24000


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--assets", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.out.exists():
        parser.error("Output directory must not exist.")
    ffmpeg = shutil.which("ffmpeg")
    if not ffmpeg:
        parser.error("FFmpeg is required.")

    import numpy as np
    import soundfile as sf
    import torch

    fixtures = Path(__file__).resolve().parent.parent / "tests" / "fixtures"
    lock = json.loads((fixtures / "tts_mithi_flash_assets.json").read_bytes())
    torch.set_num_threads(2)
    torch.set_num_interop_threads(1)
    mod = checked_module(args.assets.resolve(), lock)
    model = mod.Mithi(str(args.assets.resolve()), device="cpu")
    if mod.SR != SAMPLE_RATE:
        raise ValueError("Unexpected sample rate.")
    args.out.mkdir(parents=True)
    report = {"revision": lock["revision"], "voice": VOICE, "language": "hi", "seed": SEED,
              "threads": 2, "torch": torch.__version__, "sample_rate": SAMPLE_RATE,
              "pause_ms": PAUSE_MS, "cases": []}
    silence = np.zeros(SAMPLE_RATE * PAUSE_MS // 1000, dtype=np.float32)

    def sentence(text):
        clip = np.asarray(model.synth_sentence(text, "hi", VOICE, seed=SEED)).reshape(-1)
        if clip.size < SAMPLE_RATE // 2 or not np.isfinite(clip).all() or np.max(np.abs(clip)) <= 0.001:
            raise ValueError(f"Unexpected audio for {text!r}")
        return np.clip(clip, -1.0, 1.0)

    for context, (first, prefix, verb) in SCRIPTS.items():
        for neg in (True, False):
            second = f"{prefix} {'मत ' if neg else ''}{verb}"
            joined = f"{first}, {second}।"
            for mode in ("joined", "split"):
                t = time.monotonic()
                audio = sentence(joined) if mode == "joined" else np.concatenate(
                    (sentence(f"{first}।"), silence, sentence(f"{second}।"))
                )
                elapsed = time.monotonic() - t
                ident = f"{context}-{'negative' if neg else 'positive'}-{mode}"
                full = args.out / f"{ident}.wav"
                phone = args.out / f"{ident}-g711.wav"
                sf.write(full, audio, SAMPLE_RATE, subtype="PCM_16")
                subprocess.run([
                    ffmpeg, "-nostdin", "-v", "error", "-i", str(full), "-ac", "1", "-ar", "8000",
                    "-af", "highpass=f=300,lowpass=f=3400", "-c:a", "pcm_mulaw", str(phone),
                ], check=True)
                report["cases"].append({
                    "id": ident, "context": context, "negative": neg, "mode": mode,
                    "clauses": [first, second], "actual_text": [joined] if mode == "joined" else [f"{first}।", f"{second}।"],
                    "generation_s": round(elapsed, 3), "duration_s": round(len(audio)/SAMPLE_RATE, 3),
                    "files": {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in (full, phone)},
                })
    (args.out / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2)+"\n", encoding="utf-8")


if __name__ == "__main__":
    main()

