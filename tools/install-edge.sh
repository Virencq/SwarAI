#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
# Misaki requires Python below 3.13; prefer a compatible interpreter.
compatible() {
    [ -x "$1" ] && "$1" -c 'import sys; sys.exit(0 if (3, 11) <= sys.version_info[:2] < (3, 13) and sys.maxsize > 2**32 else 1)'
}
p="$PWD/.venv-edge/bin/python"
constraints="$PWD/tools/edge-constraints.txt"
if ! compatible "$p"; then
    base=""
    for exe in python3.12 python3.11 python3; do
        candidate="$(command -v "$exe" || true)"
        if [ -n "$candidate" ] && compatible "$candidate"; then
            base="$candidate"
            break
        fi
    done
    if [ -z "$base" ]; then
        echo 'Mithi Edge requires 64-bit Python 3.12 or 3.11 with venv support.' >&2
        exit 1
    fi
    if [ -e .venv-edge ]; then
        backup=".venv-edge-incompatible-$(date +%Y%m%d-%H%M%S)-$"
        mv .venv-edge "$backup"
        echo "Preserved incompatible environment at $backup"
    fi
    "$base" -m venv .venv-edge
    compatible "$p" || { echo 'Compatible Edge venv creation failed.' >&2; exit 1; }
fi
"$p" --version
"$p" -m pip install --upgrade pip
"$p" -m pip install 'torch==2.9.1+cpu' --constraint "$constraints" --index-url https://download.pytorch.org/whl/cpu
"$p" -m pip install --constraint "$constraints" 'transformers>=5.0' 'safetensors>=0.4' 'sentencepiece>=0.2' 'numpy>=1.26' 'soundfile>=0.12' 'misaki[en]>=0.9.4' 'espeakng-loader>=0.2.4' 'phonemizer-fork>=3.3.2' 'spacy>=3.8' 'num2words>=0.5' huggingface_hub
# Check TorchScript compatibility before downloading the tokenizer.
"$p" -c 'import torch; assert torch.__version__ == "2.9.1+cpu" and callable(getattr(torch.jit, "script", None)), torch.__version__; import spacy; print("Torch and spaCy imports OK:", torch.__version__)'
PIP_CONSTRAINT="$constraints" "$p" -m spacy download en_core_web_sm
"$p" -m pip check
"$p" -c 'import torch, spacy; assert torch.__version__ == "2.9.1+cpu" and callable(getattr(torch.jit, "script", None)); spacy.load("en_core_web_sm"); print("English tokenizer ready")'
"$p" tools/install_edge.py models/mithi-edge --revision "${1:-main}"
"$p" -m pip freeze > .venv-edge/requirements.lock.txt
