# Model Evaluation and Selection

## Policy

SwarAI is model-independent. No candidate becomes the default until quality, resource, compatibility and licensing checks pass. Review model code, weights, tokenizer, voice dataset and runtime dependencies separately.

## Current TTS decision

### Experimental first adapter: Oomni/Mithi Tiny

- 13.2M parameters; upstream reports approximately 9.9 MB of weights.
- Hindi and English among 11 Indian languages.
- Two voices: Satvik and Charvi.
- 24 kHz mono output; upstream documents CPU operation.
- Upstream model card declares Apache-2.0 and commercial use with attribution.
- Runs through the upstream Python package in an isolated process; Rust owns the API and process boundary.

Known limitations from upstream:
- Flatter intonation and emotion than larger systems.
- Only two voices.
- Rare names and loanwords may be mispronounced.
- No published MOS or human listening evaluation.
- No native Hinglish code-switching mode.
- Python runtime and dependencies increase installation footprint.

Status: **Experimental**, not validated or production. The initial adapter supports per-utterance hi or en, not automatic language switching. The model pack is not bundled.

### Other TTS candidates

- Mithi Edge / Flash: larger Mithi candidates with more voices; evaluate after the Tiny adapter baseline.
- Supertonic 3: Hindi and English supported; sherpa-onnx provides a Rust example. The model uses OpenRAIL-M, including use-based restrictions and downstream obligations; not selected as the default until product/legal review.
- Piper Hindi voices: sherpa-onnx supports Rust inference, but the Pratham voice model card identifies a CC BY-NC-SA 4.0 training dataset. Excluded from paid/commercial use unless separate rights are obtained.
- Mithi v2 Flash ONNX community conversion: frontend/tokenizer work remains outside the exported graphs; not a turnkey adapter.

## STT

Evaluate:
- sherpa-onnx streaming recognizers with verified Hindi and English support;
- Whisper and faster-whisper-compatible deployments;
- compact Indic and code-switching models with reproducible Hindi/Hinglish results.

No STT candidate is approved yet. Check dataset and weight licences before selection.

## Inference backends

- ONNX Runtime / sherpa-onnx: preferred for compatible models; official Rust bindings exist.
- Candle: evaluate for models with supported operations and acceptable performance.
- Isolated external process adapter: acceptable compatibility path while model inference remains replaceable; do not make Python a requirement for the Rust API itself.

## Benchmark matrix

For each candidate record:

| Metric | Required measurement |
|---|---|
| Model download size | MB / GB |
| Peak RAM | MB |
| Idle RAM | MB |
| CPU utilisation | Average and peak |
| GPU VRAM | Average and peak, if used |
| First audio latency | ms |
| Real-time factor | x |
| Streaming chunk interval | ms |
| Hindi quality | Native-speaker score |
| Indian English quality | Native-speaker score |
| Hinglish quality | Native-speaker score |
| Voice cloning | Supported / unsupported and quality |
| Licence | Code, weights, voice dataset and dependencies |
| Platform support | Windows / Linux / macOS |

## Hardware profiles

Run tests on:
1. Factory server: Intel Core i5-7500U, 12 GB RAM, Ubuntu Server, CPU-only.
2. CPU-only modern laptop.
3. Optional entry-level GPU.
4. Production GPU host.

Keep test corpus, audio format, warm-up procedure, concurrency and measurement method constant.

## Promotion rules

A model may be marked:
- **Experimental:** integration works, benchmark incomplete.
- **Validated:** quality, resource and licence checks passed for stated hardware.
- **Production:** streaming, concurrency, recovery, monitoring and security checks passed.

Do not describe a model as ElevenLabs-equivalent unless a published, repeatable evaluation supports that statement.

See docs/MODEL_LICENSE_REGISTER.md and docs/MODEL_PACK_MITHI_TINY.md.

## Repeatable STT evaluation harness

The repository includes `tools/evaluate_stt.py`, a Python-standard-library
CLI that sends each local WAV file to the configured SwarAI
`POST /v1/audio/transcriptions` endpoint (local by default). It does not
upload audio anywhere except that configured endpoint. Keep the evaluation corpus private unless its
recordings and transcripts are licensed for redistribution and all speakers
have provided the required consent.

Create a corpus directory containing WAV files and a UTF-8 JSONL manifest.
Each non-empty line is one utterance:

```json
{"id":"hi-001","audio":"audio/hi-001.wav","reference":"नमस्ते, आप कैसे हैं?","language":"hindi_in"}
{"id":"en-001","audio":"audio/en-001.wav","reference":"Please confirm the delivery address.","language":"english_in"}
{"id":"mix-001","audio":"audio/mix-001.wav","reference":"कल delivery कब होगी?","language":"hinglish_in"}
```

Paths are relative to the manifest directory; paths that escape that directory
are rejected. Use genuine, consented recordings and human-verified verbatim
references. Include quiet speech, telephone-bandwidth audio, background noise,
different speakers and naturally code-switched utterances. Keep train/dev/test
speakers disjoint where possible. Do not synthesize the reference transcripts
from the model being evaluated.

Run against the local API:

```bash
python3 tools/evaluate_stt.py \
  --manifest ./corpus/manifest.jsonl \
  --base-url http://127.0.0.1:8787 \
  --timeout 180 \
  --output ./results/whisper-tiny.json
```

On Linux, optionally sample the API process resident memory during the run:

```bash
API_PID=$(systemctl show -p MainPID --value swarai)
PIDS=("$API_PID" $(pgrep -P "$API_PID" || true))
RSS_ARGS=()
for PID in "${PIDS[@]}"; do RSS_ARGS+=(--pid "$PID"); done
python3 tools/evaluate_stt.py \
  --manifest ./corpus/manifest.jsonl \
  "${RSS_ARGS[@]}" \
  --output ./results/whisper-tiny.json
```

The JSON report contains per-utterance transcripts, requested and detected
language, model identifier, request latency, corpus-level and requested-
language-grouped WER/CER, mean latency, p95 latency and optional sampled API
RSS for the selected API/model process IDs. WER uses whitespace-delimited
normalized words. CER uses normalized Unicode characters with whitespace removed. Punctuation and case are ignored;
Unicode NFKC normalization is applied. These conventions must remain fixed
when comparing model candidates.

The RSS value sums samples from Linux `/proc/<pid>/status` for each selected
PID; include both the API and its Whisper child process. It is not a
kernel-recorded peak, may miss short-lived spikes and can double-count shared
pages. Run the harness on the factory i5-7500U itself for meaningful latency
and memory results. The report
contains recognized text, so store it with the same access controls as the
original audio and transcripts.

The harness reports the backend's detected-language field but does not turn
that field into a language-identification accuracy score: Whisper's language
field may be a dominant-language label and does not reliably represent
segment-level Hindi-English code switching. Evaluate Hinglish with native
speaker review and segment-level annotations. No corpus audio is included in
the repository; no quality, latency or RAM result is claimed until this
harness is run on a licensed, representative corpus against the target host.
