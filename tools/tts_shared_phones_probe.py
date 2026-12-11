"""Compare two TTS paths with the same input phones; offline diagnostics only."""

import argparse
import hashlib
import importlib
import json
from pathlib import Path
import shutil
import subprocess
import time

from tts_mithi_flash_probe import checked_module
from tts_local_ab import verify_assets


CASES = {
    "negative": "Warranty card verify किए बिना spare kit मत भेजिए।",
    "positive": "Warranty card verify किए बिना spare kit भेजिए।",
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--flash", type=Path, required=True)
    parser.add_argument("--kokoro", type=Path, required=True, help="Path to the locked kokoro directory")
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.out.exists():
        parser.error("Output directory must not exist.")
    if args.kokoro.name != "kokoro":
        parser.error("Pass the locked Kokoro assets directory, named kokoro.")
    ffmpeg = shutil.which("ffmpeg")
    if not ffmpeg:
        parser.error("FFmpeg is required.")

    import numpy as np
    import onnxruntime as ort
    import soundfile as sf
    import torch

    fixtures = Path(__file__).resolve().parent.parent / "tests" / "fixtures"
    flash_lock = json.loads((fixtures / "tts_mithi_flash_assets.json").read_bytes())
    kokoro_lock = json.loads((fixtures / "tts_local_ab_assets.json").read_bytes())
    verify_assets(args.kokoro.parent, "kokoro", kokoro_lock)
    mod = checked_module(args.flash.resolve(), flash_lock)
    fe = importlib.import_module("mithi_tts.frontend")
    torch.set_num_threads(2)
    torch.set_num_interop_threads(1)
    flash = mod.Mithi(str(args.flash.resolve()), device="cpu")
    vocab = json.loads((args.kokoro / "tokenizer.json").read_bytes())["model"]["vocab"]
    style = np.fromfile(args.kokoro / "voices/hf_alpha.bin", dtype="<f4").reshape(-1, 256)
    opts = ort.SessionOptions()
    opts.inter_op_num_threads = 1
    opts.intra_op_num_threads = 2
    kokoro = ort.InferenceSession(
        str(args.kokoro / "onnx/model_quantized.onnx"),
        sess_options=opts, providers=["CPUExecutionProvider"],
    )
    if kokoro.get_providers() != ["CPUExecutionProvider"]:
        raise RuntimeError("Kokoro is not using the expected CPU provider.")

    def flash_read(text, expected):
        captures = []
        original = fe.phonemes

        def record(message, lang):
            reading = original(message, lang)
            captures.append(reading[1])
            return reading

        try:
            fe.phonemes = record
            audio = flash.synth_sentence(text, "hi", "ahana", seed=101)
        finally:
            fe.phonemes = original
        if captures != [expected]:
            raise RuntimeError("Flash did not consume the expected phone string.")
        return np.clip(audio, -1.0, 1.0)

    report = {
        "flash_revision": flash_lock["revision"],
        "kokoro_revision": kokoro_lock["models"]["kokoro"]["revision"],
        "settings":{"torch":torch.__version__, "onnxruntime":ort.__version__, "device":"cpu","threads":2,
                    "sample_rate":24000,"seed_flash":101,"flash_voice":"ahana","kokoro_voice":"hf_alpha","kokoro_speed":1},
        "cases": [],
    }
    if mod.SR != 24000:
        raise ValueError("Unexpected Flash sample rate.")
    args.out.mkdir(parents=True)
    for ident, text in CASES.items():
        _, phones = fe.phonemes(text, "hi")
        unknown = sorted(set(phones) - set(vocab)) + sorted(set(phones) - set(flash.vocab))
        if unknown:
            raise ValueError(f"Vocab mismatch; dropping phones is prohibited: {unknown}")
        ids = [vocab[c] for c in phones]
        flash_ids = [flash.vocab[c] for c in phones]
        if flash_ids != ids or not 1 <= len(ids) <= len(style):
            raise ValueError("Compared inputs must be identical and fit Kokoro's style table.")
        rendered = {}
        for engine in ("flash", "kokoro"):
            started = time.monotonic()
            if engine == "flash":
                audio = flash_read(text, phones)
            else:
                audio = kokoro.run(None, {
                    "input_ids": np.array([[0, *ids, 0]], dtype=np.int64),
                    "style": style[len(ids)-1:len(ids)],
                    "speed": np.array([1.0], dtype=np.float32),
                })[0]
            elapsed = time.monotonic() - started
            audio = np.asarray(audio).reshape(-1)
            if len(audio) <= 24000 or not np.isfinite(audio).all() or np.max(np.abs(audio)) <= 0.001:
                raise ValueError(f"Unexpected audio: {ident}/{engine}")
            full = args.out / f"{ident}-{engine}.wav"
            phone = args.out / f"{ident}-{engine}-g711.wav"
            sf.write(full, audio, 24000, subtype="PCM_16")
            subprocess.run([
                ffmpeg, "-nostdin", "-v", "error", "-i", str(full), "-ac", "1", "-ar", "8000",
                "-af", "highpass=f=300,lowpass=f=3400", "-c:a", "pcm_mulaw", str(phone),
            ], check=True)
            rendered[engine] = {
                "duration_s": round(len(audio)/24000, 3),
                "generation_s": round(elapsed, 3),
                "files": {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in (full, phone)},
            }
        report["cases"].append({"id":ident,"text":text,"phones":phones,"input_ids":[0,*ids,0],"rendered":rendered})
    (args.out / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2)+"\n", encoding="utf-8")


if __name__ == "__main__":
    main()

