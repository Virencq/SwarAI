"""Run the real Flash smoke CLI against controlled local HTTP fixtures."""

from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import io
import json
import os
import shutil
from pathlib import Path
import subprocess
import sys
from threading import Thread
import unittest
import wave


CLI = Path(__file__).resolve().parents[1] / "tools" / "smoke_flash_preview.py"


def make_wav(byte):
    with io.BytesIO() as buffer:
        with wave.open(buffer, "wb") as audio:
            audio.setparams((1, 2, 24000, 0, "NONE", "not compressed"))
            audio.writeframes(bytes([byte, 0]) * 240)
        return buffer.getvalue()


@contextmanager
def fixture_server(fault=None):
    class Handler(BaseHTTPRequestHandler):
        number = 0

        def log_message(self, *args):
            pass

        def send(self, status, content_type, body=b""):
            self.send_response(status)
            self.send_header("Content-Type", content_type)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            if self.path != "/health":
                return self.send(404, "text/plain")
            if fault == "redirect":
                self.send_response(302)
                self.send_header("Location", "/other-health")
                self.end_headers()
                return
            flags = {"tts_flash_preview_configured": True, "tts_product_ready": fault == "product-ready",
                     "tts_configured": False}
            self.send(200, "application/json", json.dumps(flags).encode())

        def do_POST(self):
            data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            if self.path == "/v1/audio/speech":
                return self.send(503, "application/json")
            if self.path != "/v1/audio/speech/flash-preview":
                return self.send(404, "text/plain")
            if data.get("style"):
                return self.send(501, "application/json")
            if data["language"] == "auto" or len(data["text"]) > 300:
                return self.send(400, "application/json")
            if data["language"] == "hinglish_in" and data["text"].isascii():
                return self.send(400, "application/json")
            type(self).number += 1
            n = type(self).number
            audio = make_wav(1 if fault == "identical" else n)
            if n == 2 and fault == "truncated":
                # The declared RIFF and data lengths still describe the original.
                audio = audio[:-6]
            elif n == 2 and fault == "invalid-data-size":
                # Valid RIFF size, but the data chunk claims more frames than are present.
                audio = audio[:40] + (500).to_bytes(4, "little") + audio[44:]
            self.send(200, "audio/wav", audio)

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        thread = Thread(target=server.serve_forever, kwargs={"poll_interval": 0.02}, daemon=True)
        thread.start()
        try:
            yield server.server_port
        finally:
            server.shutdown()
            thread.join()


class FlashSmokeTest(unittest.TestCase):
    def run_case(self, fault=None):
        from tempfile import TemporaryDirectory
        with TemporaryDirectory() as temp, fixture_server(fault) as port:
            out = Path(temp) / "evidence"
            env = {**os.environ, "http_proxy": "http://127.0.0.1:1",
                   "https_proxy": "http://127.0.0.1:1", "no_proxy": ""}
            run = subprocess.run(
                [sys.executable, "-O", str(CLI), "--port", str(port), "--out", str(out)],
                text=True, capture_output=True, timeout=10, env=env,
            )
            manifest = out / "report.json"
            if fault is None:
                self.assertEqual(run.returncode, 0, run.stderr)
                self.assertEqual(len(json.loads(manifest.read_text(encoding="utf-8"))), 12)
                self.assertEqual(len(list(out.glob("*.wav"))), 12)
                self.assertIn("First successful request observed", run.stdout)
                self.assertIn("not first audio", run.stdout)
            else:
                self.assertNotEqual(run.returncode, 0, (run.stdout, run.stderr))
                self.assertFalse(manifest.exists())
            return run.stderr

    def test_valid_matrix_under_optimized_python_without_proxy(self):
        self.run_case()

    def test_bad_pcm_is_rejected_without_success_manifest(self):
        self.assertIn("RIFF length", self.run_case("truncated"))
        self.assertIn("complete non-silent PCM", self.run_case("invalid-data-size"))
        self.assertIn("identical WAVs", self.run_case("identical"))

    def test_wrong_health_or_redirect_is_rejected(self):
        self.assertIn("preview-only TTS", self.run_case("product-ready"))
        self.assertIn("expected HTTP 200, received 302", self.run_case("redirect"))

    @unittest.skipUnless(shutil.which("ffmpeg"), "offline listening packs need FFmpeg")
    def test_all_listening_corpora_pair_only_with_own_keys(self):
        from tempfile import TemporaryDirectory
        with TemporaryDirectory() as temp, fixture_server() as port:
            root = Path(temp)
            outputs = {}
            for mode in ("comparison", "meaning-v1", "delivery-v2"):
                samples, pack = root / (mode + "-wav"), root / mode
                subprocess.run([sys.executable, str(CLI), "--port", str(port),
                                "--corpus", mode, "--out", str(samples)], check=True, capture_output=True)
                run = subprocess.run([sys.executable, str(CLI.with_name("pack_flash_listening.py")),
                                      "--smoke", str(samples), "--out", str(pack)],
                                     check=True, capture_output=True)
                self.assertEqual(run.returncode, 0)
                key = json.loads((pack / "key.json").read_text(encoding="utf-8"))
                html = (pack / "listen.html").read_text(encoding="utf-8")
                prompts = {row["expected"] for row in key["clips"]}
                self.assertEqual(len(prompts), 3 if mode == "comparison" else 12)
                self.assertFalse(any(prompt in html for prompt in prompts))
                self.assertEqual("read different lines" in html, mode != "comparison")
                if mode == "delivery-v2":
                    self.assertIn("अगर सील टूटी हो तो box accept मत कीजिए।", prompts)
                answers = {"schema": 1, "pack": key["pack"],
                           "responses": [{"id": row["id"], "heard": "परीक्षण", "naturalness": 3}
                                         for row in key["clips"]],
                           "sets": [{"id": group, "distinct": "unsure", "notes": ""} for group in "ABC"]}
                result = root / (mode + "-results.json")
                result.write_text(json.dumps(answers), encoding="utf-8")
                report = root / (mode + "-review.json")
                subprocess.run([sys.executable, str(CLI.with_name("review_flash_listening.py")),
                                "--key", str(pack / "key.json"), "--results", str(result),
                                "--out", str(report)], check=True, capture_output=True)
                review = json.loads(report.read_text(encoding="utf-8"))
                self.assertEqual(review["corpus"], mode)
                self.assertEqual(review["assessment"], "human_review_required")
                self.assertEqual({clip["expected"] for group in review["sets"] for clip in group["clips"]},
                                 prompts)
                outputs[mode] = (pack / "key.json", result)
            wrong = subprocess.run([sys.executable, str(CLI.with_name("review_flash_listening.py")),
                                    "--key", str(outputs["comparison"][0]),
                                    "--results", str(outputs["delivery-v2"][1]),
                                    "--out", str(root / "wrong.json")], capture_output=True, text=True)
            self.assertNotEqual(wrong.returncode, 0)
            self.assertIn("Pack ID does not match", wrong.stderr)


if __name__ == "__main__":
    unittest.main()
