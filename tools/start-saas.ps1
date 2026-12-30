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
    'SWARAI_KITTEN_DIR','SWARAI_KITTEN_PYTHON','SWARAI_KITTEN_WORKER','SWARAI_EDGE_DIR','SWARAI_EDGE_PYTHON','SWARAI_EDGE_WORKER','SWARAI_EDGE_MANIFEST',
    'SWARAI_TTS_PREWARM','SWARAI_TTS_WARM_VOICE','SWARAI_TTS_WARM_LANGUAGE',
    'SWARAI_TTS_CACHE_MIB','SWARAI_TTS_CACHE_TTL_SECS',
    'SWARAI_TTS_ENGINE','SWARAI_STT_ENGINE','SWARAI_KOKORO_BETA_ENABLED','SWARAI_KOKORO_DIR','SWARAI_INDIC_DIR','SWARAI_SHERPA_STT_DIR',
    'SWARAI_SHERPA_PYTHON','SWARAI_SHERPA_WORKER','SWARAI_SHERPA_THREADS','SWARAI_SHERPA_TIMEOUT_SECS',
    'SWARAI_NATIVE_STT_DIR','SWARAI_DIARIZATION_DIR','SWARAI_WEBRTC_ENABLED','SWARAI_WEBRTC_PYTHON','SWARAI_WEBRTC_WORKER',
    'SWARAI_IDENTITY_DB','SWARAI_MITHI_DIR','SWARAI_PYTHON','SWARAI_WORKER_SCRIPT',
    'SWARAI_MODEL_MANIFEST','SWARAI_TTS_THREADS','SWARAI_TTS_TIMEOUT_SECS','SWARAI_TTS_IDLE_SECS',
    'SWARAI_WHISPER_SERVER_BIN','SWARAI_WHISPER_MODEL','SWARAI_WHISPER_PORT',
    'SWARAI_WHISPER_THREADS','SWARAI_WHISPER_MANIFEST','SWARAI_WHISPER_INTEGRITY_ROOT',
    'SWARAI_WHISPER_STARTUP_TIMEOUT_SECS','SWARAI_WHISPER_REQUEST_TIMEOUT_SECS',
    'SWARAI_MAX_SESSIONS','SWARAI_SESSION_MAX_SECS','SWARAI_SESSION_IDLE_SECS',
    'SWARAI_ADAPTIVE_DELIVERY','SWARAI_VAD_ADAPTIVE','SWARAI_VAD_RMS','SWARAI_VAD_ONSET_FRAMES','SWARAI_VAD_END_FRAMES',
    'SWARAI_LLM_ENDPOINT','SWARAI_LLM_MODEL'
)
$explicitTtsEngine = $env:SWARAI_TTS_ENGINE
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
# Migrate old saved selections without deleting installed engines. Explicit shell overrides are honored.
if (-not $explicitTtsEngine) { $env:SWARAI_TTS_ENGINE = 'kitten-pico' }
if ($env:SWARAI_TTS_ENGINE -eq 'kitten-pico') {
    $env:SWARAI_KOKORO_BETA_ENABLED = 'false'
    if (-not $env:SWARAI_KITTEN_DIR) { $env:SWARAI_KITTEN_DIR = Join-Path $root 'models\kitten-pico' }
    if (-not $env:SWARAI_KITTEN_PYTHON) { $env:SWARAI_KITTEN_PYTHON = Join-Path $root '.venv-kitten\Scripts\python.exe' }
    if (-not $env:SWARAI_KITTEN_WORKER) { $env:SWARAI_KITTEN_WORKER = Join-Path $root 'runtime\kitten_worker.py' }
    foreach ($path in @($env:SWARAI_KITTEN_PYTHON,$env:SWARAI_KITTEN_WORKER,(Join-Path $env:SWARAI_KITTEN_DIR 'ready-int4'))) {
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Kitten Pico not installed: $path. Run tools\install-kitten.ps1 once." }
    }
    $env:SWARAI_TTS_PREWARM = 'true'
    $env:SWARAI_TTS_IDLE_SECS = '0'
}
if (-not $env:SWARAI_STT_ENGINE) {
    $env:SWARAI_STT_ENGINE = if ($env:SWARAI_TTS_ENGINE -eq 'mithi-edge') { 'omnilingual' } else { 'whisper' }
}
if ($env:SWARAI_TTS_ENGINE -eq 'mithi-edge') {
    # The single-model profile explicitly disables legacy parallel/alternate engines.
    $env:SWARAI_KOKORO_BETA_ENABLED = 'false'
    if ($env:SWARAI_NATIVE_STT_DIR) {
        Write-Warning 'Single-model profile: disabling separate native Zipformer STT and its WebRTC bridge.'
        Remove-Item Env:SWARAI_NATIVE_STT_DIR -ErrorAction SilentlyContinue
        $env:SWARAI_WEBRTC_ENABLED = 'false'
    }
    $env:SWARAI_TTS_IDLE_SECS = '0'
}
if ($env:SWARAI_TTS_ENGINE -notin @('kitten-pico','mithi-edge','mithi','kokoro','indic') -or $env:SWARAI_STT_ENGINE -notin @('whisper','zipformer','omnilingual')) {
    throw 'Invalid speech engine selection.'
}
if ($env:SWARAI_KOKORO_BETA_ENABLED -eq 'true' -or $env:SWARAI_TTS_ENGINE -in @('kokoro','indic') -or $env:SWARAI_STT_ENGINE -ne 'whisper' -or $env:SWARAI_NATIVE_STT_DIR -or $env:SWARAI_DIARIZATION_DIR) {
    if (-not $env:SWARAI_SHERPA_PYTHON) { $env:SWARAI_SHERPA_PYTHON = Join-Path $root '.venv-sherpa\Scripts\python.exe' }
    if (-not $env:SWARAI_SHERPA_WORKER) { $env:SWARAI_SHERPA_WORKER = Join-Path $root 'runtime\sherpa_worker.py' }
    foreach ($path in @($env:SWARAI_SHERPA_PYTHON,$env:SWARAI_SHERPA_WORKER)) {
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Missing Sherpa runtime: $path. Run tools\install-sherpa.ps1 first." }
    }
    if ($env:SWARAI_KOKORO_BETA_ENABLED -eq 'true' -or $env:SWARAI_TTS_ENGINE -eq 'kokoro' -or $env:SWARAI_STT_ENGINE -ne 'whisper' -or $env:SWARAI_NATIVE_STT_DIR -or $env:SWARAI_DIARIZATION_DIR) {
        & $env:SWARAI_SHERPA_PYTHON -c 'import sherpa_onnx, numpy'
        if ($LASTEXITCODE -ne 0) { throw 'Sherpa Python native binding is not installed.' }
    }
    if (-not $env:SWARAI_KOKORO_DIR) { $env:SWARAI_KOKORO_DIR = Join-Path $root 'models\kokoro-int8' }
    if (-not $env:SWARAI_SHERPA_STT_DIR) { $env:SWARAI_SHERPA_STT_DIR = Join-Path (Join-Path $root 'models') $env:SWARAI_STT_ENGINE }
    if (-not $env:SWARAI_SHERPA_THREADS) { $env:SWARAI_SHERPA_THREADS = '2' }
}
if ($env:SWARAI_KOKORO_BETA_ENABLED -eq 'true') {
    if (-not (Test-Path -LiteralPath (Join-Path $env:SWARAI_KOKORO_DIR 'model.int8.onnx') -PathType Leaf)) { throw 'Kokoro model missing. Run tools\install-sherpa.ps1 -OnlyTTS.' }
    Write-Host 'Additional TTS voice: Kokoro hf_beta (one shared, lazy-loaded TTS worker).'
}
if ($env:SWARAI_TTS_ENGINE -eq 'mithi-edge') {
    if (-not $env:SWARAI_EDGE_DIR) { $env:SWARAI_EDGE_DIR = Join-Path $root 'models\mithi-edge' }
    if (-not $env:SWARAI_EDGE_PYTHON) { $env:SWARAI_EDGE_PYTHON = Join-Path $root '.venv-edge\Scripts\python.exe' }
    if (-not $env:SWARAI_EDGE_WORKER) { $env:SWARAI_EDGE_WORKER = Join-Path $root 'runtime\mithi_edge_worker.py' }
    if (-not $env:SWARAI_EDGE_MANIFEST) { $env:SWARAI_EDGE_MANIFEST = Join-Path $env:SWARAI_EDGE_DIR 'swarai-manifest.json' }
    foreach ($path in @($env:SWARAI_EDGE_PYTHON,$env:SWARAI_EDGE_WORKER,$env:SWARAI_EDGE_MANIFEST,(Join-Path $env:SWARAI_EDGE_DIR 'run.py'))) {
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Mithi Edge runtime missing: $path. Run tools\install-edge.ps1." }
    }
    & $env:SWARAI_EDGE_PYTHON -c 'import torch, transformers, sentencepiece, soundfile'
    if ($LASTEXITCODE -ne 0) { throw 'Mithi Edge dependencies missing. Run tools\install-edge.ps1.' }
    Write-Host 'TTS: one resident Mithi Edge multilingual CPU model (Charvi/Satvik).'
} elseif ($env:SWARAI_TTS_ENGINE -eq 'kitten-pico') {
    Write-Host 'TTS: Kitten Pico INT4 ONNX, Hindi and English (local CPU).'
} elseif ($env:SWARAI_TTS_ENGINE -eq 'mithi') {
$python = $env:SWARAI_PYTHON
if (-not $python) {
    $python = Join-Path $root '.venv312\Scripts\python.exe'
    if (-not (Test-Path -LiteralPath $python -PathType Leaf)) { $python = Join-Path $root '.venv\Scripts\python.exe' }
}
$model = $env:SWARAI_MITHI_DIR
if (-not $model) { $model = Join-Path $root 'models\mithi-tiny' }
$worker = $env:SWARAI_WORKER_SCRIPT
if (-not $worker) { $worker = Join-Path $root 'runtime\mithi_worker.py' }
foreach ($path in @($python,$worker,(Join-Path $model 'run.py'))) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Required local runtime file missing: $path" }
}
$python = (Resolve-Path -LiteralPath $python).ProviderPath
$model = (Resolve-Path -LiteralPath $model).ProviderPath
$worker = (Resolve-Path -LiteralPath $worker).ProviderPath
& $python --version
if ($LASTEXITCODE -ne 0) { throw 'Configured Python interpreter failed.' }

    $env:SWARAI_MITHI_DIR = $model
    $env:SWARAI_WORKER_SCRIPT = $worker
    $env:SWARAI_PYTHON = $python
} elseif ($env:SWARAI_TTS_ENGINE -eq 'indic') {
    if (-not $env:SWARAI_INDIC_DIR) { $env:SWARAI_INDIC_DIR = Join-Path $root 'models\indic-tiny' }
    & $env:SWARAI_SHERPA_PYTHON -c 'import onnxruntime, numpy'
    if ($LASTEXITCODE -ne 0) { throw 'Indic ONNX runtime missing. Run tools\install-indic.ps1.' }
    foreach ($lang in @('en','hi')) {
        foreach ($file in @('config.json','indic_tiny_tts\__init__.py','onnx\text_encoder.onnx','onnx\flow_decoder.onnx','onnx\vocoder.onnx')) {
            $path = Join-Path (Join-Path $env:SWARAI_INDIC_DIR $lang) $file
            if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Indic model missing: $path. Run tools\install-indic.ps1." }
        }
    }
    Write-Host 'TTS: Indic Tiny ONNX (Indian English / Hindi preview).'
} else {
    if (-not (Test-Path -LiteralPath (Join-Path $env:SWARAI_KOKORO_DIR 'model.int8.onnx') -PathType Leaf)) { throw 'Kokoro INT8 model missing. Run tools\install-sherpa.ps1.' }
    Write-Host 'TTS: Kokoro INT8 (preview).'
}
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
# Reuse the project-local Whisper installation on every launch, even in a
# fresh PowerShell session. Explicit operator-supplied paths take precedence.
if ($env:SWARAI_STT_ENGINE -eq 'whisper') {
$whisperRoot = Join-Path $root 'whisper'
if (-not $env:SWARAI_WHISPER_SERVER_BIN -and -not $env:SWARAI_WHISPER_MODEL) {
    $localModel = Join-Path $whisperRoot 'ggml-base-q5_1.bin'
    if (Test-Path -LiteralPath $whisperRoot -PathType Container) {
        $localServers = @(Get-ChildItem -LiteralPath $whisperRoot -Recurse -File -Filter 'whisper-server.exe')
        if ($localServers.Count -eq 1 -and (Test-Path -LiteralPath $localModel -PathType Leaf)) {
            $env:SWARAI_WHISPER_SERVER_BIN = $localServers[0].FullName
            $env:SWARAI_WHISPER_MODEL = $localModel
        } elseif ($localServers.Count -gt 0 -or (Test-Path -LiteralPath $localModel)) {
            throw 'Incomplete or ambiguous project-local Whisper installation. Set SWARAI_WHISPER_SERVER_BIN and SWARAI_WHISPER_MODEL explicitly.'
        }
    }
}
if ($env:SWARAI_WHISPER_SERVER_BIN -or $env:SWARAI_WHISPER_MODEL) {
    foreach ($sttPath in @($env:SWARAI_WHISPER_SERVER_BIN,$env:SWARAI_WHISPER_MODEL)) {
        if (-not $sttPath -or -not (Test-Path -LiteralPath $sttPath -PathType Leaf)) {
            throw 'Whisper STT requires valid executable and model paths.'
        }
    }
    $env:SWARAI_WHISPER_SERVER_BIN = (Resolve-Path -LiteralPath $env:SWARAI_WHISPER_SERVER_BIN).ProviderPath
    $env:SWARAI_WHISPER_MODEL = (Resolve-Path -LiteralPath $env:SWARAI_WHISPER_MODEL).ProviderPath
    if (-not $env:SWARAI_WHISPER_THREADS) { $env:SWARAI_WHISPER_THREADS = '2' }
    if (-not $env:SWARAI_WHISPER_PORT) { $env:SWARAI_WHISPER_PORT = '18080' }
    Write-Host "STT: Whisper configured ($env:SWARAI_WHISPER_MODEL); inference readiness checked at startup."
} else {
    if ($RequireSTT) { throw 'STT is required but Whisper executable/model are missing. Configure both paths.' }
    Write-Warning 'STT disabled: no configured Whisper executable and model found.'
}

} else {
    if (-not (Test-Path -LiteralPath $env:SWARAI_SHERPA_STT_DIR -PathType Container)) { throw 'Sherpa STT model directory missing. Run tools\install-sherpa.ps1.' }
    Write-Host "STT: Sherpa $env:SWARAI_STT_ENGINE; initialized at API startup."
}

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
