"""Subprocess integration tests for the persistent Mithi JSON-lines worker.

The tests inject tiny fake torch/run modules, so they exercise process startup,
model reuse and protocol behavior without downloading or installing ML weights.
"""
import json
import pathlib
import subprocess
import sys
import tempfile
import unittest


REPO_ROOT = pathlib.Path(__file__).parents[1]
WORKER = REPO_ROOT / "runtime" / "mithi_worker.py"


class PersistentWorkerProcessTests(unittest.TestCase):
    def test_one_process_handles_multiple_requests_and_recovers_from_bad_input(self):
        with tempfile.TemporaryDirectory() as temp_dir:
            root = pathlib.Path(temp_dir)
            model_dir = root / "fake_model"
            model_dir.mkdir()
            marker = root / "model-load-count.txt"

            (model_dir / "torch.py").write_text(
                "def set_num_threads(value):\n    pass\n", encoding="utf-8"
            )
            (model_dir / "run.py").write_text(
                "import os\\n"
                "class Mithi:\\n"
                "    def __init__(self, device):\\n"
                "        with open(os.environ['FAKE_MODEL_MARKER'], 'a') as f: f.write('loaded\\n')\\n"
                "    def synthesize(self, text, lang, voice):\\n"
                "        return (lang + ':' + voice + ':' + text).encode('utf-8')\\n"
                "    def save(self, audio, output_path):\\n"
                "        with open(output_path, 'wb') as f: f.write(b'FAKEWAV' + audio)\\n",
                encoding="utf-8",
            )

            first_output = root / "first.wav"
            second_output = root / "second.wav"
            requests = [
                {
                    "text": "नमस्ते",
                    "language": "hi",
                    "voice": "charvi",
                    "output_path": str(first_output),
                },
                {"not": "a valid synthesis request"},
                {
                    "text": "Hello",
                    "language": "en",
                    "voice": "satvik",
                    "output_path": str(second_output),
                },
            ]
            payload = "".join(json.dumps(item, ensure_ascii=False) + "\n" for item in requests)
            import os
            env = os.environ.copy()
            env["FAKE_MODEL_MARKER"] = str(marker)

            completed = subprocess.run(
                [sys.executable, str(WORKER), str(model_dir), "2"],
                input=payload,
                text=True,
                capture_output=True,
                timeout=15,
                env=env,
                check=False,
            )

            self.assertEqual(completed.returncode, 0, completed.stderr)
            responses = [json.loads(line) for line in completed.stdout.splitlines()]
            self.assertEqual(len(responses), 3)
            self.assertEqual(responses[0], {"ok": True})
            self.assertFalse(responses[1]["ok"])
            self.assertEqual(responses[2], {"ok": True})
            self.assertEqual(marker.read_text(encoding="utf-8").splitlines(), ["loaded"])
            self.assertEqual(first_output.read_bytes(), "FAKEWAVhi:charvi:नमस्ते".encode("utf-8"))
            self.assertEqual(second_output.read_bytes(), b"FAKEWAVen:satvik:Hello")


if __name__ == "__main__":
    unittest.main()
