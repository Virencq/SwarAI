import contextlib
import importlib.util
import io
import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("worker", Path(__file__).with_name("faster_whisper_worker.py"))
worker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(worker)


class FakeModel:
    def transcribe(self, path, **kwargs):
        self.path = path
        self.kwargs = kwargs
        return iter([SimpleNamespace(start=0.0, end=0.6, text=" Namaste"),
                     SimpleNamespace(start=0.7, end=2.0, text=" hello"),
                     SimpleNamespace(start=3.0, end=4.0, text=" discarded")]), SimpleNamespace(duration=1.0, language="hi")


class WorkerTests(unittest.TestCase):
    def test_auto_prompt_and_timestamps(self):
        model = FakeModel()
        result = worker.transcribe(model, "test.wav", "auto", "Neway")
        self.assertIsNone(model.kwargs["language"])
        self.assertEqual(model.kwargs["initial_prompt"], "Neway")
        self.assertEqual(model.kwargs["beam_size"], 1)
        self.assertTrue(model.kwargs["vad_filter"])
        self.assertEqual(result["text"], "Namaste hello")
        self.assertEqual(result["language"], "hi")
        self.assertEqual(result["segments"][-1]["end"], 1.0)

    def test_forced_modes_and_reject_invalid(self):
        model = FakeModel()
        for lang in ("en", "hi"):
            worker.transcribe(model, "test.wav", lang)
            self.assertEqual(model.kwargs["language"], lang)
        with self.assertRaises(ValueError):
            worker.transcribe(model, "test.wav", "wrong")
        with self.assertRaises(ValueError):
            worker.transcribe(model, "test.wav", "auto", "x" * 501)

    def test_worker_reuses_one_model_and_handles_errors(self):
        with tempfile.TemporaryDirectory() as tmp:
            Path(tmp, worker.MARKER).write_text("small\n")
            model = FakeModel()
            lines = io.StringIO('{"input_path":"a.wav"}\nnot-json\n{"input_path":"b.wav","language":"en"}\n')
            out = io.StringIO()
            with patch.object(worker, "load_model", return_value=model) as load, patch.object(worker.sys, "stdin", lines), contextlib.redirect_stdout(out):
                worker.main(tmp, 2, "faster-whisper")
            response = [json.loads(line) for line in out.getvalue().splitlines()]
            self.assertEqual(response[0], {"ready": True})
            self.assertTrue(response[1]["ok"])
            self.assertFalse(response[2]["ok"])
            self.assertTrue(response[3]["ok"])
            load.assert_called_once()

    def test_missing_marker_fails_closed(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(worker, "load_model") as load:
            with self.assertRaises(RuntimeError):
                worker.main(tmp, 2, "faster-whisper")
            load.assert_not_called()

    def test_silence_probe_valid_wav(self):
        class Silence:
            def transcribe(self, stream, **kwargs):
                with worker.wave.open(stream, "rb") as wav:
                    assert wav.getframerate() == 16000
                    assert wav.getnframes() == 16000
                return iter([]), SimpleNamespace(duration=1.0, language="en")
        worker.verify(Silence())


if __name__ == "__main__":
    unittest.main()
