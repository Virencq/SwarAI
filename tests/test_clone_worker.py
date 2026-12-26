"""Unit tests for the pluggable zero-shot voice-cloning worker protocol."""
import importlib.util
import pathlib
import tempfile
import unittest

MODULE_PATH = pathlib.Path(__file__).parents[1] / "runtime" / "clone_worker.py"
SPEC = importlib.util.spec_from_file_location("clone_worker", MODULE_PATH)
worker = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(worker)


class CloneWorkerValidationTests(unittest.TestCase):
    def test_accepts_valid_request_with_existing_reference_wav(self):
        with tempfile.NamedTemporaryFile(suffix=".wav") as ref:
            ref.write(b"RIFFfake")
            ref.flush()
            text, lang, ref_path, out_path = worker.validate_request(
                {
                    "text": "नमस्ते",
                    "language": "hi",
                    "reference_wav": ref.name,
                    "output_path": "/tmp/out.wav",
                }
            )
            self.assertEqual(text, "नमस्ते")
            self.assertEqual(lang, "hi")
            self.assertEqual(ref_path, ref.name)
            self.assertEqual(out_path, "/tmp/out.wav")

    def test_rejects_missing_reference_file(self):
        with self.assertRaisesRegex(ValueError, "does not exist"):
            worker.validate_request(
                {
                    "text": "Hello",
                    "language": "en",
                    "reference_wav": "/tmp/definitely-missing-ref-swarai.wav",
                    "output_path": "/tmp/out.wav",
                }
            )

    def test_rejects_invalid_text_and_language(self):
        with tempfile.NamedTemporaryFile(suffix=".wav") as ref:
            with self.assertRaisesRegex(ValueError, "invalid text"):
                worker.validate_request(
                    {"text": "  ", "language": "en", "reference_wav": ref.name, "output_path": "/tmp/o"}
                )
            with self.assertRaisesRegex(ValueError, "unsupported language"):
                worker.validate_request(
                    {"text": "hi", "language": "fr", "reference_wav": ref.name, "output_path": "/tmp/o"}
                )


if __name__ == "__main__":
    unittest.main()
