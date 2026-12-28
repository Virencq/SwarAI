"""The local paragraph comparison must not rewrite text or replay into an old folder."""
import io
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
import wave

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
from probe_flash_paragraphs import CASES, compare_sentences


def wav():
    buf = io.BytesIO()
    with wave.open(buf, "wb") as sound:
        sound.setparams((1, 2, 24000, 0, "NONE", "not compressed"))
        sound.writeframes(b"\x01\x00\x02\x00" * 60)
    return buf.getvalue()


def health():
    return (200, "application/json", b'{"tts_flash_preview_configured":true,"tts_product_ready":false}')


class ParagraphCompareTest(unittest.TestCase):
    def test_single_language_has_exact_sentence_content_and_audio_gaps(self):
        sent = []
        fixture = wav()

        def request(base, route, data=None):
            self.assertEqual(base, "http://127.0.0.1:18789")
            if route == "/health":
                return health()
            self.assertEqual(route, "/v1/audio/speech/flash-preview")
            self.assertEqual(data["voice"], "f1_female_natural")
            sent.append((data["language"], data["text"]))
            return (200, "audio/wav", fixture)

        def convert(args, *, check):
            self.assertTrue(check)
            Path(args[-1]).write_bytes(b"fixture phone copy")

        with TemporaryDirectory() as d, patch("probe_flash_paragraphs.request", side_effect=request), patch(
            "probe_flash_paragraphs.subprocess.run", side_effect=convert
        ):
            target = Path(d) / "fresh"
            compare_sentences(target, 18789, "hinglish_in")
            report = json.loads((target / "render.json").read_text(encoding="utf-8"))
            pair, = report["pairs"]
            parts = pair["split_parts"]
            full, _ = CASES["hinglish_in"]
            self.assertEqual(" ".join(parts), full)
            self.assertEqual(sent, [("english_in", "The delivery note is ready."), ("hinglish_in", full)]
                             + [("hinglish_in", part) for part in parts])
            self.assertEqual((target / "hinglish_in-closing.wav").read_bytes(), fixture)
            with wave.open(str(target / "hinglish_in-joined.wav"), "rb") as audio:
                self.assertEqual(audio.getnframes(), 120 * len(parts) + 4800 * (len(parts) - 1))

    def test_existing_directory_never_sends_speech_request(self):
        with TemporaryDirectory() as d, patch("probe_flash_paragraphs.request", return_value=health()) as request:
            with self.assertRaises(FileExistsError):
                compare_sentences(Path(d), 18789)
            request.assert_called_once_with("http://127.0.0.1:18789", "/health")


if __name__ == "__main__":
    unittest.main()
