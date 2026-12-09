# Factory Server Deployment — Ubuntu Server

## Hardware target

- OS: Ubuntu Server (64-bit)
- CPU: Intel Core i5-7500U (2 cores / 4 threads)
- RAM: 12 GB
- Storage: SSD
- Accelerator: CPU-only; no GPU assumed
- Initial business target: 1–3 simultaneous telephone calls

This is a constrained edge host. It is suitable for an integration prototype and a carefully benchmarked low-volume deployment. **One to three concurrent calls are a target to validate, not a capacity guarantee.** Start with one live call, then test two and three under realistic load.

## Deployment decision

Use a hybrid architecture:

1. SwarAI is a separate Rust service on the factory server.
2. Pipecat remains the real-time voice orchestration layer in its own Python virtual environment.
3. The Independent AI Agent Platform API handles agent workflow, sales logic and WACRM integration.
4. Use a hosted LLM initially. Do not run a large local LLM on this 12 GB host.
5. VoiceLink remains the external SIP/telephony provider. The server must have stable internet connectivity and the SIP/RTP reachability required by the provider.
6. The first local TTS adapter is Mithi Tiny, invoked through an isolated Python process. Keep STT provider selection configurable; use hosted STT until a commercially cleared local model passes Hindi/Hinglish and CPU benchmarks.

Pipecat is Python-based; keeping it separate does not change SwarAI's Rust-owned API and orchestration. Model-specific Python dependencies are isolated behind the Rust model adapter.

## Resource and concurrency policy

Initial conservative limits:

- One active local neural inference job at a time; the API returns HTTP 429 if another synthesis is active.
- One live call for the first acceptance test.
- Mithi Tiny thread count defaults to 2 and is configurable from 1 to 4.
- Keep the number of Pipecat workers low; do not spawn one heavyweight model process per call.
- Keep the LLM remote.
- Do not run model training, fine-tuning or large embedding jobs on this host.

Promote to two and then three simultaneous calls only when all active sessions maintain real-time audio, CPU remains below sustained saturation, memory has safe headroom, and no audio queues grow continuously. If not, use cloud STT/TTS fallback or move inference to a stronger host.

## TTS model pack

The first experimental model pack is Oomni/Mithi Tiny. Its upstream model card declares Apache-2.0, permits commercial use with attribution, lists Hindi and English, reports 13.2M parameters / approximately 9.9 MB of weights and documents CPU execution. It has two voices (Satvik and Charvi), flatter prosody than larger systems, no published MOS evaluation and no native Hinglish mode. Do not describe it as production quality until native-speaker tests pass. The Rust adapter starts runtime/mithi_worker.py lazily on the first request. After loading Mithi, the worker sends an explicit JSON readiness handshake; Rust waits for this signal before sending synthesis requests. Startup and synthesis each have a bounded timeout. A startup timeout or worker failure discards the child process so a later request can start a clean worker. Install the worker at /opt/swarai/runtime/mithi_worker.py and set SWARAI_WORKER_SCRIPT.

Install Python prerequisites, create the service account, then install the model under the service data directory and the Python environment under /opt/swarai:

```bash
sudo apt update
sudo apt install -y python3 python3-venv
id -u swarai >/dev/null 2>&1 || sudo useradd --system --home /var/lib/swarai --create-home --shell /usr/sbin/nologin swarai
sudo install -d -o swarai -g swarai /opt/swarai /opt/swarai/runtime /var/lib/swarai/models
sudo -u swarai python3 -m venv /opt/swarai/venv
sudo -u swarai /opt/swarai/venv/bin/python -m pip install --upgrade pip huggingface_hub
sudo -u swarai /opt/swarai/venv/bin/hf download Oomni/mithi-tiny --local-dir /var/lib/swarai/models/mithi-tiny
sudo -u swarai /opt/swarai/venv/bin/pip install \
  "torch>=2.4" "transformers>=5.0" "safetensors>=0.4" \
  "numpy>=1.26" "soundfile>=0.12" "misaki[en]>=0.9.4" \
  "espeakng-loader>=0.2.4" "phonemizer-fork>=3.3.2" \
  "spacy>=3.8" "num2words>=0.5"
sudo -u swarai /opt/swarai/venv/bin/python -m spacy download en_core_web_sm
sudo install -m 0644 runtime/mithi_worker.py /opt/swarai/runtime/mithi_worker.py\nsudo chown -R swarai:swarai /var/lib/swarai /opt/swarai
```

Run an upstream smoke test before starting the service:

```bash
sudo -u swarai /opt/swarai/venv/bin/python \
  /var/lib/swarai/models/mithi-tiny/run.py \
  --device cpu --threads 2 --lang hi --voice charvi \
  --text "नमस्ते, आप कैसे हैं?" --out /tmp/swarai-test.wav
file /tmp/swarai-test.wav
```

Listen to the output. Verify Hindi pronunciation, voice quality and resource use. Preserve the model licence and attribution. Review each installed Python dependency's licence separately.

More detail: docs/MODEL_PACK_MITHI_TINY.md and docs/MODEL_LICENSE_REGISTER.md.


## Model-pack integrity preflight

When TTS is enabled, create a SHA-256 manifest from the exact model directory
after downloading and reviewing the intended model revision. Keep the manifest
outside the model directory so it cannot hash itself. The API verifies every
listed file before startup completes when `SWARAI_MODEL_MANIFEST` is set.
A missing file, unsafe path, duplicate entry, malformed digest or hash
mismatch is a startup error. The manifest is optional for backwards
compatibility, but should be configured for controlled deployments.

Create the manifest on the trusted download/build machine (Python standard
library only; no model files are uploaded anywhere):

```bash
sudo install -d -o swarai -g swarai -m 0750 /var/lib/swarai/manifests
sudo -u swarai /opt/swarai/venv/bin/python - <<'PY'
import hashlib
import json
from pathlib import Path

root = Path("/var/lib/swarai/models/mithi-tiny").resolve()
manifest = Path("/var/lib/swarai/manifests/mithi-tiny.sha256.json")
files = []
for path in sorted(root.rglob("*")):
    if path.is_symlink():
        raise SystemExit(f"Refusing symlink in model pack: {path}")
    if path.is_file():
        digest = hashlib.sha256()
        with path.open("rb") as stream:
            for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                digest.update(chunk)
        files.append({"path": path.relative_to(root).as_posix(),
                      "sha256": digest.hexdigest()})
if not files:
    raise SystemExit("No regular files found in model directory")
manifest.write_text(json.dumps({"version": 1, "files": files},
                                indent=2) + "\n", encoding="utf-8")
print(f"Wrote {len(files)} file hashes to {manifest}")
PY
sudo chown swarai:swarai /var/lib/swarai/manifests/mithi-tiny.sha256.json
sudo chmod 0640 /var/lib/swarai/manifests/mithi-tiny.sha256.json
```

Review and retain the manifest alongside the model revision record. Regenerate
it only after an intentional model update; do not use a freshly generated
manifest to bless an unexplained or untrusted change. The verifier streams
file contents in 64 KiB chunks and rejects paths that escape the model root,
including symlink escapes. It does not establish upstream provenance or
licence rights: pin the source revision and retain its licence/attribution
separately.

## Build and run SwarAI

Install the stable Rust toolchain and build on the Ubuntu host (or build for the exact target architecture):

```bash
sudo apt update
sudo apt install -y build-essential pkg-config curl git python3 python3-venv
# Install Rust using the official rustup installer, then reopen the shell.
git clone https://github.com/Virencq/SwarAI.git
cd SwarAI
cargo build --release -p swarai-api
```

Install the binary and create the protected environment file:

```bash
sudo install -m 0755 target/release/swarai-api /opt/swarai/swarai-api
sudo install -d -m 0750 -o root -g swarai /etc/swarai
sudo tee /etc/swarai/swarai.env >/dev/null <<'EOF'
SWARAI_BIND=127.0.0.1:8787
SWARAI_MITHI_DIR=/var/lib/swarai/models/mithi-tiny
SWARAI_PYTHON=/opt/swarai/venv/bin/python
SWARAI_TTS_THREADS=2
SWARAI_TTS_TIMEOUT_SECS=120
SWARAI_MODEL_MANIFEST=/var/lib/swarai/manifests/mithi-tiny.sha256.json
EOF
sudo chown root:swarai /etc/swarai/swarai.env
sudo chmod 0640 /etc/swarai/swarai.env
```

Create /etc/systemd/system/swarai.service:

```ini
[Unit]
Description=SwarAI Voice Runtime
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
User=swarai
Group=swarai
EnvironmentFile=/etc/swarai/swarai.env
ExecStart=/opt/swarai/swarai-api
Restart=on-failure
RestartSec=3
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=strict
ProtectHome=true
ReadWritePaths=/var/lib/swarai /var/log/swarai
LimitNOFILE=65536

[Install]
WantedBy=multi-user.target
```

Then:

```bash
sudo systemctl daemon-reload
sudo systemctl enable --now swarai
curl http://127.0.0.1:8787/health
sudo systemctl status swarai --no-pager
```

The health response includes tts_configured. It should be true when the model path environment variable is set. If service startup fails, inspect journalctl -u swarai -n 100 --no-pager.

## API smoke test

The current experimental endpoint accepts a single utterance and returns a WAV file. It is not yet a streaming API. The Mithi model is kept loaded in a persistent worker process between requests; synthesis remains serialized to one job at a time. Each worker response has a configurable timeout (`SWARAI_TTS_TIMEOUT_SECS`, default 120 seconds, accepted range 5–600). On timeout the Rust adapter kills and discards the worker; the next request starts a fresh process and reloads the model. The timeout includes cold model startup on the first request, so choose a value that accommodates measured startup time on the target host. The Rust reader also rejects worker protocol lines larger than 1 MiB and terminates the failed worker rather than parsing an unbounded response.

```bash
curl -X POST http://127.0.0.1:8787/v1/audio/speech \
  -H 'Content-Type: application/json' \
  -d '{"text":"नमस्ते, आप कैसे हैं?","language":"hi","voice":"charvi"}' \
  --output /tmp/swarai-output.wav
file /tmp/swarai-output.wav
```

Supported language values are hi and en. Supported voices are charvi and satvik. One synthesis runs at a time. Keep port 8787 on loopback; do not expose it directly to the internet.

## Agent platform and Pipecat

- Deploy the existing FastAPI service in a dedicated Python virtual environment using the repository's pinned requirements.
- Run Pipecat in a separate virtual environment/process with the project's pinned, tested Python version and dependencies.
- Keep SwarAI's inference API behind a private loopback connection initially.
- Configure the Pipecat SwarAI adapter with the internal service URL; do not hard-code model names or provider secrets in source.
- Configure VoiceLink credentials and runtime keys in a root-readable or service-readable environment file, never in Git or the desktop bundle.
- Keep WACRM credentials encrypted server-side using the existing integration design and a strong, separately backed-up encryption key.
- Use PostgreSQL before multi-tenant production; SQLite is acceptable only for a single-node development/controlled pilot with backups and no concurrent write-heavy workload.

## Network and security

- Use a fixed LAN address and DHCP reservation; use a static public IP or a supported secure SIP connectivity method if required by VoiceLink.
- Terminate HTTPS with a valid TLS certificate.
- Do not expose ports 8000, 8787, database ports or internal Pipecat control ports directly to the internet.
- Allow SIP/RTP traffic only according to VoiceLink's current trunk documentation and account settings.
- Use a firewall, SSH key authentication, security updates and least-privilege service accounts.
- Store API tokens in protected environment files or a secrets manager; never commit real values.
- Default to no audio recording. If recording is enabled, obtain required consent, set retention and deletion policies, and restrict access.
- Keep call transcripts, audio and CRM data tenant-scoped; do not log secrets or raw audio by default.

## Acceptance test plan

1. Verify SwarAI health endpoint reports TTS configured.
2. Run a Hindi and an English TTS request; inspect the WAV output and listen to both.
3. Capture CPU, peak RSS, first-audio latency and real-time factor for 20 representative utterances.
4. Run one VoiceLink test call; verify duplex audio, interruption/barge-in, hang-up cleanup and WACRM call outcome persistence.
5. Run a 30-minute single-call soak test and capture CPU, RAM, RTF, first-audio latency, dropped frames and queue depth.
6. Repeat with two calls, then three calls. Record per-call and aggregate results.
7. If any session misses real-time audio or memory/CPU headroom becomes unsafe, cap concurrency and use cloud fallback or stronger inference hardware.

## Current implementation status

The repository now contains an experimental persistent Mithi Tiny TTS worker, a Rust JSON-lines process adapter and a bounded REST endpoint for WAV synthesis, in addition to the Rust core and health endpoint. This repository work has **not** installed or started the service on the factory Ubuntu server. STT, Hinglish auto-routing, real-time streaming, authentication, API keys, tenant quotas, metering, Pipecat adapter and production security remain incomplete. Run the installation and acceptance tests above before calling the server deployed.


## Optional local Whisper STT activation

The Rust API can now start the local Whisper adapter when both
`SWARAI_WHISPER_SERVER_BIN` and `SWARAI_WHISPER_MODEL` are set. If neither is
set, STT remains disabled and `/health` reports `stt_configured: false`.
If only one is set, or either path is invalid, the API fails startup rather
than silently advertising an unusable STT backend.

Add these entries to the protected `/etc/swarai/swarai.env` only after
installing and auditing the exact whisper.cpp binary and model:

```ini
SWARAI_WHISPER_SERVER_BIN=/opt/swarai/bin/whisper-server
SWARAI_WHISPER_MODEL=/opt/swarai/models/ggml-tiny.bin
SWARAI_WHISPER_PORT=18080
SWARAI_WHISPER_THREADS=2
SWARAI_WHISPER_INTEGRITY_ROOT=/opt/swarai
SWARAI_WHISPER_MANIFEST=/var/lib/swarai/manifests/whisper.sha256.json
SWARAI_WHISPER_STARTUP_TIMEOUT_SECS=120
SWARAI_WHISPER_REQUEST_TIMEOUT_SECS=120
```

Startup timeout accepts 1–600 seconds; request timeout accepts 5–3600
seconds. The server binds to IPv4 loopback and the API serializes local STT
inference to one request at a time. After the listener starts, SwarAI submits
a one-second 16 kHz mono PCM-silence request through the actual multipart
`/inference` endpoint and validates the returned `verbose_json` schema.
An empty transcript is valid for silence; an HTTP or schema failure prevents
startup. The probe uses the configured request timeout and runs on a blocking
thread outside the Tokio runtime. `/health` reports STT configured only after
this probe succeeds. This verifies model-load/inference-path readiness, not
Hindi/Hinglish accuracy or production performance. Do not expose port 18080.

The transcription endpoint accepts validated 16-bit PCM WAV and optional
`X-SwarAI-Language` values `auto`, `hindi_in`, `english_in`, or
`hinglish_in`. The latter two regional modes map to Whisper's generic
`en`/automatic detection respectively; they do not guarantee Indian accent
classification or Hinglish code-switch accuracy. Verify those with a
representative native-speaker evaluation set before production use.


## Whisper executable and model integrity preflight

For controlled STT deployments, place the Whisper executable and model under
one integrity root (the example uses `/opt/swarai`) and keep the manifest
outside that root. Set both `SWARAI_WHISPER_INTEGRITY_ROOT` and
`SWARAI_WHISPER_MANIFEST`. Startup verifies every manifest entry and also
requires that the exact configured executable and model paths are individually
covered by verified entries. A valid manifest that omits either file is
rejected. The manifest uses the same version-1 JSON structure as the Mithi
manifest, but has its own root and file list.

Example layout:

```text
/opt/swarai/
  bin/whisper-server
  models/ggml-tiny.bin
/var/lib/swarai/manifests/whisper.sha256.json
```

Generate the manifest only after fetching and auditing the intended upstream
binary and model revision. This script hashes exactly the two configured
artifacts and uses Python's standard library:

```bash
sudo -u swarai /opt/swarai/venv/bin/python - <<'PY'
import hashlib
import json
from pathlib import Path

root = Path("/opt/swarai").resolve()
files = []
for relative in ("bin/whisper-server", "models/ggml-tiny.bin"):
    path = root / relative
    if path.is_symlink() or not path.is_file():
        raise SystemExit(f"Expected regular file, refusing: {path}")
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    files.append({"path": relative, "sha256": digest.hexdigest()})

manifest = Path("/var/lib/swarai/manifests/whisper.sha256.json")
manifest.parent.mkdir(parents=True, exist_ok=True)
manifest.write_text(json.dumps({"version": 1, "files": files},
                               indent=2) + "\n", encoding="utf-8")
print(f"Wrote hashes for {len(files)} Whisper artifacts to {manifest}")
PY
sudo chown swarai:swarai /var/lib/swarai/manifests/whisper.sha256.json
sudo chmod 0640 /var/lib/swarai/manifests/whisper.sha256.json
```

The manifest must be regenerated and reviewed after an intentional binary or
model update. Never regenerate it automatically during API startup, because
that would bless an unverified replacement. SHA-256 establishes local
integrity against the retained manifest; it does not prove upstream
authenticity, source revision or licensing. Record and audit those separately.

## TTS startup configuration validation

If `SWARAI_MITHI_DIR` is unset, TTS remains disabled and the API can start
without a local TTS model. If it is set, startup now requires an existing
model directory containing `run.py` and an existing worker script at
`SWARAI_WORKER_SCRIPT` (or the default
`/opt/swarai/runtime/mithi_worker.py`). Invalid explicit paths stop API
startup with a configuration error rather than silently disabling TTS.

When TTS is enabled, `SWARAI_TTS_THREADS` must be an integer from 1 to 4
(default 2), and `SWARAI_TTS_TIMEOUT_SECS` must be an integer from 5 to 600
(default 120). Invalid values now fail startup instead of silently falling
back to defaults. The Python executable is still resolved by the operating
system when the worker is launched; confirm that `SWARAI_PYTHON` points to
the intended virtual-environment interpreter.


## Repeatable TTS latency benchmark

After the service and one of the currently supported Mithi voices are manually configured, run the repository's standard-library benchmark client from the repository root:

```bash
python3 tools/benchmark_tts.py --base-url http://127.0.0.1:8787 \
  --voice charvi --iterations 5 --output-dir benchmark-results
```

The first request for each language case is recorded separately as cold-start latency (including lazy worker/model startup if this is the first request after service start). Subsequent requests are warm samples. The JSON report contains median and p95 client-observed latency and real-time factor (RTF = synthesis wall time / generated WAV duration). WAV samples and the report are written to the selected output directory; no source or model files are changed. Use the same service state, host load and utterance set when comparing runs.

The current harness covers a Hindi and an English request using the two currently implemented Mithi voice IDs (charvi, satvik). It does not claim Hinglish synthesis support or implement the requested four final voice identities. It does not measure service CPU, peak RSS, acoustic quality, first streamed audio (the endpoint is non-streaming), or concurrent-call capacity. Capture CPU/RAM separately on the target host (for example with pidstat and /usr/bin/time -v) and complete native-speaker and 1/2/3-call acceptance tests before assigning capacity figures. Do not interpret the client-side RTF alone as proof of real-time telephony readiness.
