"""A matching digest alone must not qualify a clip for human listening."""
import hashlib
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
import wave

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))

from pack_flash_listening import read_manifest
from smoke_flash_preview import LINES, VOICES


def fixture_wav(samples=b"\x01\x00" * 120):
    output = io.BytesIO()
    with wave.open(output, "wb") as wav:
        wav.setparams((1, 2, 24000, 0, "NONE", "not compressed"))
        wav.writeframes(samples)
    return output.getvalue()


class FlashListeningInputTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.files = [f"{language}-{voice}.wav" for language in LINES for voice in VOICES]

    def make_manifest(self, first):
        rows = []
        for position, name in enumerate(self.files):
            data = first if position == 0 else fixture_wav()
            (self.root / name).write_bytes(data)
            rows.append({"file": name, "sha256": hashlib.sha256(data).hexdigest()})
        (self.root / "report.json").write_text(json.dumps(rows), encoding="utf-8")

    def test_accepts_complete_non_silent_inputs(self):
        self.make_manifest(fixture_wav())
        hashes, _ = read_manifest(self.root)
        self.assertEqual(set(hashes), set(self.files))

    def test_rejects_truncated_silent_or_extra_bytes_even_with_matching_hash(self):
        valid = fixture_wav()
        for sample in (valid[:-2], fixture_wav(bytes(240)), valid + b"unexpected"):
            with self.subTest(sha256=hashlib.sha256(sample).hexdigest()):
                self.make_manifest(sample)
                with self.assertRaisesRegex(ValueError, "not suitable for listening"):
                    read_manifest(self.root)
