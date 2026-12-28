import io
from pathlib import Path
import struct
import sys
import unittest
import wave

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
from audit_flash_audio_levels import wave_levels


def wav_of(*samples):
    output = io.BytesIO()
    with wave.open(output, "wb") as wav:
        wav.setparams((1, 2, 8000, 0, "NONE", "not compressed"))
        wav.writeframes(struct.pack("<" + "h" * len(samples), *samples))
    return output.getvalue()


class FlashAudioLevelTests(unittest.TestCase):
    def test_reports_peak_and_whole_clip_rms_separately(self):
        result = wave_levels(wav_of(0, 16384, -16384, 0))
        self.assertEqual(result["sample_rate"], 8000)
        self.assertEqual(result["frames"], 4)
        self.assertEqual(result["peak_dbfs"], -6.02)
        self.assertEqual(result["whole_clip_rms_dbfs"], -9.03)
        self.assertEqual(result["full_scale_samples"], 0)

    def test_zero_signal_and_full_scale_are_not_rounded_into_a_claim(self):
        self.assertIsNone(wave_levels(wav_of(0, 0))["peak_dbfs"])
        self.assertIsNone(wave_levels(wav_of(0, 0))["whole_clip_rms_dbfs"])
        self.assertEqual(wave_levels(wav_of(-32768, 32767, 0))["full_scale_samples"], 2)
        with self.assertRaisesRegex(ValueError, "incomplete"):
            wave_levels(wav_of(1, -1)[:-1])
