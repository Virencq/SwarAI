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
