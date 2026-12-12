# Test the four Flash voices locally

This is a **Milestone 1 evaluation build**, not the production speech engine. It exposes four candidates in the browser: Ahana, Vaidehi, Anirban and Nakul. It runs on CPU through the Rust API and one persistent, local Python model worker. See the [asset and dependency review](TTS_FLASH_ASSET_REVIEW.md) before considering redistribution.

Use Hindi in Devanagari, Indian English in Latin script, or Hinglish with both scripts. The preview does not rewrite scripts, detect language automatically or accept Roman-only Hinglish in Hinglish mode. It accepts up to 300 characters and default neutral speech only. Playback speed in Studio changes only browser playback, not the WAV. Changing the script, language or voice clears the old download; generate again to get the current version. **Check critical words, before/after, amounts and codes yourself.** See the [phone-band holdout](TTS_FLASH_FOUR_VOICE_PHONE_HOLDOUT.md) for known misreads. Do not route calls or production traffic to the preview.

## Setup on Ubuntu

Start in the repository root on `feat/voice-id-api-boundary` with stable Rust and Python 3.12 (the baseline used to verify this build). The packages and weights are downloaded once. The English pronunciation pipeline is pinned to the [spaCy 3.8.0 wheel and its published checksum](https://github.com/explosion/spacy-models/releases/tag/en_core_web_sm-3.8.0). Use a new model directory; no model or executable is downloaded by the inference worker.

```sh
python3.12 -m venv .venv-flash
. .venv-flash/bin/activate
python -m pip install --index-url https://download.pytorch.org/whl/cpu 'torch==2.8.0'
python -m pip install 'huggingface_hub==1.33.0' 'transformers==5.0.0' \
  'numpy==2.3.5' 'safetensors==0.6.2' 'sentencepiece==0.2.1' 'soundfile==0.13.1' \
  'misaki[en]==0.9.4' 'espeakng-loader==0.2.4' 'phonemizer-fork==3.3.2' \
  'spacy==3.8.21' 'num2words==0.5.14'
python -m pip install 'https://github.com/explosion/spacy-models/releases/download/en_core_web_sm-3.8.0/en_core_web_sm-3.8.0-py3-none-any.whl#sha256=1932429db727d4bff3deed6b34cfc05df17794f4a52eeb26cf8928f7c1a0fb85'

hf download Oomni/mithi-v2-flash \
  LICENSE README.md config.json run.py decoder.safetensors writer.safetensors voices.safetensors \
  indic_encoder/config.json indic_encoder/model.safetensors indic_encoder/spiece.model indic_encoder/old2new.npy \
  --revision 1fc0dd68496a2483508ec764d310146c41ff90be --local-dir "$PWD/.flash-assets"

unset SWARAI_MITHI_DIR
export SWARAI_PYTHON="$PWD/.venv-flash/bin/python"
export SWARAI_FLASH_PREVIEW_DIR="$PWD/.flash-assets"
export SWARAI_BIND=127.0.0.1:8787
cargo run --release --locked -p swarai-api
```

Keep the server on loopback; it refuses external binds with Flash enabled. Do not expose it through a proxy. The legacy Mithi Tiny engine and Flash preview are mutually exclusive. If you already have the exact files and a compatible Python environment, use their paths instead of downloading again. For Windows PowerShell, set the three `SWARAI_*` variables with `$env:NAME = 'value'` and point `SWARAI_PYTHON` to the virtual environment's `Scripts\python.exe`; this build was not verified on Windows.

The Rust server uses UTF-8 for its Python worker pipes, regardless of the parent shell’s Python I/O encoding. This prevents Hindi and mixed-script requests from failing or being misread on legacy code pages. The preview remains unverified on Windows itself.

Open **http://127.0.0.1:8787/**. In the Text to speech panel, check for **Local Flash preview · Not for production**. Click **Try Hinglish**, select Ahana, then Generate speech. Listen at 1.00× and 1.08× and verify the check stays **before dispatch**. Then use the same line on Vaidehi, Anirban and Nakul. The first request loads and checksum-verifies the [pinned assets](../tests/fixtures/tts_mithi_flash_assets.json) and can be slower than subsequent ones. If a request fails, check the server terminal for the exact missing dependency or asset.

## Repeatable evidence

In a second terminal, run from the repository root:

```sh
python3 tools/smoke_flash_preview.py --out ./flash-local-review
```

This makes 12 local synthesis requests (all four voices in each language), checks WAV format and verifies that the preview does not enable the production endpoint. The folder contains WAVs and timing/sha256 in `report.json`. The first timing includes cold load. Waveform differences do not prove the voices sound distinct; a good sample does not certify all pronunciations. If you can share just the report and which voices or phrases sounded wrong, that is enough for the next pass. STT and microphone status are unchanged.

## Blind listening pass

Once the smoke test has produced `./flash-local-review/report.json` and its WAVs, build a scorecard with FFmpeg installed:

```sh
python3 tools/pack_flash_listening.py --smoke ./flash-local-review --out ./flash-native-review
```

Open `flash-native-review/listen.html` directly in a browser. No server, sign-in or internet connection is needed for listening. Give the listener only the HTML, not `key.json`. All 12 existing samples are checked against their smoke hashes, converted through 8 kHz G.711 μ-law and embedded. Each language is one set; voice order is shuffled separately in each set. The page keeps the script and voice names out of view and downloads the completed results locally. If a clip is not intelligible, write “unclear” rather than guessing.

Keep the original `key.json` for this pack. After the listener finishes, pair it with `swarai-listening-results.json` by their matching `pack` ID. Share those two files and the smoke `report.json` for interpretation; do not open the key before listening. This is an initial phone-band screen, not acceptance: it excludes Roman-only inputs and does not cover the full pronunciation, amount and identifier contrasts. Use the [fixed phone holdout](TTS_FLASH_FOUR_VOICE_PHONE_HOLDOUT.md) for the more demanding test.

To disable the preview, stop SwarAI and restart it without `SWARAI_FLASH_PREVIEW_DIR`. No deployment, authentication or desktop installation is required.
