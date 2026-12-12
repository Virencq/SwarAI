import unittest
from pathlib import PurePosixPath, PureWindowsPath

from runtime.mithi_flash_worker import manifest_relative_names


class FlashAssetPathTests(unittest.TestCase):
    def test_manifest_uses_forward_slashes_on_linux_and_windows(self):
        for root in (PurePosixPath("/home/test/Flash assets"), PureWindowsPath(r"C:\SwarAI\Flash assets")):
            with self.subTest(root=root):
                actual = [root / "indic_encoder" / name for name in ("config.json", "old2new.npy")]
                self.assertEqual(manifest_relative_names(root, actual),
                                 {"indic_encoder/config.json", "indic_encoder/old2new.npy"})
