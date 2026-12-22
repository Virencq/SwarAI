"""Explicit model acquisition and local inference smoke. No remote model code."""
import hashlib
import json
import subprocess
import sys
import tempfile
import wave
from pathlib import Path

from huggingface_hub import snapshot_download, hf_hub_download

ZIP_REPO = "csukuangfj/sherpa-onnx-streaming-zipformer-en-2023-06-26"
ZIP_REV = "672fbf1b30579d6585301139bb363f42a0ad4a24"
SEG_REPO = "csukuangfj/sherpa-onnx-pyannote-segmentation-3-0"
SEG_REV = "9403a6902bb58e3d5ae8c7e77c3422de279db2e0"
EMBED_FILE = "3dspeaker_speech_eres2net_base_sv_zh-cn_3dspeaker_16k.onnx"
EMBED_SHA = "f1ee61be04000b50392a63442e5dd9feaea7e81dddd494d3647cf1c3d88a1498"

def download(root):
    zip_root = root / "zipformer"
    diar_root = root / "diarization"
    zip_files = [f"{kind}-epoch-99-avg-1-chunk-16-left-128.int8.onnx"
                 for kind in ("encoder", "decoder", "joiner")] + ["tokens.txt", "bpe.model"]
    snapshot_download(ZIP_REPO, revision=ZIP_REV, local_dir=str(zip_root),
                      allow_patterns=zip_files + ["README.md", "LICENSE"])
    snapshot_download(SEG_REPO, revision=SEG_REV, local_dir=str(diar_root),
                      allow_patterns=["model.int8.onnx", "LICENSE", "README.md"])
    path = Path(hf_hub_download("csukuangfj/speaker-embedding-models", EMBED_FILE, local_dir=str(diar_root)))
    with path.open("rb") as file:
        digest = hashlib.file_digest(file, "sha256").hexdigest()
    if digest != EMBED_SHA:
        raise RuntimeError("Speaker embedding hash mismatch")
    for file in [*(zip_root / name for name in zip_files), diar_root / "model.int8.onnx"]:
        if not file.is_file() or not file.stat().st_size:
            raise RuntimeError(f"Missing model artifact: {file}")
    return zip_root, diar_root

def exercise(worker, model, mode, requests):
    run = subprocess.run([sys.executable, str(worker), str(model), "2", mode],
                         input="".join(json.dumps(r) + "\n" for r in requests),
                         text=True, encoding="utf-8", capture_output=True,
                         check=True, timeout=240)
    responses = [json.loads(line) for line in run.stdout.splitlines()]
    if len(responses) != len(requests) + 1 or not responses[0].get("ready"):
        raise RuntimeError(f"{mode} readiness failed")
    for response in responses[1:]:
        if not response.get("ok"):
            raise RuntimeError(f"{mode}: {response.get('error', 'inference failed')}")
    return responses[-1]

if __name__ == "__main__":
    root = Path(sys.argv[1]).resolve()
    worker = Path(__file__).resolve().parents[1] / "runtime" / "sherpa_worker.py"
    zip_root, diar_root = download(root)
    exercise(worker, zip_root, "zipformer-stream",
             [{"op":"audio", "pcm":[0]*1600} for _ in range(10)] + [{"op":"commit"}])
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / "silence.wav"
        with wave.open(str(path), "wb") as wav:
            wav.setnchannels(1)
            wav.setsampwidth(2)
            wav.setframerate(16000)
            wav.writeframes(b"\x00" * 16000 * 2 * 6)
        exercise(worker, diar_root, "diarization", [{"input_path":str(path)}])
    print("Native streaming decoder and diarization inference smoke passed")
