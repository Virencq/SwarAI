# Mithi Tiny model pack (experimental)

## Selection and status

Mithi Tiny is the first CPU TTS baseline for SwarAI: 13.2M parameters, approximately 9.9 MB of weights, 24 kHz mono output, Hindi and English support, and two voices (Satvik and Charvi). The upstream model card declares Apache-2.0 and explicitly permits commercial use with attribution.

This is an **experimental baseline**, not a production-quality or ElevenLabs-equivalent voice. Upstream documents flatter prosody than larger systems, limited voice choice, possible pronunciation errors for rare names and loanwords, and no published MOS or independent human evaluation. It has no native Hinglish mode; the current API accepts `hi` or `en` per utterance. Hinglish requires a separate text-normalisation/language-routing layer and native-speaker evaluation.

Sources:
- Model card: https://huggingface.co/Oomni/mithi-tiny
- Upstream licence: https://huggingface.co/Oomni/mithi-tiny/blob/main/LICENSE

## Revision pinning — mandatory for a controlled install

Do not deploy from a moving `main` revision without recording the exact model commit. Select and review a full 40-character Hugging Face commit SHA from the model's revision history before downloading. Set it explicitly in the shell:

```bash
export MITHI_REVISION="REPLACE_WITH_REVIEWED_40_CHARACTER_COMMIT_SHA"
case "$MITHI_REVISION" in
  (*[!0-9a-fA-F]*|'') echo "MITHI_REVISION must be a hexadecimal commit SHA" >&2; exit 1 ;;
esac
if [ "${#MITHI_REVISION}" -ne 40 ]; then
  echo "Use the full 40-character commit SHA, not main or a short hash" >&2
  exit 1
fi
```

Keep this SHA in the deployment record. A model revision identifies the upstream snapshot; the local SHA-256 manifest described below records the exact files actually installed. Neither one replaces the other.

## Automated provisioning helper

From the repository root on Ubuntu, the provisioning script can create the service account, install the pinned model snapshot and Python runtime, capture the dependency freeze, and generate the local SHA-256 manifest:

```bash
sudo env MITHI_REVISION="REPLACE_WITH_REVIEWED_40_CHARACTER_COMMIT_SHA" \
  bash tools/install_mithi_tiny.sh
```

The script requires a full 40-character Hugging Face commit SHA and refuses to overwrite a non-empty model directory. It does not run an audio-quality test or start the API. After it finishes, complete the manual Hindi/English smoke tests below. If provisioning stops part-way through, inspect the paths it reports and move any partial model directory aside before retrying; the script intentionally will not overwrite it.

## Manual install on Ubuntu

Use a dedicated Python virtual environment. Upstream requires Python 3.10 or newer. Keep model data under `/var/lib/swarai` and the runtime environment under `/opt/swarai`:

```bash
sudo apt update
sudo apt install -y python3 python3-venv
id -u swarai >/dev/null 2>&1 || sudo useradd --system --home /var/lib/swarai --create-home --shell /usr/sbin/nologin swarai
sudo install -d -o swarai -g swarai /opt/swarai /var/lib/swarai/models /var/lib/swarai/manifests
sudo -u swarai python3 -m venv /opt/swarai/venv
sudo -u swarai /opt/swarai/venv/bin/python -m pip install --upgrade pip huggingface_hub

sudo -u swarai env MITHI_REVISION="$MITHI_REVISION" \
  /opt/swarai/venv/bin/hf download Oomni/mithi-tiny \
  --revision "$MITHI_REVISION" \
  --local-dir /var/lib/swarai/models/mithi-tiny

printf '%s\n' "$MITHI_REVISION" | \
  sudo tee /var/lib/swarai/manifests/mithi-tiny.revision >/dev/null
sudo chown swarai:swarai /var/lib/swarai/manifests/mithi-tiny.revision
sudo chmod 0640 /var/lib/swarai/manifests/mithi-tiny.revision

sudo -u swarai /opt/swarai/venv/bin/pip install \
  "torch>=2.4" "transformers>=5.0" "safetensors>=0.4" \
  "numpy>=1.26" "soundfile>=0.12" "misaki[en]>=0.9.4" \
  "espeakng-loader>=0.2.4" "phonemizer-fork>=3.3.2" \
  "spacy>=3.8" "num2words>=0.5"
sudo -u swarai /opt/swarai/venv/bin/python -m spacy download en_core_web_sm
sudo chown -R swarai:swarai /var/lib/swarai/models/mithi-tiny
```

The version ranges above reproduce the upstream installation requirements, not a fully locked dependency environment. After a successful install, capture the exact resolved Python package versions and retain the output with the deployment record:

```bash
sudo -u swarai /opt/swarai/venv/bin/pip freeze --all \
  | sudo tee /var/lib/swarai/manifests/mithi-tiny-python-freeze.txt >/dev/null
sudo chown swarai:swarai /var/lib/swarai/manifests/mithi-tiny-python-freeze.txt
sudo chmod 0640 /var/lib/swarai/manifests/mithi-tiny-python-freeze.txt
sudo -u swarai /opt/swarai/venv/bin/pip check
```

Review the licence of every installed Python distribution separately before redistribution or paid deployment. The model's Apache-2.0 licence does not automatically grant rights to every runtime dependency.

## Upstream CPU smoke test

Run this before enabling the Rust API:

```bash
sudo -u swarai /opt/swarai/venv/bin/python \
  /var/lib/swarai/models/mithi-tiny/run.py \
  --device cpu --threads 2 --lang hi --voice charvi \
  --text "नमस्ते, आप कैसे हैं?" --out /tmp/swarai-test.wav
file /tmp/swarai-test.wav
```

Listen to the generated WAV. Verify Hindi pronunciation and audio integrity. Repeat with English and the second voice. This is a manual smoke test, not a quality or performance benchmark.

## Integrity manifest

After reviewing the downloaded snapshot and its licence, generate the version-1 SHA-256 manifest using the procedure in [Factory Server Deployment](FACTORY_SERVER_DEPLOYMENT.md#model-pack-integrity-preflight). Keep the manifest outside the model directory. Retain all of the following together:

- Full upstream commit SHA in `mithi-tiny.revision`.
- Upstream `LICENSE` and model card/README from the downloaded snapshot.
- SHA-256 manifest for the installed model files.
- Python package freeze and dependency licence audit.
- Date, operator and host used for installation.

Do not generate a new manifest automatically at service startup. A manifest generated from an untrusted replacement merely blesses those replacement bytes. SHA-256 verifies local files against the retained manifest; it does not prove upstream provenance or licensing.

## Verify model integrity before service start

After provisioning, verify the retained manifest without importing PyTorch or loading model weights:

```bash
sudo -u swarai python3 tools/verify_model_manifest.py \
  --model-dir /var/lib/swarai/models/mithi-tiny \
  --manifest /var/lib/swarai/manifests/mithi-tiny.sha256.json
```

Exit code 0 means every listed file matches its recorded SHA-256 digest; exit code 1 reports missing or changed files; exit code 2 indicates an invalid manifest or unsafe path. The verifier rejects duplicate entries, path traversal, absolute paths and symlinks. It checks files listed in the manifest; it does not establish upstream provenance, detect unlisted additions, or verify licensing. Keep the manifest protected and generated only during a reviewed installation.

## Configure SwarAI API

Set these values in the protected service environment:

```ini
SWARAI_MITHI_DIR=/var/lib/swarai/models/mithi-tiny
SWARAI_PYTHON=/opt/swarai/venv/bin/python
SWARAI_WORKER_SCRIPT=/opt/swarai/runtime/mithi_worker.py
SWARAI_TTS_THREADS=2
SWARAI_TTS_TIMEOUT_SECS=120
SWARAI_MODEL_MANIFEST=/var/lib/swarai/manifests/mithi-tiny.sha256.json
SWARAI_BIND=127.0.0.1:8787
```

Install the repository's `runtime/mithi_worker.py` at the configured worker path, then start the API using the systemd unit in [Factory Server Deployment](FACTORY_SERVER_DEPLOYMENT.md).

Health check:

```bash
curl http://127.0.0.1:8787/health
```

Synthesis request:

```bash
curl -X POST http://127.0.0.1:8787/v1/audio/speech \
  -H 'Content-Type: application/json' \
  -d '{"text":"नमस्ते, आप कैसे हैं?","language":"hi","voice":"charvi"}' \
  --output /tmp/swarai-output.wav
file /tmp/swarai-output.wav
```

Available voices are currently `charvi` and `satvik`; supported utterance language values are `hi` and `en`.

## Factory CPU policy

Target host: Ubuntu Server, Intel Core i5-7500U, 12 GB RAM, SSD, CPU-only.

- Begin with one inference at a time and `SWARAI_TTS_THREADS=2`.
- Do not infer concurrency capacity from the small parameter count or weight-file size.
- Measure cold worker startup, warm synthesis latency, real-time factor, peak RSS and CPU utilisation using representative Hindi and English utterances.
- Run a 30-minute single-call soak test before testing two concurrent calls.
- Increase concurrency only if audio deadlines are met and CPU, memory and queue depth retain safe headroom.
- This API currently returns a complete WAV per request; it is not incremental audio streaming.
- Keep the service on loopback behind the private agent/Pipecat integration. Do not expose port 8787 directly to the internet.

The upstream model card's limitations and absence of published MOS remain relevant even if the installation smoke test succeeds.

## Alternative model — not selected for this host yet

Oomni Mithi v2 Flash is an Apache-2.0, 99.1M-parameter model with 10 voices and approximately 199 MB of weights. Its model card documents CPU inference, but its published timing is on an AMD EPYC 9554 server (about 3 seconds for a 7-second utterance at four threads). That hardware is not comparable to the factory i5-7500U. Keep v2 Flash as a later voice-quality candidate; do not replace Tiny on this host until memory, latency and native-speaker quality are measured locally.

Source: https://huggingface.co/Oomni/mithi-v2-flash

## Current implementation boundary

The Rust adapter starts `runtime/mithi_worker.py` lazily on the first synthesis request. The worker loads the model once, sends a readiness handshake and handles sequential JSON-lines requests while remaining warm. Rust supervises the child process, applies bounded startup/request timeouts, rejects oversized protocol responses and discards a failed worker so a later request can start cleanly.

This repository contains the adapter and deployment instructions. It does **not** mean the model has been installed on the factory server, that synthesis has been tested there, or that latency/quality targets have passed.
