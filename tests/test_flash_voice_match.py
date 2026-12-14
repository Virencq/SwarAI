"""Voice identity rounds keep the answers private and avoid obvious cues."""
import hashlib
import json
from pathlib import Path
import random
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))

from pack_flash_voice_match import render
from smoke_flash_preview import DEFAULT_CORPUS, LINES, VOICES


class VoiceMatchTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.out = Path(self.temp.name) / "pack"
        self.wavs = {f"{lang}-{voice}.wav": f"{lang}:{voice}".encode() for lang in LINES for voice in VOICES}

    def test_rounds_are_balanced_cross_language_and_blind(self):
        with patch("pack_flash_voice_match.read_manifest", return_value=(self.wavs, DEFAULT_CORPUS)), \
             patch("pack_flash_voice_match.phone_audio", side_effect=lambda src: hashlib.sha256(src).digest()):
            render(Path("."), self.out, random.Random(7))
        key = json.loads((self.out / "key.json").read_text(encoding="utf-8"))
        page = (self.out / "listen.html").read_text(encoding="utf-8")
        self.assertEqual(sorted(r["correct"] for r in key["rounds"]), ["A", "A", "B", "B"])
        self.assertEqual({r["clips"]["X"]["voice"] for r in key["rounds"]}, set(VOICES))
        for row in key["rounds"]:
            a, b, x = (row["clips"][k] for k in "ABX")
            self.assertEqual(a["language"], b["language"])
            self.assertNotEqual(a["language"], x["language"])
            self.assertNotEqual(a["voice"], b["voice"])
            self.assertEqual(a["voice"][0], b["voice"][0])
            self.assertEqual(row["clips"][row["correct"]]["voice"], x["voice"])
        for secret in (*VOICES, *LINES, *LINES.values()):
            self.assertNotIn(secret, page)
        self.assertIn(key["pack"], page)

    def test_rejects_unmatched_text_corpus_and_duplicate_phone_audio(self):
        with patch("pack_flash_voice_match.read_manifest", return_value=(self.wavs, "meaning-v1")):
            with self.assertRaisesRegex(ValueError, "same script"):
                render(Path("."), self.out, random.Random(7))
        with patch("pack_flash_voice_match.read_manifest", return_value=(self.wavs, DEFAULT_CORPUS)), \
             patch("pack_flash_voice_match.phone_audio", return_value=b"identical"):
            with self.assertRaisesRegex(ValueError, "identical phone audio"):
                render(Path("."), self.out, random.Random(7))
        self.assertFalse(self.out.exists())
