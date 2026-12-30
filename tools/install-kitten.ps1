# Downloads only during explicit install; verifies both languages offline.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$venv = Join-Path $root '.venv-kitten'
$python = Join-Path $venv 'Scripts\python.exe'
if (-not (Test-Path -LiteralPath $python -PathType Leaf)) {
    & py -3.12 -m venv $venv
    if ($LASTEXITCODE -ne 0) { throw 'Install Python 3.12 or create .venv-kitten first.' }
}
& $python -m pip install 'kittenml==0.9.9' 'onnxruntime>=1.20,<2' numpy
if ($LASTEXITCODE -ne 0) { throw 'Kitten SDK installation failed.' }
$model = Join-Path $root 'models\kitten-pico'
$worker = Join-Path $root 'runtime\kitten_worker.py'
& $python $worker $model 2 install
if ($LASTEXITCODE -ne 0) { throw 'Kitten model download/inference failed.' }
& $python $worker $model 2 verify
if ($LASTEXITCODE -ne 0) { throw 'Kitten offline verification failed.' }
Write-Host 'Kitten Pico English and Hindi verified offline. Start with .\Start-SwarAI.ps1 -RequireSTT'
