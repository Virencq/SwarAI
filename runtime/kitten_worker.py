"""SwarAI's offline Kitten Pico adapter using the documented kittenml SDK."""
import contextlib
import json
import math
import os
from pathlib import Path
import sys
import wave

MODEL = "KittenML/kitten-tts-2-pico"
VOICE_MAP = {
    "charvi": {"en": "Eleanor", "hi": "Priya"},
    "satvik": {"en": "Otis", "hi": "Arjun"},
    # Keep persisted API identifiers compatible with existing AgentOS clients.
    "kokoro_beta": {"en": "Edith", "hi": "Priya"},
    "kokoro_psi": {"en": "Frank", "hi": "Arjun"},
}
PROBES = {"en": "Hello, how may I help you?", "hi": "नमस्ते, मैं आपकी क्या सहायता कर सकता हूँ?"}
MAX_BYTES = 25 * 1024 * 1024 - 44


def request_params(req):
    text, lang, voice = req["text"], req["language"], req["voice"]
    speed = req.get("speed", 1.0)
    if not isinstance(text, str) or not text.strip() or len(text) > 4000:
        raise ValueError("Invalid text")
    if not isinstance(voice, str) or voice not in VOICE_MAP or lang not in ("en", "hi"):
        raise ValueError("Unsupported voice or language")
    if isinstance(speed, bool) or not isinstance(speed, (float, int)) or not math.isfinite(speed) or not 0.85 <= speed <= 1.15:
        raise ValueError("Invalid speed")
    return text, lang, VOICE_MAP[voice][lang], float(speed)


def load_model(root, threads, download=False):
    # Use an isolated cache, not the user's global HF cache. Runtime cannot fetch
    # missing weights. Installation is the only mode allowed to contact HF.
    os.environ["HF_HOME"] = str(root)
    os.environ["HF_HUB_CACHE"] = str(root / "hub")
    os.environ["HF_HUB_OFFLINE"] = "0" if download else "1"
    os.environ["HF_HUB_DISABLE_TELEMETRY"] = "1"
    for key in ("OMP_NUM_THREADS", "OPENBLAS_NUM_THREADS", "MKL_NUM_THREADS"):
        os.environ[key] = str(threads)
    from kittenml import KittenTTS
    return KittenTTS(MODEL, backend="onnx", device="cpu", weights="int4")


def pcm_bytes(model, text, lang, voice, speed):
    import numpy as np
    audio = np.asarray(model.generate(text, language=lang, voice=voice, speed=speed))
    if audio.ndim != 1 or audio.size == 0 or audio.size * 2 > MAX_BYTES or not np.isfinite(audio).all():
        raise ValueError("Invalid generated samples")
    if int(model.sample_rate) != 24000:
        raise ValueError("Unexpected Kitten sample rate")
    pcm = (np.clip(audio, -1, 1) * 32767).astype("<i2")
    if not np.any(pcm):
        raise ValueError("Silent audio")
    return pcm.tobytes()


def probe(model, all_voices=False):
    # Verify actual inference for both languages rather than just imports.
    for lang, text in PROBES.items():
        names = {voices[lang] for voices in VOICE_MAP.values()} if all_voices else {VOICE_MAP["charvi"][lang]}
        for voice in sorted(names):
            pcm_bytes(model, text, lang, voice, 1.0)


def serve(model, stdin=sys.stdin, stdout=sys.stdout):
    print(json.dumps({"ready": True}), file=stdout, flush=True)
    for line in stdin:
        try:
            req = json.loads(line)
            with contextlib.redirect_stdout(sys.stderr):
                pcm = pcm_bytes(model, *request_params(req))
                with wave.open(req["output_path"], "wb") as out:
                    out.setnchannels(1)
                    out.setsampwidth(2)
                    out.setframerate(24000)
                    out.writeframes(pcm)
            response = {"ok": True}
        except Exception as exc:
            response = {"ok": False, "error": str(exc)[:1000]}
        print(json.dumps(response), file=stdout, flush=True)


def main():
    if len(sys.argv) != 4:
        raise ValueError("usage: kitten_worker.py CACHE_DIR THREADS install|verify|kitten-pico")
    root, threads, mode = Path(sys.argv[1]).resolve(), int(sys.argv[2]), sys.argv[3]
    if not 1 <= threads <= 4 or mode not in ("install", "verify", "kitten-pico"):
        raise ValueError("Invalid worker settings")
    with contextlib.redirect_stdout(sys.stderr):
        if mode == "install":
            root.mkdir(parents=True, exist_ok=True)
            (root / "ready-int4").unlink(missing_ok=True)
        elif mode == "kitten-pico" and not (root / "ready-int4").is_file():
            raise ValueError("Run the Kitten Pico installer first")
        model = load_model(root, threads, download=mode == "install")
        probe(model, all_voices=mode != "kitten-pico")
        if mode == "verify":
            (root / "ready-int4").write_text("kittenml==0.9.9; INT4; en/hi\n", encoding="utf-8")
    if mode == "kitten-pico":
        serve(model)


if __name__ == "__main__":
    main()
