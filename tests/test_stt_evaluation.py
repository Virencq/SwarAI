"""Unit tests for the dependency-free STT evaluation helpers."""
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from io import BytesIO

sys.path.insert(0, str(Path(__file__).parents[1] / "tools"))
from evaluate_stt import error_counts, load_cases, normalize_text, summarize, transcribe


class TextMetricTests(unittest.TestCase):
    def test_normalizes_case_punctuation_and_unicode(self):
        self.assertEqual(normalize_text("  HELLO,   दुनिया! "), "hello दुनिया")

    def test_exact_match_has_zero_word_and_character_errors(self):
        counts = error_counts("नमस्ते, how are you?", "नमस्ते how are you")
        self.assertEqual(counts["word_errors"], 0)
        self.assertEqual(counts["character_errors"], 0)

    def test_counts_substitution_and_deletion(self):
        counts = error_counts("hello world", "hello there")
        self.assertEqual(counts["word_errors"], 1)
        self.assertEqual(counts["reference_words"], 2)
        self.assertGreater(counts["character_errors"], 0)

    def test_summary_aggregates_corpus_error_rates_and_latency(self):
        rows = [
            {"requested_language": "hindi_in", "word_errors": 1, "reference_words": 10,
             "character_errors": 2, "reference_characters": 40, "latency_ms": 100.0},
            {"requested_language": "hindi_in", "word_errors": 0, "reference_words": 10,
             "character_errors": 0, "reference_characters": 40, "latency_ms": 200.0},
        ]
        result = summarize(rows)
        self.assertEqual(result["overall"]["wer"], 0.05)
        self.assertEqual(result["overall"]["cer"], 0.025)
        self.assertEqual(result["overall"]["mean_latency_ms"], 150.0)
        self.assertIn("hindi_in", result["by_requested_language"])


class CorpusManifestTests(unittest.TestCase):
    def test_loads_relative_audio_paths(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "sample.wav").write_bytes(b"placeholder")
            manifest = root / "corpus.jsonl"
            manifest.write_text(json.dumps({
                "id": "hindi-001",
                "audio": "sample.wav",
                "reference": "नमस्ते",
                "language": "hindi_in",
            }) + "\n", encoding="utf-8")
            cases = load_cases(manifest)
            self.assertEqual(cases[0]["id"], "hindi-001")
            self.assertEqual(cases[0]["_audio_path"], (root / "sample.wav").resolve())

    def test_rejects_audio_path_traversal(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "corpus"
            root.mkdir()
            manifest = root / "corpus.jsonl"
            manifest.write_text(json.dumps({
                "id": "escape",
                "audio": "../outside.wav",
                "reference": "text",
                "language": "auto",
            }) + "\n", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "escapes corpus directory"):
                load_cases(manifest)

    def test_rejects_unsupported_language_mode(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "sample.wav").write_bytes(b"placeholder")
            manifest = root / "corpus.jsonl"
            manifest.write_text(json.dumps({
                "id": "bad-language",
                "audio": "sample.wav",
                "reference": "text",
                "language": "fr",
            }) + "\n", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "language must be one of"):
                load_cases(manifest)


class HttpContractTests(unittest.TestCase):
    def test_transcribe_sends_raw_wav_body_and_parses_api_response(self):
        class FakeResponse:
            def __enter__(self):
                return self

            def __exit__(self, *_args):
                return False

            def read(self):
                return b'{"text":"namaste","language":"hi","model":"whisper-tiny"}'

        with tempfile.TemporaryDirectory() as temporary:
            audio_path = Path(temporary) / "sample.wav"
            audio_path.write_bytes(b"RIFF-test-wav-bytes")
            case = {
                "id": "case-1",
                "_audio_path": audio_path,
                "language": "hinglish_in",
                "prompt": "Neway OT table",
            }
            with patch("evaluate_stt.urllib.request.urlopen", return_value=FakeResponse()) as urlopen:
                payload, latency = transcribe("http://127.0.0.1:8787/", case, 5.0)

            request = urlopen.call_args.args[0]
            self.assertEqual(request.full_url, "http://127.0.0.1:8787/v1/audio/transcriptions")
            self.assertEqual(request.data, b"RIFF-test-wav-bytes")
            self.assertEqual(request.get_header("Content-type"), "audio/wav")
            self.assertEqual(request.get_header("X-swarai-language"), "hinglish_in")
            self.assertEqual(request.get_header("X-swarai-prompt"), "Neway OT table")
            self.assertEqual(payload["text"], "namaste")
            self.assertGreaterEqual(latency, 0)

    def test_transcribe_reports_http_status_and_bounded_error_body(self):
        import urllib.error

        error = urllib.error.HTTPError(
            "http://127.0.0.1:8787/v1/audio/transcriptions",
            503,
            "Unavailable",
            {},
            BytesIO(b'{"error":"stt_not_configured"}'),
        )
        with tempfile.TemporaryDirectory() as temporary:
            audio_path = Path(temporary) / "sample.wav"
            audio_path.write_bytes(b"RIFF-test")
            case = {"id": "offline-case", "_audio_path": audio_path, "language": "auto"}
            with patch("evaluate_stt.urllib.request.urlopen", side_effect=error):
                with self.assertRaisesRegex(RuntimeError, "HTTP 503.*stt_not_configured"):
                    transcribe("http://127.0.0.1:8787", case, 5.0)

    def test_transcribe_rejects_response_without_text(self):
        class FakeResponse:
            def __enter__(self):
                return self

            def __exit__(self, *_args):
                return False

            def read(self):
                return b'{"language":"hi"}'

        with tempfile.TemporaryDirectory() as temporary:
            audio_path = Path(temporary) / "sample.wav"
            audio_path.write_bytes(b"RIFF-test")
            case = {"id": "bad-response", "_audio_path": audio_path, "language": "auto"}
            with patch("evaluate_stt.urllib.request.urlopen", return_value=FakeResponse()):
                with self.assertRaisesRegex(RuntimeError, "invalid transcription response"):
                    transcribe("http://127.0.0.1:8787", case, 5.0)


if __name__ == "__main__":
    unittest.main()
