# Mithi Tiny model pack (experimental)

## Why this is the first TTS adapter

Mithi Tiny is a compact India-first candidate: 13.2M parameters, approximately 9.9 MB of weights, 24 kHz mono output, Hindi and English support, and two built-in voices (Satvik and Charvi). Its upstream model card declares Apache-2.0 and permits commercial use with attribution. It is CPU-capable.

This is an **experimental first adapter**, not a production-quality voice claim. Upstream documents flatter prosody than larger systems, limited voice choice, pronunciation issues for rare names/loanwords, and no published MOS or independent human evaluation. It does not provide a native Hinglish mode. The API currently accepts `hi` or `en` for each utterance. The Rust adapter validates the returned file as bounded 16-bit PCM mono/stereo WAV (maximum 25 MiB and 10 minutes) before returning it; a RIFF/WAVE header alone is not treated as sufficient evidence of valid audio.

Sources:
- Model card: https://huggingface.co/Oomni/mithi-tiny
- Upstream license: https://huggingface.co/Oomni/mithi-tiny/blob/main/LICENSE

## Install on Ubuntu

Use a dedicated virtual environment. The model's upstream quick start requires Python 3.10 or newer.

```bash
sudo install -d -o swarai -g swarai /var/lib/swarai/models/mithi-tiny /opt/swarai/venv
sudo -u swarai python3 -m venv /opt/swarai/venv
sudo -u swarai /opt/swarai/venv/bin/python -m pip install --upgrade pip huggingface_hub
# Supply a reviewed, full 40-character Hugging Face commit SHA; never use main.
export MITHI_REVISION="REPLACE_WITH_REVIEWED_40_CHARACTER_COMMIT_SHA"
if ! [[ "$MITHI_REVISION" =~ ^[0-9a-fA-F]{40}$ ]]; then
  echo "MITHI_REVISION must be a reviewed full 40-character commit SHA" >&2
  exit 1
fi
sudo -u swarai /opt/swarai/venv/bin/hf download Oomni/mithi-tiny --revision "$MITHI_REVISION" \
  --local-dir /var/lib/swarai/models/mithi-tiny
sudo -u swarai /opt/swarai/venv/bin/pip install \
  "torch>=2.4" "transformers>=5.0" "safetensors>=0.4" \
  "numpy>=1.26" "soundfile>=0.12" "misaki[en]>=0.9.4" \
  "espeakng-loader>=0.2.4" "phonemizer-fork>=3.3.2" \
  "spacy>=3.8" "num2words>=0.5"
sudo -u swarai /opt/swarai/venv/bin/python -m spacy download en_core_web_sm
```

Run the upstream CPU smoke test before connecting the API:

```bash
/opt/swarai/venv/bin/python /var/lib/swarai/models/mithi-tiny/run.py --device cpu --threads 2 \
  --lang hi --voice charvi \
  --text "नमस्ते, आप कैसे हैं?" --out /tmp/swarai-test.wav
file /tmp/swarai-test.wav
```

Listen to the generated WAV and verify Hindi pronunciation before proceeding.

## Configure SwarAI API

Set these environment variables in the service environment:

```bash
SWARAI_MITHI_DIR=/opt/swarai/models/mithi-tiny
SWARAI_PYTHON=/opt/swarai/venv/bin/python
SWARAI_TTS_THREADS=2
SWARAI_BIND=127.0.0.1:8787
```

Start the API:

```bash
cargo run --release -p swarai-api
```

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
```

For English, use `"language":"en"`. Available voices are `charvi` and `satvik`.

## Resource and safety controls

- The Rust adapter starts `runtime/mithi_worker.py` lazily on the first synthesis request. The worker loads the model once, sends a readiness handshake, and then handles sequential JSON-lines requests while remaining warm. Rust supervises the child process, applies bounded startup/request timeouts, rejects oversized protocol responses and discards a failed worker so a later request can start cleanly. This reduces repeated model loading but does not provide streaming audio or prove conversational latency.
- API defaults to one active synthesis at a time; extra requests receive HTTP 429.
- CPU threads are limited to 1–4; default is 2.
- Request text is capped at 4,000 characters.
- Model is not bundled or silently downloaded by the API.
- The Python process is invoked directly without a shell.
- Do not expose port 8787 publicly. Put authentication, tenant quotas, TLS and rate limiting in front before SaaS use.
- Peak RAM, first-audio latency and real-time factor are **not yet measured** on the factory i5-7500U / 12 GB host.
- This adapter generates a complete WAV per request; it is not yet incremental streaming.

## Licensing

Mithi Tiny's upstream model card declares Apache-2.0 and commercial use. Preserve the model licence and attribution when redistributing it. Review the licence of every installed Python package independently. Do not assume the model licence overrides dependency licences.
