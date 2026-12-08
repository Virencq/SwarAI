# Model Evaluation and Selection

## Policy

SwarAI is model-independent. No candidate becomes the default until it passes quality, resource, compatibility and licensing checks.

## Candidate categories

### TTS
Evaluate compact multilingual and Hindi-capable models, including:
- Pocket TTS and compatible community ports;
- Kokoro variants where supported languages and voices meet requirements;
- Mithi Tiny / Mithi Edge;
- Chatterbox Hindi;
- other compact models with documented weights and licences.

These are candidates, not approved production dependencies. Repository names, model cards, weights and licence terms must be checked at evaluation time.

### STT
Evaluate:
- sherpa-onnx streaming recognizers;
- Whisper and faster-whisper-compatible deployments;
- compact Indic and code-switching models with reproducible Hindi/Hinglish results.

### Inference backends
- ONNX Runtime: preferred first integration when a compatible ONNX model exists.
- Candle: evaluate for models with supported operations and acceptable performance.
- External process adapter: temporary compatibility path only; keep process lifecycle and protocol explicit.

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
| Licence | Code and weights separately |
| Platform support | Windows / Linux / macOS |

## Hardware profiles

Run tests on:
1. CPU-only office PC.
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
