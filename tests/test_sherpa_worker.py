import importlib.util
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from types import SimpleNamespace

spec = importlib.util.spec_from_file_location("sherpa_worker", Path(__file__).resolve().parents[1] / "runtime" / "sherpa_worker.py")
worker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(worker)

class SherpaConfigurationTests(unittest.TestCase):
    def test_four_distinct_voice_ids(self):
        self.assertEqual(set(worker.VOICES.values()), {31, 32, 33, 34})

    def test_indic_maps_stable_voice_ids(self):
        self.assertEqual(worker.INDIC_VOICES, {"charvi": "female", "satvik": "male"})

    def test_indic_requires_local_model(self):
        with tempfile.TemporaryDirectory() as temp:
            with self.assertRaisesRegex(ValueError, "Missing local model artifact"):
                worker.load_indic(Path(temp), 2, "en")

    def test_indic_loads_selected_local_pack_with_bounded_threads(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for lang in ("en", "hi"):
                for name in ("config.json", "indic_tiny_tts/__init__.py", "onnx/text_encoder.onnx",
                             "onnx/flow_decoder.onnx", "onnx/vocoder.onnx"):
                    path = root / lang / name
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.touch()
            fake = SimpleNamespace(TinyTTSOnnx=SimpleNamespace(
                from_pretrained=lambda path, **kwargs: (path, kwargs)))
            import sys
            with patch.dict("sys.modules", {"indic_tiny_tts": fake}), patch.object(sys, "path", list(sys.path)), patch.dict("os.environ", {}):
                self.assertEqual(worker.load_indic(root, 2, "hi"), (str(root / "hi"), {"threads": 2}))
                self.assertEqual(worker.load_indic(root, 2, "en"), (str(root / "en"), {"threads": 2}))

    def test_indic_worker_writes_four_mono_wavs_with_language_switch(self):
        import subprocess
        import sys
        import json
        import wave
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for lang in ("en", "hi"):
                for name in ("config.json", "indic_tiny_tts/__init__.py", "onnx/text_encoder.onnx",
                             "onnx/flow_decoder.onnx", "onnx/vocoder.onnx"):
                    path = root / lang / name
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.touch()
            (root / "en/indic_tiny_tts/__init__.py").write_text(
                "import numpy as np\nclass TinyTTSOnnx:\n"
                "    sample_rate = 24000\n"
                "    @classmethod\n    def from_pretrained(cls, path, threads): return cls()\n"
                "    def synthesize(self, text, voice): return np.ones(240, dtype=np.float32) * 0.1\n",
                encoding="utf-8")
            requests = [{"text": "test", "language": lang, "voice": voice,
                         "output_path": str(root / f"{lang}-{voice}.wav")}
                        for lang in ("en", "hi") for voice in ("charvi", "satvik")]
            result = subprocess.run([sys.executable, str(Path(worker.__file__)), str(root), "2", "indic"],
                                    input="".join(json.dumps(r) + "\n" for r in requests),
                                    text=True, capture_output=True, timeout=30, check=True)
            replies = [json.loads(line) for line in result.stdout.splitlines()]
            self.assertEqual(replies, [{"ready": True}] + [{"ok": True}] * 4)
            for request in requests:
                with wave.open(request["output_path"]) as audio:
                    self.assertEqual(audio.getnchannels(), 1)
                    self.assertEqual(audio.getsampwidth(), 2)
                    self.assertEqual(audio.getframerate(), 24000)
                    self.assertEqual(audio.getnframes(), 240)

    def test_zipformer_rejects_ambiguous_encoder(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for name in ("tokens.txt", "encoder-a.int8.onnx", "encoder-b.int8.onnx"):
                (root / name).touch()
            fake = SimpleNamespace(OnlineRecognizer=SimpleNamespace(from_transducer=lambda **kw: kw))
            with patch.dict("sys.modules", {"sherpa_onnx": fake}):
                with self.assertRaisesRegex(ValueError, "exactly one INT8 encoder"):
                    worker.load_stt(root, 2, "zipformer")

    def test_zipformer_config_uses_cpu_and_selected_files(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for name in ("tokens.txt", "encoder-a.int8.onnx", "decoder-a.int8.onnx", "joiner-a.int8.onnx"):
                (root / name).touch()
            fake = SimpleNamespace(OnlineRecognizer=SimpleNamespace(from_transducer=lambda **kw: kw))
            with patch.dict("sys.modules", {"sherpa_onnx": fake}):
                config = worker.load_stt(root, 2, "zipformer")
            self.assertEqual(config["provider"], "cpu")
            self.assertEqual(config["num_threads"], 2)
            self.assertTrue(config["encoder"].endswith("encoder-a.int8.onnx"))

    def test_omnilingual_uses_int8_model(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "tokens.txt").touch()
            (root / "model.int8.onnx").touch()
            fake = SimpleNamespace(OfflineRecognizer=SimpleNamespace(from_omnilingual_asr_ctc=lambda **kw: kw))
            with patch.dict("sys.modules", {"sherpa_onnx": fake}):
                config = worker.load_stt(root, 2, "omnilingual")
            self.assertTrue(config["model"].endswith("model.int8.onnx"))
            self.assertEqual(config["provider"], "cpu")

if __name__ == "__main__":
    unittest.main()
