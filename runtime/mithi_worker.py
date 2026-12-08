#!/usr/bin/env python3
"""Persistent JSON-lines worker for the Mithi Tiny model.

Loads model weights once, then handles one synthesis request at a time.
Protocol: {"text": ..., "language": ..., "voice": ..., "output_path": ...}
Response: {"ok": true} or {"ok": false, "error": "..."}.
stdout is reserved for protocol responses; diagnostics go to stderr.
"""
import contextlib
import json
import os
import sys
import traceback

def main() -> int:
    if len(sys.argv) != 3:
        print("usage: mithi_worker.py MODEL_DIR THREADS", file=sys.stderr)
        return 2

    model_dir = os.path.abspath(sys.argv[1])
    threads = max(1, min(4, int(sys.argv[2])))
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

    for line in sys.stdin:
        try:
            request = json.loads(line)
            text = request["text"]
            language = request["language"]
            voice = request["voice"]
            output_path = request["output_path"]
            if not isinstance(text, str) or not text.strip() or len(text) > 4000:
                raise ValueError("invalid text")
            if language not in ("hi", "en"):
                raise ValueError("unsupported language")
            if voice not in ("satvik", "charvi"):
                raise ValueError("unsupported voice")
            with contextlib.redirect_stdout(sys.stderr):
                audio = tts.synthesize(text, lang=language, voice=voice)
                tts.save(audio, output_path)
            print(json.dumps({"ok": True}), flush=True)
        except Exception as exc:
            print(json.dumps({"ok": False, "error": str(exc)[:1000]}), flush=True)

    return 0

if __name__ == "__main__":
    raise SystemExit(main())
