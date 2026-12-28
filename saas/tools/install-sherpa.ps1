# Explicit installer: isolated native Sherpa binding and selected model artifacts.
# Existing Mithi, Whisper, identity database and saved settings are untouched.
[CmdletBinding()]
param([ValidateSet('zipformer','omnilingual')][string]$STT = 'zipformer', [switch]$SkipTTS, [switch]$OnlyTTS)
$ErrorActionPreference = 'Stop'
if ($OnlyTTS -and $SkipTTS) { throw 'OnlyTTS and SkipTTS are mutually exclusive.' }
$root = Split-Path -Parent $PSScriptRoot
$venv = Join-Path $root '.venv-sherpa'
$python = Join-Path $venv 'Scripts\python.exe'
if (-not (Test-Path -LiteralPath $python -PathType Leaf)) {
    & python -m venv $venv
    if ($LASTEXITCODE -ne 0) { throw 'Python venv creation failed; install Python 3.11 or 3.12.' }
}
& $python -m pip install sherpa-onnx numpy huggingface_hub
if ($LASTEXITCODE -ne 0) { throw 'Sherpa dependency installation failed.' }
function Get-Model([string]$repo,[string]$dir,[string[]]$files) {
    $downloadArgs = @($repo, $dir) + $files
    & $python -c 'import sys; from huggingface_hub import snapshot_download; snapshot_download(sys.argv[1], local_dir=sys.argv[2], allow_patterns=sys.argv[3:])' @downloadArgs
    if ($LASTEXITCODE -ne 0) { throw "Model download failed: $repo" }
    foreach ($pattern in $files) {
        if ($pattern -notmatch '[*?]' -and -not (Test-Path -LiteralPath (Join-Path $dir $pattern) -PathType Leaf)) { throw "Model artifact missing: $pattern in $dir" }
    }
}
if (-not $SkipTTS) {
    Get-Model 'csukuangfj/kokoro-int8-multi-lang-v1_0' (Join-Path $root 'models\kokoro-int8') @('model.int8.onnx','voices.bin','tokens.txt','espeak-ng-data/*','dict/*','lexicon-us-en.txt','lexicon-zh.txt','LICENSE','README.md')
}
if ($OnlyTTS) {
    Write-Host 'Kokoro-only installation; existing STT models unchanged.'
} elseif ($STT -eq 'zipformer') {
    Get-Model 'csukuangfj/sherpa-onnx-streaming-zipformer-en-2023-06-26' (Join-Path $root 'models\zipformer') @('*left-128.int8.onnx','tokens.txt','bpe.model','README.md')
} else {
    Get-Model 'csukuangfj/sherpa-onnx-omnilingual-asr-1600-languages-300M-ctc-int8-2025-11-12' (Join-Path $root 'models\omnilingual') @('model.int8.onnx','tokens.txt','LICENSE','README.md')
}
& $python -c 'import sherpa_onnx, numpy'
if ($LASTEXITCODE -ne 0) { throw 'Sherpa import failed.' }
Write-Host 'Install complete. Select engines in the shell and start SwarAI; see docs/SHERPA_PREVIEW.md.'
