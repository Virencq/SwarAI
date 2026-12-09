#!/usr/bin/env python3
"""Verify a SwarAI version-1 SHA-256 model manifest without loading the model."""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from pathlib import Path, PurePosixPath


class ManifestError(ValueError):
    """The manifest is malformed or references an unsafe path."""


def _object_without_duplicate_keys(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ManifestError(f"duplicate JSON key: {key}")
        result[key] = value
    return result


def load_manifest(path: Path) -> list[dict[str, str]]:
    try:
        data = json.loads(
            path.read_text(encoding="utf-8"),
            object_pairs_hook=_object_without_duplicate_keys,
        )
    except (OSError, UnicodeError, json.JSONDecodeError) as exc:
        raise ManifestError(f"cannot read valid JSON manifest: {exc}") from exc

    if not isinstance(data, dict) or type(data.get("version")) is not int or data.get("version") != 1:
        raise ManifestError("manifest version must be integer 1")
    entries = data.get("files")
    if not isinstance(entries, list) or not entries:
        raise ManifestError("manifest files must be a non-empty array")

    seen: set[str] = set()
    validated = []
    for index, entry in enumerate(entries):
        if not isinstance(entry, dict) or set(entry) != {"path", "sha256"}:
            raise ManifestError(f"files[{index}] must contain only path and sha256")
        name, digest = entry["path"], entry["sha256"]
        if not isinstance(name, str) or not name or chr(0) in name or chr(92) in name:
            raise ManifestError(f"files[{index}].path is invalid")
        relative = PurePosixPath(name)
        if relative.is_absolute() or any(part in ("", ".", "..") for part in name.split("/")):
            raise ManifestError(f"unsafe model path: {name}")
        normalized = relative.as_posix()
        if normalized in seen:
            raise ManifestError(f"duplicate model path: {normalized}")
        seen.add(normalized)
        if not isinstance(digest, str) or not re.fullmatch(r"[0-9a-f]{64}", digest):
            raise ManifestError(f"files[{index}].sha256 must be 64 lowercase hex characters")
        validated.append({"path": normalized, "sha256": digest})
    return validated


def verify_model(root: Path, manifest_path: Path) -> list[str]:
    if not root.is_dir():
        raise ManifestError(f"model directory does not exist: {root}")
    root = root.resolve(strict=True)
    entries = load_manifest(manifest_path)
    errors = []

    for entry in entries:
        relative = PurePosixPath(entry["path"])
        candidate = root
        unsafe = False
        for part in relative.parts:
            candidate = candidate / part
            if candidate.is_symlink():
                errors.append(f"symlink is not allowed: {entry['path']}")
                unsafe = True
                break
        if unsafe:
            continue
        try:
            resolved = candidate.resolve(strict=True)
            resolved.relative_to(root)
        except FileNotFoundError:
            errors.append(f"missing file: {entry['path']}")
            continue
        except (OSError, ValueError):
            errors.append(f"unsafe or inaccessible path: {entry['path']}")
            continue
        if not resolved.is_file():
            errors.append(f"not a regular file: {entry['path']}")
            continue
        digest = hashlib.sha256()
        try:
            with resolved.open("rb") as stream:
                for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                    digest.update(chunk)
        except OSError as exc:
            errors.append(f"cannot read {entry['path']}: {exc}")
            continue
        if digest.hexdigest() != entry["sha256"]:
            errors.append(f"SHA-256 mismatch: {entry['path']}")
    return errors


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model-dir", required=True, type=Path)
    parser.add_argument("--manifest", required=True, type=Path)
    args = parser.parse_args(argv)
    try:
        errors = verify_model(args.model_dir, args.manifest)
    except ManifestError as exc:
        print(f"INVALID: {exc}", file=sys.stderr)
        return 2
    if errors:
        for error in errors:
            print(f"FAIL: {error}", file=sys.stderr)
        return 1
    print("OK: all manifest entries match their SHA-256 digests")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
