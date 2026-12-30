"""Managed local Faster-Whisper worker; stdout is a private JSON-line protocol."""
import json
import os
from pathlib import Path
import sys
import io
import wave
import contextlib

MODEL = "small"
MARKER = "ready-int8"


def load_model(directory, threads):
    from faster_whisper import WhisperModel
    if not all((directory / name).is_file() for name in ("model.bin", "config.json", "tokenizer.json")):
        raise RuntimeError("Faster-Whisper model is incomplete; run tools/install-faster-whisper.ps1.")
    return WhisperModel(str(directory), device="cpu", compute_type="int8",
                        cpu_threads=threads, num_workers=1, local_files_only=True)


def transcribe(model, path, language="auto", prompt=None):
    if language not in ("auto", "en", "hi"):
        raise ValueError("Unsupported recognition mode")
    if prompt is not None and (not isinstance(prompt, str) or len(prompt) > 500):
        raise ValueError("Invalid recognition prompt")
    segments, info = model.transcribe(
        path, language=None if language == "auto" else language,
        task="transcribe", beam_size=1, best_of=1, temperature=0.0,
        condition_on_previous_text=False, vad_filter=True,
        vad_parameters={"min_silence_duration_ms": 250},
        initial_prompt=prompt or None,
    )
    duration = float(info.duration)
    result = []
    for segment in segments:
        start = max(0.0, min(duration, float(segment.start)))
        end = max(start, min(duration, float(segment.end)))
        if end > start and segment.text.strip():
            result.append({"start": start, "end": end, "text": segment.text})
    return {"text": "".join(s["text"] for s in result).strip(),
            "language": info.language, "duration": duration, "segments": result}


def verify(model):
    buffer = io.BytesIO()
    with wave.open(buffer, "wb") as wav:
        wav.setnchannels(1)
        wav.setsampwidth(2)
        wav.setframerate(16000)
        wav.writeframes(bytes(32000))
    buffer.seek(0)
    result = transcribe(model, buffer, "en")
    if not isinstance(result["text"], str) or result["duration"] < 0:
        raise RuntimeError("Invalid offline verification result")


def emit(message):
    print(json.dumps(message, ensure_ascii=True, allow_nan=False), flush=True)


def main(directory, threads, mode):
    directory = Path(directory).resolve()
    if threads not in range(1, 5):
        raise ValueError("threads must be between 1 and 4")
    if mode == "install":
        os.environ["HF_HUB_OFFLINE"] = "0"
        from faster_whisper.utils import download_model
        directory.mkdir(parents=True, exist_ok=True)
        (directory / MARKER).unlink(missing_ok=True)
        download_model(MODEL, output_dir=str(directory))
        model = load_model(directory, threads)
        verify(model)
        (directory / MARKER).write_text(MODEL + "\n", encoding="ascii")
        return
    if mode not in ("verify", "faster-whisper"):
        raise ValueError("Unknown worker mode")
    if not (directory / MARKER).is_file() or (directory / MARKER).read_text().strip() != MODEL:
        raise RuntimeError("Install and verify the Small INT8 model first")
    os.environ["HF_HUB_OFFLINE"] = "1"
    os.environ["TRANSFORMERS_OFFLINE"] = "1"
    with contextlib.redirect_stdout(sys.stderr):
        model = load_model(directory, threads)
        if mode == "verify":
            verify(model)
            return
    emit({"ready": True})
    for line in sys.stdin:
        try:
            request = json.loads(line)
            with contextlib.redirect_stdout(sys.stderr):
                result = transcribe(model, request["input_path"],
                                    request.get("language", "auto"), request.get("prompt"))
            emit({"ok": True, "data": result})
        except Exception as exc:
            # Avoid reflecting transcript, vocabulary or local paths in errors.
            emit({"ok": False, "error": "Faster-Whisper inference failed: " + type(exc).__name__})


if __name__ == "__main__":
    try:
        main(sys.argv[1], int(sys.argv[2]), sys.argv[3])
    except Exception as exc:
        print("Faster-Whisper startup failed: " + str(exc), file=sys.stderr)
        sys.exit(1)
