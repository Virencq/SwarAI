#!/usr/bin/env python3
"""Local, persistent CPU Sherpa-ONNX adapter. No downloads, Torch or network."""
import contextlib
import json
import os
import sys
import wave
from pathlib import Path

VOICES = {"charvi": 31, "kokoro_beta": 32, "satvik": 33, "kokoro_psi": 34}

def speech_speed(request):
    speed = request.get('speed', 1.0)
    if isinstance(speed, bool) or not isinstance(speed, (int, float)) or not 0.85 <= speed <= 1.15:
        raise ValueError('Unsupported speech speed')
    return float(speed)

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

INDIC_VOICES = {"charvi": "female", "satvik": "male"}

def load_indic(root, threads, language):
    if language not in ("en", "hi"):
        raise ValueError("Unsupported Indic language")
    pack = root / language
    for name in ("config.json", "indic_tiny_tts/__init__.py", "onnx/text_encoder.onnx",
                 "onnx/flow_decoder.onnx", "onnx/vocoder.onnx"):
        required(pack, name)
    # Both pinned packs ship the same version of the shared runtime.
    # Load code once from the English pack and pass a local language-specific config.
    runtime = str(root / "en")
    if runtime not in sys.path:
        sys.path.insert(0, runtime)
    os.environ["HF_HUB_OFFLINE"] = "1"
    from indic_tiny_tts import TinyTTSOnnx
    return TinyTTSOnnx.from_pretrained(str(pack), threads=threads)

def load_stt(root, threads, mode):
    import sherpa_onnx as so
    tokens = required(root, "tokens.txt")
    if mode in ("zipformer", "zipformer-stream"):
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
        if mode == "zipformer-stream":
            kwargs["enable_endpoint_detection"] = True
        return so.OnlineRecognizer.from_transducer(
            encoder=one("encoder"), decoder=one("decoder"), joiner=one("joiner"),
            tokens=tokens, num_threads=threads, provider="cpu", **kwargs)
    if mode != "omnilingual":
        raise ValueError("Unsupported STT model")
    return so.OfflineRecognizer.from_omnilingual_asr_ctc(
        model=required(root, "model.int8.onnx"), tokens=tokens,
        num_threads=threads, provider="cpu")

def load_diarizer(root, threads):
    import sherpa_onnx as so
    config = so.OfflineSpeakerDiarizationConfig(
        segmentation=so.OfflineSpeakerSegmentationModelConfig(
            pyannote=so.OfflineSpeakerSegmentationPyannoteModelConfig(
                model=required(root, "model.int8.onnx")),
            num_threads=threads, provider="cpu"),
        embedding=so.SpeakerEmbeddingExtractorConfig(
            model=required(root, "3dspeaker_speech_eres2net_base_sv_zh-cn_3dspeaker_16k.onnx"),
            num_threads=threads, provider="cpu"),
        clustering=so.FastClusteringConfig(num_clusters=-1, threshold=0.5),
        min_duration_on=0.3, min_duration_off=0.5)
    if not config.validate():
        raise ValueError("Invalid diarization configuration")
    return so.OfflineSpeakerDiarization(config)


class NativeStream:
    """Incremental online decoder. Each audio sample is submitted only once."""
    def __init__(self, engine):
        self.engine = engine
        self.stream = engine.create_stream()
        self.samples = 0

    def update(self, request):
        import numpy as np
        op = request.get("op")
        if op == "reset":
            self.stream = self.engine.create_stream()
            self.samples = 0
            return {"ok": True, "text": "", "final": False}
        if op == "audio":
            values = request.get("pcm")
            if not isinstance(values, list) or not 1 <= len(values) <= 3200:
                raise ValueError("Expected bounded 16 kHz PCM chunk")
            if any(not isinstance(v, int) or not -32768 <= v <= 32767 for v in values):
                raise ValueError("Invalid PCM sample")
            self.stream.accept_waveform(16000, np.asarray(values, dtype=np.float32) / 32768.0)
            self.samples += len(values)
        elif op == "commit":
            if not self.samples:
                return {"ok": True, "text": "", "final": True}
            self.stream.accept_waveform(16000, np.zeros(8000, dtype=np.float32))
            self.stream.input_finished()
        else:
            raise ValueError("Unsupported streaming operation")
        while self.engine.is_ready(self.stream):
            self.engine.decode_stream(self.stream)
        text = self.engine.get_result(self.stream).strip()
        final = op == "commit" or self.engine.is_endpoint(self.stream)
        if final:
            self.stream = self.engine.create_stream()
            self.samples = 0
        return {"ok": True, "text": text, "final": final}


def diarize(engine, path):
    rate, samples = read_pcm(path)
    if rate != engine.sample_rate or not samples.size:
        raise ValueError("Diarization requires 16 kHz mono PCM")
    duration = len(samples) / rate
    segments = []
    for item in engine.process(samples).sort_by_start_time():
        start = max(0.0, min(float(item.start), duration))
        end = max(start, min(float(item.end), duration))
        if end > start:
            segments.append({"start": start, "end": end, "speaker": f"speaker_{int(item.speaker):02}"})
            if len(segments) > 10000:
                raise ValueError("Diarization result exceeds segment limit")
    return {"segments": segments, "duration": duration,
            "speaker_count": len({s["speaker"] for s in segments})}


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
        raise ValueError("usage: sherpa_worker.py MODEL_DIR THREADS kokoro|indic|zipformer|zipformer-stream|omnilingual|diarization")
    root, threads, mode = Path(sys.argv[1]).resolve(), int(sys.argv[2]), sys.argv[3]
    if not 1 <= threads <= 4 or mode not in ("kokoro", "indic", "zipformer", "zipformer-stream", "omnilingual", "diarization"):
        raise ValueError("invalid worker settings")
    lang = "en"
    with contextlib.redirect_stdout(sys.stderr):
        if mode == "indic":
            engine = load_indic(root, threads, lang)
        elif mode == "diarization":
            engine = load_diarizer(root, threads)
        elif mode == "zipformer-stream":
            engine = NativeStream(load_stt(root, threads, mode))
        else:
            engine = load_tts(root, threads, lang) if mode == "kokoro" else load_stt(root, threads, mode)
    print(json.dumps({"ready": True}), flush=True)
    for line in sys.stdin:
        try:
            req = json.loads(line)
            with contextlib.redirect_stdout(sys.stderr):
                if mode in ("kokoro", "indic"):
                    import numpy as np
                    voices = INDIC_VOICES if mode == "indic" else VOICES
                    text, voice, language = req["text"], req["voice"], req["language"]
                    speed = speech_speed(req)
                    if not isinstance(text, str) or not text.strip() or len(text) > 4000 or voice not in voices or language not in ("hi", "en"):
                        raise ValueError("Invalid speech request")
                    # Keep one language instance resident. Switch only on language
                    # change; no second model loaded alongside the first.
                    if language != lang:
                        engine = None
                        engine = (load_indic if mode == "indic" else load_tts)(root, threads, language)
                        lang = language
                    if mode == "indic":
                        kwargs = {} if speed == 1.0 else {"speed": speed}
                        samples = engine.synthesize(text, voice=voices[voice], **kwargs)
                        sample_rate = engine.sample_rate
                    else:
                        audio = engine.generate(text, sid=voices[voice], speed=speed)
                        samples, sample_rate = audio.samples, audio.sample_rate
                    samples = np.asarray(samples)
                    if not np.isfinite(samples).all() or samples.ndim != 1:
                        raise ValueError("Invalid generated samples")
                    pcm = (np.clip(samples, -1, 1) * 32767).astype("<i2")
                    if not pcm.size or pcm.nbytes > 25 * 1024 * 1024 - 44:
                        raise ValueError("Invalid generated audio")
                    with wave.open(req["output_path"], "wb") as out:
                        out.setnchannels(1)
                        out.setsampwidth(2)
                        out.setframerate(sample_rate)
                        out.writeframes(pcm.tobytes())
                    response = {"ok": True}
                elif mode == "zipformer-stream":
                    response = engine.update(req)
                elif mode == "diarization":
                    response = {"ok": True, "data": diarize(engine, req["input_path"])}
                else:
                    response = {"ok": True, "text": transcribe(engine, mode, req["input_path"])}
            print(json.dumps(response, ensure_ascii=False), flush=True)
        except Exception as exc:
            print(json.dumps({"ok": False, "error": str(exc)[:1000]}), flush=True)
    return 0

if __name__ == "__main__":
    sys.exit(main())
