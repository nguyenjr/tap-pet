<#
.SYNOPSIS
Registers or unregisters the optional Tap Pet sparse MSIX Package Identity (ADR-0003).

.DESCRIPTION
Grants Windows Package Identity to an unpacked or NSIS-installed Tap Pet binary so the
WinRT UserNotificationListener API can mirror Windows Action Center notifications.
Unsigned local builds degrade gracefully to Built-in and Custom Reminders if this script
is not run.

.PARAMETER ExternalLocation
Directory containing tap-pet.exe (defaults to src-tauri\target\debug for local dev).

.PARAMETER ManifestPath
Path to the sparse AppxManifest.xml template (defaults to scripts\AppxManifest.xml).

.PARAMETER Unregister
Removes the registered sparse package for the current user.

.EXAMPLE
.\scripts\register-sparse-package.ps1
.\scripts\register-sparse-package.ps1 -ExternalLocation "C:\Program Files\Tap Pet"
.\scripts\register-sparse-package.ps1 -Unregister
#>
[CmdletBinding()]
param(
    [string]$ExternalLocation = "",
    [string]$ManifestPath = "",
    [switch]$Unregister
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$packageName = "TapPet.DesktopCompanion"
$repoRoot = Split-Path -Parent $PSScriptRoot

if ([string]::IsNullOrWhiteSpace($ManifestPath)) {
    $ManifestPath = Join-Path $PSScriptRoot "AppxManifest.xml"
}
if ([string]::IsNullOrWhiteSpace($ExternalLocation)) {
    # Prefer the parent install directory when running from an NSIS install (<install_dir>\scripts\),
    # falling back to src-tauri\target\debug for local development checkouts.
    if ((Test-Path -LiteralPath (Join-Path $repoRoot "tap-pet.exe")) -or
        (Test-Path -LiteralPath (Join-Path $repoRoot "Tap Pet.exe"))) {
        $ExternalLocation = $repoRoot
    } else {
        $ExternalLocation = Join-Path $repoRoot "src-tauri\target\debug"
    }
}

if ($Unregister) {
    $existing = Get-AppxPackage -Name $packageName -ErrorAction SilentlyContinue
    if ($null -eq $existing) {
        Write-Host "Sparse package '$packageName' is not currently registered."
        exit 0
    }
    $existing | Remove-AppxPackage
    Write-Host "Unregistered sparse package '$packageName'."
    exit 0
}

if (-not (Test-Path -LiteralPath $ManifestPath)) {
    throw "AppxManifest.xml not found at: $ManifestPath"
}
if (-not (Test-Path -LiteralPath $ExternalLocation)) {
    throw "ExternalLocation directory not found: $ExternalLocation (build tap-pet first or pass -ExternalLocation)"
}

$resolvedManifest = (Resolve-Path -LiteralPath $ManifestPath).Path
$resolvedExternal = (Resolve-Path -LiteralPath $ExternalLocation).Path

Write-Host "Registering Tap Pet sparse MSIX package..."
Write-Host "  Manifest:         $resolvedManifest"
Write-Host "  ExternalLocation: $resolvedExternal"

Add-AppxPackage -Register $resolvedManifest -ExternalLocation $resolvedExternal

Write-Host ""
Write-Host "Sparse package registered successfully."
Write-Host "Next steps:"
Write-Host "  1. Build with '--features winrt-action-center' (or run a signed release build)."
Write-Host "  2. Launch Tap Pet from: $resolvedExternal\tap-pet.exe"
Write-Host "  3. Grant notification access in Windows Settings -> Privacy & security -> Notifications."
