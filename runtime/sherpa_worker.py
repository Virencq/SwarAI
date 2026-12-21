#!/usr/bin/env python3
"""Local, persistent CPU Sherpa-ONNX adapter. No downloads, Torch or network."""
import contextlib
import json
import sys
import wave
from pathlib import Path

VOICES = {"charvi": 31, "kokoro_beta": 32, "satvik": 33, "kokoro_psi": 34}

def required(root, name):
    p = root / name
    if not p.is_file():
        raise ValueError(f"Missing local model artifact: {name}")
    return str(p)

def load_tts(root, threads, language):
    import sherpa_onnx as so
    model = so.OfflineTtsKokoroModelConfig(
        model=required(root, "model.int8.onnx"),
        voices=required(root, "voices.bin"),
        tokens=required(root, "tokens.txt"),
        data_dir=str(root / "espeak-ng-data"),
        dict_dir=str(root / "dict"),
        lexicon=required(root, "lexicon-us-en.txt") + "," + required(root, "lexicon-zh.txt"),
        lang="hi" if language == "hi" else "en-us",
    )
    config = so.OfflineTtsConfig(model=so.OfflineTtsModelConfig(
        kokoro=model, num_threads=threads, provider="cpu", debug=False),
        max_num_sentences=1)
    if not config.validate():
        raise ValueError("Invalid Kokoro model pack")
    return so.OfflineTts(config)

def load_stt(root, threads, mode):
    import sherpa_onnx as so
    tokens = required(root, "tokens.txt")
    if mode == "zipformer":
        def one(prefix):
            files = list(root.glob(prefix + "-*.int8.onnx"))
            if len(files) != 1:
                raise ValueError(f"Install exactly one INT8 {prefix} file")
            return str(files[0])
        # A startup hotword file can contain BPE-tokenized product names.
        kwargs = {}
        hotwords = root / "hotwords.txt"
        if hotwords.is_file():
            kwargs = dict(hotwords_file=str(hotwords), decoding_method="modified_beam_search",
                          modeling_unit="bpe", bpe_vocab=required(root, "bpe.model"))
        return so.OnlineRecognizer.from_transducer(
            encoder=one("encoder"), decoder=one("decoder"), joiner=one("joiner"),
            tokens=tokens, num_threads=threads, provider="cpu", **kwargs)
    if mode != "omnilingual":
        raise ValueError("Unsupported STT model")
    return so.OfflineRecognizer.from_omnilingual_asr_ctc(
        model=required(root, "model.int8.onnx"), tokens=tokens,
        num_threads=threads, provider="cpu")

def read_pcm(path):
    import numpy as np
    # Rust validates the WAV body; independently bound inputs and normalize mono.
    with wave.open(path, "rb") as f:
        rate, channels, width, frames = f.getframerate(), f.getnchannels(), f.getsampwidth(), f.getnframes()
        if width != 2 or channels not in (1, 2) or not 8000 <= rate <= 48000 or frames > rate * 600 or frames * channels * 2 > 25 * 1024 * 1024:
            raise ValueError("Unsupported PCM input")
        samples = np.frombuffer(f.readframes(frames), dtype="<i2").astype(np.float32)
    return rate, samples.reshape(-1, channels).mean(axis=1) / 32768.0

def transcribe(engine, mode, path):
    import numpy as np
    rate, samples = read_pcm(path)
    stream = engine.create_stream()
    if mode == "zipformer":
        # Feed bounded chunks to the streaming recognizer; final result is returned
        # to Rust, which owns turn detection and existing partial-transcript logic.
        for i in range(0, len(samples), rate):
            stream.accept_waveform(rate, samples[i:i+rate])
            while engine.is_ready(stream):
                engine.decode_stream(stream)
        stream.accept_waveform(rate, np.zeros(rate // 2, dtype=np.float32))
        stream.input_finished()
        while engine.is_ready(stream):
            engine.decode_stream(stream)
        return engine.get_result(stream).strip()
    stream.accept_waveform(rate, samples)
    engine.decode_stream(stream)
    return stream.result.text.strip()

def main():
    if len(sys.argv) != 4:
        raise ValueError("usage: sherpa_worker.py MODEL_DIR THREADS kokoro|zipformer|omnilingual")
    root, threads, mode = Path(sys.argv[1]).resolve(), int(sys.argv[2]), sys.argv[3]
    if not 1 <= threads <= 4 or mode not in ("kokoro", "zipformer", "omnilingual"):
        raise ValueError("invalid worker settings")
    lang = "en"
    with contextlib.redirect_stdout(sys.stderr):
        engine = load_tts(root, threads, lang) if mode == "kokoro" else load_stt(root, threads, mode)
    print(json.dumps({"ready": True}), flush=True)
    for line in sys.stdin:
        try:
            req = json.loads(line)
            with contextlib.redirect_stdout(sys.stderr):
                if mode == "kokoro":
                    import numpy as np
                    text, voice, language = req["text"], req["voice"], req["language"]
                    if not isinstance(text, str) or not text.strip() or len(text) > 4000 or voice not in VOICES or language not in ("hi", "en"):
                        raise ValueError("Invalid speech request")
                    # Keep one language instance resident. Switch only on language
                    # change; no second model loaded alongside the first.
                    if language != lang:
                        engine = None
                        engine = load_tts(root, threads, language)
                        lang = language
                    audio = engine.generate(text, sid=VOICES[voice], speed=1.0)
                    pcm = (np.clip(np.asarray(audio.samples), -1, 1) * 32767).astype("<i2")
                    if not pcm.size or pcm.nbytes > 25 * 1024 * 1024 - 44:
                        raise ValueError("Invalid generated audio")
                    with wave.open(req["output_path"], "wb") as out:
                        out.setnchannels(1)
                        out.setsampwidth(2)
                        out.setframerate(audio.sample_rate)
                        out.writeframes(pcm.tobytes())
                    response = {"ok": True}
                else:
                    response = {"ok": True, "text": transcribe(engine, mode, req["input_path"])}
            print(json.dumps(response, ensure_ascii=False), flush=True)
        except Exception as exc:
            print(json.dumps({"ok": False, "error": str(exc)[:1000]}), flush=True)
    return 0

if __name__ == "__main__":
    sys.exit(main())
