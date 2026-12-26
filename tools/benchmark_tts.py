#!/usr/bin/env python3
"""Dependency-free TTS latency, cache-speedup, and streaming TTFA benchmark harness.

Usage:
  python3 tools/benchmark_tts.py --base-url http://127.0.0.1:8787
  python3 tools/benchmark_tts.py --base-url http://127.0.0.1:8787 --output results/tts-bench.json
"""
from __future__ import annotations

import argparse
import json
import statistics
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

DEFAULT_PROMPTS = [
    ("hi", "charvi", "नमस्ते सर, आप कैसे हैं? मैं SwarAI से बोल रही हूँ।"),
    ("hi-en", "charvi", "Your order is ready. क्या मैं delivery schedule confirm कर सकती हूँ?"),
    ("en", "satvik", "The total amount is one lakh forty thousand rupees, plus GST."),
]


def parse_args() -> argparse.Namespace:
    p = argparse.ArgumentParser(description="SwarAI TTS benchmark harness")
    p.add_argument("--base-url", default="http://127.0.0.1:8787")
    p.add_argument("--api-key", default="")
    p.add_argument("--format", default="wav_24000")
    p.add_argument("--output", type=Path, help="Optional JSON report path")
    p.add_argument("--pid", type=int, action="append", default=[], help="Linux PID(s) to sample RSS")
    return p.parse_args()


def sample_rss_kb(pids: list[int]) -> int | None:
    if not pids:
        return None
    total = 0
    for pid in pids:
        status = Path(f"/proc/{pid}/status")
        if not status.is_file():
            continue
        for line in status.read_text(encoding="utf-8", errors="ignore").splitlines():
            if line.startswith("VmRSS:"):
                parts = line.split()
                if len(parts) >= 2 and parts[1].isdigit():
                    total += int(parts[1])
                break
    return total


def call_tts(base: str, voice: str, language: str, text: str, fmt: str, api_key: str, stream: bool) -> dict:
    path = f"/v1/text-to-speech/{voice}{'/stream' if stream else ''}?output_format={fmt}"
    headers = {"Content-Type": "application/json"}
    if api_key:
        headers["xi-api-key"] = api_key
    body = json.dumps({"text": text, "language_code": language}, ensure_ascii=False).encode("utf-8")
    req = urllib.request.Request(base + path, data=body, headers=headers, method="POST")
    t0 = time.perf_counter()
    with urllib.request.urlopen(req, timeout=180) as resp:
        first_chunk = resp.read(256)
        ttfa_ms = (time.perf_counter() - t0) * 1000.0
        rest = resp.read()
        total_ms = (time.perf_counter() - t0) * 1000.0
        payload = first_chunk + rest
        return {
            "bytes": len(payload),
            "ttfa_ms": round(ttfa_ms, 2),
            "total_ms": round(total_ms, 2),
            "cache": resp.headers.get("x-swarai-cache", "stream" if stream else ""),
            "detected_language": resp.headers.get("x-swarai-detected-language", ""),
        }


def main() -> int:
    args = parse_args()
    base = args.base_url.rstrip("/")
    results = []
    rss_samples = []

    for lang, voice, text in DEFAULT_PROMPTS:
        miss = call_tts(base, voice, lang, text, args.format, args.api_key, stream=False)
        hit = call_tts(base, voice, lang, text, args.format, args.api_key, stream=False)
        streamed = call_tts(base, voice, lang, text, args.format, args.api_key, stream=True)
        rss = sample_rss_kb(args.pid)
        if rss is not None:
            rss_samples.append(rss)
        results.append(
            {
                "language": lang,
                "voice": voice,
                "chars": len(text),
                "cold": miss,
                "warm": hit,
                "stream": streamed,
            }
        )
        print(
            f"{voice}/{lang} ({len(text)} chars): "
            f"cold={miss['total_ms']}ms ({miss['cache']}), "
            f"warm={hit['total_ms']}ms ({hit['cache']}), "
            f"stream_ttfa={streamed['ttfa_ms']}ms, total={streamed['total_ms']}ms"
        )

    report = {
        "base_url": base,
        "format": args.format,
        "mean_cold_ms": round(statistics.mean(r["cold"]["total_ms"] for r in results), 2),
        "mean_warm_ms": round(statistics.mean(r["warm"]["total_ms"] for r in results), 2),
        "mean_stream_ttfa_ms": round(statistics.mean(r["stream"]["ttfa_ms"] for r in results), 2),
        "max_sampled_rss_kb": max(rss_samples) if rss_samples else None,
        "runs": results,
    }
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print(f"Wrote benchmark report to {args.output}")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (urllib.error.URLError, OSError, TimeoutError) as exc:
        print(f"FAIL: {exc}", file=sys.stderr)
        raise SystemExit(1)
