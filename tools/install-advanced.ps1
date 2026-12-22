# Opt-in native streaming + diarization + isolated WebRTC transport.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$sherpa = Join-Path $root '.venv-sherpa\Scripts\python.exe'
if (-not (Test-Path -LiteralPath $sherpa)) {
    & python -m venv (Join-Path $root '.venv-sherpa')
    if ($LASTEXITCODE -ne 0) { throw 'Sherpa environment creation failed.' }
}
& $sherpa -m pip install sherpa-onnx numpy huggingface_hub
if ($LASTEXITCODE -ne 0) { throw 'Sherpa dependency installation failed.' }
& $sherpa (Join-Path $root 'tools\install_advanced.py') (Join-Path $root 'models')
if ($LASTEXITCODE -ne 0) { throw 'Native streaming or diarization failed the installation smoke test.' }
$rtc = Join-Path $root '.venv-webrtc\Scripts\python.exe'
if (-not (Test-Path -LiteralPath $rtc)) {
    & python -m venv (Join-Path $root '.venv-webrtc')
    if ($LASTEXITCODE -ne 0) { throw 'WebRTC environment creation failed.' }
}
& $rtc -m pip install aiortc aiohttp numpy
if ($LASTEXITCODE -ne 0) { throw 'WebRTC dependency installation failed.' }
& $rtc -c 'import aiortc, aiohttp, av, numpy'
if ($LASTEXITCODE -ne 0) { throw 'WebRTC dependency import failed.' }
Write-Host 'Advanced speech installed. Follow docs\ADVANCED_SPEECH.md to enable the features.'
