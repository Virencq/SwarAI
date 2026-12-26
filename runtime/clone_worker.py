#!/usr/bin/env python3
"""Persistent JSON-lines worker for a pluggable zero-shot voice-cloning model.

Expects `MODEL_DIR/clone_engine.py` exporting a `CloneEngine` class with:
    engine = CloneEngine(device="cpu", threads=threads)
    audio = engine.synthesize(text, lang=language, reference_wav=reference_wav)
    engine.save(audio, output_path)

Loads weights once, prints `{"ready": true}` on stdout, then handles one
request at a time. All engine logs are redirected to stderr so stdout stays
strictly reserved for protocol JSON lines.
"""
import contextlib
import json
import os
import sys
import traceback


MAX_TEXT_CHARS = 4000
ALLOWED_LANGUAGES = ("hi", "en")


def validate_request(request):
    """Validate incoming JSON-lines payload before touching model or disk."""
    if not isinstance(request, dict):
        raise ValueError("request must be a JSON object")
    text = request.get("text")
    language = request.get("language")
    reference_wav = request.get("reference_wav")
    output_path = request.get("output_path")
    if not isinstance(text, str) or not text.strip() or len(text) > MAX_TEXT_CHARS:
        raise ValueError("invalid text")
    if language not in ALLOWED_LANGUAGES:
        raise ValueError("unsupported language")
    if not isinstance(reference_wav, str) or not reference_wav.strip():
        raise ValueError("invalid reference_wav path")
    if not os.path.isfile(reference_wav):
        raise ValueError("reference_wav file does not exist")
    if not isinstance(output_path, str) or not output_path.strip():
        raise ValueError("invalid output_path")
    return text, language, reference_wav, output_path


def main() -> int:
    if len(sys.argv) != 3:
        print("usage: clone_worker.py MODEL_DIR THREADS", file=sys.stderr)
        return 2

    model_dir = os.path.abspath(sys.argv[1])
    try:
        threads = max(1, min(8, int(sys.argv[2])))
    except ValueError:
        print("THREADS must be an integer", file=sys.stderr)
        return 2
    if not os.path.isdir(model_dir):
        print("model directory does not exist", file=sys.stderr)
        return 2
    if not os.path.isfile(os.path.join(model_dir, "clone_engine.py")):
        print("MODEL_DIR does not contain clone_engine.py", file=sys.stderr)
        return 2

    sys.path.insert(0, model_dir)
    try:
        with contextlib.redirect_stdout(sys.stderr):
            from clone_engine import CloneEngine

            device = os.environ.get("SWARAI_CLONE_DEVICE", "cpu").strip() or "cpu"
            engine = CloneEngine(device=device, threads=threads)
    except Exception:
        traceback.print_exc(file=sys.stderr)
        return 3

    print(json.dumps({"ready": True}), flush=True)

    for line in sys.stdin:
        try:
            request = json.loads(line)
            text, language, reference_wav, output_path = validate_request(request)
            with contextlib.redirect_stdout(sys.stderr):
                audio = engine.synthesize(text, lang=language, reference_wav=reference_wav)
                engine.save(audio, output_path)
            print(json.dumps({"ok": True}), flush=True)
        except Exception as exc:
            print(json.dumps({"ok": False, "error": str(exc)[:1000]}), flush=True)

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
