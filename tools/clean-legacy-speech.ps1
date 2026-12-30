# Remove only known retired SwarAI model packs / dedicated environments.
# Default is preview. -Apply explicitly deletes listed folders, not account data.
[CmdletBinding()]
param([switch]$Apply)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (((Get-Item -LiteralPath $root -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) { throw 'Repository root is a reparse point; review paths manually.' }
$relativePaths = @(
    'models\mithi-tiny','models\mithi-edge','models\kokoro-int8','models\indic-tiny',
    'models\zipformer','models\omnilingual','.venv-edge','.venv-sherpa','whisper'
)
if ($Apply -and (Get-NetTCPConnection -LocalPort 8787 -State Listen -ErrorAction SilentlyContinue)) {
    throw 'Stop SwarAI before cleaning legacy runtimes.'
}
function Measure-SafeDirectory([string]$path) {
    # Do not follow or remove junctions/symlinks, including nested links.
    $pending = New-Object 'System.Collections.Generic.Stack[string]'
    $pending.Push($path)
    $bytes = [long]0
    while ($pending.Count -gt 0) {
        $current = Get-Item -LiteralPath ($pending.Pop()) -Force
        if (($current.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
            throw "Reparse point found, refusing cleanup: $($current.FullName)"
        }
        if ($current.PSIsContainer) {
            foreach ($child in (Get-ChildItem -LiteralPath $current.FullName -Force)) { $pending.Push($child.FullName) }
        } else { $bytes += $current.Length }
    }
    return $bytes
}
# Refuse junctions at the model root as well as inside each candidate.
$modelsRoot = Join-Path $root 'models'
if (Test-Path -LiteralPath $modelsRoot) {
    if (((Get-Item -LiteralPath $modelsRoot -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
        throw 'The models folder is a reparse point. Review paths manually.'
    }
}
$total = [long]0
$targets = @()
foreach ($relative in $relativePaths) {
    $path = Join-Path $root $relative
    if (-not (Test-Path -LiteralPath $path -PathType Container)) { continue }
    $bytes = Measure-SafeDirectory $path
    $total += $bytes
    $targets += $path
    Write-Host ("{0} : {1:N1} MiB" -f $relative, ($bytes / 1MB))
}
Write-Host ("Total retired assets: {0:N1} MiB" -f ($total / 1MB))
if (-not $Apply) {
    Write-Host 'Preview only. To remove these folders, stop all processes that use these packs, then rerun with -Apply.'
    return
}
if ($targets.Count -eq 0) { return }
foreach ($path in $targets) {
    # Check again immediately before deletion.
    $null = Measure-SafeDirectory $path
    Remove-Item -LiteralPath $path -Recurse -Force
    Write-Host "Removed $path"
}
Write-Host 'Kitten, Faster-Whisper, generic Python environments, project code and account data were not selected.'
