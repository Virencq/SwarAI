# Native Windows CPU-only Mithi Edge installation. Does not change active models.
[CmdletBinding()]
param([string]$Revision = 'main')
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$venv = Join-Path $root '.venv-edge'
$python = Join-Path $venv 'Scripts\python.exe'
if (-not (Test-Path -LiteralPath $python -PathType Leaf)) {
    & python -m venv $venv
    if ($LASTEXITCODE -ne 0) { throw 'Install Python 3.11 or 3.12 and retry.' }
}
& $python -m pip install --upgrade pip
if ($LASTEXITCODE -ne 0) { throw 'pip upgrade failed.' }
& $python -m pip install 'torch>=2.4' --index-url https://download.pytorch.org/whl/cpu
if ($LASTEXITCODE -ne 0) { throw 'CPU Torch installation failed.' }
& $python -m pip install 'transformers>=5.0' 'safetensors>=0.4' 'sentencepiece>=0.2' 'numpy>=1.26' 'soundfile>=0.12' 'misaki[en]>=0.9.4' 'espeakng-loader>=0.2.4' 'phonemizer-fork>=3.3.2' 'spacy>=3.8' 'num2words>=0.5' huggingface_hub
if ($LASTEXITCODE -ne 0) { throw 'Edge runtime installation failed.' }
& $python -m spacy download en_core_web_sm
if ($LASTEXITCODE -ne 0) { throw 'English tokenizer installation failed.' }
& $python (Join-Path $PSScriptRoot 'install_edge.py') (Join-Path $root 'models\mithi-edge') --revision $Revision
if ($LASTEXITCODE -ne 0) { throw 'Model installation or multilingual synthesis check failed.' }
& $python -m pip freeze | Set-Content -Encoding ASCII (Join-Path $venv 'requirements.lock.txt')
Write-Host 'Edge installed. Listen to models\mithi-edge\samples before selecting it; see docs/MULTILINGUAL_TTS.md.'
