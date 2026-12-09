"""Unit tests for the dependency-free STT evaluation helpers."""
import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parents[1] / "tools"))
from evaluate_stt import error_counts, load_cases, normalize_text, summarize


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


if __name__ == "__main__":
    unittest.main()
