#!/usr/bin/env python3
"""One persistent offline multilingual Mithi Edge model, CPU only.

Language is a synthesize parameter, not an engine selector. The process is
supervised by Rust; one model load per worker lifecycle, no network inference.
"""
import contextlib
import json
import os
import sys
import wave
from pathlib import Path

LANGUAGES = frozenset("en hi bn gu kn ml mr or pa ta te".split())
VOICES = frozenset(("charvi", "satvik"))  # stable product voices only


def validate_request(req):
    if not isinstance(req, dict):
        raise ValueError("invalid request")
    text, language, voice, output = (req.get(k) for k in ("text", "language", "voice", "output_path"))
    if not isinstance(text, str) or not text.strip() or len(text) > 4000:
        raise ValueError("invalid text")
    if language not in LANGUAGES or voice not in VOICES:
        raise ValueError("unsupported language or voice")
    if req.get("speed", 1.0) != 1.0:
        raise ValueError("Edge requires speed 1.0")
    if not isinstance(output, str) or not output.strip():
        raise ValueError("missing output")
    return text, language, voice, output


def check_pack(root):
    config = json.loads((root / "config.json").read_text(encoding="utf-8"))
    if not LANGUAGES <= set(config.get("languages", [])):
        raise ValueError("model pack does not declare every required language")
    if not VOICES <= set(config.get("voices", [])):
        raise ValueError("model pack missing Charvi or Satvik")
    if config.get("sample_rate") != 24000:
        raise ValueError("unexpected Edge sample rate")


def load_engine(root, threads):
    # Runtime never downloads models or opens a remote inference connection.
    os.environ["HF_HUB_OFFLINE"] = "1"
    os.environ["TRANSFORMERS_OFFLINE"] = "1"
    os.environ["CUDA_VISIBLE_DEVICES"] = ""
    check_pack(root)
    sys.path.insert(0, str(root))
    import torch
    torch.set_num_threads(threads)
    torch.set_num_interop_threads(1)
    from run import Mithi
    return Mithi(device="cpu")


def run_request(engine, request):
    text, language, voice, output = validate_request(request)
    audio = engine.synthesize(text, lang=language, voice=voice)
    engine.save(audio, output)
    # Rust independently validates the WAV's complete RIFF/PCM structure.
    with wave.open(output, "rb") as wav:
        if wav.getnchannels() != 1 or wav.getsampwidth() != 2 or wav.getframerate() != 24000 or not wav.getnframes():
            raise ValueError("invalid PCM16 mono 24 kHz output")


def main():
    if len(sys.argv) != 4 or sys.argv[3] != "mithi-edge":
        print("usage: mithi_edge_worker.py MODEL_DIR THREADS mithi-edge", file=sys.stderr)
        return 2
    root, threads = Path(sys.argv[1]).resolve(), int(sys.argv[2])
    if not root.is_dir() or not 1 <= threads <= 4:
        return 2
    try:
        with contextlib.redirect_stdout(sys.stderr):
            engine = load_engine(root, threads)
    except Exception as exc:
        print(f"Edge model startup failed: {type(exc).__name__}", file=sys.stderr)
        return 3
    print(json.dumps({"ready": True}), flush=True)
    for line in sys.stdin:
        try:
            req = json.loads(line)
            with contextlib.redirect_stdout(sys.stderr):
                run_request(engine, req)
            print(json.dumps({"ok": True}), flush=True)
        except Exception as exc:
            # Do not echo customer text in diagnostics.
            print(json.dumps({"ok": False, "error": type(exc).__name__}), flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
