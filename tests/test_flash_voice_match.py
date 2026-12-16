"""Voice identity rounds keep the answers private and avoid obvious cues."""
from collections import defaultdict
from copy import deepcopy
import hashlib
import json
import os
from pathlib import Path
import random
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))

import io
import struct
import wave

from pack_flash_voice_match import FULL_LANGUAGE_PAIRS, active_rms, build_full_pairing, build_pairing, level_match, render
from review_flash_listening import pair_voice_matches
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

    @unittest.skipUnless(os.environ.get("SWARAI_CHROMIUM"), "requires local Chromium and Playwright")
    def test_browser_does_not_count_seeking_as_full_playback(self):
        from playwright.sync_api import sync_playwright

        def short_test_clip(data):
            sample = hashlib.sha256(data).digest()[:2]
            stream = io.BytesIO()
            with wave.open(stream, "wb") as wav:
                wav.setparams((1, 2, 8000, 0, "NONE", "not compressed"))
                wav.writeframes((sample + b"\x00\x00") * 1600)
            return stream.getvalue()

        with patch("pack_flash_voice_match.read_manifest", return_value=(self.wavs, DEFAULT_CORPUS)), \
             patch("pack_flash_voice_match.phone_audio", side_effect=short_test_clip):
            render(Path("."), self.out, random.Random(7))
        with sync_playwright() as p:
            browser = p.chromium.launch(executable_path=os.environ["SWARAI_CHROMIUM"])
            page = browser.new_page(offline=True, viewport={"width": 320, "height": 720})
            page.goto((self.out / "listen.html").as_uri())
            for field in page.locator("select").all():
                field.select_option("unsure")
            page.evaluate("""async () => {
                const clips = [...document.querySelectorAll('audio')];
                for (const [index, clip] of clips.entries()) {
                    const loaded = new Promise(resolve => clip.addEventListener('loadedmetadata', resolve, {once:true}));
                    clip.preload = 'metadata';
                    clip.load();
                    await loaded;
                    clip.currentTime = index === 0 ? clip.duration - .10 : 0;
                    const ended = new Promise(resolve => clip.addEventListener('ended', resolve, {once:true}));
                    await clip.play();
                    await ended;
                }
            }""")
            button = page.get_by_role("button", name="Download voice matches")
            button.click()
            self.assertIn("Finish listening to Round 1 clip A", page.locator("#status").inner_text())
            self.assertTrue(page.locator("audio").first.evaluate("clip => clip === document.activeElement"))
            page.locator("audio").first.evaluate("""async clip => {
                clip.currentTime = 0;
                const ended = new Promise(resolve => clip.addEventListener('ended', resolve, {once:true}));
                await clip.play();
                await ended;
            }""")
            with page.expect_download() as download:
                button.click()
            answers = json.loads(download.value.path().read_text(encoding="utf-8"))
            key = json.loads((self.out / "key.json").read_text(encoding="utf-8"))
            self.assertEqual(answers["pack"], key["pack"])
            self.assertEqual([x["choice"] for x in answers["answers"]], ["unsure"] * 4)
            browser.close()

    def test_reference_positions_are_balanced_within_each_gender(self):
        for seed in range(100):
            for full in (False, True):
                with self.subTest(seed=seed, full=full):
                    build = build_full_pairing if full else build_pairing
                    groups = defaultdict(list)
                    targets = defaultdict(set)
                    for _, reference, query, voice, _, side in build(random.Random(seed)):
                        groups[(voice[0], reference if full else None, query if full else None)].append(side)
                        targets[voice].add(side)
                    self.assertEqual(len(groups), 6 if full else 2)
                    for sides in groups.values():
                        self.assertCountEqual(sides, ["A", "B"])
                    if full:
                        self.assertTrue(all(sides == {"A", "B"} for sides in targets.values()))

    def matched_key(self, *, full=False):
        with patch("pack_flash_voice_match.read_manifest", return_value=(self.wavs, DEFAULT_CORPUS)), \
             patch("pack_flash_voice_match.phone_audio", side_effect=lambda src: hashlib.sha256(src).digest()):
            render(Path("."), self.out, random.Random(7), full=full)
        key = json.loads((self.out / "key.json").read_text(encoding="utf-8"))
        answers = [{"round": r["round"], "choice": r["correct"]} for r in key["rounds"]]
        return key, {"schema": key["schema"], "pack": key["pack"], "answers": answers}

    def test_review_keeps_unsure_and_does_not_approve_a_voice(self):
        key, results = self.matched_key()
        results["answers"][0]["choice"] = "unsure"
        old_choice = results["answers"][1]["choice"]
        results["answers"][1]["choice"] = "B" if old_choice == "A" else "A"
        results["answers"].reverse()
        report = pair_voice_matches(key, results)
        self.assertEqual(report["assessment"], "human_review_required")
        self.assertEqual([row["result"] for row in report["rounds"]], ["unsure", "different", "match", "match"])

    def test_review_keeps_male_confusion_separate_from_female_matches(self):
        key, results = self.matched_key(full=True)
        for row, answer in zip(key["rounds"], results["answers"], strict=True):
            if not row["clips"]["X"]["voice"].startswith("m"):
                continue
            if row["clips"]["X"]["voice"] == VOICES[2]:
                answer["choice"] = "unsure"
            else:
                answer["choice"] = "B" if row["correct"] == "A" else "A"
        report = pair_voice_matches(key, results)
        self.assertEqual(report["by_voice_pair"], [
            {"voices": list(VOICES[:2]), "match": 6, "different": 0, "unsure": 0},
            {"voices": list(VOICES[2:]), "match": 0, "different": 3, "unsure": 3},
        ])
        self.assertIsNone(report["key_level_matching"])
        self.assertEqual(report["assessment"], "human_review_required")

    def test_review_rejects_wrong_pack_and_duplicate_incomplete_or_invalid_answers(self):
        key, results = self.matched_key()
        for bad in (
            dict(results, pack="0" * 64),
            dict(results, answers=results["answers"][:-1]),
            dict(results, answers=results["answers"][1:] + [results["answers"][1]]),
            dict(results, answers=[dict(results["answers"][0], choice="C"), *results["answers"][1:]]),
        ):
            with self.assertRaises(ValueError):
                pair_voice_matches(key, bad)

    def test_review_validates_voice_mapping_even_with_recomputed_hash(self):
        key, results = self.matched_key()
        damaged = deepcopy(key)
        row = damaged["rounds"][0]
        row["clips"]["X"]["language"] = row["clips"]["A"]["language"]
        damaged["pack"] = hashlib.sha256(json.dumps(damaged["rounds"], sort_keys=True).encode()).hexdigest()
        with self.assertRaisesRegex(ValueError, "inconsistent voice contrast"):
            pair_voice_matches(damaged, dict(results, pack=damaged["pack"]))

    def test_rejects_unmatched_text_corpus_and_duplicate_phone_audio(self):
        with patch("pack_flash_voice_match.read_manifest", return_value=(self.wavs, "meaning-v1")):
            with self.assertRaisesRegex(ValueError, "same script"):
                render(Path("."), self.out, random.Random(7))
        with patch("pack_flash_voice_match.read_manifest", return_value=(self.wavs, DEFAULT_CORPUS)), \
             patch("pack_flash_voice_match.phone_audio", return_value=b"identical"):
            with self.assertRaisesRegex(ValueError, "identical phone audio"):
                render(Path("."), self.out, random.Random(7))
        self.assertFalse(self.out.exists())


    def test_builder_rejects_identical_phone_audio_across_unrelated_rounds(self):
        # Every round stays within one gender. These two never share a round.
        female = f"hindi_in:{VOICES[2]}".encode()
        male = f"english_in:{VOICES[0]}".encode()
        def convert(data):
            return b"same phone bytes" if data in (female, male) else hashlib.sha256(data).digest()
        with patch("pack_flash_voice_match.read_manifest", return_value=(self.wavs, DEFAULT_CORPUS)), \
             patch("pack_flash_voice_match.phone_audio", side_effect=convert):
            with self.assertRaisesRegex(ValueError, "identical phone audio"):
                render(Path("."), self.out, random.Random(7), full=True)
        self.assertFalse(self.out.exists())

    def test_reviewer_rejects_cross_round_collision_even_with_recomputed_pack(self):
        key, results = self.matched_key(full=True)
        clips = [clip for row in key["rounds"] for clip in row["clips"].values()]
        female_hash = next(c["phone_sha256"] for c in clips
                           if (c["language"], c["voice"]) == ("hindi_in", VOICES[2]))
        for clip in clips:
            if (clip["language"], clip["voice"]) == ("english_in", VOICES[0]):
                clip["phone_sha256"] = female_hash
        for row in key["rounds"]:
            self.assertEqual(len({c["phone_sha256"] for c in row["clips"].values()}), 3)
        tag = hashlib.sha256(json.dumps(key["rounds"], sort_keys=True).encode()).hexdigest()
        with self.assertRaisesRegex(ValueError, "identical phone audio"):
            pair_voice_matches(dict(key, pack=tag), dict(results, pack=tag))

    def test_reviewer_rejects_conflicting_hashes_for_one_repeated_clip(self):
        for field in ("source_sha256", "phone_sha256"):
            self.out = Path(self.temp.name) / field
            key, results = self.matched_key(full=True)
            key["rounds"][0]["clips"]["A"][field] = "0" * 64
            tag = hashlib.sha256(json.dumps(key["rounds"], sort_keys=True).encode()).hexdigest()
            with self.assertRaisesRegex(ValueError, "different hashes for the same clip"):
                pair_voice_matches(dict(key, pack=tag), dict(results, pack=tag))

    def test_full_rounds_cover_every_voice_and_language_pair(self):
        key, results = self.matched_key(full=True)
        self.assertEqual(key["schema"], 2)
        results["answers"][0]["choice"] = "unsure"
        report = pair_voice_matches(key, results)
        self.assertEqual(report["assessment"], "human_review_required")
        self.assertEqual(report["rounds"][0]["result"], "unsure")
        for ref, target in FULL_LANGUAGE_PAIRS:
            subset = [r for r in report["rounds"] if (r["reference_language"], r["target_language"]) == (ref, target)]
            self.assertCountEqual([r["target_voice"] for r in subset], VOICES)
            self.assertEqual(sorted(r["correct_reference"] for r in subset), ["A", "A", "B", "B"])
        for voice in VOICES:
            self.assertEqual({r["correct_reference"] for r in report["rounds"] if r["target_voice"] == voice}, {"A", "B"})
        page = (self.out / "listen.html").read_text(encoding="utf-8")
        self.assertEqual(page.count("<fieldset>"), 12)
        self.assertIn("schema: 2", page)
        for secret in (*VOICES, *LINES, *LINES.values()):
            self.assertNotIn(secret, page)

    def test_full_review_rejects_incomplete_version_mismatch_and_duplicated_pair(self):
        key, results = self.matched_key(full=True)
        for bad in (dict(results, schema=1), dict(results, answers=results["answers"][:-1])):
            with self.assertRaises(ValueError):
                pair_voice_matches(key, bad)
        damaged = deepcopy(key)
        damaged["rounds"][1] = dict(damaged["rounds"][0], round="2")
        damaged["pack"] = hashlib.sha256(json.dumps(damaged["rounds"], sort_keys=True).encode()).hexdigest()
        with self.assertRaisesRegex(ValueError, "inconsistent voice contrast"):
            pair_voice_matches(damaged, dict(results, pack=damaged["pack"]))

class LevelMatchingTest(unittest.TestCase):
    def make_phone(self, samples):
        buffer = io.BytesIO()
        with wave.open(buffer, "wb") as stream:
            stream.setparams((1, 2, 8000, 0, "NONE", "not compressed"))
            stream.writeframes(struct.pack(f"<{len(samples)}h", *samples))
        return buffer.getvalue()

    def unpack(self, audio):
        with wave.open(io.BytesIO(audio)) as stream:
            frames = stream.getnframes()
            return struct.unpack(f"<{frames}h", stream.readframes(frames))

    def test_attenuation_reduces_level_clues_without_changing_duration_or_silence(self):
        quiet = [0] * 160 + [400, -400] * 160
        loud = [1600, -1600] * 160 + [0] * 320
        levels = level_match({"quiet": self.make_phone(quiet), "loud": self.make_phone(loud)})
        actual_quiet, actual_loud = self.unpack(levels["quiet"]), self.unpack(levels["loud"])
        self.assertEqual(actual_quiet, tuple(quiet))
        self.assertEqual(actual_loud, tuple([400, -400] * 160 + [0] * 320))
        self.assertEqual(active_rms(actual_loud), active_rms(actual_quiet))

    def test_silent_clip_does_not_make_all_clips_silent(self):
        with self.assertRaisesRegex(ValueError, "silent"):
            level_match({"silent": self.make_phone([0] * 320)})
