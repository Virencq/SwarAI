"""Check the same pinned-file validation used by preflight and worker startup."""

import hashlib
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

WORKER = Path(__file__).resolve().parents[1] / "runtime/mithi_flash_worker.py"
spec = importlib.util.spec_from_file_location("flash_asset_worker", WORKER)
worker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(worker)


class FlashAssetTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        path = Path(self.tmp.name).resolve()
        self.root = path / "pack"
        self.root.mkdir()
        (self.root / "indic_encoder").mkdir()
        self.manifest = path / "manifest.json"
        self.runner = b"raise AssertionError('preflight must not execute this source')\n"
        files = {"run.py": self.runner, "indic_encoder/config.json": b'{"fixture":true}'}
        for name, data in files.items():
            (self.root / name).write_bytes(data)
        self.manifest.write_text(json.dumps({"revision": "local-fixture", "files": [
            [name, len(data), hashlib.sha256(data).hexdigest()] for name, data in files.items()
        ]}), encoding="utf-8")

    def test_good_pack_returns_bytes_without_executing_runner(self):
        self.assertEqual(worker.verify_assets(self.root, self.manifest), ("local-fixture", 2, self.runner))

    def test_missing_encoder_file_and_wrong_length_name_the_file(self):
        config = self.root / "indic_encoder/config.json"
        config.unlink()
        with self.assertRaisesRegex(ValueError, "missing Flash assets: indic_encoder/config.json"):
            worker.verify_assets(self.root, self.manifest)
        config.write_bytes(b"{}")
        with self.assertRaisesRegex(ValueError, "size mismatch: indic_encoder/config.json"):
            worker.verify_assets(self.root, self.manifest)

    def test_same_length_change_fails_checksum(self):
        (self.root / "run.py").write_bytes(self.runner.replace(b"must not", b"do never"))
        with self.assertRaisesRegex(ValueError, "checksum failed: run.py"):
            worker.verify_assets(self.root, self.manifest)

    def test_command_reports_incomplete_download_without_importing_dependencies(self):
        command = subprocess.run([sys.executable, "-S", str(WORKER), "--check-assets", str(self.root)],
                                 capture_output=True, text=True, check=False)
        self.assertEqual(command.returncode, 3)
        self.assertIn("missing Flash assets", command.stderr)
        self.assertFalse(command.stdout)


    def test_runtime_command_rejects_invalid_assets_before_loading_dependencies(self):
        result = subprocess.run(
            [sys.executable, "-S", str(WORKER), "--check-runtime", str(self.root)],
            input="", capture_output=True, text=True, check=False,
        )
        self.assertEqual(result.returncode, 3)
        self.assertIn("missing Flash assets", result.stderr)
        self.assertNotIn("ModuleNotFoundError", result.stderr)
        self.assertFalse(result.stdout)

    def test_frontend_check_uses_hindi_english_and_mixed_script(self):
        calls = []

        def phonemes(text, lang):
            calls.append((text, lang))
            return text, "ɦa"

        worker.check_preview_frontend(phonemes)
        self.assertEqual([lang for _, lang in calls], ["hi", "en", "hi"])
        self.assertIn("ऑर्डर", calls[0][0])
        self.assertNotIn("पहले", calls[1][0])
        self.assertIn("पहले", calls[2][0])
        self.assertIn("check", calls[2][0])

    def test_frontend_check_names_empty_or_failed_pronunciation(self):
        for result in (" .?!", OSError("fixture pronunciation library failure")):
            def phonemes(text, lang):
                if lang == "en":
                    if isinstance(result, OSError):
                        raise result
                    return text, result
                return text, "ɦa"

            with self.subTest(result=result):
                with self.assertRaisesRegex(RuntimeError, "check failed for Indian English"):
                    worker.check_preview_frontend(phonemes)
