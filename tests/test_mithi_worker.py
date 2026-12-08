"""Unit tests for the persistent Mithi worker protocol."""
import importlib.util
import pathlib
import unittest

MODULE_PATH = pathlib.Path(__file__).parents[1] / "runtime" / "mithi_worker.py"
SPEC = importlib.util.spec_from_file_location("mithi_worker", MODULE_PATH)
worker = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(worker)


class ValidateRequestTests(unittest.TestCase):
    def valid(self):
        return {
            "text": "नमस्ते",
            "language": "hi",
            "voice": "charvi",
            "output_path": "/tmp/test.wav",
        }

    def test_accepts_hindi_request(self):
        self.assertEqual(worker.validate_request(self.valid())[1:], ("hi", "charvi", "/tmp/test.wav"))

    def test_accepts_english_request(self):
        request = self.valid()
        request.update(text="Hello", language="en", voice="satvik")
        self.assertEqual(worker.validate_request(request)[1:3], ("en", "satvik"))

    def test_rejects_non_object(self):
        with self.assertRaisesRegex(ValueError, "JSON object"):
            worker.validate_request([])

    def test_rejects_empty_or_oversized_text(self):
        for value in ("  ", "x" * 4001, None):
            request = self.valid()
            request["text"] = value
            with self.subTest(value=type(value).__name__), self.assertRaisesRegex(ValueError, "invalid text"):
                worker.validate_request(request)

    def test_rejects_unsupported_language_and_voice(self):
        for key, value, message in (
            ("language", "hinglish", "unsupported language"),
            ("voice", "unknown", "unsupported voice"),
        ):
            request = self.valid()
            request[key] = value
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, message):
                worker.validate_request(request)

    def test_rejects_missing_output_path(self):
        request = self.valid()
        request["output_path"] = ""
        with self.assertRaisesRegex(ValueError, "output path"):
            worker.validate_request(request)


if __name__ == "__main__":
    unittest.main()
