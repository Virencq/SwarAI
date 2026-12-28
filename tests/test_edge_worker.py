"""Protocol smoke using a fake engine, not a claim of real voice accuracy."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
import wave

ROOT = Path(__file__).resolve().parents[1]
CORPUS = json.loads((ROOT / "tests/fixtures/multilingual_tts.json").read_text(encoding="utf-8"))
WORKER = ROOT / "runtime/mithi_edge_worker.py"
LANGUAGES = [code for code in CORPUS if "-" not in code]


class WorkerTests(unittest.TestCase):
    def test_one_checkpoint_handles_all_languages_and_two_voices(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            marker = root / "loads"
            (root / "config.json").write_text(json.dumps(dict(languages=LANGUAGES, voices=["charvi","satvik"],sample_rate=24000)), encoding="utf-8")
            (root / "torch.py").write_text("def set_num_threads(n): pass\ndef set_num_interop_threads(n): pass\n", encoding="utf-8")
            (root / "run.py").write_text('''import os, wave
class Mithi:
    def __init__(self, device):
        assert device == "cpu"
        with open(os.environ["SWARAI_TEST_LOAD_MARKER"], "a") as f:
            f.write("load\\n")
    def synthesize(self, text, lang, voice):
        assert text and lang and voice
        return b"\\x01\\x00" * 480
    def save(self, result, output):
        with wave.open(output, "wb") as f:
            f.setnchannels(1)
            f.setsampwidth(2)
            f.setframerate(24000)
            f.writeframes(result)
''', encoding="utf-8")
            requests = []
            for lang in LANGUAGES:
                for voice in ("charvi", "satvik"):
                    requests.append(dict(text=CORPUS[lang], language=lang, voice=voice,
                                         output_path=str(root/f"{lang}-{voice}.wav")))
            bad = dict(requests[0], language="as", output_path=str(root/"invalid.wav"))
            requests.insert(3, bad)
            env = dict(os.environ, SWARAI_TEST_LOAD_MARKER=str(marker), PYTHONUTF8="1")
            result = subprocess.run([sys.executable,str(WORKER),str(root),"2","mithi-edge"],
                                    input="".join(json.dumps(r)+"\n" for r in requests),
                                    encoding="utf-8",capture_output=True,env=env,timeout=15,check=True)
            replies = [json.loads(line) for line in result.stdout.splitlines()]
            self.assertEqual(replies[0],{"ready":True})
            self.assertEqual(len(replies),len(requests)+1)
            self.assertFalse(replies[4]["ok"])
            self.assertEqual(marker.read_text().splitlines(),["load"])
            self.assertFalse((root/"invalid.wav").exists())
            for request, reply in zip(requests, replies[1:]):
                if request["language"]=="as": continue
                self.assertTrue(reply["ok"])
                with wave.open(request["output_path"],"rb") as f:
                    self.assertEqual((f.getnchannels(),f.getsampwidth(),f.getframerate(),f.getnframes()),(1,2,24000,480))

    def test_pack_missing_required_languages_rejected_before_model_import(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            (root/"config.json").write_text('{"languages":["en"],"voices":["charvi","satvik"],"sample_rate":24000}')
            result=subprocess.run([sys.executable,str(WORKER),str(root),"2","mithi-edge"],
                                  capture_output=True,timeout=15)
            self.assertEqual(result.returncode,3)
            self.assertNotIn(b'"ready"',result.stdout)


if __name__ == "__main__":
    unittest.main()
