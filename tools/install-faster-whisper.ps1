# Explicit one-time install; no network downloads during normal startup.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$venv = Join-Path $root '.venv-faster-whisper'
$python = Join-Path $venv 'Scripts\python.exe'
if (-not (Test-Path -LiteralPath $python -PathType Leaf)) {
    & py -3.12 -m venv $venv
    if ($LASTEXITCODE -ne 0) { throw 'Install Python 3.12 or restore the STT venv.' }
}
# Faster-Whisper 1.2.1 still passes metadata_errors to av.open; PyAV 19 removed it.
& $python -m pip install 'faster-whisper==1.2.1' 'av>=11,<19'
if ($LASTEXITCODE -ne 0) { throw 'Faster-Whisper dependency installation failed.' }
$model = Join-Path $root 'models\faster-whisper-small'
$worker = Join-Path $root 'runtime\faster_whisper_worker.py'
& $python $worker $model 2 install
if ($LASTEXITCODE -ne 0) { throw 'Faster-Whisper model installation failed.' }
& $python $worker $model 2 verify
if ($LASTEXITCODE -ne 0) { throw 'Faster-Whisper offline verification failed.' }
Write-Host 'Faster-Whisper Small INT8 verified offline. Start with .\Start-SwarAI.ps1 -RequireSTT'
