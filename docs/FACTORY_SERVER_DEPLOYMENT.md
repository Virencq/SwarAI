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
6. Start with local TTS only after its model passes CPU and latency benchmarks. Keep STT provider selection configurable; use a hosted STT fallback if local recognition overloads the CPU.

Pipecat is Python-based; keeping it separate does not change SwarAI's Rust-native runtime goal. Pipecat's transport layer supports WebSocket connections for telephony providers and custom connections.

## Resource and concurrency policy

Initial conservative limits:

- One active local neural inference job at a time.
- One live call for the first acceptance test.
- Keep the number of Pipecat workers low; do not spawn one heavyweight model process per call.
- Load each approved model once and share it safely across sessions where its runtime supports concurrent requests.
- Bound audio queues and reject or queue new work rather than allowing unbounded memory growth.
- Keep the LLM remote.
- Do not run model training, fine-tuning or large embedding jobs on this host.

Promote to two and then three simultaneous calls only when all active sessions maintain real-time audio, CPU remains below sustained saturation, memory has safe headroom, and no audio queues grow continuously. If not, use cloud STT/TTS fallback or move inference to a stronger host.

## Inference backend

Evaluate sherpa-onnx first for Rust-accessible local speech functions. Its Rust bindings expose streaming/offline ASR, offline TTS and VAD, and publish Linux x86_64 build support. This is an inference framework, not a guarantee that every candidate model is supported. Select only a model with a compatible exported format, a clear commercial licence, Hindi/Indian-English/Hinglish evidence, and measured performance on this exact CPU.

Do not assume a model's compressed weight size equals its runtime RAM requirement. Measure peak resident memory after model load and during synthesis/recognition. Keep model files out of Git; install approved model packs under `/var/lib/swarai/models` and record their version, checksum, source and licence in a manifest.

Model acceptance gates:
- Hindi, Indian English and code-switched Hinglish reviewed by native speakers.
- Local inference real-time factor (RTF) at or below 1.0 at the intended concurrency.
- First-audio latency measured from end-of-text / first complete phrase.
- Peak memory and CPU measured during a 30-minute call soak test.
- Telephone-band audio quality checked through the actual VoiceLink path.
- Model, weights, tokenizer and dataset licences reviewed separately.

## Service layout

Suggested filesystem layout:

```text
/opt/swarai/                 # release binary and application files
/etc/swarai/swarai.env       # operator-managed configuration, mode 0640
/var/lib/swarai/models/      # approved model packs
/var/lib/agent-platform/     # local data only if SQLite is used
/var/log/swarai/             # structured service logs
```

Keep the SwarAI API bound to loopback initially (`127.0.0.1:8787`). Keep the agent API and Pipecat control endpoints private as well. Expose only the required HTTPS/WebSocket routes through a TLS reverse proxy. SIP signalling and RTP media ports must be opened only as specified by the VoiceLink account configuration; do not guess or broadly expose UDP ranges.

## Build and run SwarAI

Install the stable Rust toolchain and build on the Ubuntu host (or build for the exact target architecture):

```bash
sudo apt update
sudo apt install -y build-essential pkg-config curl git
# Install Rust using the official rustup installer, then reopen the shell.
git clone https://github.com/Virencq/SwarAI.git
cd SwarAI
cargo build --release -p swarai-api
```

The current scaffold exposes only `GET /health`; it does not yet provide production STT/TTS endpoints. The following service is therefore a deployment smoke test, not a finished voice engine.

Create a dedicated account and install the binary:

```bash
sudo useradd --system --home /var/lib/swarai --create-home --shell /usr/sbin/nologin swarai
sudo install -d -o swarai -g swarai /opt/swarai /var/lib/swarai/models
sudo install -m 0755 target/release/swarai-api /opt/swarai/swarai-api
```

Create `/etc/systemd/system/swarai.service`:

```ini
[Unit]
Description=SwarAI Voice Runtime
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
User=swarai
Group=swarai
Environment=SWARAI_BIND=127.0.0.1:8787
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

Only enable the service after the binary has been installed. Create `/var/log/swarai` with the service account as owner if file logging is configured; otherwise use journald.

## Agent platform and Pipecat

- Deploy the existing FastAPI service in a dedicated Python virtual environment using the repository's pinned requirements.
- Run Pipecat in a separate virtual environment/process with the project's pinned, tested Python version and dependencies.
- Keep SwarAI's HTTP/WebSocket inference API behind a private loopback connection initially.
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

1. Verify SwarAI health endpoint and agent API health endpoint.
2. Verify Pipecat can connect to the SwarAI adapter over loopback.
3. Run offline TTS and STT tests with the selected model packs.
4. Run one VoiceLink test call; verify duplex audio, interruption/barge-in, hang-up cleanup and WACRM call outcome persistence.
5. Run a 30-minute single-call soak test and capture CPU, RAM, RTF, first-audio latency, dropped frames and queue depth.
6. Repeat with two calls, then three calls. Record per-call and aggregate results.
7. If any session misses real-time audio or memory/CPU headroom becomes unsafe, cap concurrency and use cloud fallback or stronger inference hardware.

## Current implementation status

The SwarAI repository currently contains a Rust workspace and an Axum health endpoint only. STT/TTS model adapters, realtime endpoints, Pipecat adapter and production authentication are not implemented yet. Do not describe the server as running the completed voice agent until those components are built, installed and tested.
