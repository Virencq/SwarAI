"""Explicit install and all-language smoke test; never runs during API startup."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import time
import wave

ROOT = Path(__file__).resolve().parents[1]
CORPUS = json.loads((ROOT / "tests/fixtures/multilingual_tts.json").read_text(encoding="utf-8"))
REPO = "Oomni/mithi-v1-edge"
WORKER = ROOT / "runtime/mithi_edge_worker.py"
VOICES = ("charvi", "satvik")


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024*1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def smoke(root, threads):
    samples = root / "samples"
    samples.mkdir(exist_ok=True)
    requests = []
    for code, text in CORPUS.items():
        if "-" in code:  # pure-language model smoke; mixed handled by Rust API
            continue
        for voice in VOICES:
            path = samples / f"{code}-{voice}.wav"
            path.unlink(missing_ok=True)
            requests.append(dict(language=code, text=text, voice=voice, output_path=str(path)))
    start = time.perf_counter()
    result = subprocess.run([sys.executable, str(WORKER), str(root), str(threads), "mithi-edge"],
                            input="".join(json.dumps(r) + "\n" for r in requests),
                            text=True, encoding="utf-8", capture_output=True, timeout=900, check=True)
    replies = [json.loads(line) for line in result.stdout.splitlines()]
    if len(replies) != len(requests)+1 or not replies[0].get("ready"):
        raise RuntimeError("Invalid Edge worker handshake")
    for request, reply in zip(requests, replies[1:]):
        if not reply.get("ok"):
            raise RuntimeError(f"Edge synthesis failed for {request['language']}/{request['voice']}")
        with wave.open(request["output_path"], "rb") as audio:
            if audio.getframerate() != 24000 or audio.getnchannels() != 1 or audio.getsampwidth() != 2 or not audio.getnframes():
                raise RuntimeError("Invalid generated WAV")
            print(f"{request['language']}/{request['voice']}: {audio.getnframes()/24000:.2f}s audio")
    print(f"All {len(requests)} files generated in {time.perf_counter()-start:.2f}s including load. Native listening still required.")


def install(root, revision, threads):
    from huggingface_hub import HfApi, snapshot_download
    info = HfApi().model_info(REPO, revision=revision)
    pinned = info.sha
    if not pinned or len(pinned) != 40:
        raise RuntimeError("Unable to resolve exact upstream revision")
    manifest_path = root / "swarai-manifest.json"
    if root.exists() and any(root.iterdir()):
        if not manifest_path.is_file():
            raise RuntimeError("Existing unverified directory; choose a new empty model directory")
        previous = json.loads(manifest_path.read_text(encoding="utf-8"))
        if previous.get("revision") != pinned:
            raise RuntimeError("Different model revision: use a separate empty directory")
        for entry in previous["files"]:
            p = root / entry["path"]
            if not p.is_file() or sha256(p) != entry["sha256"]:
                raise RuntimeError("Existing model failed integrity check; use a fresh directory")
        smoke(root, threads)
        return
    snapshot_download(REPO, revision=pinned, local_dir=str(root),
                      ignore_patterns=["onnx/*", "assets/*", ".gitattributes"])
    for name in ("run.py", "config.json", "LICENSE"):
        if not (root/name).is_file():
            raise RuntimeError(f"Missing model artifact {name}")
    license_text = (root/"LICENSE").read_text(encoding="utf-8")
    if "Apache License" not in license_text or "Version 2.0" not in license_text:
        raise RuntimeError("Unexpected model license")
    assets = sorted(p for p in root.rglob("*") if p.is_file() and ".cache" not in p.relative_to(root).parts)
    if not any(p.suffix == ".safetensors" for p in assets):
        raise RuntimeError("Model weights missing")
    # Lock the exact reviewed pack, including Python code and tokenizer assets.
    manifest = dict(version=1, repository=REPO, revision=pinned,
                    files=[dict(path=p.relative_to(root).as_posix(), sha256=sha256(p)) for p in assets])
    smoke(root, threads)
    manifest_path.write_text(json.dumps(manifest, indent=2)+"\n", encoding="utf-8")
    print(f"Installed {REPO}@{pinned}. Manifest: {manifest_path}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("model_dir", type=Path)
    parser.add_argument("--revision", default="main", help="optional reviewed commit SHA; main is resolved and locked before download")
    parser.add_argument("--threads", type=int, choices=range(1, 5), default=2)
    args = parser.parse_args()
    install(args.model_dir.resolve(), args.revision, args.threads)
