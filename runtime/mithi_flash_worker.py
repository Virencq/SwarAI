"""Persistent CPU worker for the pinned, local-only Mithi Flash preview."""

import contextlib
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import sys
import traceback

PRESETS = {"ahana", "vaidehi", "anirban", "nakul"}
MAX_CHARS = 300
MANIFEST_PATH = Path(__file__).resolve().parents[1] / "tests/fixtures/tts_mithi_flash_assets.json"


def manifest_relative_names(root, paths):
    # The pinned manifest uses "/" separators on every host, including Windows.
    return {path.relative_to(root).as_posix() for path in paths}


def verify_assets(root, manifest_path=MANIFEST_PATH):
    """Return the pinned revision and exact verified runner bytes, without importing the model."""
    manifest = json.loads(manifest_path.read_bytes())
    # The runner prefers an alternate "model" subdirectory if one exists.
    # Only the pinned flat layout and checked encoder files are supported.
    if (root / "model").exists():
        raise ValueError("unexpected Flash model subdirectory")
    encoder = root / "indic_encoder"
    if not encoder.is_dir():
        raise ValueError("missing Flash asset directory: indic_encoder")
    names = manifest_relative_names(root, encoder.iterdir())
    expected_names = {name for name, _, _ in manifest["files"] if name.startswith("indic_encoder/")}
    missing, extra = expected_names - names, names - expected_names
    if missing:
        raise ValueError("missing Flash assets: " + ", ".join(sorted(missing)))
    if extra:
        raise ValueError("unexpected files under indic_encoder; use a clean pinned model folder")
    source = None
    for name, size, digest in manifest["files"]:
        path = root / name
        if not path.is_file():
            raise ValueError(f"missing Flash asset: {name}")
        if path.resolve() != path:
            raise ValueError(f"Flash asset must be a local file, not a link: {name}")
        current_size = path.stat().st_size
        if current_size != size:
            raise ValueError(f"Flash asset size mismatch: {name} ({current_size} bytes, expected {size})")
        with path.open("rb") as file:
            if name == "run.py":
                source = file.read()
                actual = hashlib.sha256(source).hexdigest()
            else:
                actual = hashlib.file_digest(file, "sha256").hexdigest()
        if actual != digest:
            raise ValueError(f"Flash asset checksum failed: {name}")

    if source is None:
        raise RuntimeError("Flash runner missing from pinned manifest")
    return manifest["revision"], len(manifest["files"]), source


def load_runner(root, source):
    # Execute the exact verified source bytes, never a cached .pyc.
    spec = importlib.util.spec_from_file_location("pinned_mithi_flash", root / "run.py")
    if spec is None:
        raise RuntimeError("Flash runner missing from pinned manifest")
    runner = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = runner
    exec(compile(source, str(root / "run.py"), "exec"), runner.__dict__)
    return runner


def check_preview_frontend(phonemes):
    # The pinned runner initializes pronunciation support lazily. Loading its
    # weights alone does not exercise spaCy, eSpeak or the mixed-script path.
    for label, text, language in (
        ("Hindi", "आपका ऑर्डर तैयार है।", "hi"),
        ("Indian English", "Your order is ready.", "en"),
        ("mixed-script Hinglish", "Please पहले check करें।", "hi"),
    ):
        try:
            normalized, phones = phonemes(text, language)
            if not normalized.strip() or not any(char.isalpha() for char in phones):
                raise ValueError("empty pronunciation")
        except Exception as error:
            raise RuntimeError(f"Flash pronunciation check failed for {label}") from error


def main():
    if len(sys.argv) == 3 and sys.argv[1] == "--check-assets":
        try:
            root = Path(sys.argv[2]).resolve(strict=True)
            revision, count, _ = verify_assets(root)
        except (OSError, ValueError, RuntimeError) as error:
            print(f"Flash asset check failed: {error}", file=sys.stderr)
            return 3
        print(f"Verified {count} Flash files at pinned revision {revision}. No model was started.")
        return 0
    if len(sys.argv) != 3:
        print("usage: mithi_flash_worker.py MODEL_DIR THREADS or --check-assets MODEL_DIR or --check-runtime MODEL_DIR",
              file=sys.stderr)
        return 2
    check_runtime = sys.argv[1] == "--check-runtime"
    try:
        root = Path(sys.argv[2] if check_runtime else sys.argv[1]).resolve(strict=True)
        threads = 2 if check_runtime else int(sys.argv[2])
        if not 1 <= threads <= 4:
            raise ValueError("invalid Flash thread count")
        revision, _, source = verify_assets(root)
        os.environ["HF_HUB_OFFLINE"] = "1"
        os.environ["TRANSFORMERS_OFFLINE"] = "1"
        for key in ("FR3_TN_LONG_DIGITS", "FR3_TN_URL_SPELL", "FR3_TN_STRICT", "CHUNK_MAX_CHARS", "CHUNK_MIN_CHARS"):
            os.environ.pop(key, None)
        with contextlib.redirect_stdout(sys.stderr):
            import numpy as np
            import spacy
            import torch

            # Misaki otherwise tries to install this model on first use.
            if not spacy.util.is_package("en_core_web_sm"):
                raise RuntimeError("Install en_core_web_sm in SWARAI_PYTHON before starting Flash")
            torch.set_num_threads(threads)
            torch.set_num_interop_threads(1)
            runner = load_runner(root, source)
            model = runner.Mithi(str(root), device="cpu")
            if runner.SR != 24000 or not PRESETS.issubset(model.voices) or not PRESETS.issubset(model.packs):
                raise ValueError("Flash sample rate or candidate roster mismatch")
            if check_runtime:
                from mithi_tts.frontend import phonemes

                check_preview_frontend(phonemes)
    except Exception:
        traceback.print_exc(file=sys.stderr)
        return 3

    if check_runtime:
        print(f"Flash loaded on CPU at pinned revision {revision}: four candidate presets, 24 kHz. Pronunciation checks passed for Hindi, Indian English and mixed-script Hinglish. No WAV was generated.")
        return 0

    print('{"ready":true}', flush=True)
    for line in sys.stdin:
        try:
            request = json.loads(line)
            text = request["text"]
            language = request["language"]
            voice = request["voice"]
            output = request["output_path"]
            if not isinstance(text, str) or not text.strip() or len(text) > MAX_CHARS:
                raise ValueError("invalid Flash preview text")
            if language not in ("hi", "en") or voice not in PRESETS:
                raise ValueError("invalid Flash preview language or preset")
            with contextlib.redirect_stdout(sys.stderr):
                audio = model.synthesize(text, lang=language, voice=voice, seed=101)
                if (audio.ndim != 1 or not 0 < len(audio) <= 120 * runner.SR
                        or not np.isfinite(audio).all() or np.max(np.abs(audio)) <= 0.001):
                    raise ValueError("invalid Flash preview audio")
                model.save(audio, output)
            print('{"ok":true}', flush=True)
        except Exception as error:
            print(json.dumps({"ok": False, "error": str(error)[:1000]}), flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
