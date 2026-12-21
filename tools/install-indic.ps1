# Explicit local preview installer. Does not modify saved settings or delete engines.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$venv = Join-Path $root '.venv-sherpa'
$python = Join-Path $venv 'Scripts\python.exe'
if (-not (Test-Path -LiteralPath $python -PathType Leaf)) {
    & python -m venv $venv
    if ($LASTEXITCODE -ne 0) { throw 'Python venv creation failed.' }
}
& $python -m pip install onnxruntime numpy huggingface_hub
if ($LASTEXITCODE -ne 0) { throw 'Indic ONNX dependency installation failed.' }
& $python (Join-Path $root 'tools\install_indic.py') (Join-Path $root 'models\indic-tiny')
if ($LASTEXITCODE -ne 0) { throw 'Indic model installation or synthesis check failed.' }
Write-Host 'Indic preview installed. Listen to the four WAV files in models\indic-tiny\samples.'
