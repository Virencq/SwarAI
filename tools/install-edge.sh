#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
python3 -m venv .venv-edge
p="$PWD/.venv-edge/bin/python"
"$p" -m pip install --upgrade pip
"$p" -m pip install 'torch>=2.4' --index-url https://download.pytorch.org/whl/cpu
"$p" -m pip install 'transformers>=5.0' 'safetensors>=0.4' 'sentencepiece>=0.2' 'numpy>=1.26' 'soundfile>=0.12' 'misaki[en]>=0.9.4' 'espeakng-loader>=0.2.4' 'phonemizer-fork>=3.3.2' 'spacy>=3.8' 'num2words>=0.5' huggingface_hub
"$p" -m spacy download en_core_web_sm
"$p" tools/install_edge.py models/mithi-edge --revision "${1:-main}"
"$p" -m pip freeze > .venv-edge/requirements.lock.txt
