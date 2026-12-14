"""A matching digest alone must not qualify a clip for human listening."""
import hashlib
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch
import wave

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))

from pack_flash_dispatch_pair import pack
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


    def test_pace_pair_generates_one_utterance_and_keeps_the_key_private(self):
        full = fixture_wav()
        with patch("pack_flash_dispatch_pair.validated_preview_wav", return_value=(full, .005, 1)) as synth:
            with patch("pack_flash_dispatch_pair.phone_audio",
                       side_effect=lambda _, faster: fixture_wav(b"\x01\x00" * (100 if faster else 120))):
                pack(8787, self.root / "pace", compare_pace=True)
        synth.assert_called_once()
        key = json.loads((self.root / "pace/key.json").read_text(encoding="utf-8"))
        self.assertEqual(key["comparison"], "pace_1.00_vs_1.08")
        self.assertEqual({r["variant"] for r in key["clips"]}, {"normal", "faster"})
        self.assertEqual({r["full_wav_sha256"] for r in key["clips"]}, {hashlib.sha256(full).hexdigest()})
        self.assertEqual(len({r["phone_wav_sha256"] for r in key["clips"]}), 2)
        page = (self.root / "pace/listen.html").read_text(encoding="utf-8")
        self.assertNotIn(key["clips"][0]["script"], page)
        self.assertNotIn("pace_1.00_vs_1.08", page)
