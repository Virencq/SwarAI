# Single entry point for SwarAI on native Windows PowerShell 5.1 or later.
[CmdletBinding()]
param(
    [switch]$Status,
    [switch]$RequireSTT,
    [switch]$SaveConfiguration,
    [switch]$ConfigureAdmin,
    [switch]$OperatorKeyOnly
)
$ErrorActionPreference = 'Stop'
$launcher = Join-Path $PSScriptRoot 'tools\start-saas.ps1'
$base = 'http://127.0.0.1:8787'
function Get-SwarAIHealth {
    try {
        $health = Invoke-RestMethod -Uri ($base + '/health') -Method Get -TimeoutSec 4 -ErrorAction Stop
        if ($health.service -eq 'swarai-api' -and $health.status -eq 'ok') { return $health }
    } catch {}
    return $null
}
function Show-SwarAIStatus($health) {
    if (-not $health) {
        Write-Host 'SwarAI API is not responding at 127.0.0.1:8787.'
        return
    }
    Write-Host "API: online ($($health.version))"
    Write-Host "TTS configured: $($health.tts_configured) ($($health.tts_engine))"
    if ($health.tts_languages) { Write-Host "TTS languages: $($health.tts_languages -join ', ')" }
    Write-Host "STT configured: $($health.stt_configured) ($($health.stt_engine))"
    Write-Host "LLM configured: $($health.llm_configured)"
    Write-Host "Identity configured: $($health.identity_configured)"
    try {
        $ready = Invoke-RestMethod -Uri ($base + '/ready') -Method Get -TimeoutSec 4 -ErrorAction Stop
        Write-Host "Readiness: $($ready.status)"
    } catch { Write-Warning 'Readiness not confirmed. Full readiness requires configured TTS, initialized STT and a working identity database.' }
    Write-Host "Customer: $base/"
    Write-Host "Admin:    $base/admin"
    Write-Host "Studio:   $base/studio"
    Write-Host "API base: $base/v1"
    Write-Host 'Configuration/readiness checks do not prove voice quality or live call success.'
}
if ($Status) {
    Show-SwarAIStatus (Get-SwarAIHealth)
    return
}
if (-not (Test-Path -LiteralPath $launcher -PathType Leaf)) { throw "Missing launcher: $launcher" }
$tokens = $null
$parseErrors = $null
[System.Management.Automation.Language.Parser]::ParseFile($launcher,[ref]$tokens,[ref]$parseErrors) | Out-Null
if ($parseErrors.Count -gt 0) {
    $messages = ($parseErrors | ForEach-Object { $_.Message }) -join '; '
    throw "Startup script syntax error: $messages"
}
if (-not $ConfigureAdmin -and -not $OperatorKeyOnly) {
    $health = Get-SwarAIHealth
    if ($health) {
        Show-SwarAIStatus $health
        if ($SaveConfiguration) { throw 'Stop the existing instance before saving startup settings.' }
        if ($RequireSTT -and -not $health.stt_configured) { throw 'Existing instance has no STT configuration.' }
        if (-not $health.identity_configured -or -not $health.tts_configured) { throw 'Existing instance is missing identity or TTS configuration. Stop it and start again.' }
        Write-Host 'SwarAI is already running. No duplicate instance started.'
        return
    }
}
Push-Location $PSScriptRoot
try {
    & $launcher -RequireSTT:$RequireSTT -SaveConfiguration:$SaveConfiguration -ConfigureAdmin:$ConfigureAdmin -OperatorKeyOnly:$OperatorKeyOnly
} finally { Pop-Location }
