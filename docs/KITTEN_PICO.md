# Kitten Pico (SaaS / AgentOS)

Windows, from the repository root, stop SwarAI and run:

```powershell
git pull --ff-only origin main
.\tools\install-kitten.ps1
.\Start-SwarAI.ps1 -RequireSTT
```

The installer creates an isolated Python 3.12 venv, installs the pinned Kitten SDK, downloads the EN/HI INT4 models and voices to a dedicated HF cache and tests all six voices online and again offline. The normal worker uses offline mode and never silently falls back to Kokoro. The launcher defaults to Pico even if saved settings named an older engine. Explicit process-level SWARAI_TTS_ENGINE overrides are honored for rollback; existing model files, identities, API keys and STT settings are retained.

On Linux, create .venv-kitten using Python 3.12, install kittenml==0.9.9, onnxruntime>=1.20,<2 and numpy in that venv, invoke runtime/kitten_worker.py models/kitten-pico 2 install and then verify using that Python. Export SWARAI_TTS_ENGINE=kitten-pico, SWARAI_KITTEN_DIR and SWARAI_KITTEN_PYTHON as absolute paths; use the existing SaaS setup.

Stable voice IDs (including two legacy identifiers, retained for stored configuration):

| ID | English | Hindi |
| --- | --- | --- |
| charvi | Eleanor | Priya |
| satvik | Otis | Arjun |
| kokoro_beta | Edith | Priya |
| kokoro_psi | Frank | Arjun |

These identifiers do not invoke Kokoro in the Pico profile. Studio shows the actual voices. Voice identity is not identical across languages; only gender stays consistent. The previous Rust mixed-script planner routes Devanagari and Latin spans, with phrase-chunked PCM streaming, cancellation, pace-based delivery and telephony formats retained. Romanized Hindi, natural code switching, native model streaming, emotional expression and actual call performance are not guaranteed or validated. STT remains the operator's current configured engine; no silent STT migration. The standalone modular Rust API and Jarvis are unchanged.

Upstream: https://huggingface.co/KittenML/kitten-tts-2-pico (Apache-2.0 model, 7.2M parameters per language, 4 MB INT4 weights per language, excluding cache/SDK/runtime). https://github.com/KittenML/KittenTTS/blob/main/docs/kitten-tts-2-tiny.md documents the inference interface.

Verify health, Studio Hindi/English/Hinglish samples, WAV/PCM/G.711, speed, and AgentOS live call interruption on target hardware. Measure first audio, real-time factor, RAM and 1–3 concurrent calls before production use.
