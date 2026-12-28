"""Compare raw Roman and manually mixed Hinglish locally through the pinned Flash worker."""
import argparse
import hashlib, json, os, subprocess, sys
from pathlib import Path

CASES = {
    "english-do-and-mat": ("Do not move the floor mat jab tak power off na ho.", "Do not move the floor mat जब तक power off न हो।"),
    "hindi-mat-and-do": ("Floor mat mat hatana; do spare pads rakhna.", "Floor mat मत हटाना; दो spare pads रखना।"),
    "english-do-and-main": ("Do reserve the main unit, ek unit dispatch ke liye.", "Do reserve the main unit, एक unit dispatch के लिए।"),
    "hindi-main-and-mat": ("Main main switch band karunga, aap backup off mat karna.", "मैं main switch बंद करूँगा, आप backup off मत करना।"),
}
VOICES = ["ahana", "vaidehi", "anirban", "nakul"]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[1])
parser.add_argument("--assets", type=Path, required=True)
parser.add_argument("--out", type=Path, required=True)
args = parser.parse_args()
top = args.repo.resolve()
out = args.out.resolve()
out.mkdir()
with subprocess.Popen([sys.executable, str(top/"runtime/mithi_flash_worker.py"), str(args.assets.resolve()), "2"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, env={**os.environ, "OMP_NUM_THREADS":"2","MKL_NUM_THREADS":"2","PYTHONIOENCODING":"utf-8"}) as worker:
    assert json.loads(worker.stdout.readline()) == {"ready": True}
    records = []
    for case, pair in CASES.items():
        for variant, text in zip(("roman","human-mixed"),pair):
            for voice in VOICES:
                ident = f"{case}-{variant}-{voice}"
                full = out / f"{ident}.wav"
                phone = out / f"{ident}-g711.wav"
                worker.stdin.write(json.dumps({"text":text,"language":"hi","voice":voice,"output_path":str(full)})+"\n")
                worker.stdin.flush()
                assert json.loads(worker.stdout.readline()) == {"ok":True}, ident
                subprocess.run(["ffmpeg","-nostdin","-v","error","-i",str(full),"-ac","1","-ar","8000","-af","highpass=f=300,lowpass=f=3400","-c:a","pcm_mulaw",str(phone)],check=True)
                records.append({"case":case,"variant":variant,"text":text,"voice":voice,"full":full.name,"phone":phone.name,"full_sha256":hashlib.sha256(full.read_bytes()).hexdigest(),"phone_sha256":hashlib.sha256(phone.read_bytes()).hexdigest()})
                print(ident,flush=True)
    worker.stdin.close()
    assert worker.wait(timeout=8)==0
(out/"render.json").write_text(json.dumps(records,ensure_ascii=False,indent=2)+"\n")
