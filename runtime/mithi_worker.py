#!/usr/bin/env python3
"""Persistent JSON-lines worker for the Mithi Tiny model.

Loads model weights once, announces readiness, then handles one synthesis
request at a time. stdout is reserved for protocol responses; diagnostics go
to stderr.
"""
import contextlib
import json
import os
import sys
import traceback


def validate_request(request):
    """Validate the wire payload before passing it to the model or filesystem."""
    if not isinstance(request, dict):
        raise ValueError("request must be a JSON object")
    text = request.get("text")
    language = request.get("language")
    voice = request.get("voice")
    output_path = request.get("output_path")
    if not isinstance(text, str) or not text.strip() or len(text) > 4000:
        raise ValueError("invalid text")
    if language not in ("hi", "en"):
        raise ValueError("unsupported language")
    if voice not in ("satvik", "charvi"):
        raise ValueError("unsupported voice")
    if not isinstance(output_path, str) or not output_path.strip():
        raise ValueError("invalid output path")
    return text, language, voice, output_path


def main() -> int:
    if len(sys.argv) != 3:
        print("usage: mithi_worker.py MODEL_DIR THREADS", file=sys.stderr)
        return 2

    model_dir = os.path.abspath(sys.argv[1])
    try:
        threads = max(1, min(4, int(sys.argv[2])))
    except ValueError:
        print("THREADS must be an integer", file=sys.stderr)
        return 2
    if not os.path.isdir(model_dir):
        print("model directory does not exist", file=sys.stderr)
        return 2

    sys.path.insert(0, model_dir)
    try:
        with contextlib.redirect_stdout(sys.stderr):
            import torch
            torch.set_num_threads(threads)
            from run import Mithi
            tts = Mithi(device="cpu")
    except Exception:
        traceback.print_exc(file=sys.stderr)
        return 3

    # Rust waits for this explicit handshake before sending synthesis work.
    print(json.dumps({"ready": True}), flush=True)

    for line in sys.stdin:
        try:
            request = json.loads(line)
            text, language, voice, output_path = validate_request(request)
            with contextlib.redirect_stdout(sys.stderr):
                audio = tts.synthesize(text, lang=language, voice=voice)
                tts.save(audio, output_path)
            print(json.dumps({"ok": True}), flush=True)
        except Exception as exc:
            print(json.dumps({"ok": False, "error": str(exc)[:1000]}), flush=True)

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
