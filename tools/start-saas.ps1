# Native Windows 11 local authenticated preview. No model downloads or CI.
[CmdletBinding()]
param([switch]$ShowOperatorKey, [switch]$OperatorKeyOnly, [switch]$ConfigureAdmin, [switch]$SaveConfiguration, [switch]$RequireSTT)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$manifest = Join-Path $root 'saas\Cargo.toml'
if (-not (Test-Path -LiteralPath $manifest -PathType Leaf)) { throw "Missing SaaS workspace: $manifest" }
$state = Join-Path $env:LOCALAPPDATA 'SwarAI'
New-Item -ItemType Directory -Path $state -Force | Out-Null
# Only explicitly supported non-secret settings are loaded from local state.
# Shell settings override saved settings. Never source executable config files.
$configFile = Join-Path $state 'startup.json'
$settings = @(
    'SWARAI_KITTEN_DIR','SWARAI_KITTEN_PYTHON','SWARAI_KITTEN_WORKER',
    'SWARAI_FASTER_WHISPER_DIR','SWARAI_FASTER_WHISPER_PYTHON','SWARAI_FASTER_WHISPER_WORKER',
    'SWARAI_FASTER_WHISPER_THREADS','SWARAI_FASTER_WHISPER_TIMEOUT_SECS',
    'SWARAI_TTS_PREWARM','SWARAI_TTS_WARM_VOICE','SWARAI_TTS_WARM_LANGUAGE',
    'SWARAI_TTS_CACHE_MIB','SWARAI_TTS_CACHE_TTL_SECS','SWARAI_TTS_THREADS','SWARAI_TTS_TIMEOUT_SECS',
    'SWARAI_IDENTITY_DB','SWARAI_WEBRTC_ENABLED','SWARAI_WEBRTC_PYTHON','SWARAI_WEBRTC_WORKER',
    'SWARAI_MAX_SESSIONS','SWARAI_SESSION_MAX_SECS','SWARAI_SESSION_IDLE_SECS',
    'SWARAI_ADAPTIVE_DELIVERY','SWARAI_VAD_ADAPTIVE','SWARAI_VAD_RMS','SWARAI_VAD_ONSET_FRAMES','SWARAI_VAD_END_FRAMES',
    'SWARAI_LLM_ENDPOINT','SWARAI_LLM_MODEL'
)
if (Test-Path -LiteralPath $configFile -PathType Leaf) {
    $saved = Get-Content -LiteralPath $configFile -Raw | ConvertFrom-Json
    foreach ($name in $settings) {
        $property = $saved.PSObject.Properties[$name]
        if ($property -and -not [Environment]::GetEnvironmentVariable($name,'Process')) {
            if ($property.Value -isnot [string]) { throw "Invalid saved setting: $name" }
            [Environment]::SetEnvironmentVariable($name,$property.Value,'Process')
        }
    }
}
$llmKeyFile = Join-Path $state 'llm-key.dpapi'
if (-not $OperatorKeyOnly -and -not $ConfigureAdmin -and -not $env:SWARAI_LLM_API_KEY -and (Test-Path -LiteralPath $llmKeyFile -PathType Leaf)) {
    $llmSecure = (Get-Content -LiteralPath $llmKeyFile -Raw).Trim() | ConvertTo-SecureString
    $llmPtr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($llmSecure)
    try { $env:SWARAI_LLM_API_KEY = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($llmPtr) }
    finally { [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($llmPtr) }
}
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
            & cargo run --manifest-path $manifest -p swarai-api -- --create-admin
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
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw 'Cargo not found. Install or restore the existing Rust toolchain.' }
# Supported Windows production profile: one TTS worker and one STT worker.
# Never load previous saved experimental engines or their extra workers.
$env:SWARAI_TTS_ENGINE = 'kitten-pico'
$env:SWARAI_STT_ENGINE = 'faster-whisper'
$env:SWARAI_KOKORO_BETA_ENABLED = 'false'
Remove-Item Env:SWARAI_NATIVE_STT_DIR, Env:SWARAI_DIARIZATION_DIR -ErrorAction SilentlyContinue
if (-not $env:SWARAI_KITTEN_DIR) { $env:SWARAI_KITTEN_DIR = Join-Path $root 'models\kitten-pico' }
if (-not $env:SWARAI_KITTEN_PYTHON) { $env:SWARAI_KITTEN_PYTHON = Join-Path $root '.venv-kitten\Scripts\python.exe' }
if (-not $env:SWARAI_KITTEN_WORKER) { $env:SWARAI_KITTEN_WORKER = Join-Path $root 'runtime\kitten_worker.py' }
foreach ($path in @($env:SWARAI_KITTEN_PYTHON,$env:SWARAI_KITTEN_WORKER,(Join-Path $env:SWARAI_KITTEN_DIR 'ready-int4'))) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Kitten Pico not installed: $path. Run tools\install-kitten.ps1 once." }
}
$env:SWARAI_TTS_PREWARM = 'true'
$env:SWARAI_TTS_IDLE_SECS = '0'
Write-Host 'TTS: Kitten Pico INT4 ONNX (local CPU).'
$env:SWARAI_BIND = '127.0.0.1:8787'
$env:SWARAI_REQUIRE_AUTH = 'true'
$env:SWARAI_BROWSER_REGISTRATION = 'true'
$env:SWARAI_ACCOUNT_BROWSER_ORIGIN = 'http://127.0.0.1:8787'
$env:SWARAI_REALTIME_BROWSER_ORIGIN = 'http://127.0.0.1:8787'
if (-not $env:SWARAI_IDENTITY_DB) {
    $env:SWARAI_IDENTITY_DB = Join-Path $state 'identity.sqlite3'
}
if (-not $env:SWARAI_TTS_THREADS) { $env:SWARAI_TTS_THREADS = '2' }
$env:PYTHONUTF8 = '1'
if (-not $env:SWARAI_FASTER_WHISPER_DIR) { $env:SWARAI_FASTER_WHISPER_DIR = Join-Path $root 'models\faster-whisper-small' }
if (-not $env:SWARAI_FASTER_WHISPER_PYTHON) { $env:SWARAI_FASTER_WHISPER_PYTHON = Join-Path $root '.venv-faster-whisper\Scripts\python.exe' }
if (-not $env:SWARAI_FASTER_WHISPER_WORKER) { $env:SWARAI_FASTER_WHISPER_WORKER = Join-Path $root 'runtime\faster_whisper_worker.py' }
if (-not $env:SWARAI_FASTER_WHISPER_THREADS) { $env:SWARAI_FASTER_WHISPER_THREADS = '2' }
foreach ($path in @($env:SWARAI_FASTER_WHISPER_PYTHON,$env:SWARAI_FASTER_WHISPER_WORKER,(Join-Path $env:SWARAI_FASTER_WHISPER_DIR 'ready-int8'))) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Faster-Whisper not installed: $path. Run tools\install-faster-whisper.ps1 once." }
}
Write-Host 'STT: Faster-Whisper Small INT8 (resident local CPU worker).'
if ($env:SWARAI_WEBRTC_ENABLED -eq 'true') {
    if (-not $env:SWARAI_WEBRTC_PYTHON) { $env:SWARAI_WEBRTC_PYTHON = Join-Path $root '.venv-webrtc\Scripts\python.exe' }
    if (-not $env:SWARAI_WEBRTC_WORKER) { $env:SWARAI_WEBRTC_WORKER = Join-Path $root 'runtime\webrtc_bridge.py' }
    if (-not (Test-Path -LiteralPath $env:SWARAI_WEBRTC_PYTHON -PathType Leaf)) { throw 'WebRTC runtime missing. Run tools\install-advanced.ps1.' }
    & $env:SWARAI_WEBRTC_PYTHON -c 'import aiortc, aiohttp, av, numpy'
    if ($LASTEXITCODE -ne 0) { throw 'WebRTC runtime import failed.' }
    Write-Host 'WebRTC: http://127.0.0.1:8787/webrtc'
}
Write-Host "Customer: http://127.0.0.1:8787/"
Write-Host "Admin:    http://127.0.0.1:8787/admin"
Write-Host "Studio:   http://127.0.0.1:8787/studio (customer session or scoped API key)"
Write-Host "Identity database: $env:SWARAI_IDENTITY_DB"
Write-Host 'Create a separate admin account once with -ConfigureAdmin. Operator key remains available for local recovery.'
if ($SaveConfiguration) {
    $snapshot = [ordered]@{}
    foreach ($name in $settings) {
        $value = [Environment]::GetEnvironmentVariable($name,'Process')
        if ($value) { $snapshot[$name] = $value }
    }
    if ($env:SWARAI_LLM_API_KEY) {
        ConvertTo-SecureString -String $env:SWARAI_LLM_API_KEY -AsPlainText -Force |
            ConvertFrom-SecureString | Set-Content -LiteralPath $llmKeyFile -Encoding ASCII
    }
    $tempConfig = $configFile + '.tmp'
    $snapshot | ConvertTo-Json | Set-Content -LiteralPath $tempConfig -Encoding UTF8
    Move-Item -LiteralPath $tempConfig -Destination $configFile -Force
    Write-Host "Saved startup configuration: $configFile"
}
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
if ($recoveryKey -notmatch '^[a-fA-F0-9]{64}$') { throw 'Stored API key recovery secret is invalid.' }
$previousRecoveryKey = $env:SWARAI_KEY_RECOVERY_SECRET
$previousKey = $env:SWARAI_OPERATOR_API_KEY
$env:SWARAI_KEY_RECOVERY_SECRET = $recoveryKey
$env:SWARAI_OPERATOR_API_KEY = $key
Push-Location $root
try {
    Write-Host "Starting Rust API and managed speech workers. Press Ctrl+C to stop."
    & cargo run --manifest-path $manifest -p swarai-api
    if ($LASTEXITCODE -ne 0) { throw "SwarAI exited with code $LASTEXITCODE" }
} finally {
    Pop-Location
    if ($null -eq $previousKey) { Remove-Item Env:SWARAI_OPERATOR_API_KEY -ErrorAction SilentlyContinue }
    else { $env:SWARAI_OPERATOR_API_KEY = $previousKey }
    if ($null -eq $previousRecoveryKey) { Remove-Item Env:SWARAI_KEY_RECOVERY_SECRET -ErrorAction SilentlyContinue }
    else { $env:SWARAI_KEY_RECOVERY_SECRET = $previousRecoveryKey }
    Remove-Variable recoveryKey, previousRecoveryKey, key, previousKey -ErrorAction SilentlyContinue
}
