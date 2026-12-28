"""Compare one, two and four CPU threads on the pinned Flash worker (Linux)."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import selectors
import statistics
import subprocess
import sys
import time

from smoke_flash_preview import HOLDOUT_CORPUS, VOICES, prompt_for, wav_seconds

ROOT = Path(__file__).resolve().parents[1]
PRESETS = ("ahana", "vaidehi", "anirban", "nakul")
ORDERS = ((1, 2, 4), (4, 1, 2), (2, 4, 1))


def reply(worker, expected, message):
    with selectors.DefaultSelector() as selector:
        selector.register(worker.stdout, selectors.EVENT_READ)
        if not selector.select(90):
            raise RuntimeError(f"{message}: worker timed out")
    try:
        report = json.loads(worker.stdout.readline())
    except ValueError as error:
        raise RuntimeError(f"{message}: worker stopped or returned invalid JSON") from error
    if report != expected:
        raise RuntimeError(f"{message}: worker did not confirm success; check worker.log")


def peak_rss_kib(pid):
    status = (Path("/proc") / str(pid) / "status").read_text(encoding="ascii")
    value = next((line.split()[1] for line in status.splitlines() if line.startswith("VmHWM:")), None)
    if value is None:
        raise RuntimeError("Could not read worker VmHWM on this Linux host")
    return int(value)


def measure(python, assets, folder, threads, trial):
    folder.mkdir()
    command = [str(python), str(ROOT / "runtime/mithi_flash_worker.py"), str(assets), str(threads)]
    env = {**os.environ, "PYTHONIOENCODING": "utf-8", "CUDA_VISIBLE_DEVICES": "",
           "OMP_NUM_THREADS": str(threads), "MKL_NUM_THREADS": str(threads),
           "HF_HUB_OFFLINE": "1", "TRANSFORMERS_OFFLINE": "1"}
    start = time.monotonic()
    samples = []
    with (folder / "worker.log").open("w", encoding="utf-8") as log:
        with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log,
                              text=True, encoding="utf-8", env=env) as worker:
            try:
                reply(worker, {"ready": True}, "Start")
                setup = time.monotonic() - start
                cases = [("warmup", "Check the battery before dispatch.", "en", "ahana")]
                cases.extend((preset, prompt_for("hinglish_in", voice, HOLDOUT_CORPUS), "hi", preset)
                             for voice, preset in zip(VOICES, PRESETS, strict=True))
                for name, text, lang, preset in cases:
                    wav = folder / f"{name}.wav"
                    request = {"text": text, "language": lang, "voice": preset, "output_path": str(wav)}
                    started = time.monotonic()
                    worker.stdin.write(json.dumps(request, ensure_ascii=False) + "\n")
                    worker.stdin.flush()
                    reply(worker, {"ok": True}, name)
                    elapsed = time.monotonic() - started
                    body = wav.read_bytes()
                    duration = wav_seconds(body)
                    samples.append({"clip": name, "audio_s": round(duration, 3), "worker_s": round(elapsed, 3),
                                    "rtf": round(elapsed / duration, 3), "sha256": hashlib.sha256(body).hexdigest()})
                peak = peak_rss_kib(worker.pid)
                worker.stdin.close()
                if worker.wait(timeout=10) != 0:
                    raise RuntimeError("Flash worker exited unsuccessfully")
            finally:
                if worker.poll() is None:
                    worker.kill()
                    worker.wait(timeout=10)
    result = {"trial": trial, "threads": threads, "load_s": round(setup, 3),
              "worker_peak_rss_kib": peak, "first_wav": samples[0], "warm_wavs": samples[1:]}
    print(f"Trial {trial}: {threads} threads, worker peak {peak} KiB, "
          f"four-request median {statistics.median(r['worker_s'] for r in samples[1:]):.3f} s", flush=True)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--python", type=Path, default=Path(sys.executable), help="Flash runtime interpreter")
    parser.add_argument("--assets", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path, help="New directory")
    args = parser.parse_args()
    if not sys.platform.startswith("linux"):
        parser.error("This comparison needs Linux /proc worker memory counters")
    try:
        out = args.out.resolve()
        out.mkdir()
        rows = [measure(args.python.absolute(), args.assets.resolve(), out / f"trial-{i}-threads-{t}", t, i)
                for i, order in enumerate(ORDERS, 1) for t in order]
        manifest = json.loads((ROOT / "tests/fixtures/tts_mithi_flash_assets.json").read_text("utf-8"))
        report = {"model_revision": manifest["revision"], "corpus": HOLDOUT_CORPUS,
                  "measurement": "direct worker, one request at a time; first WAV excluded from warm timing",
                  "trials": rows}
        (out / "report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as error:
        parser.exit(1, f"Flash comparison failed: {error}\n")


if __name__ == "__main__":
    main()
