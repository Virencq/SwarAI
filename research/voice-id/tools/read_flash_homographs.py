"""Read back the phone-band Flash homograph experiment with two local recognizers."""
import argparse, hashlib, json, subprocess
from pathlib import Path

import numpy as np
from faster_whisper import WhisperModel
from shruti_onnx import Shruti

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--shruti", type=Path, required=True)
parser.add_argument("--swift", type=Path, required=True)
parser.add_argument("--out", type=Path, required=True)
args = parser.parse_args()
folder = args.out.resolve()
rows = json.loads((folder/"render.json").read_text(encoding="utf-8"))
assert len(rows)==32 and len({r["phone_sha256"] for r in rows})==32
shruti = Shruti(str(args.shruti.resolve()), threads=2)
swift = WhisperModel(str(args.swift.resolve()), device="cpu", compute_type="int8", cpu_threads=2, num_workers=1, local_files_only=True)
for row in rows:
    path = folder/row["phone"]
    assert hashlib.sha256(path.read_bytes()).hexdigest() == row["phone_sha256"]
    assert hashlib.sha256((folder/row["full"]).read_bytes()).hexdigest() == row["full_sha256"]
    audio = np.frombuffer(subprocess.check_output(["ffmpeg","-nostdin","-v","error","-i",str(path),"-ar","16000","-ac","1","-f","f32le","-"]), dtype="<f4")
    assert len(audio)>16000 and np.isfinite(audio).all() and np.max(np.abs(audio))>0.001
    row["shruti"] = shruti.transcribe(audio,language="hi",beams=5)["text"]
    result,_ = swift.transcribe(audio,language="hi",task="transcribe",beam_size=5,temperature=0.0,condition_on_previous_text=False,vad_filter=False,without_timestamps=True)
    row["swift"] = " ".join(item.text.strip() for item in result).strip()
    print(row["case"],row["variant"],row["voice"],row["shruti"],"|",row["swift"],flush=True)
(folder/"readback.json").write_text(json.dumps(rows,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
