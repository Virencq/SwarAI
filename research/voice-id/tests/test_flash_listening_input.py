"""A matching digest alone must not qualify a clip for human listening."""
import hashlib
import io
import json
from pathlib import Path
import random
import sys
import tempfile
import unittest
from unittest.mock import patch
import wave

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))

from pack_flash_dispatch_pair import pack
from pack_flash_listening import phone_audio, read_manifest, render
from review_flash_listening import pair_review
from smoke_flash_preview import LINES, VOICES


def fixture_wav(samples=b"\x01\x00\x02\x00" * 60):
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
        wavs, _ = read_manifest(self.root)
        self.assertEqual(set(wavs), set(self.files))
        self.assertTrue(all(data == fixture_wav() for data in wavs.values()))

    def test_rejects_truncated_constant_or_extra_bytes_even_with_matching_hash(self):
        valid = fixture_wav()
        for sample in (valid[:-2], fixture_wav(bytes(240)), fixture_wav(b"\x2a\x00" * 120), valid + b"unexpected"):
            with self.subTest(sha256=hashlib.sha256(sample).hexdigest()):
                self.make_manifest(sample)
                with self.assertRaisesRegex(ValueError, "not suitable for listening"):
                    read_manifest(self.root)


    def test_rejects_odd_data_size_even_with_matching_hash_and_riff_size(self):
        wav = fixture_wav()
        pcm_size = int.from_bytes(wav[40:44], "little")
        wav = wav[:40] + (pcm_size + 1).to_bytes(4, "little") + wav[44:] + bytes(2)
        wav = wav[:4] + (len(wav) - 8).to_bytes(4, "little") + wav[8:]
        self.make_manifest(wav)
        with self.assertRaisesRegex(ValueError, "not suitable for listening: .*partial sample"):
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

    def test_seal_pair_keeps_the_two_opposite_actions_out_of_the_listening_page(self):
        def synthesize(_, _path, payload, _label):
            broken = "टूटी" in payload["text"]
            return fixture_wav((b"\x01\x00" if broken else b"\x02\x00") * 120), .005, 1
        with patch("pack_flash_dispatch_pair.validated_preview_wav", side_effect=synthesize) as synth:
            with patch("pack_flash_dispatch_pair.phone_audio", side_effect=lambda src, faster: src):
                pack(8787, self.root / "seal", compare_seal=True)
        self.assertEqual(synth.call_count, 2)
        key = json.loads((self.root / "seal/key.json").read_text(encoding="utf-8"))
        self.assertEqual(key["comparison"], "seal_instruction")
        actions = {row["variant"]: row["expected_action"] for row in key["clips"]}
        self.assertEqual(actions, {"broken": "Do not accept if the seal is broken.",
                                   "intact": "Accept if the seal is intact."})
        page = (self.root / "seal/listen.html").read_text(encoding="utf-8")
        for clip in key["clips"]:
            self.assertNotIn(clip["script"], page)
            self.assertNotIn(clip["expected_action"], page)
        self.assertIn("flash-listening-notes.json", page)

    def test_gst_pair_keeps_amount_and_tax_treatment_in_the_private_key(self):
        def synthesize(_, _path, payload, _label):
            self.assertEqual(payload["language"], "english_in")
            self.assertEqual(payload["voice"], "f1_female_natural")
            included = "includes GST" in payload["text"]
            return fixture_wav((b"\x01\x00" if included else b"\x02\x00") * 120), .005, 1
        with patch("pack_flash_dispatch_pair.validated_preview_wav", side_effect=synthesize) as synth:
            with patch("pack_flash_dispatch_pair.phone_audio", side_effect=lambda src, faster: src):
                pack(8787, self.root / "gst", compare_gst=True)
        self.assertEqual(synth.call_count, 2)
        key = json.loads((self.root / "gst/key.json").read_text(encoding="utf-8"))
        self.assertEqual(key["comparison"], "gst_treatment")
        self.assertEqual({row["expected_amount_inr"] for row in key["clips"]}, {18750})
        self.assertEqual({row["expected_tax"] for row in key["clips"]},
                         {"GST is already included.", "GST will be added separately."})
        page = (self.root / "gst/listen.html").read_text(encoding="utf-8")
        self.assertIn("what happens to GST", page)
        for row in key["clips"]:
            self.assertNotIn(row["script"], page)
            self.assertNotIn(row["expected_tax"], page)
        self.assertNotIn("18750", page)

    def test_dimensions_pair_keeps_the_swapped_axes_and_unit_in_the_private_key(self):
        def synthesize(_, _path, payload, _label):
            self.assertEqual(payload["language"], "hinglish_in")
            self.assertEqual(payload["voice"], "f1_female_natural")
            shorter = "लंबाई एक" in payload["text"]
            return fixture_wav((b"\x01\x00" if shorter else b"\x02\x00") * 120), .005, 1
        with patch("pack_flash_dispatch_pair.validated_preview_wav", side_effect=synthesize) as synth:
            with patch("pack_flash_dispatch_pair.phone_audio", side_effect=lambda src, faster: src):
                pack(8787, self.root / "dimensions", compare_dimensions=True)
        self.assertEqual(synth.call_count, 2)
        key = json.loads((self.root / "dimensions/key.json").read_text(encoding="utf-8"))
        self.assertEqual(key["comparison"], "ordered_dimensions")
        self.assertEqual({(r["expected_length"], r["expected_width"], r["expected_unit"])
                          for r in key["clips"]}, {("1.5", "2.5", "mm"), ("2.5", "1.5", "mm")})
        page = (self.root / "dimensions/listen.html").read_text(encoding="utf-8")
        self.assertIn("Write the length, width and unit", page)
        self.assertNotIn("ordered_dimensions", page)
        for row in key["clips"]:
            self.assertNotIn(row["script"], page)
        with self.assertRaisesRegex(ValueError, "not a combination"):
            pack(8787, self.root / "invalid-dimensions", compare_gst=True, compare_dimensions=True)
        self.assertFalse((self.root / "invalid-dimensions").exists())

    def test_callback_pair_keeps_both_exact_numbers_in_the_private_key(self):
        def synthesize(base, _path, payload, _label):
            self.assertEqual(base, "http://127.0.0.1:8787")
            self.assertEqual(payload["language"], "english_in")
            self.assertEqual(payload["voice"], "f1_female_natural")
            tail_first = "0106" in payload["text"]
            return fixture_wav((b"\x01\x00" if tail_first else b"\x02\x00") * 120), .005, 1

        with patch("pack_flash_dispatch_pair.validated_preview_wav", side_effect=synthesize) as synth:
            with patch("pack_flash_dispatch_pair.phone_audio", side_effect=lambda src, faster: src):
                pack(8787, self.root / "callback", compare_callback=True)
        self.assertEqual(synth.call_count, 2)
        key = json.loads((self.root / "callback/key.json").read_text(encoding="utf-8"))
        self.assertEqual(key["comparison"], "callback_digits")
        self.assertEqual({r["expected_callback"] for r in key["clips"]}, {"+12025550106", "+12025550160"})
        page = (self.root / "callback/listen.html").read_text(encoding="utf-8")
        self.assertIn("including the plus and country code", page)
        self.assertIn("Do not dial either number", page)
        for row in key["clips"]:
            self.assertNotIn(row["script"], page)
            self.assertNotIn(row["expected_callback"], page)
        with self.assertRaisesRegex(ValueError, "not a combination"):
            pack(8787, self.root / "invalid-callback", compare_dimensions=True, compare_callback=True)
        self.assertFalse((self.root / "invalid-callback").exists())

    def test_crore_pair_keeps_exact_rupee_amounts_in_private_key(self):
        def synthesize(base, _path, payload, _label):
            self.assertEqual(base, "http://127.0.0.1:8787")
            self.assertEqual(payload["language"], "hinglish_in")
            self.assertEqual(payload["voice"], "f1_female_natural")
            frame = bytes((1 if "2.5Cr" in payload["text"] else 2, 0))
            return fixture_wav(frame * 120), .005, 1

        with patch("pack_flash_dispatch_pair.validated_preview_wav", side_effect=synthesize) as synth:
            with patch("pack_flash_dispatch_pair.phone_audio", side_effect=lambda src, faster: src):
                pack(8787, self.root / "crore", compare_crore=True)
        self.assertEqual(synth.call_count, 2)
        key = json.loads((self.root / "crore/key.json").read_text(encoding="utf-8"))
        self.assertEqual(key["comparison"], "crore_amount")
        self.assertEqual({row["expected_amount_inr"] for row in key["clips"]}, {25000000, 250000000})
        page = (self.root / "crore/listen.html").read_text(encoding="utf-8")
        self.assertIn("Write the exact quoted amount and its currency", page)
        for row in key["clips"]:
            self.assertNotIn(row["script"], page)
            self.assertNotIn(row["variant"], page)
            self.assertNotIn(str(row["expected_amount_inr"]), page)
        with self.assertRaisesRegex(ValueError, "not a combination"):
            pack(8787, self.root / "invalid-crore", compare_callback=True, compare_crore=True)
        self.assertFalse((self.root / "invalid-crore").exists())

    def test_pace_and_seal_cannot_be_combined(self):
        with self.assertRaisesRegex(ValueError, "Choose either"):
            pack(8787, self.root / "invalid", compare_pace=True, compare_seal=True)
        self.assertFalse((self.root / "invalid").exists())

    def test_phone_conversion_rejects_constant_pcm_even_when_ffmpeg_returns_frames(self):
        for pcm in (bytes(240), b"\x2a\x00" * 120, b"\xff\xff" * 120, b"\x01\x00"):
            with self.subTest(first_sample=pcm[:2], size=len(pcm)):
                with patch("pack_flash_listening.subprocess.check_output",
                           side_effect=[b"mulaw", pcm]) as ffmpeg:
                    with self.assertRaisesRegex(ValueError, "no varying PCM"):
                        phone_audio(fixture_wav())
                self.assertEqual(ffmpeg.call_args_list[0].kwargs["input"], fixture_wav())
                self.assertIn("pipe:0", ffmpeg.call_args_list[0].args[0])

    def test_pack_converts_the_snapshotted_inputs_if_files_change_after_validation(self):
        self.make_manifest(fixture_wav())
        seen = []
        def convert(samples):
            seen.append(samples)
            for name in self.files:
                (self.root / name).write_bytes(b"after validation")
            return fixture_wav(bytes((len(seen), 0)) * 120)
        out = self.root / "snapshot-pack"
        with patch("pack_flash_listening.phone_audio", side_effect=convert):
            render(self.root, out, random.Random(3))
        self.assertEqual(seen, [fixture_wav()] * 12)
        key = json.loads((out / "key.json").read_text(encoding="utf-8"))
        self.assertEqual({entry["source_sha256"] for entry in key["clips"]},
                         {hashlib.sha256(fixture_wav()).hexdigest()})

    def test_identical_phone_audio_is_not_presented_as_distinct_voices(self):
        self.make_manifest(fixture_wav())
        out = self.root / "identical-pack"
        with patch("pack_flash_listening.phone_audio", return_value=fixture_wav()):
            with self.assertRaisesRegex(ValueError, "identical phone audio"):
                render(self.root, out, random.Random(3))
        self.assertFalse(out.exists())

    def test_rejects_identical_phone_audio_in_two_language_sets(self):
        self.make_manifest(fixture_wav())
        out = self.root / "cross-language-pack"
        # Each group still has four distinct clips; only the first clip
        # of the second language repeats one from the first language.
        values = (1, 2, 3, 4, 1, 6, 7, 8, 9, 10, 11, 12)
        with patch("pack_flash_listening.phone_audio",
                   side_effect=[fixture_wav(bytes((i, 0)) * 120) for i in values]):
            with self.assertRaisesRegex(ValueError, "identical phone audio"):
                render(self.root, out, random.Random(3))
        self.assertFalse(out.exists())

    def test_review_rejects_repeated_phone_audio_even_with_matching_pack_id(self):
        self.make_manifest(fixture_wav())
        out = self.root / "review-pack"
        with patch("pack_flash_listening.phone_audio",
                   side_effect=[fixture_wav(bytes((i, 0)) * 120) for i in range(1, 13)]):
            render(self.root, out, random.Random(3))
        key = json.loads((out / "key.json").read_text(encoding="utf-8"))
        results = {"schema": 1, "pack": key["pack"],
                   "responses": [{"id": clip["id"], "heard": "Fixture.", "naturalness": 3}
                                 for clip in key["clips"]],
                   "sets": [{"id": letter, "distinct": "unsure", "notes": ""} for letter in "ABC"]}
        self.assertEqual(pair_review(key, results)["assessment"], "human_review_required")
        key["clips"][4]["phone_pcm_sha256"] = key["clips"][0]["phone_pcm_sha256"]
        body = json.dumps(key["clips"], sort_keys=True, ensure_ascii=False).encode("utf-8")
        key["pack"] = results["pack"] = hashlib.sha256(body).hexdigest()
        with self.assertRaisesRegex(ValueError, "identical phone audio"):
            pair_review(key, results)
