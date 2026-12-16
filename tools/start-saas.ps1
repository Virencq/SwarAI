# Native Windows 11 local authenticated preview. No model downloads or CI.
[CmdletBinding()]
param([switch]$ShowOperatorKey, [switch]$OperatorKeyOnly, [switch]$ConfigureAdmin)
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
if ($ConfigureAdmin) {
    if (-not $env:SWARAI_IDENTITY_DB) { $env:SWARAI_IDENTITY_DB = Join-Path $state 'identity.sqlite3' }
    $email = Read-Host 'Administrator email (use a different email from your customer account)'
    $password = Read-Host 'Administrator password (minimum 12 characters)' -AsSecureString
    $confirm = Read-Host 'Confirm administrator password' -AsSecureString
    $p1 = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($password)
    $p2 = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($confirm)
    try {
        $plain = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($p1)
        $again = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($p2)
        if ($plain.Length -lt 12 -or $plain -cne $again) { throw 'Passwords must match and contain at least 12 characters.' }
        $env:SWARAI_ADMIN_EMAIL = $email
        $env:SWARAI_ADMIN_PASSWORD = $plain
        Push-Location $root
        try {
            & cargo run -p swarai-api -- --create-admin
            if ($LASTEXITCODE -ne 0) { throw 'Administrator creation failed. Use a new email address.' }
        } finally { Pop-Location }
    } finally {
        [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($p1)
        [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($p2)
        Remove-Item Env:SWARAI_ADMIN_EMAIL, Env:SWARAI_ADMIN_PASSWORD -ErrorAction SilentlyContinue
        Remove-Variable plain, again -ErrorAction SilentlyContinue
    }
    return
}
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
Write-Host 'Create a separate admin account once with -ConfigureAdmin. Operator key remains available for local recovery.'
# Separate master secret for re-copying newly issued customer keys.
# Keep this DPAPI-protected file backed up with the identity database.
$recoveryFile = Join-Path $state 'key-recovery.dpapi'
if (-not (Test-Path -LiteralPath $recoveryFile)) {
    $bytes = New-Object byte[] 32
    $rng = [System.Security.Cryptography.RandomNumberGenerator]::Create()
    try { $rng.GetBytes($bytes) } finally { $rng.Dispose() }
    $generated = [BitConverter]::ToString($bytes).Replace('-', '').ToLowerInvariant()
    ConvertTo-SecureString -String $generated -AsPlainText -Force |
        ConvertFrom-SecureString | Set-Content -LiteralPath $recoveryFile -Encoding ASCII
    Remove-Variable generated
}
$recoverySecure = (Get-Content -LiteralPath $recoveryFile -Raw).Trim() | ConvertTo-SecureString
$recoveryPtr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($recoverySecure)
try { $recoveryKey = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($recoveryPtr) }
finally { [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($recoveryPtr) }
if ($recoveryKey -notmatch '^[a-fA-F0-9]{64}
$env:SWARAI_OPERATOR_API_KEY = $key
Push-Location $root
try {
    & cargo run -p swarai-api
    if ($LASTEXITCODE -ne 0) { throw "SwarAI exited with code $LASTEXITCODE" }
} finally {
    Pop-Location
    if ($null -eq $previousKey) { Remove-Item Env:SWARAI_OPERATOR_API_KEY -ErrorAction SilentlyContinue }
    else { $env:SWARAI_OPERATOR_API_KEY = $previousKey }
    if ($null -eq $previousRecoveryKey) { Remove-Item Env:SWARAI_KEY_RECOVERY_SECRET -ErrorAction SilentlyContinue }
    else { $env:SWARAI_KEY_RECOVERY_SECRET = $previousRecoveryKey }
    Remove-Variable recoveryKey, previousRecoveryKey -ErrorAction SilentlyContinue
    Remove-Variable key -ErrorAction SilentlyContinue
}
) { throw 'Stored API key recovery secret is invalid.' }
$previousRecoveryKey = $env:SWARAI_KEY_RECOVERY_SECRET
$env:SWARAI_KEY_RECOVERY_SECRET = $recoveryKey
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
