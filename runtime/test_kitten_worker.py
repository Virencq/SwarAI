"""Protocol regression tests without downloading a model."""
import io
import json
from pathlib import Path
import tempfile
import unittest
import wave
import numpy as np
import kitten_worker as worker


class FakeModel:
    sample_rate = 24000

    def __init__(self):
        self.calls = []

    def generate(self, text, **kwargs):
        self.calls.append((text, kwargs))
        return np.array([0.25, -0.25], dtype=np.float32)


class KittenTests(unittest.TestCase):
    def test_voice_map_and_speed(self):
        for voice, langs in worker.VOICE_MAP.items():
            for lang, name in langs.items():
                params = worker.request_params(dict(text="Hello", language=lang, voice=voice, speed=1.1))
                self.assertEqual(params, ("Hello", lang, name, 1.1))

    def test_protocol_and_wav(self):
        model = FakeModel()
        with tempfile.TemporaryDirectory() as tmp:
            target = str(Path(tmp) / "out.wav")
            requests = [
                dict(text="Hello", language="en", voice="charvi", output_path=target),
                dict(text="नमस्ते", language="hi", voice="satvik", output_path=target),
                dict(text="Hello", language="en", voice="bad", output_path=target),
            ]
            stream = io.StringIO("\n".join(map(json.dumps, requests)))
            out = io.StringIO()
            worker.serve(model, stream, out)
            result = list(map(json.loads, out.getvalue().splitlines()))
            self.assertEqual([r.get("ok", r.get("ready")) for r in result], [True, True, True, False])
            self.assertEqual([c[1]["voice"] for c in model.calls], ["Eleanor", "Arjun"])
            with wave.open(target) as wav:
                self.assertEqual((wav.getframerate(), wav.getnchannels(), wav.getsampwidth()), (24000, 1, 2))

    def test_invalid_speed(self):
        for speed in [False, float("nan"), 2, "fast"]:
            with self.assertRaises(ValueError):
                worker.request_params(dict(text="Hello", language="en", voice="charvi", speed=speed))

    def test_probe_all_native_voices(self):
        model = FakeModel()
        worker.probe(model, all_voices=True)
        self.assertEqual({c[1]["voice"] for c in model.calls}, {"Eleanor", "Otis", "Edith", "Frank", "Priya", "Arjun"})

    def test_reject_silence(self):
        model = FakeModel()
        model.generate = lambda *a, **kw: np.zeros(2)
        with self.assertRaises(ValueError):
            worker.pcm_bytes(model, "Hello", "en", "Eleanor", 1.0)


if __name__ == "__main__":
    unittest.main()
