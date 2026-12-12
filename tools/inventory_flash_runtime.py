"""Inventory the installed CPU Flash preview dependencies; not a license verdict."""

import argparse
from collections import deque
import hashlib
from importlib.metadata import PackageNotFoundError, distribution
import json
from pathlib import Path
import platform

from packaging.requirements import Requirement
from packaging.utils import canonicalize_name

# These are the preview setup's roots, not every package in a developer venv.
ROOTS = (
    "torch==2.8.0+cpu", "transformers==5.0.0", "huggingface-hub==1.33.0",
    "numpy==2.3.5", "safetensors==0.6.2", "sentencepiece==0.2.1",
    "soundfile==0.13.1", "misaki[en]==0.9.4", "espeakng-loader==0.2.4",
    "phonemizer-fork==3.3.2", "spacy==3.8.21", "num2words==0.5.14",
    "en-core-web-sm==3.8.0",
)
NATIVE_PREFIXES = ("libespeak-ng.", "espeak-ng.dll", "libsndfile", "libgomp.")


def hash_file(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def metadata_digest(raw):
    return hashlib.sha256(raw.encode("utf-8")).hexdigest()


def collect_packages():
    pending = deque((Requirement(root), "Flash preview") for root in ROOTS)
    seen = set()
    found = {}
    while pending:
        requirement, source = pending.popleft()
        name = canonicalize_name(requirement.name)
        try:
            package = distribution(name)
        except PackageNotFoundError as exc:
            raise ValueError(f"Missing {requirement} required by {source}") from exc
        if requirement.specifier and not requirement.specifier.contains(package.version, prereleases=True):
            raise ValueError(f"Installed {name}=={package.version} does not satisfy {requirement} from {source}")
        entry = found.setdefault(name, {"dist": package, "requires": set(), "extras": set()})
        for extra in sorted(requirement.extras | {""}):
            if (name, extra) in seen:
                continue
            seen.add((name, extra))
            if extra:
                entry["extras"].add(extra)
            for raw in package.requires or []:
                dep = Requirement(raw)
                if dep.marker is None or dep.marker.evaluate(environment={"extra": extra}):
                    entry["requires"].add(raw)
                    pending.append((dep, name))
    return found


def record_package(name, entry):
    dist = entry["dist"]
    metadata = dist.metadata
    found_licenses, native, espeak_data = {}, {}, {}
    for file in sorted(dist.files or [], key=str):
        path = dist.locate_file(file)
        if not path.is_file() or ".." in file.parts:
            continue
        upper = file.name.upper()
        if upper.startswith(("LICENSE", "COPYING", "NOTICE")):
            found_licenses[str(file)] = hash_file(path)
        if file.name.startswith(NATIVE_PREFIXES):
            native[str(file)] = hash_file(path)
        if "espeak-ng-data" in file.parts:
            espeak_data[str(file)] = hash_file(path)
    declared = metadata.get("License-Expression") or (metadata.get("License") or "").strip()
    license_summary = declared.splitlines()[0][:160] if declared else None
    result = {
        "name": name, "version": dist.version, "extras": sorted(entry["extras"]),
        "active_requirements": sorted(entry["requires"]),
        "license_metadata_first_line": license_summary,
        "license_classifiers": sorted(line for line in metadata.get_all("Classifier", [])
                                      if line.startswith("License ::")),
        "metadata_license_sha256": metadata_digest(declared) if declared else None,
        "license_files": found_licenses,
        "selected_native_files": native,
    }
    if espeak_data:
        result["espeak_data"] = {
            "files": len(espeak_data),
            "inventory_sha256": metadata_digest(json.dumps(espeak_data, sort_keys=True)),
        }
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True, help="New JSON output")
    args = parser.parse_args()
    if args.out.exists():
        parser.error("Output file already exists.")
    found = collect_packages()
    evidence = {
        "scope": "Preview Python dependency metadata and selected binary file hashes. Not an SBOM or redistribution clearance.",
        "platform": {"system": platform.system(), "architecture": platform.machine(),
                     "python": platform.python_version()},
        "roots": list(ROOTS),
        "packages": [record_package(name, value) for name, value in sorted(found.items())],
    }
    with args.out.open("x", encoding="utf-8") as file:
        json.dump(evidence, file, indent=2, sort_keys=True)
        file.write("\n")


if __name__ == "__main__":
    main()
