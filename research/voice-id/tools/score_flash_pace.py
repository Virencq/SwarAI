"""Compare the original and 1.08x-pitch-preserving Flash phone reads without rerendering speech."""
import argparse
import hashlib
import json
import subprocess
from pathlib import Path

import numpy as np
from faster_whisper import WhisperModel
from shruti_onnx import Shruti


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, required=True, help="Original output of probe_flash_homographs.py")
    parser.add_argument("--baseline", type=Path, required=True, help="Pinned tts_flash_homographs.json")
    parser.add_argument("--shruti", type=Path, required=True)
    parser.add_argument("--swift", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    records = [r for r in json.loads(args.baseline.read_text(encoding="utf-8")) if r["variant"] == "human-mixed"]
    if len(records) != 16:
        raise ValueError("Expected the 16 mixed-script baseline clips")
    args.out.mkdir()
    shruti = Shruti(str(args.shruti.resolve()), threads=2)
    swift = WhisperModel(str(args.swift.resolve()), device="cpu", compute_type="int8", cpu_threads=2,
                         num_workers=1, local_files_only=True)
    rows = []
    for old in records:
        full, phone = (args.source / old[k] for k in ("full", "phone"))
        if sha256(full) != old["full_sha256"] or sha256(phone) != old["phone_sha256"]:
            raise ValueError(f"Baseline clip checksum failed: {full.name}")
        fast = args.out / (full.stem + "-108-g711.wav")
        filters = "atempo=1.08,highpass=f=300,lowpass=f=3400"
        subprocess.run(["ffmpeg","-nostdin","-v","error","-i",str(full),"-ar","8000","-ac","1",
                        "-af",filters,"-c:a","pcm_mulaw",str(fast)], check=True)
        before, after = [float(subprocess.check_output([
            "ffprobe", "-v", "error", "-show_entries", "format=duration",
            "-of", "default=noprint_wrappers=1:nokey=1", str(p)
        ])) for p in (phone,fast)]
        audio = np.frombuffer(subprocess.check_output([
            "ffmpeg","-nostdin","-v","error","-i",str(fast),"-ar","16000","-ac","1","-f","f32le","-"
        ]), dtype="<f4")
        if len(audio) <= 16000 or not np.isfinite(audio).all() or np.max(np.abs(audio)) <= 0.001:
            raise ValueError(f"Invalid audio: {fast.name}")
        result, _ = swift.transcribe(audio, language="hi", task="transcribe", beam_size=5, temperature=0.0,
                                    condition_on_previous_text=False, vad_filter=False, without_timestamps=True)
        row = {k: old[k] for k in ("case", "voice", "text", "full_sha256", "phone_sha256")}
        row.update({
            "seconds_100": round(before, 4), "seconds_108": round(after, 4), "pace_108_sha256": sha256(fast),
            "shruti_100": old["shruti"], "swift_100": old["swift"],
            "shruti_108": shruti.transcribe(audio, language="hi", beams=5)["text"],
            "swift_108": " ".join(item.text.strip() for item in result).strip(),
        })
        rows.append(row)
        print(row, flush=True)
    (args.out/"pace.json").write_text(json.dumps(rows, ensure_ascii=False, indent=2)+"\n", encoding="utf-8")


if __name__ == "__main__":
    main()
