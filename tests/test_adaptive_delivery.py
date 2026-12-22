"""Validate the worker's bounded speed contract without model downloads."""
import importlib.util
import unittest
import contextlib
import io
import json
import sys
import tempfile
from types import SimpleNamespace
from unittest.mock import patch
import numpy as np
from pathlib import Path
spec = importlib.util.spec_from_file_location("sherpa_worker", Path(__file__).resolve().parents[1] / "runtime" / "sherpa_worker.py")
worker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(worker)

class SpeedTest(unittest.TestCase):
    def test_default_and_bounds(self):
        self.assertEqual(worker.speech_speed({}), 1.0)
        for speed in (0.85, 0.9, 1.0, 1.1, 1.15):
            self.assertEqual(worker.speech_speed({"speed":speed}), speed)

    def test_reject_unsafe_or_invalid_values(self):
        for speed in (False, True, None, "1", 0.0, 0.84, 1.16, float("nan"), float("inf")):
            with self.subTest(speed=speed), self.assertRaises(ValueError):
                worker.speech_speed({"speed":speed})

    def test_speed_reaches_both_native_engines(self):
        for mode, voice in (("kokoro", "kokoro_beta"), ("indic", "charvi")):
            speeds = []
            def synthesize(text, voice, speed=1.0):
                speeds.append(speed)
                return np.ones(240, dtype=np.float32) * 0.1
            def generate(text, sid, speed):
                return SimpleNamespace(samples=synthesize(text, sid, speed), sample_rate=24000)
            fake = SimpleNamespace(synthesize=synthesize, generate=generate, sample_rate=24000)
            with tempfile.TemporaryDirectory() as root:
                requests = [{"text":"test","voice":voice,"language":"en","output_path":str(Path(root) / f"{i}.wav"), **({"speed":speed} if speed != 1.0 else {})} for i,speed in enumerate((0.9,1.0,1.1))]
                stdin = io.StringIO("".join(json.dumps(r)+"\n" for r in requests))
                stdout = io.StringIO()
                with patch.object(sys,"argv",[worker.__file__,root,"2",mode]), patch.object(sys,"stdin",stdin), patch.object(worker,"load_tts",return_value=fake), patch.object(worker,"load_indic",return_value=fake), contextlib.redirect_stdout(stdout):
                    self.assertEqual(worker.main(),0)
                self.assertEqual(speeds,[0.9,1.0,1.1])
                self.assertEqual([json.loads(line) for line in stdout.getvalue().splitlines()],[{"ready":True}]+[{"ok":True}]*3)

if __name__ == "__main__":
    unittest.main()
