"""Smoke-test real local Flash synthesis. Start the server as in docs/FLASH_LOCAL_PREVIEW.md."""

import argparse
import hashlib
import io
import json
from pathlib import Path
import platform
import re
import socket
import statistics
import sys
import time
from urllib.error import HTTPError
from urllib.parse import urlsplit
from urllib.request import HTTPRedirectHandler, ProxyHandler, Request, build_opener
import wave

VOICES = (
    "f1_female_natural", "f2_female_professional",
    "m1_male_natural", "m2_male_professional",
)
LINES = {
    "hindi_in": "नमस्ते, आपका ऑर्डर कल भेजा जाएगा।",
    "english_in": "Your quotation is ready. The battery backup is included.",
    "hinglish_in": "Please dispatch से पहले battery backup check कर लीजिए।",
}

# Unique sentences prevent one voice's clip from giving away the next.
# Order corresponds to VOICES. Keep these fixed so results can be compared.
MEANING_LINES = {
    "hindi_in": (
        "केवल दो पैड रखें। नीला पैड मत हटाइए।",
        "जाँच के बाद ही डिब्बा भेजिए। पहले मत भेजिए।",
        "कुल पंद्रह हज़ार रुपये हैं, पचास हज़ार नहीं।",
        "वारंटी बारह महीने की है। बिल संभालकर रखिए।",
    ),
    "english_in": (
        "The service fee is fifteen thousand rupees, not fifty thousand.",
        "Please send the invoice after installation, not before.",
        "Use reference H four seven nine, not H seven four nine.",
        "Keep three spare handles. Do not discard the blue one.",
    ),
    "hinglish_in": (
        "Battery backup check के बाद ही dispatch करिए।",
        "सिर्फ दो spare pads भेजिए। नीला pad मत हटाइए।",
        "Service fee पंद्रह हज़ार है, पचास हज़ार नहीं।",
        "Invoice पर H four seven nine लिखिए, H seven four nine नहीं।",
    ),
}
DELIVERY_LINES = {
    "hindi_in": (
        "ढक्कन बन्द हो तो ही डिब्बा लीजिए।",
        "बिल के साथ दो अतिरिक्त तार रखिए, तीन नहीं।",
        "मशीन की जाँच से पहले बिजली मत जोड़िए।",
        "किराया बारह सौ रुपये है, बारह हज़ार नहीं।",
    ),
    "english_in": (
        "Confirm the pickup after nine, not before nine.",
        "Keep the spare red cable. Return the blue one.",
        "Use reference T six nine two, not T nine six two.",
        "The inspection fee is eighteen hundred rupees, not eight hundred.",
    ),
    "hinglish_in": (
        "अगर सील टूटी हो तो box accept मत कीजिए।",
        "पहले fitting check करिए। उसके बाद ही invoice भेजिए।",
        "Courier को सिर्फ़ तीन cartons दीजिए, चार नहीं।",
        "Service fee केवल बाईस सौ रुपये है। Delivery fee अलग है।",
    ),
}
DEFAULT_CORPUS = "comparison"
HOLDOUT_CORPUS = "meaning-v1"
DELIVERY_CORPUS = "delivery-v2"
CORPORA = (DEFAULT_CORPUS, HOLDOUT_CORPUS, DELIVERY_CORPUS)


def prompt_for(language, voice, corpus):
    if corpus == HOLDOUT_CORPUS:
        return MEANING_LINES[language][VOICES.index(voice)]
    if corpus == DELIVERY_CORPUS:
        return DELIVERY_LINES[language][VOICES.index(voice)]
    if corpus != DEFAULT_CORPUS:
        raise ValueError("Unknown listening corpus")
    return LINES[language]


MAX_RESPONSE_BYTES = 2 * 1024 * 1024


class NoRedirects(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


LOCAL_OPENER = build_opener(ProxyHandler({}), NoRedirects())


def bounded_body(response):
    body = response.read(MAX_RESPONSE_BYTES + 1)
    if len(body) > MAX_RESPONSE_BYTES:
        raise ValueError("Local server response exceeded 2 MiB")
    return body


def request(base, path, payload=None):
    data = json.dumps(payload).encode() if payload is not None else None
    headers = {"Content-Type": "application/json"} if data is not None else {}
    try:
        with LOCAL_OPENER.open(Request(base + path, data, headers), timeout=250) as response:
            return response.status, response.headers.get_content_type(), bounded_body(response)
    except HTTPError as error:
        with error:
            return error.code, error.headers.get_content_type(), bounded_body(error)


def pcm_has_variation(pcm):
    """Check mono 16-bit PCM for signal, not loudness or intelligibility."""
    if len(pcm) < 4 or len(pcm) % 2:
        return False
    samples = iter(memoryview(pcm).cast("H"))
    first = next(samples)
    return any(sample != first for sample in samples)


def wav_seconds(body):
    if len(body) < 12 or body[:4] != b"RIFF" or int.from_bytes(body[4:8], "little") + 8 != len(body):
        raise ValueError("WAV RIFF length did not match the response")
    # wave rounds an odd data length down to whole frames and stops at the first
    # data chunk. Check the complete container before qualifying a listening take.
    offset, seen = 12, set()
    while offset < len(body):
        if offset + 8 > len(body):
            raise ValueError("Incomplete WAV chunk header")
        kind = body[offset:offset + 4]
        size = int.from_bytes(body[offset + 4:offset + 8], "little")
        offset += 8 + size + size % 2
        if offset > len(body):
            raise ValueError("Expected complete PCM frames and WAV chunks")
        if kind in (b"fmt ", b"data"):
            if kind in seen:
                raise ValueError("Duplicate WAV format or data chunk")
            seen.add(kind)
        if kind == b"data" and size % 2:
            raise ValueError("Expected complete PCM frames, not a partial sample")
    try:
        with wave.open(io.BytesIO(body), "rb") as sound:
            if (sound.getnchannels(), sound.getsampwidth(), sound.getframerate()) != (1, 2, 24000):
                raise ValueError("Expected a 24 kHz mono 16-bit PCM WAV")
            count = sound.getnframes()
            frames = sound.readframes(count)
            if count <= 0 or len(frames) != count * 2:
                raise ValueError("Expected complete PCM frames")
            if not pcm_has_variation(frames):
                raise ValueError("Generated WAV has no varying PCM samples")
    except (wave.Error, EOFError) as error:
        raise ValueError("Invalid WAV payload") from error
    return count / 24000


def expect_status(actual, expected, operation):
    if actual != expected:
        raise ValueError(f"{operation}: expected HTTP {expected}, received {actual}")


def proc_stat(folder):
    return (folder / "stat").read_text().rsplit(")", 1)[1].split()


def affinity_count(mask):
    if mask is None:
        return None
    groups = mask.strip().split(",")
    if not all(re.fullmatch(r"[0-9a-fA-F]{1,8}", group) for group in groups):
        raise ValueError("Unexpected Linux CPU affinity mask")
    count = sum(int(group, 16).bit_count() for group in groups)
    if not count:
        raise ValueError("Linux process has an empty CPU affinity mask")
    return count


def proc_snapshot(pid, proc=Path("/proc")):
    folder = proc / str(pid)
    status = dict(line.split(":", 1) for line in (folder / "status").read_text().splitlines() if ":" in line)
    stat = proc_stat(folder)
    peak, unit = status["VmHWM"].split()
    if unit != "kB":
        raise ValueError("Unexpected Linux peak memory unit")
    # After comm, field 3 is index 0. Fields 14 and 15 are user/system ticks.
    return {"started_ticks": int(stat[19]), "cpu_ticks": int(stat[11]) + int(stat[12]),
            "peak_rss_kib": int(peak), "allowed_logical_cpus": affinity_count(status.get("Cpus_allowed"))}


def preview_listener(api_pid, base, proc=Path("/proc")):
    """Return the one loopback listener inode owned by the measured API."""
    address = urlsplit(base)
    if address.scheme != "http" or address.hostname != "127.0.0.1" or address.port is None:
        raise ValueError("Linux counters require the direct IPv4 loopback preview URL")
    host = int.from_bytes(socket.inet_aton(address.hostname), sys.byteorder)
    endpoint = f"{host:08X}:{address.port:04X}"
    folder = proc / str(api_pid)
    try:
        listeners = {
            fields[9] for line in (folder / "net/tcp").read_text().splitlines()[1:]
            if len(fields := line.split()) >= 10 and fields[1] == endpoint and fields[3] == "0A"
        }
        owned = set()
        for entry in (folder / "fd").iterdir():
            try:
                destination = str(entry.readlink())
            except FileNotFoundError:
                continue  # An unrelated descriptor closed during enumeration.
            if destination.startswith("socket:[") and destination.endswith("]"):
                inode = destination[8:-1]
                if inode in listeners:
                    owned.add(inode)
    except PermissionError:
        raise ValueError("Run the Linux counters as the user running swarai-api") from None
    if len(owned) != 1:
        raise ValueError(f"The supplied swarai-api PID does not own the preview listener on port {address.port}")
    return owned.pop()


def flash_worker(api_pid, proc=Path("/proc"), allow_idle=False):
    matches = []
    # /proc/<tid>/children is not present on all kernels. Read the parent
    # PID field instead; inspect argv only for direct children of the API.
    for folder in proc.iterdir():
        if not folder.name.isdecimal():
            continue
        try:
            if int(proc_stat(folder)[1]) != api_pid:
                continue
            args = (folder / "cmdline").read_bytes().split(b"\0")
        except (FileNotFoundError, PermissionError, ProcessLookupError):
            continue  # Unrelated process exited or is not accessible.
        if any(arg.endswith(b"/mithi_flash_worker.py") for arg in args):
            matches.append(int(folder.name))
    if not matches and allow_idle:
        return None
    if len(matches) != 1:
        raise ValueError("Expected one Flash worker under the supplied swarai-api PID")
    return matches[0]


def linux_footprint(api_pid, api_before, worker_pid, worker_first):
    import os
    if flash_worker(api_pid) != worker_pid:
        raise ValueError("Flash worker changed during the run")
    api_after = proc_snapshot(api_pid)
    worker_after = proc_snapshot(worker_pid)
    if (api_after["started_ticks"] != api_before["started_ticks"] or
            worker_after["started_ticks"] != worker_first["started_ticks"]):
        raise ValueError("API or Flash worker restarted during the run")
    if (api_after["allowed_logical_cpus"] != api_before["allowed_logical_cpus"]
            or worker_after["allowed_logical_cpus"] != worker_first["allowed_logical_cpus"]):
        raise ValueError("API or Flash worker allowed CPU count changed during the run")
    hz = os.sysconf("SC_CLK_TCK")
    return {
        "scope": "Linux process lifetime peak resident memory; not combined peak memory",
        "api_peak_rss_kib": api_after["peak_rss_kib"],
        "worker_peak_rss_kib": worker_after["peak_rss_kib"],
        "api_allowed_logical_cpus": api_after["allowed_logical_cpus"],
        "worker_allowed_logical_cpus": worker_after["allowed_logical_cpus"],
        "api_suite_cpu_s": round((api_after["cpu_ticks"] - api_before["cpu_ticks"]) / hz, 3),
        "worker_since_start_cpu_s": round(worker_after["cpu_ticks"] / hz, 3),
        "worker_after_first_wav_cpu_s": round((worker_after["cpu_ticks"] - worker_first["cpu_ticks"]) / hz, 3),
    }


def validated_preview_wav(base, endpoint, payload, name):
    started = time.monotonic()
    status, content_type, wav = request(base, endpoint, payload)
    elapsed = time.monotonic() - started
    expect_status(status, 200, name)
    if content_type != "audio/wav":
        raise ValueError(f"{name}: expected audio/wav, received {content_type}")
    try:
        seconds = wav_seconds(wav)
    except ValueError as error:
        raise ValueError(f"{name}: {error}") from error
    return wav, seconds, elapsed


def timing_host(system=None, cpuinfo=Path("/proc/cpuinfo")):
    # Keep only hardware/OS fields needed to compare local test runs.
    system = system or platform.system()
    model = None
    try:
        if system == "Linux":
            with cpuinfo.open(encoding="utf-8", errors="replace") as file:
                for line in file:
                    field, _, value = line.partition(":")
                    if field.strip() == "model name" and value.strip():
                        model = value
                        break
        elif system == "Windows":
            import winreg
            with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE,
                                r"HARDWARE\DESCRIPTION\System\CentralProcessor\0") as key:
                model, _ = winreg.QueryValueEx(key, "ProcessorNameString")
    except OSError:
        pass
    name = " ".join(model.split())[:160] if isinstance(model, str) else ""
    return {"cpu_model": name or None, "os": system, "os_release": platform.release(),
            "architecture": platform.machine()}


def repeat_timing(base, preview, payload, name, corpus, first):
    wav, seconds, elapsed = first
    second_wav, second_seconds, second_elapsed = validated_preview_wav(
        base, preview, payload, "Immediate repeat of " + name,
    )
    return {
        "corpus": corpus,
        "sample": name,
        "timing_host": timing_host(),
        "first_complete_wav_s": round(elapsed, 3),
        "repeat_complete_wav_s": round(second_elapsed, 3),
        "first_audio_duration_s": round(seconds, 3),
        "repeat_audio_duration_s": round(second_seconds, 3),
        "first_sha256": hashlib.sha256(wav).hexdigest(),
        "repeat_sha256": hashlib.sha256(second_wav).hexdigest(),
    }


def write_timing_pair(out, pair):
    (out / "repeat-first.json").write_text(json.dumps(pair, indent=2) + "\n", encoding="utf-8")
    print(f"Immediate repeat of the same voice, language and text: {pair['repeat_complete_wav_s']:.3f} s "
          f"(first observed: {pair['first_complete_wav_s']:.3f} s).")


def write_linux_footprint(out, api_pid, api_before, worker_pid, worker_first, base, listener):
    if preview_listener(api_pid, base) != listener:
        raise ValueError("The API listener changed during the run")
    footprint = linux_footprint(api_pid, api_before, worker_pid, worker_first)
    footprint["loopback_listener_verified"] = True
    (out / "linux-footprint.json").write_text(json.dumps(footprint, indent=2) + "\n", encoding="utf-8")
    print(f"Process counters: {out / 'linux-footprint.json'}")


def run(base, out, corpus=DEFAULT_CORPUS, api_pid=None, repeat_first=False, timing_only=False):
    if api_pid is not None:
        if (Path("/proc") / str(api_pid) / "comm").read_text().strip() != "swarai-api":
            raise ValueError("Provide the PID of swarai-api, not Cargo or the smoke script")
        api_before = proc_snapshot(api_pid)
        listener = preview_listener(api_pid, base)
        if flash_worker(api_pid, allow_idle=True) is not None:
            raise ValueError("Restart swarai-api before measuring a cold preview run")
    product = "/v1/audio/speech"
    preview = f"{product}/flash-preview"
    status, content_type, data = request(base, "/health")
    expect_status(status, 200, "Health check")
    if content_type != "application/json":
        raise ValueError("Health check did not return JSON")
    health = json.loads(data)
    expected_flags = {"tts_flash_preview_configured": True, "tts_product_ready": False, "tts_configured": False}
    if not isinstance(health, dict) or any(health.get(flag) is not value for flag, value in expected_flags.items()):
        raise ValueError("Health check did not confirm preview-only TTS")
    payload = {"voice": VOICES[0], "language": "hindi_in", "text": LINES["hindi_in"]}
    expect_status(request(base, product, payload)[0], 503, "Production route")
    for label, override, expected in [
        ("Auto language", {"language": "auto"}, 400),
        ("Roman-only Hinglish", {"language": "hinglish_in", "text": "Please dispatch se pehle check kar lijiye."}, 400),
        ("Input over 300 characters", {"text": "न" * 301}, 400),
        ("Pace request", {"style": {"pace_percent": 108}}, 501),
    ]:
        expect_status(request(base, preview, {**payload, **override})[0], expected, label)

    out.mkdir(parents=True, exist_ok=False)
    if timing_only:
        voice = VOICES[0]
        name = f"hindi_in-{voice}.wav"
        payload = {"text": prompt_for("hindi_in", voice, corpus),
                   "voice": voice, "language": "hindi_in"}
        first = validated_preview_wav(base, preview, payload, name)
        if api_pid is not None:
            worker_pid = flash_worker(api_pid)
            worker_first = proc_snapshot(worker_pid)
        pair = repeat_timing(base, preview, payload, name, corpus, first)
        if api_pid is not None:
            write_linux_footprint(out, api_pid, api_before, worker_pid, worker_first, base, listener)
        write_timing_pair(out, pair)
        print("Complete WAV timings only; not first audio. No listening pack was generated.")
        return
    samples = []
    timing_pair = None
    pcm_owners = {}
    for language in LINES:
        for voice in VOICES:
            text = prompt_for(language, voice, corpus)
            payload = {"text": text, "voice": voice, "language": language}
            name = f"{language}-{voice}.wav"
            wav, seconds, elapsed = validated_preview_wav(base, preview, payload, name)
            if api_pid is not None and not samples:
                worker_pid = flash_worker(api_pid)
                worker_first = proc_snapshot(worker_pid)
            digest = hashlib.sha256(wav).hexdigest()
            # WAV metadata can differ even when a mistaken response reused audio.
            # Compare already-validated 24 kHz/16-bit/mono samples across all 12.
            with wave.open(io.BytesIO(wav), "rb") as sound:
                pcm = hashlib.sha256(sound.readframes(sound.getnframes())).hexdigest()
            if pcm in pcm_owners:
                raise ValueError(f"{pcm_owners[pcm]} and {name} returned identical WAVs by decoded PCM")
            pcm_owners[pcm] = name
            (out / name).write_bytes(wav)
            record = {"file": name, "sha256": digest, "duration_s": round(seconds, 3),
                      "request_s": round(elapsed, 3), "rtf": round(elapsed / seconds, 3)}
            if corpus != DEFAULT_CORPUS:
                record["corpus"] = corpus
            if repeat_first and not samples:
                timing_pair = repeat_timing(base, preview, payload, name, corpus, (wav, seconds, elapsed))
            samples.append(record)
            print(record, flush=True)
    if api_pid is not None:
        write_linux_footprint(out, api_pid, api_before, worker_pid, worker_first, base, listener)
    if timing_pair is not None:
        write_timing_pair(out, timing_pair)
    # Keep the pack builder's schema stable. The manifest is a success marker
    # and must not exist if any response fails validation.
    (out / "report.json").write_text(json.dumps(samples, indent=2) + "\n", encoding="utf-8")
    label = "Other 11 samples median" if timing_pair is not None else "Next 11 median"
    print(f"First successful request observed: {samples[0]['request_s']:.3f} s. "
          f"{label}: {statistics.median(row['request_s'] for row in samples[1:]):.3f} s.")
    print("Timings are for complete WAVs, not first audio. Restart the server before testing a cold load.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8787, help="Local server port")
    parser.add_argument("--out", type=Path, required=True, help="New output directory")
    parser.add_argument("--corpus", choices=CORPORA, default=DEFAULT_CORPUS,
                        help="Choose comparison prompts or a different-line corpus")
    timing = parser.add_mutually_exclusive_group()
    timing.add_argument("--repeat-first", action="store_true",
                        help="Also time an immediate repeat of the first identical voice, language and text")
    timing.add_argument("--timing-only", action="store_true",
                        help="Validate and time only two identical downloads; do not save listening WAVs")
    parser.add_argument("--linux-api-pid", type=int,
                        help="Also record local Rust/Flash process counters on Linux")
    args = parser.parse_args()
    if not 1 <= args.port <= 65535:
        parser.error("--port must be between 1 and 65535")
    if args.linux_api_pid is not None and (not sys.platform.startswith("linux") or args.linux_api_pid < 1):
        parser.error("--linux-api-pid requires Linux and a positive swarai-api PID")
    try:
        run(f"http://127.0.0.1:{args.port}", args.out, args.corpus, args.linux_api_pid, args.repeat_first, args.timing_only)
    except (OSError, ValueError, KeyError, IndexError) as error:
        parser.exit(1, f"Flash smoke test failed: {error}\n")


if __name__ == "__main__":
    main()
