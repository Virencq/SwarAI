#!/usr/bin/env python3
"""Benchmark the configured SwarAI TTS HTTP endpoint without model dependencies.

The first request is reported separately as cold-start latency. Subsequent
requests are reported as warm samples. This script does not start services,
download models, or modify repository files.
"""
from __future__ import annotations

import argparse
import json
import statistics
import time
import urllib.error
import urllib.request
import wave
from pathlib import Path


DEFAULT_CASES = [
    ("hindi", "hi", "नमस्ते, आप कैसे हैं?"),
    ("indian_english", "en", "Hello, how can I help you today?"),
]


def request_audio(url: str, payload: dict[str, str], timeout: float) -> tuple[bytes, float]:
    body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
    request = urllib.request.Request(
        url,
        data=body,
        headers={"Content-Type": "application/json", "Accept": "audio/wav"},
        method="POST",
    )
    started = time.perf_counter()
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            content_type = response.headers.get("Content-Type", "").split(";", 1)[0].strip()
            audio = response.read()
    except urllib.error.HTTPError as exc:
        detail = exc.read(2048).decode("utf-8", errors="replace")
        raise RuntimeError(f"HTTP {exc.code}: {detail}") from exc
    elapsed = time.perf_counter() - started
    if content_type != "audio/wav":
        raise RuntimeError(f"Expected audio/wav, received {content_type or 'no Content-Type'}")
    if not audio:
        raise RuntimeError("The TTS endpoint returned an empty audio body")
    return audio, elapsed


def wav_duration(audio: bytes) -> float:
    import io

    try:
        with wave.open(io.BytesIO(audio), "rb") as wav:
            frames = wav.getnframes()
            rate = wav.getframerate()
            if rate <= 0 or frames <= 0:
                raise RuntimeError("WAV has no audio frames or an invalid sample rate")
            return frames / rate
    except (wave.Error, EOFError) as exc:
        raise RuntimeError(f"Response is not a readable WAV file: {exc}") from exc


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base-url", default="http://127.0.0.1:8787")
    parser.add_argument("--voice", default="charvi", choices=("charvi", "satvik"))
    parser.add_argument("--iterations", type=int, default=5,
                        help="warm requests per language case (1–50)")
    parser.add_argument("--timeout", type=float, default=180.0)
    parser.add_argument("--output-dir", type=Path, default=Path("benchmark-results"))
    args = parser.parse_args()

    if not 1 <= args.iterations <= 50:
        parser.error("--iterations must be between 1 and 50")
    if not 1 <= args.timeout <= 1800:
        parser.error("--timeout must be between 1 and 1800 seconds")

    endpoint = args.base_url.rstrip("/") + "/v1/audio/speech"
    args.output_dir.mkdir(parents=True, exist_ok=True)
    report: dict[str, object] = {
        "endpoint": endpoint,
        "voice": args.voice,
        "iterations_per_case": args.iterations,
        "measurement_note": (
            "Client-observed latency and WAV real-time factor only. "
            "CPU, peak RSS, acoustic quality and concurrency require separate host-side measurement."
        ),
        "cases": [],
    }

    for label, language, text in DEFAULT_CASES:
        payload = {"text": text, "language": language, "voice": args.voice}
        samples: list[float] = []
        durations: list[float] = []
        cold_audio, cold_seconds = request_audio(endpoint, payload, args.timeout)
        cold_duration = wav_duration(cold_audio)
        cold_path = args.output_dir / f"{label}-cold.wav"
        cold_path.write_bytes(cold_audio)
        for index in range(args.iterations):
            audio, elapsed = request_audio(endpoint, payload, args.timeout)
            duration = wav_duration(audio)
            (args.output_dir / f"{label}-warm-{index + 1:02d}.wav").write_bytes(audio)
            samples.append(elapsed)
            durations.append(duration)

        case = {
            "case": label,
            "language": language,
            "cold_start_seconds": round(cold_seconds, 4),
            "cold_audio_seconds": round(cold_duration, 4),
            "cold_rtf": round(cold_seconds / cold_duration, 4),
            "warm_latency_seconds": [round(value, 4) for value in samples],
            "warm_median_seconds": round(statistics.median(samples), 4),
            "warm_p95_seconds": round(sorted(samples)[max(0, int(len(samples) * 0.95 + 0.999) - 1)], 4),
            "warm_audio_seconds_median": round(statistics.median(durations), 4),
            "warm_rtf_median": round(statistics.median(samples) / statistics.median(durations), 4),
            "cold_audio_file": str(cold_path),
        }
        report["cases"].append(case)  # type: ignore[union-attr]
        print(json.dumps(case, ensure_ascii=False))

    report_path = args.output_dir / "tts-benchmark.json"
    report_path.write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"Report: {report_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
