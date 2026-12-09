#!/usr/bin/env python3
"""Evaluate SwarAI STT using a JSONL corpus and the public HTTP contract.

Uses only the Python standard library. Audio is read locally and sent only to
the configured SwarAI endpoint. No audio or transcript is uploaded elsewhere.
"""
from __future__ import annotations

import argparse
import json
import math
import re
import threading
import time
import unicodedata
import urllib.error
import urllib.request
from collections import defaultdict
from pathlib import Path
from typing import Any


LANGUAGES = {"auto", "hindi_in", "english_in", "hinglish_in"}
ENDPOINT_PATH = "/v1/audio/transcriptions"


def normalize_text(value: str) -> str:
    """Normalize Unicode/case and replace punctuation with token boundaries."""
    value = unicodedata.normalize("NFKC", value).casefold()
    chars = []
    for char in value:
        category = unicodedata.category(char)
        if char.isspace() or category.startswith(("P", "S")):
            chars.append(" ")
        elif category.startswith(("L", "M", "N")):
            chars.append(char)
    return re.sub(r"\s+", " ", "".join(chars)).strip()


def edit_distance(reference: list[str], hypothesis: list[str]) -> int:
    """Levenshtein distance with O(min(n, m)) memory."""
    if len(reference) < len(hypothesis):
        reference, hypothesis = hypothesis, reference
    previous = list(range(len(hypothesis) + 1))
    for row, ref_item in enumerate(reference, 1):
        current = [row]
        for column, hyp_item in enumerate(hypothesis, 1):
            current.append(min(
                current[-1] + 1,
                previous[column] + 1,
                previous[column - 1] + (ref_item != hyp_item),
            ))
        previous = current
    return previous[-1]


def error_counts(reference: str, hypothesis: str) -> dict[str, int]:
    ref = normalize_text(reference)
    hyp = normalize_text(hypothesis)
    ref_words = ref.split()
    hyp_words = hyp.split()
    ref_chars = list(ref.replace(" ", ""))
    hyp_chars = list(hyp.replace(" ", ""))
    return {
        "word_errors": edit_distance(ref_words, hyp_words),
        "reference_words": len(ref_words),
        "character_errors": edit_distance(ref_chars, hyp_chars),
        "reference_characters": len(ref_chars),
    }


class RssSampler:
    """Sample Linux VmRSS for the API PID; values are sampled, not kernel peaks."""

    def __init__(self, pid: int, interval: float = 0.05) -> None:
        self.pid = pid
        self.interval = interval
        self.peak_kib = 0
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._run, daemon=True)

    def start(self) -> None:
        self._sample()
        self._thread.start()

    def _sample(self) -> None:
        status = Path(f"/proc/{self.pid}/status")
        try:
            for line in status.read_text(encoding="utf-8").splitlines():
                if line.startswith("VmRSS:"):
                    self.peak_kib = max(self.peak_kib, int(line.split()[1]))
                    break
        except (OSError, ValueError, IndexError):
            return

    def _run(self) -> None:
        while not self._stop.wait(self.interval):
            self._sample()

    def stop(self) -> None:
        self._stop.set()
        self._thread.join(timeout=max(1.0, self.interval * 4))
        self._sample()


def load_cases(manifest: Path) -> list[dict[str, Any]]:
    cases = []
    root = manifest.resolve().parent
    for line_number, raw in enumerate(manifest.read_text(encoding="utf-8").splitlines(), 1):
        if not raw.strip():
            continue
        try:
            item = json.loads(raw)
        except json.JSONDecodeError as error:
            raise ValueError(f"manifest line {line_number}: invalid JSON: {error}") from error
        if not isinstance(item, dict):
            raise ValueError(f"manifest line {line_number}: each row must be a JSON object")
        for field in ("id", "audio", "reference", "language"):
            if not isinstance(item.get(field), str) or not item[field].strip():
                raise ValueError(f"manifest line {line_number}: '{field}' must be a non-empty string")
        if item["language"] not in LANGUAGES:
            raise ValueError(
                f"manifest line {line_number}: language must be one of {sorted(LANGUAGES)}"
            )
        audio_path = Path(item["audio"])
        if audio_path.is_absolute():
            raise ValueError(f"manifest line {line_number}: audio path must be relative")
        resolved = (root / audio_path).resolve()
        try:
            resolved.relative_to(root)
        except ValueError as error:
            raise ValueError(f"manifest line {line_number}: audio path escapes corpus directory") from error
        if not resolved.is_file():
            raise ValueError(f"manifest line {line_number}: audio file not found: {resolved}")
        item["_audio_path"] = resolved
        cases.append(item)
    if not cases:
        raise ValueError("corpus manifest contains no evaluation cases")
    return cases


def transcribe(base_url: str, case: dict[str, Any], timeout: float) -> tuple[dict[str, Any], float]:
    audio = case["_audio_path"].read_bytes()
    request = urllib.request.Request(
        base_url.rstrip("/") + ENDPOINT_PATH,
        data=audio,
        method="POST",
        headers={
            "Content-Type": "audio/wav",
            "X-SwarAI-Language": case["language"],
            **({"X-SwarAI-Prompt": case["prompt"]} if case.get("prompt") else {}),
        },
    )
    started = time.perf_counter()
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            payload = json.loads(response.read().decode("utf-8"))
    except urllib.error.HTTPError as error:
        detail = error.read(4096).decode("utf-8", errors="replace")
        raise RuntimeError(f"HTTP {error.code} for case {case['id']}: {detail}") from error
    except (urllib.error.URLError, TimeoutError, UnicodeDecodeError, json.JSONDecodeError) as error:
        raise RuntimeError(f"request failed for case {case['id']}: {error}") from error
    elapsed_ms = (time.perf_counter() - started) * 1000
    if not isinstance(payload, dict) or not isinstance(payload.get("text"), str):
        raise RuntimeError(f"invalid transcription response for case {case['id']}")
    return payload, elapsed_ms


def summarize(rows: list[dict[str, Any]]) -> dict[str, Any]:
    totals = defaultdict(int)
    groups: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for row in rows:
        groups[row["requested_language"]].append(row)
        for key in ("word_errors", "reference_words", "character_errors", "reference_characters"):
            totals[key] += row[key]

    def rates(values: list[dict[str, Any]]) -> dict[str, Any]:
        counts = {key: sum(item[key] for item in values) for key in (
            "word_errors", "reference_words", "character_errors", "reference_characters"
        )}
        return {
            **counts,
            "wer": counts["word_errors"] / counts["reference_words"] if counts["reference_words"] else None,
            "cer": counts["character_errors"] / counts["reference_characters"] if counts["reference_characters"] else None,
            "mean_latency_ms": round(sum(item["latency_ms"] for item in values) / len(values), 2),
            "p95_latency_ms": round(sorted(item["latency_ms"] for item in values)[math.ceil(0.95 * len(values)) - 1], 2),
        }

    return {
        "overall": rates(rows),
        "by_requested_language": {language: rates(values) for language, values in sorted(groups.items())},
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", required=True, type=Path, help="JSONL corpus manifest")
    parser.add_argument("--base-url", default="http://127.0.0.1:8787", help="SwarAI API base URL")
    parser.add_argument("--timeout", type=float, default=180.0, help="per-utterance HTTP timeout in seconds")
    parser.add_argument("--pid", type=int, help="optional Linux PID of swarai-api for sampled RSS")
    parser.add_argument("--output", type=Path, default=Path("stt-evaluation-results.json"))
    args = parser.parse_args()

    if args.timeout <= 0:
        parser.error("--timeout must be positive")
    try:
        cases = load_cases(args.manifest)
        sampler = RssSampler(args.pid) if args.pid else None
        if sampler:
            sampler.start()
        rows = []
        try:
            for index, case in enumerate(cases, 1):
                response, latency_ms = transcribe(args.base_url, case, args.timeout)
                counts = error_counts(case["reference"], response["text"])
                row = {
                    "id": case["id"],
                    "requested_language": case["language"],
                    "detected_language": response.get("language"),
                    "model": response.get("model"),
                    "latency_ms": round(latency_ms, 2),
                    "transcript": response["text"],
                    **counts,
                }
                rows.append(row)
                print(f"[{index}/{len(cases)}] {case['id']}: {latency_ms:.0f} ms")
        finally:
            if sampler:
                sampler.stop()

        result = {
            "schema_version": 1,
            "endpoint": args.base_url.rstrip("/") + ENDPOINT_PATH,
            "case_count": len(rows),
            "metrics": summarize(rows),
            "sampled_api_peak_rss_mib": round(sampler.peak_kib / 1024, 2) if sampler else None,
            "rss_note": "Linux /proc VmRSS sampled during this run; not a guaranteed kernel peak." if sampler else "Not measured; pass --pid on Linux to sample the API process.",
            "cases": rows,
        }
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(result["metrics"], ensure_ascii=False, indent=2))
        print(f"Results written to {args.output}")
        return 0
    except (OSError, ValueError, RuntimeError) as error:
        parser.exit(1, f"evaluation failed: {error}\n")


if __name__ == "__main__":
    raise SystemExit(main())
