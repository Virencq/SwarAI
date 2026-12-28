# Native Windows CPU-only Mithi Edge installation. Does not change active models.
[CmdletBinding()]
param([string]$Revision = 'main', [string]$PythonExe)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$venv = Join-Path $root '.venv-edge'
$python = Join-Path $venv 'Scripts\python.exe'
$constraints = Join-Path $PSScriptRoot 'edge-constraints.txt'

# Misaki 0.9.4 does not support Python >=3.13. Check before downloading
# PyTorch or installing anything, and never use the default Python blindly.
function Test-EdgePython([string]$Exe) {
    if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) { return $false }
    try {
        & $Exe -c 'import sys; sys.exit(0 if (3, 11) <= sys.version_info[:2] < (3, 13) and sys.maxsize > 2**32 else 1)' 2>$null
        return ($LASTEXITCODE -eq 0)
    } catch { return $false }
}

function Find-EdgePython {
    if ($PythonExe) {
        if (-not (Test-EdgePython $PythonExe)) { throw '-PythonExe must point to a 64-bit Python 3.12 or 3.11 executable.' }
        return (Resolve-Path -LiteralPath $PythonExe).ProviderPath
    }
    $launcher = Get-Command py.exe -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($launcher) {
        foreach ($version in @('3.12','3.11')) {
            try {
                $candidate = & $launcher.Source "-$version" -c 'import sys; print(sys.executable)' 2>$null | Select-Object -Last 1
                if ($LASTEXITCODE -eq 0 -and $candidate -and (Test-EdgePython $candidate)) { return $candidate }
            } catch {}
        }
    }
    $default = Get-Command python.exe -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($default -and (Test-EdgePython $default.Source)) { return $default.Source }
    throw 'Mithi Edge needs 64-bit Python 3.12 (recommended) or 3.11. Install it, run py -0p to verify, and retry.'
}

if (-not (Test-EdgePython $python)) {
    # Find the compatible interpreter before touching the existing environment.
    $base = Find-EdgePython
    if (Test-Path -LiteralPath $venv) {
        $backupName = '.venv-edge-incompatible-' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '-' + ([guid]::NewGuid().ToString('N').Substring(0,8))
        Rename-Item -LiteralPath $venv -NewName $backupName
        Write-Warning "Previous incompatible virtual environment preserved as $backupName. You can delete this backup after the new installation succeeds."
    }
    & $base -m venv $venv
    if ($LASTEXITCODE -ne 0 -or -not (Test-EdgePython $python)) { throw 'Failed to create compatible Edge virtual environment.' }
}
& $python --version
if ($LASTEXITCODE -ne 0) { throw 'Edge Python version check failed.' }
& $python -m pip install --upgrade pip
if ($LASTEXITCODE -ne 0) { throw 'pip upgrade failed.' }
& $python -m pip install 'torch==2.9.1+cpu' --constraint $constraints --index-url https://download.pytorch.org/whl/cpu
if ($LASTEXITCODE -ne 0) { throw 'CPU Torch installation failed.' }
& $python -m pip install --constraint $constraints 'transformers>=5.0' 'safetensors>=0.4' 'sentencepiece>=0.2' 'numpy>=1.26' 'soundfile>=0.12' 'misaki[en]>=0.9.4' 'espeakng-loader>=0.2.4' 'phonemizer-fork>=3.3.2' 'spacy>=3.8' 'num2words>=0.5' huggingface_hub
if ($LASTEXITCODE -ne 0) { throw 'Edge runtime installation failed.' }
# Check the exact CPU runtime and TorchScript before invoking spaCy.
& $python -c "import torch; assert torch.__version__ == '2.9.1+cpu' and callable(getattr(torch.jit, 'script', None)), torch.__version__; import spacy; print('Torch and spaCy imports OK:', torch.__version__)"
if ($LASTEXITCODE -ne 0) { throw 'Edge CPU runtime compatibility check failed.' }
# spaCy launches pip internally: retain the same pin for its installation.
$previousConstraint = $env:PIP_CONSTRAINT
try {
    $env:PIP_CONSTRAINT = $constraints
    & $python -m spacy download en_core_web_sm
    if ($LASTEXITCODE -ne 0) { throw 'English tokenizer installation failed.' }
} finally {
    $env:PIP_CONSTRAINT = $previousConstraint
}
& $python -m pip check
if ($LASTEXITCODE -ne 0) { throw 'Edge dependency consistency check failed.' }
& $python -c "import torch, spacy; assert torch.__version__ == '2.9.1+cpu' and callable(getattr(torch.jit, 'script', None)); spacy.load('en_core_web_sm'); print('English tokenizer ready')"
if ($LASTEXITCODE -ne 0) { throw 'English tokenizer readiness check failed.' }
& $python (Join-Path $PSScriptRoot 'install_edge.py') (Join-Path $root 'models\mithi-edge') --revision $Revision
if ($LASTEXITCODE -ne 0) { throw 'Model installation or multilingual synthesis check failed.' }
& $python -m pip freeze | Set-Content -Encoding ASCII (Join-Path $venv 'requirements.lock.txt')
Write-Host 'Edge installed. Listen to models\mithi-edge\samples before selecting it; see docs/MULTILINGUAL_TTS.md.'
