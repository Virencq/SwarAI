import io
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
import wave

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import pack_flash_dispatch_pair as pairs


def phone_fixture(_wav, *, faster=False):
    buffer = io.BytesIO()
    with wave.open(buffer, "wb") as writer:
        writer.setparams((1, 2, 8000, 0, "NONE", "not compressed"))
        writer.writeframes(b"\x01\x00" * (800 if faster else 860))
    return buffer.getvalue()


class PacePairTests(unittest.TestCase):
    def test_each_locale_compares_two_speeds_of_one_take(self):
        for language in pairs.PACE_SCRIPTS:
            with self.subTest(language=language), TemporaryDirectory() as tmp:
                out = Path(tmp) / "pack"
                with patch.object(pairs, "validated_preview_wav", return_value=(b"one take", 0.1075, 1.0)) as render, \
                     patch.object(pairs, "phone_audio", side_effect=phone_fixture):
                    pairs.pack(8787, out, compare_pace=True, pace_language=language)
                render.assert_called_once()
                self.assertEqual(render.call_args.args[2]["language"], language)
                key = json.loads((out / "key.json").read_text(encoding="utf-8"))
                self.assertEqual(key["language"], language)
                audio = {entry["variant"]: entry for entry in key["clips"]}
                self.assertEqual(audio["normal"]["script"], audio["faster"]["script"])
                self.assertEqual(audio["normal"]["full_wav_sha256"], audio["faster"]["full_wav_sha256"])
                self.assertLess(audio["faster"]["phone_duration_s"], audio["normal"]["phone_duration_s"])
                self.assertNotIn(pairs.PACE_SCRIPTS[language], (out / "listen.html").read_text(encoding="utf-8"))

    def test_pace_locale_does_not_change_other_listening_checks(self):
        with TemporaryDirectory() as tmp, patch.object(pairs, "validated_preview_wav") as render:
            out = Path(tmp) / "pack"
            with self.assertRaisesRegex(ValueError, "--pace"):
                pairs.pack(8787, out, compare_gst=True, pace_language="hindi_in")
            with self.assertRaisesRegex(ValueError, "supported pace language"):
                pairs.pack(8787, out, compare_pace=True, pace_language="unknown")
            render.assert_not_called()
            self.assertFalse(out.exists())
