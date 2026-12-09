#!/usr/bin/env bash
# Provision the experimental Mithi Tiny model pack on Ubuntu.
# Run as root: MITHI_REVISION=<reviewed-40-char-hf-commit> bash tools/install_mithi_tiny.sh
set -Eeuo pipefail
umask 027

SERVICE_USER="${SWARAI_SERVICE_USER:-swarai}"
SERVICE_GROUP=""
MODEL_ID="Oomni/mithi-tiny"
MODEL_REVISION="${MITHI_REVISION:-}"
VENV="/opt/swarai/venv"
MODEL_DIR="/var/lib/swarai/models/mithi-tiny"
MANIFEST_DIR="/var/lib/swarai/manifests"
MANIFEST="$MANIFEST_DIR/mithi-tiny.sha256.json"
REVISION_RECORD="$MANIFEST_DIR/mithi-tiny.revision"
FREEZE_RECORD="$MANIFEST_DIR/mithi-tiny-python-freeze.txt"

fail() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }

[[ "$EUID" -eq 0 ]] || fail "Run this script as root (for example: sudo env MITHI_REVISION=... bash tools/install_mithi_tiny.sh)."
command -v python3 >/dev/null 2>&1 || fail "python3 is required; install python3 and python3-venv first."
command -v runuser >/dev/null 2>&1 || fail "runuser is required (Ubuntu util-linux)."
python3 -m venv --help >/dev/null 2>&1 || fail "python3-venv is required; install the Ubuntu python3-venv package."

[[ "$MODEL_REVISION" =~ ^[0-9a-fA-F]{40}$ ]] || fail "Set MITHI_REVISION to a reviewed full 40-character Hugging Face commit SHA; floating branches are not accepted."

python3 - <<'PY' || fail "Python 3.10 or newer is required."
import sys
raise SystemExit(0 if sys.version_info >= (3, 10) else 1)
PY

if ! id "$SERVICE_USER" >/dev/null 2>&1; then
  useradd --system --home /var/lib/swarai --create-home --shell /usr/sbin/nologin "$SERVICE_USER"
fi

SERVICE_GROUP="$(id -gn "$SERVICE_USER")"
install -d -o "$SERVICE_USER" -g "$SERVICE_GROUP" /opt/swarai "$MODEL_DIR" "$MANIFEST_DIR"

if find "$MODEL_DIR" -mindepth 1 -maxdepth 1 -print -quit | grep -q .; then
  fail "$MODEL_DIR is not empty. Refusing to overwrite an existing model pack; move it aside after reviewing it."
fi

if [[ ! -x "$VENV/bin/python" ]]; then
  runuser -u "$SERVICE_USER" -- python3 -m venv "$VENV"
fi

runuser -u "$SERVICE_USER" -- "$VENV/bin/python" -m pip install --upgrade pip huggingface_hub
runuser -u "$SERVICE_USER" -- "$VENV/bin/hf" download "$MODEL_ID" \
  --revision "$MODEL_REVISION" \
  --local-dir "$MODEL_DIR"

runuser -u "$SERVICE_USER" -- "$VENV/bin/pip" install \
  "torch>=2.4" "transformers>=5.0" "safetensors>=0.4" \
  "numpy>=1.26" "soundfile>=0.12" "misaki[en]>=0.9.4" \
  "espeakng-loader>=0.2.4" "phonemizer-fork>=3.3.2" \
  "spacy>=3.8" "num2words>=0.5"
runuser -u "$SERVICE_USER" -- "$VENV/bin/python" -m spacy download en_core_web_sm
runuser -u "$SERVICE_USER" -- "$VENV/bin/python" -m pip check

[[ -s "$MODEL_DIR/run.py" ]] || fail "Downloaded snapshot is missing run.py."
[[ -s "$MODEL_DIR/LICENSE" ]] || fail "Downloaded snapshot is missing LICENSE."
[[ -s "$MODEL_DIR/config.json" ]] || fail "Downloaded snapshot is missing config.json."

printf '%s\n' "$MODEL_REVISION" > "$REVISION_RECORD"
runuser -u "$SERVICE_USER" -- "$VENV/bin/python" -m pip freeze --all > "$FREEZE_RECORD"
chown "$SERVICE_USER:$SERVICE_GROUP" "$REVISION_RECORD" "$FREEZE_RECORD"
chmod 0640 "$REVISION_RECORD" "$FREEZE_RECORD"

python3 - "$MODEL_DIR" "$MANIFEST" <<'PY'
import hashlib
import json
import os
import sys
import tempfile
from pathlib import Path

root = Path(sys.argv[1]).resolve(strict=True)
manifest = Path(sys.argv[2])
entries = []

for path in sorted(root.rglob("*")):
    if path.is_symlink():
        raise SystemExit(f"Refusing symlink in downloaded model pack: {path}")
    if not path.is_file():
        continue
    relative = path.relative_to(root)
    # Hugging Face local-dir cache metadata is not model input and can change
    # independently of the pinned model snapshot.
    if ".cache" in relative.parts:
        continue
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    entries.append({"path": relative.as_posix(), "sha256": digest.hexdigest()})

if not entries:
    raise SystemExit("No model files were found to hash.")

manifest.parent.mkdir(parents=True, exist_ok=True)
fd, temporary = tempfile.mkstemp(prefix=manifest.name + ".", dir=manifest.parent)
try:
    with os.fdopen(fd, "w", encoding="utf-8") as stream:
        json.dump({"version": 1, "files": entries}, stream, indent=2)
        stream.write("\n")
    os.chmod(temporary, 0o640)
    os.replace(temporary, manifest)
except Exception:
    try:
        os.unlink(temporary)
    except FileNotFoundError:
        pass
    raise

print(f"Created SHA-256 manifest for {len(entries)} model files: {manifest}")
PY

chown "$SERVICE_USER:$SERVICE_GROUP" "$MANIFEST"
chmod 0640 "$MANIFEST"
chown -R "$SERVICE_USER:$SERVICE_GROUP" "$MODEL_DIR" "$VENV"

printf '\nMithi Tiny provisioning completed.\n'
printf 'Model: %s\nRevision: %s\nManifest: %s\nPython freeze: %s\n' \
  "$MODEL_DIR" "$MODEL_REVISION" "$MANIFEST" "$FREEZE_RECORD"
printf '\nNext: run the manual Hindi/English CPU smoke tests in docs/MODEL_PACK_MITHI_TINY.md, listen to the WAV files, then enable the SwarAI API.\n'
