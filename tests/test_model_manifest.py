"""Security and integrity tests for the dependency-free model manifest verifier."""
import hashlib
import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parents[1] / "tools"))
from verify_model_manifest import ManifestError, verify_model


class ModelManifestTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.base = Path(self.temp.name)
        self.model = self.base / "model"
        self.model.mkdir()
        self.manifest = self.base / "manifest.json"
        self.payload = b"small model fixture"
        (self.model / "weights.bin").write_bytes(self.payload)

    def write_manifest(self, entries):
        self.manifest.write_text(json.dumps({"version": 1, "files": entries}), encoding="utf-8")

    def entry(self, name="weights.bin", data=None):
        data = self.payload if data is None else data
        return {"path": name, "sha256": hashlib.sha256(data).hexdigest()}

    def test_accepts_matching_file(self):
        self.write_manifest([self.entry()])
        self.assertEqual(verify_model(self.model, self.manifest), [])

    def test_reports_missing_file(self):
        self.write_manifest([self.entry("absent.bin")])
        self.assertTrue(any("missing file" in e for e in verify_model(self.model, self.manifest)))

    def test_reports_changed_hash(self):
        self.write_manifest([self.entry(data=b"different")])
        self.assertTrue(any("SHA-256 mismatch" in e for e in verify_model(self.model, self.manifest)))

    def test_rejects_duplicate_entries(self):
        self.write_manifest([self.entry(), self.entry()])
        with self.assertRaisesRegex(ManifestError, "duplicate model path"):
            verify_model(self.model, self.manifest)

    def test_rejects_malformed_manifest_and_digest(self):
        self.manifest.write_text("{broken", encoding="utf-8")
        with self.assertRaisesRegex(ManifestError, "valid JSON"):
            verify_model(self.model, self.manifest)
        self.write_manifest([{"path": "weights.bin", "sha256": "bad"}])
        with self.assertRaisesRegex(ManifestError, "64 lowercase hex"):
            verify_model(self.model, self.manifest)

    def test_rejects_path_traversal(self):
        self.write_manifest([self.entry("../outside.bin")])
        with self.assertRaisesRegex(ManifestError, "unsafe model path"):
            verify_model(self.model, self.manifest)

    def test_rejects_windows_style_path(self):
        self.write_manifest([self.entry("folder\\\\weights.bin")])
        with self.assertRaisesRegex(ManifestError, "path is invalid"):
            verify_model(self.model, self.manifest)

    def test_rejects_boolean_version(self):
        self.manifest.write_text(json.dumps({"version": True, "files": [self.entry()]}), encoding="utf-8")
        with self.assertRaisesRegex(ManifestError, "version must be integer 1"):
            verify_model(self.model, self.manifest)

    def test_rejects_absolute_path(self):
        self.write_manifest([self.entry("/etc/passwd")])
        with self.assertRaisesRegex(ManifestError, "unsafe model path"):
            verify_model(self.model, self.manifest)

    def test_rejects_symlink(self):
        outside = self.base / "outside.bin"
        outside.write_bytes(self.payload)
        (self.model / "linked.bin").symlink_to(outside)
        self.write_manifest([self.entry("linked.bin")])
        self.assertTrue(any("symlink" in e for e in verify_model(self.model, self.manifest)))


if __name__ == "__main__":
    unittest.main()
