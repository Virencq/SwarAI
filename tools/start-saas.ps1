# Native Windows 11 local authenticated preview. No model downloads or CI.
[CmdletBinding()]
param([switch]$ShowOperatorKey, [switch]$OperatorKeyOnly)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$state = Join-Path $env:LOCALAPPDATA 'SwarAI'
New-Item -ItemType Directory -Path $state -Force | Out-Null
$keyFile = Join-Path $state 'operator-key.dpapi'
if (-not (Test-Path -LiteralPath $keyFile)) {
    $bytes = New-Object byte[] 32
    $rng = [System.Security.Cryptography.RandomNumberGenerator]::Create()
    try { $rng.GetBytes($bytes) } finally { $rng.Dispose() }
    $generated = [BitConverter]::ToString($bytes).Replace('-', '').ToLowerInvariant()
    ConvertTo-SecureString -String $generated -AsPlainText -Force |
        ConvertFrom-SecureString | Set-Content -LiteralPath $keyFile -Encoding ASCII
    Remove-Variable generated
}
$secure = (Get-Content -LiteralPath $keyFile -Raw).Trim() | ConvertTo-SecureString
$ptr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure)
try { $key = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($ptr) }
finally { [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($ptr) }
if ($key -notmatch '^[A-Za-z0-9_-]{32,256}$') { throw 'Stored operator key is invalid.' }
if ($ShowOperatorKey -or $OperatorKeyOnly) {
    Write-Host "Operator API key (keep private): $key"
}
if ($OperatorKeyOnly) { return }
if (Get-NetTCPConnection -LocalPort 8787 -State Listen -ErrorAction SilentlyContinue) {
    throw 'Port 8787 is already in use. Stop the previous SwarAI server first.'
}
$python = Join-Path $root '.venv312\Scripts\python.exe'
if (-not (Test-Path -LiteralPath $python)) {
    $python = Join-Path $root '.venv\Scripts\python.exe'
}
$model = Join-Path $root 'models\mithi-tiny'
$worker = Join-Path $root 'runtime\mithi_worker.py'
foreach ($path in @($python,$model,$worker)) {
    if (-not (Test-Path -LiteralPath $path)) { throw "Required local runtime path missing: $path" }
}
$env:SWARAI_BIND = '127.0.0.1:8787'
$env:SWARAI_REQUIRE_AUTH = 'true'
$env:SWARAI_BROWSER_REGISTRATION = 'true'
$env:SWARAI_ACCOUNT_BROWSER_ORIGIN = 'http://127.0.0.1:8787'
$env:SWARAI_REALTIME_BROWSER_ORIGIN = 'http://127.0.0.1:8787'
if (-not $env:SWARAI_IDENTITY_DB) {
    $env:SWARAI_IDENTITY_DB = Join-Path $state 'identity.sqlite3'
}
$env:SWARAI_MITHI_DIR = $model
$env:SWARAI_WORKER_SCRIPT = $worker
$env:SWARAI_PYTHON = $python
$env:SWARAI_TTS_THREADS = '2'
$env:PYTHONUTF8 = '1'
Write-Host "Customer: http://127.0.0.1:8787/"
Write-Host "Admin:    http://127.0.0.1:8787/admin"
Write-Host "Studio:   http://127.0.0.1:8787/studio (scoped API key required)"
Write-Host "Identity database: $env:SWARAI_IDENTITY_DB"
Write-Host 'Use -OperatorKeyOnly in another terminal to retrieve the private operator key.'
$previousKey = $env:SWARAI_OPERATOR_API_KEY
$env:SWARAI_OPERATOR_API_KEY = $key
Push-Location $root
try {
    & cargo run -p swarai-api
    if ($LASTEXITCODE -ne 0) { throw "SwarAI exited with code $LASTEXITCODE" }
} finally {
    Pop-Location
    if ($null -eq $previousKey) { Remove-Item Env:SWARAI_OPERATOR_API_KEY -ErrorAction SilentlyContinue }
    else { $env:SWARAI_OPERATOR_API_KEY = $previousKey }
    Remove-Variable key -ErrorAction SilentlyContinue
}
