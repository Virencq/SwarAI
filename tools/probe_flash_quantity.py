"""Evaluate exactly-two-spare-pads phrasings through pinned Flash and two offline phone decoders."""
import argparse
import hashlib
import json
import os
import subprocess
from pathlib import Path

import numpy as np
from faster_whisper import WhisperModel
from shruti_onnx import Shruti

CASES = {
    "english-two": "Floor mat मत हटाना; exactly two spare pads रखना।",
    "hindi-recap": "Floor mat मत हटाना; spare pads रखना, कुल दो।",
    "hindi-pieces": "Floor mat मत हटाना; spare pads रखना, दो pieces।",
}
VOICES = ("ahana", "vaidehi", "anirban", "nakul")


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("engine-python", "assets", "shruti", "swift", "out"):
        parser.add_argument("--"+name, type=Path, required=True)
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[1])
    args = parser.parse_args()
    args.out.mkdir()
    rows = []
    env = {**os.environ, "PYTHONIOENCODING": "utf-8", "OMP_NUM_THREADS": "2", "MKL_NUM_THREADS": "2"}
    command = [str(args.engine_python.absolute()), str(args.repo / "runtime/mithi_flash_worker.py"),
               str(args.assets.resolve()), "2"]
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                          encoding="utf-8", env=env) as worker:
        assert json.loads(worker.stdout.readline()) == {"ready": True}
        for label, script in CASES.items():
            for voice in VOICES:
                name = f"{label}-{voice}"
                original = args.out / (name + ".wav")
                worker.stdin.write(json.dumps({"text":script,"language":"hi","voice":voice,
                                               "output_path":str(original.resolve())})+"\n")
                worker.stdin.flush()
                assert json.loads(worker.stdout.readline()) == {"ok": True}, name
                for pace in ("100","108"):
                    phone = args.out / (name + "-" + pace + "-g711.wav")
                    filt = ("atempo=1.08," if pace == "108" else "") + "highpass=f=300,lowpass=f=3400"
                    subprocess.run(["ffmpeg","-nostdin","-v","error","-i",str(original),"-ac","1","-ar","8000",
                                    "-af",filt,"-c:a","pcm_mulaw",str(phone)], check=True)
                    rows.append({"case":label,"voice":voice,"script":script,"pace":pace,
                                 "full_sha256":digest(original),"phone":phone.name,"phone_sha256":digest(phone)})
        worker.stdin.close()
        assert worker.wait(timeout=10) == 0
    shruti = Shruti(str(args.shruti.resolve()), threads=2)
    swift = WhisperModel(str(args.swift.resolve()), device="cpu", compute_type="int8", cpu_threads=2,
                         num_workers=1, local_files_only=True)
    for row in rows:
        phone = args.out / row["phone"]
        assert digest(phone) == row["phone_sha256"]
        audio = np.frombuffer(subprocess.check_output(["ffmpeg","-nostdin","-v","error","-i",str(phone),
                              "-ac","1","-ar","16000","-f","f32le","-"]),dtype="<f4")
        assert len(audio)>16000 and np.isfinite(audio).all() and np.max(np.abs(audio))>0.001
        row["shruti"] = shruti.transcribe(audio, language="hi", beams=5)["text"]
        heard,_ = swift.transcribe(audio,language="hi",task="transcribe",beam_size=5,temperature=0.0,
                                   condition_on_previous_text=False,vad_filter=False,without_timestamps=True)
        row["swift"] = " ".join(r.text.strip() for r in heard).strip()
        print(row["case"],row["voice"],row["pace"],row["shruti"],"|",row["swift"],flush=True)
    (args.out / "quantity.json").write_text(json.dumps(rows,indent=2,ensure_ascii=False)+"\n",encoding="utf-8")


if __name__ == "__main__":
    main()
