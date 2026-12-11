"""Experimental offline CPU pilot; not a SwarAI runtime adapter."""

import argparse
import hashlib
import importlib.util
import json
import os
import re
import resource
import time
import wave
from pathlib import Path
import numpy as np
import onnxruntime as ort

CASES = {
    "hi_greeting_01",
    "en_greeting_01",
    "hinglish_medical_01",
    "hinglish_mixed_script_01",
}
VOICE_MAP = {
    "kokoro": ["hf_alpha", "hf_beta", "hm_omega", "hm_psi"],
    "super": ["F1", "F2", "M1", "M2"],
}


def options():
    opts = ort.SessionOptions()
    opts.intra_op_num_threads = 1
    opts.inter_op_num_threads = 1
    return opts


def kokoro(base):
    from phonemizer.backend import EspeakBackend
    from phonemizer.backend.espeak.wrapper import EspeakWrapper
    import espeakng_loader

    EspeakWrapper.set_library(espeakng_loader.get_library_path())
    os.environ["ESPEAK_DATA_PATH"] = espeakng_loader.get_data_path()
    es = {
        lang: EspeakBackend(
            lang,
            preserve_punctuation=True,
            with_stress=True,
            language_switch="remove-flags",
        )
        for lang in ("hi", "en-gb")
    }
    vocab = json.loads((base / "tokenizer.json").read_bytes())["model"]["vocab"]
    session = ort.InferenceSession(
        str(base / "onnx/model_quantized.onnx"),
        sess_options=options(),
        providers=["CPUExecutionProvider"],
    )
    assert session.get_providers() == ["CPUExecutionProvider"]
    voices = {
        v: np.fromfile(base / f"voices/{v}.bin", dtype="<f4").reshape(-1, 256)
        for v in VOICE_MAP["kokoro"]
    }

    def speak(case, voice, mode):
        text = case["text"]
        if mode == "script-spans":
            spans = re.split(r"([\u0900-\u097f]+(?:\s+[\u0900-\u097f]+)*)", text)
            phones = " ".join(
                es["hi" if re.search(r"[\u0900-\u097f]", piece) else "en-gb"]
                .phonemize([piece.strip()])[0]
                .strip()
                for piece in spans
                if piece.strip()
            ).strip()
        else:
            phones = es[mode].phonemize([text])[0]
        unknown = sorted(set(phones) - set(vocab))
        if unknown:
            raise ValueError(f"Unmapped phonemes: {unknown!r}")
        ids = [vocab[c] for c in phones]
        bank = voices[voice]
        if not 1 <= len(ids) < len(bank):
            raise ValueError(f"Unsupported phone count: {len(ids)}")
        samples = session.run(
            None,
            {
                "input_ids": np.array([[0, *ids, 0]], np.int64),
                "style": bank[len(ids) - 1 : len(ids)],
                "speed": np.array([1], np.float32),
            },
        )[0]
        return 24000, samples, {"phonemes": phones}

    return speak


def supertonic(base, helper_path, steps):
    spec = importlib.util.spec_from_file_location(
        "pinned_supertonic_helper", helper_path
    )
    if not spec or not spec.loader:
        raise ValueError("Cannot load verified Supertonic helper")
    h = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(h)
    p = str(base / "onnx")
    sessions = h.load_onnx_all(p, options(), ["CPUExecutionProvider"])
    assert all(s.get_providers() == ["CPUExecutionProvider"] for s in sessions)
    tts = h.TextToSpeech(h.load_cfgs(p), h.load_text_processor(p), *sessions)
    voices = {
        v: h.load_voice_style([str(base / f"voice_styles/{v}.json")])
        for v in VOICE_MAP["super"]
    }

    def speak(case, voice, mode):
        np.random.seed(101)
        wav, dur = tts(case["text"], mode, voices[voice], steps, speed=1.05)
        return (
            tts.sample_rate,
            wav.reshape(-1)[: int(tts.sample_rate * float(dur.reshape(-1)[0]))],
            {"steps": steps},
        )

    return speak


def mode_for(engine, case):
    lang = case["language"]
    if engine == "kokoro":
        if lang == "en-IN":
            return "en-gb"
        return "script-spans" if case["id"] == "hinglish_mixed_script_01" else "hi"
    return {"en-IN": "en", "hi": "hi", "hinglish": "na"}[lang]


def verify_file(path, digest, expected_bytes=None):
    if expected_bytes is not None and path.stat().st_size != expected_bytes:
        raise ValueError(f"Wrong byte count: {path}")
    with path.open("rb") as source:
        actual = hashlib.file_digest(source, "sha256").hexdigest()
    if actual != digest:
        raise ValueError(f"Wrong SHA-256: {path}")


def verify_assets(workdir, engine, manifest):
    for file in manifest["models"][engine]["files"]:
        path = Path(file["path"])
        if path.is_absolute() or ".." in path.parts:
            raise ValueError("Manifest path must stay beneath its model directory")
        verify_file(workdir / engine / path, file["sha256"], file["bytes"])
    if engine == "super":
        verify_file(workdir / "super_helper.py", manifest["source_sha256"])


def main():
    p = argparse.ArgumentParser()
    p.add_argument("engine", choices=VOICE_MAP)
    p.add_argument(
        "--workdir",
        type=Path,
        required=True,
        help="Directory containing separately acquired pilot assets",
    )
    p.add_argument(
        "--out", type=Path, help="New output directory; not required for --verify-only"
    )
    p.add_argument("--verify-only", action="store_true")
    p.add_argument("--steps", type=int, default=5, choices=(2, 5, 8))
    a = p.parse_args()
    fixtures = Path(__file__).resolve().parent.parent / "tests" / "fixtures"
    manifest = json.loads((fixtures / "tts_local_ab_assets.json").read_bytes())
    verify_assets(a.workdir, a.engine, manifest)
    if a.verify_only:
        print("Pilot artifact checksums match.")
        return
    if not a.out:
        p.error("--out is required for rendering")
    corpus = json.loads((fixtures / "tts_pilot_corpus.json").read_bytes())
    cases = [x for x in corpus["samples"] if x["id"] in CASES]
    assert len(cases) == len(CASES)
    out = a.out
    out.mkdir(parents=True, exist_ok=False)
    start = time.perf_counter()
    speak = (
        kokoro(a.workdir / "kokoro")
        if a.engine == "kokoro"
        else supertonic(a.workdir / "super", a.workdir / "super_helper.py", a.steps)
    )
    record = {
        "provider": "CPUExecutionProvider",
        "threads": 1,
        "load_seconds": time.perf_counter() - start,
        "engine": a.engine,
        "model_revision": manifest["models"][a.engine]["revision"],
        "onnxruntime": ort.__version__,
        "numpy": np.__version__,
        "clips": [],
    }
    for case in cases:
        mode = mode_for(a.engine, case)
        # Natural female for every test text; all four voices on the matched Hindi greeting.
        voices = (
            VOICE_MAP[a.engine]
            if case["id"] == "hi_greeting_01"
            else VOICE_MAP[a.engine][:1]
        )
        modes = [mode, "hi"] if a.engine == "super" and mode == "na" else [mode]
        for voice in voices:
            for run_mode in modes:
                t = time.perf_counter()
                try:
                    rate, audio, meta = speak(case, voice, run_mode)
                    elapsed = time.perf_counter() - t
                    if (
                        audio.size < rate * 0.1
                        or not np.isfinite(audio).all()
                        or abs(audio).max() < 0.001
                    ):
                        raise ValueError("short, silent or non-finite audio")
                    file = out / f'{case["id"]}__{voice}__{run_mode}.wav'
                    with wave.open(str(file), "wb") as w:
                        w.setparams((1, 2, rate, 0, "NONE", "not compressed"))
                        w.writeframes(
                            (np.clip(audio, -1, 1) * 32767).astype("<i2").tobytes()
                        )
                    row = {
                        "sample": case["id"],
                        "voice": voice,
                        "mode": run_mode,
                        "audio_seconds": audio.size / rate,
                        "elapsed_seconds": elapsed,
                        "sha256": hashlib.sha256(file.read_bytes()).hexdigest(),
                        **meta,
                    }
                except ValueError as e:
                    row = {
                        "sample": case["id"],
                        "voice": voice,
                        "mode": run_mode,
                        "error": str(e),
                    }
                print(json.dumps(row, ensure_ascii=False), flush=True)
                record["clips"].append(row)
    record["peak_rss_kib"] = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    (out / "report.json").write_text(
        json.dumps(record, ensure_ascii=False, indent=2) + "\n"
    )
    print("peak RSS KiB:", record["peak_rss_kib"], flush=True)


if __name__ == "__main__":
    main()
