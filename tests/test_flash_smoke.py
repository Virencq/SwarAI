"""Run the real Flash smoke CLI against controlled local HTTP fixtures."""

from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import io
from importlib.util import module_from_spec, spec_from_file_location
import json
import math
import os
import shutil
from pathlib import Path
import subprocess
import struct
import sys
from threading import Thread
import unittest
from unittest import mock
import wave


CLI = Path(__file__).resolve().parents[1] / "tools" / "smoke_flash_preview.py"


def make_wav(byte):
    with io.BytesIO() as buffer:
        with wave.open(buffer, "wb") as audio:
            audio.setparams((1, 2, 24000, 0, "NONE", "not compressed"))
            frequency = 600 + 45 * byte
            audio.writeframes(b"".join(
                struct.pack("<h", round(4000 * math.sin(2 * math.pi * frequency * i / 24000)))
                for i in range(240)
            ))
        return buffer.getvalue()


@contextmanager
def fixture_server(fault=None, received=None):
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
            if received is not None:
                received.append(data)
            type(self).number += 1
            n = type(self).number
            repeat = fault == "identical" or (n == 5 and fault in ("cross-language", "same-pcm-new-header"))
            audio = make_wav(1 if repeat else n)
            if n == 5 and fault == "same-pcm-new-header":
                audio = audio[:12] + b"JUNK" + struct.pack("<I", 2) + b"ok" + audio[12:]
                audio = audio[:4] + struct.pack("<I", len(audio) - 8) + audio[8:]
            if n == 2 and fault == "truncated":
                # The declared RIFF and data lengths still describe the original.
                audio = audio[:-6]
            elif n == 2 and fault == "invalid-data-size":
                # Valid RIFF size, but the data chunk claims more frames than are present.
                audio = audio[:40] + (500).to_bytes(4, "little") + audio[44:]
            elif n == 2 and fault == "constant":
                # Complete WAV framing with a constant nonzero digital signal.
                audio = audio[:44] + b"\x2a\x00" * ((len(audio) - 44) // 2)
            elif n == 2 and fault in ("partial-frame", "duplicate-data", "trailing-chunk"):
                if fault == "partial-frame":
                    audio = audio[:40] + (481).to_bytes(4, "little") + audio[44:] + bytes(2)
                elif fault == "duplicate-data":
                    audio += b"data" + (2).to_bytes(4, "little") + bytes(2)
                else:
                    audio += b"JUNK"
                audio = audio[:4] + (len(audio) - 8).to_bytes(4, "little") + audio[8:]
            elif n == 2 and fault is None:
                junk = b"JUNK" + (1).to_bytes(4, "little") + bytes(2)
                audio = audio[:12] + junk + audio[12:]
                audio = audio[:4] + (len(audio) - 8).to_bytes(4, "little") + audio[8:]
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

    def test_immediate_repeat_preserves_the_listening_pack(self):
        from tempfile import TemporaryDirectory
        received = []
        with TemporaryDirectory() as temp, fixture_server(received=received) as port:
            out = Path(temp) / "evidence"
            run = subprocess.run(
                [sys.executable, "-O", str(CLI), "--port", str(port), "--out", str(out), "--repeat-first"],
                text=True, capture_output=True, timeout=10,
            )
            self.assertEqual(run.returncode, 0, run.stderr)
            self.assertEqual(len(received), 13)
            self.assertEqual(received[0], received[1])
            self.assertNotEqual(received[1], received[2])
            first = json.loads((out / "report.json").read_bytes())[0]
            pair = json.loads((out / "repeat-first.json").read_bytes())
            self.assertEqual(pair["sample"], first["file"])
            self.assertEqual(pair["first_complete_wav_s"], first["request_s"])
            self.assertEqual(pair["first_sha256"], first["sha256"])
            self.assertNotEqual(pair["repeat_sha256"], pair["first_sha256"])
            self.assertEqual(len(list(out.glob("*.wav"))), 12)
            self.assertIn("Immediate repeat of the same voice, language and text", run.stdout)

    def test_timing_only_checks_two_identical_requests_without_a_listening_pack(self):
        from tempfile import TemporaryDirectory
        for fault in (None, "truncated", "constant"):
            received = []
            with self.subTest(fault=fault), TemporaryDirectory() as temp, fixture_server(fault, received) as port:
                out = Path(temp) / "evidence"
                run = subprocess.run(
                    [sys.executable, "-O", str(CLI), "--port", str(port), "--out", str(out), "--timing-only"],
                    text=True, capture_output=True, timeout=10,
                )
                self.assertEqual(len(received), 2)
                self.assertEqual(received[0], received[1])
                self.assertEqual(received[0]["language"], "hindi_in")
                self.assertEqual(list(out.glob("*.wav")), [])
                self.assertFalse((out / "report.json").exists())
                pair = out / "repeat-first.json"
                if fault:
                    self.assertNotEqual(run.returncode, 0)
                    self.assertFalse(pair.exists())
                else:
                    self.assertEqual(run.returncode, 0, run.stderr)
                    report = json.loads(pair.read_bytes())
                    self.assertEqual(report["corpus"], "comparison")
                    self.assertEqual(set(report["timing_host"]), {"cpu_model", "os", "os_release", "architecture"})
                    self.assertIn("No listening pack", run.stdout)

    def test_truncated_repeat_cannot_produce_a_timing_pair_or_pass(self):
        from tempfile import TemporaryDirectory
        with TemporaryDirectory() as temp, fixture_server("truncated") as port:
            out = Path(temp) / "evidence"
            run = subprocess.run(
                [sys.executable, "-O", str(CLI), "--port", str(port), "--out", str(out), "--repeat-first"],
                text=True, capture_output=True, timeout=10,
            )
            self.assertNotEqual(run.returncode, 0)
            self.assertIn("Immediate repeat", run.stderr)
            self.assertFalse((out / "repeat-first.json").exists())
            self.assertFalse((out / "report.json").exists())

    def test_bad_pcm_is_rejected_without_success_manifest(self):
        self.assertIn("RIFF length", self.run_case("truncated"))
        self.assertIn("complete PCM", self.run_case("invalid-data-size"))
        self.assertIn("partial sample", self.run_case("partial-frame"))
        self.assertIn("Duplicate WAV", self.run_case("duplicate-data"))
        self.assertIn("Incomplete WAV chunk header", self.run_case("trailing-chunk"))
        self.assertIn("no varying PCM", self.run_case("constant"))
        self.assertIn("identical WAVs", self.run_case("identical"))

    def test_cross_language_duplicate_pcm_is_rejected_with_or_without_metadata(self):
        for fault in ("cross-language", "same-pcm-new-header"):
            with self.subTest(fault=fault):
                error = self.run_case(fault)
                self.assertIn("identical WAVs", error)
                self.assertIn("hindi_in-", error)
                self.assertIn("english_in-", error)

    def test_timing_host_records_exact_linux_model_or_unknown(self):
        from tempfile import TemporaryDirectory

        spec = spec_from_file_location("smoke_flash_preview", CLI)
        smoke = module_from_spec(spec)
        spec.loader.exec_module(smoke)
        with TemporaryDirectory() as temp:
            processor = Path(temp) / "cpuinfo"
            self.assertIsNone(smoke.timing_host("Linux", processor)["cpu_model"])
            processor.write_text("processor : 0\nserial : do-not-record\nmodel name : Intel(R) Core(TM) i5-7500 CPU\n",
                                 encoding="utf-8")
            result = smoke.timing_host("Linux", processor)
            self.assertEqual(result["cpu_model"], "Intel(R) Core(TM) i5-7500 CPU")
            self.assertNotIn("do-not-record", json.dumps(result))

    def test_timing_host_uses_windows_processor_name_string(self):
        from unittest.mock import MagicMock, patch

        spec = spec_from_file_location("smoke_flash_preview", CLI)
        smoke = module_from_spec(spec)
        spec.loader.exec_module(smoke)
        registry = MagicMock()
        registry.QueryValueEx.return_value = ("Intel(R) Core(TM) i7-7500U CPU", 1)
        with patch.dict(sys.modules, {"winreg": registry}):
            self.assertEqual(smoke.timing_host("Windows")["cpu_model"], "Intel(R) Core(TM) i7-7500U CPU")
        registry.OpenKey.assert_called_once_with(
            registry.HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0")
        self.assertEqual(registry.QueryValueEx.call_args.args[1], "ProcessorNameString")

    def test_linux_counters_find_direct_child_and_read_proc_stat_fields(self):
        from tempfile import TemporaryDirectory

        spec = spec_from_file_location("smoke_flash_preview", CLI)
        smoke = module_from_spec(spec)
        spec.loader.exec_module(smoke)
        with TemporaryDirectory() as temp:
            proc = Path(temp)
            for pid, parent, script in ((102, 100, b"runtime/mithi_flash_worker.py"),
                                        (103, 100, b"other.py"),
                                        (104, 101, b"runtime/mithi_flash_worker.py")):
                child = proc / str(pid)
                child.mkdir()
                (child / "cmdline").write_bytes(b"python\0" + script + b"\0model\0")
                stat = ["0"] * 20
                stat[0], stat[1], stat[11], stat[12], stat[19] = "S", str(parent), "24", "6", "890"
                (child / "stat").write_text(f"{pid} (weird) child) " + " ".join(stat))
            folder = proc / "102"
            (folder / "status").write_text("Name: python\nVmHWM: 1234 kB\nCpus_allowed:\t00000001,00000003\n")
            self.assertIsNone(smoke.flash_worker(999, proc, allow_idle=True))
            self.assertEqual(smoke.flash_worker(100, proc), 102)
            self.assertEqual(smoke.proc_snapshot(102, proc), {
                "started_ticks": 890, "cpu_ticks": 30, "peak_rss_kib": 1234, "allowed_logical_cpus": 3,
            })
            (proc / "103/cmdline").write_bytes(b"python\0/tmp/mithi_flash_worker.py\0")
            with self.assertRaisesRegex(ValueError, "Expected one Flash worker"):
                smoke.flash_worker(100, proc)

    def test_affinity_mask_is_counted_without_publishing_processor_ids(self):
        smoke = module_from_spec(spec := spec_from_file_location("smoke_flash_preview", CLI))
        spec.loader.exec_module(smoke)
        self.assertIsNone(smoke.affinity_count(None))
        self.assertEqual(smoke.affinity_count(" 00000000,80000001 "), 2)
        self.assertEqual(smoke.affinity_count("FFFFFFFF,00000001"), 33)
        for value in ("", "00000000", "0x04", "1,,3", "f" * 9):
            with self.subTest(value=value), self.assertRaisesRegex(ValueError, "affinity mask"):
                smoke.affinity_count(value)
        api_before = {"started_ticks": 10, "cpu_ticks": 4, "peak_rss_kib": 5000, "allowed_logical_cpus": 2}
        worker_first = {"started_ticks": 20, "cpu_ticks": 8, "peak_rss_kib": 6000, "allowed_logical_cpus": 1}
        with mock.patch.object(smoke, "flash_worker", return_value=102), \
             mock.patch.object(smoke, "proc_snapshot", side_effect=[api_before, dict(worker_first, allowed_logical_cpus=2)]):
            with self.assertRaisesRegex(ValueError, "allowed CPU count changed"):
                smoke.linux_footprint(100, api_before, 102, worker_first)

    @unittest.skipUnless(sys.platform.startswith("linux"), "optional Linux counters")
    def test_linux_listener_requires_owned_listening_socket_on_exact_port(self):
        from tempfile import TemporaryDirectory
        spec = spec_from_file_location("smoke_flash_preview", CLI)
        smoke = module_from_spec(spec)
        spec.loader.exec_module(smoke)
        with TemporaryDirectory() as temp:
            proc = Path(temp)
            host = int.from_bytes(b"\x7f\x00\x00\x01", sys.byteorder)
            tcp_rows = ("header\n"
                        f"0: {host:08X}:2253 00000000:0000 0A 0 0 0 0 0 4901\n"
                        f"1: {host:08X}:2254 00000000:0000 0A 0 0 0 0 0 4902\n"
                        f"2: {host:08X}:2254 00000000:0000 01 0 0 0 0 0 4903\n")
            for pid, sockets in ((100, (4901, 4903)), (101, (4902,))):
                folder = proc / str(pid)
                (folder / "net").mkdir(parents=True)
                (folder / "net/tcp").write_text(tcp_rows)
                (folder / "fd").mkdir()
                for n, inode in enumerate(sockets):
                    (folder / "fd" / str(n)).symlink_to(f"socket:[{inode}]")
            self.assertEqual(smoke.preview_listener(100, "http://127.0.0.1:8787", proc), "4901")
            self.assertEqual(smoke.preview_listener(101, "http://127.0.0.1:8788", proc), "4902")
            with self.assertRaisesRegex(ValueError, "does not own the preview listener on port 8788"):
                smoke.preview_listener(100, "http://127.0.0.1:8788", proc)

    @unittest.skipUnless(sys.platform.startswith("linux"), "optional Linux counters")
    def test_invalid_process_fails_without_success_manifest(self):
        from tempfile import TemporaryDirectory
        with TemporaryDirectory() as temp:
            for options in ([], ["--timing-only"]):
                with self.subTest(options=options):
                    out = Path(temp) / "result"
                    run = subprocess.run([sys.executable, str(CLI), "--linux-api-pid", str(os.getpid()),
                                          "--out", str(out), *options], capture_output=True, text=True, timeout=10)
                    self.assertNotEqual(run.returncode, 0)
                    self.assertIn("Provide the PID of swarai-api", run.stderr)
                    self.assertFalse(out.exists())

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
