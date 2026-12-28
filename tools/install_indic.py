"""Explicit installation only. Pin model and runtime revisions; no PyTorch."""
import json
import subprocess
import sys
import time
import wave
from pathlib import Path

PACKS = {
    "en": ("sulabhkatiyar/indic-tiny-tts-english", "c2b1dd7607a2198483a7373a4d861e6663cc1c7c"),
    "hi": ("sulabhkatiyar/indic-tiny-tts-hindi", "0ec944736087f6815201c3efc6403e58b24ae091"),
}
FILES = ["config.json", "indic_tiny_tts/__init__.py", "onnx/text_encoder.onnx",
         "onnx/flow_decoder.onnx", "onnx/vocoder.onnx"]
PATTERNS = ["config.json", "indic_tiny_tts/*", "onnx/*", "assets/*", "LICENSE.md",
            "README.md", "MANIFEST.json", "pyproject.toml"]

def install(root):
    from huggingface_hub import snapshot_download
    for lang, (repo, revision) in PACKS.items():
        pack = root / lang
        snapshot_download(repo, revision=revision, local_dir=str(pack), allow_patterns=PATTERNS)
        for name in FILES:
            if not (pack / name).is_file() or (pack / name).stat().st_size == 0:
                raise RuntimeError(f"Missing or empty model artifact: {pack / name}")

def smoke(root):
    worker = Path(__file__).resolve().parents[1] / "runtime" / "sherpa_worker.py"
    samples = root / "samples"
    samples.mkdir(parents=True, exist_ok=True)
    prompts = {
        "en": "Thank you for calling Neway. We manufacture orthopaedic operation theatre tables. How may I help you today?",
        "hi": "नमस्ते, न्यूवे में आपका स्वागत है। बताइए, हम आपकी क्या सहायता कर सकते हैं?",
    }
    requests = []
    for lang, text in prompts.items():
        for voice in ("charvi", "satvik"):
            out = samples / f"{lang}-{voice}.wav"
            if out.exists():
                out.unlink()
            requests.append({"language": lang, "voice": voice, "text": text, "output_path": str(out)})
    start = time.perf_counter()
    result = subprocess.run([sys.executable, str(worker), str(root), "2", "indic"],
                            input="".join(json.dumps(r) + "\n" for r in requests),
                            text=True, encoding="utf-8", stdout=subprocess.PIPE, timeout=240, check=True)
    replies = [json.loads(line) for line in result.stdout.splitlines() if line.strip()]
    if len(replies) != 5 or not replies[0].get("ready"):
        raise RuntimeError("Invalid Indic worker protocol response")
    for request, reply in zip(requests, replies[1:]):
        if not reply.get("ok"):
            raise RuntimeError(str(reply.get("error", "Indic synthesis failed")))
        with wave.open(request["output_path"], "rb") as wav:
            if wav.getnchannels() != 1 or wav.getsampwidth() != 2 or not wav.getnframes():
                raise RuntimeError("Invalid generated WAV")
            duration = wav.getnframes() / wav.getframerate()
        print(f'{request["output_path"]}: {duration:.2f}s audio')
    print(f"Four samples including startup and language switch: {time.perf_counter() - start:.2f}s")

if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: install_indic.py MODEL_DIR")
    root = Path(sys.argv[1]).resolve()
    install(root)
    smoke(root)
