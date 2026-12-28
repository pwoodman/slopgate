[CmdletBinding()]
param(
    [switch]$DryRun,
    [switch]$Uninstall,
    [string]$HostName = "",
    [string]$Destination = (Join-Path $env:LOCALAPPDATA "slopgate"),
    [string]$Project = (Get-Location).Path,
    [switch]$NoPath
)

$ErrorActionPreference = "Stop"
# Windows PowerShell can inherit a module path from pwsh without Get-FileHash.
# Stream both executables through the same SHA-256 implementation on either host.
function Get-SlopGateFileDigest([string]$LiteralPath) {
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $stream = [IO.File]::OpenRead($LiteralPath)
        try {
            return [BitConverter]::ToString($sha.ComputeHash($stream))
        } finally {
            $stream.Dispose()
        }
    } finally {
        $sha.Dispose()
    }
}

$repo = (Resolve-Path -LiteralPath $Project).Path
$destDir = [IO.Path]::GetFullPath($Destination)
$dest = Join-Path $destDir "slopgate.exe"
$source = Join-Path $PSScriptRoot "..\target\release\slopgate.exe"
if ($DryRun) {
    Write-Output "Would update $dest (uninstall=$Uninstall, host=$HostName, project=$repo)"
    exit 0
}
if (Test-Path -LiteralPath $dest) {
    if ((Get-Item -LiteralPath $dest).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Destination is a link" }
    $running = Get-Process -Name slopgate -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $dest }
    if ($running) { throw "The installed binary is in use. Active sessions were preserved." }
}
if (!$Uninstall) {
    if (!(Test-Path -LiteralPath $source -PathType Leaf)) { throw "Build the release with install/build.ps1 first." }
    New-Item -ItemType Directory -Force -Path $destDir | Out-Null
    $stage = Join-Path $destDir ("pending-" + [guid]::NewGuid() + ".exe")
    try {
        Copy-Item -LiteralPath $source -Destination $stage
        if ((Get-SlopGateFileDigest -LiteralPath $source) -ne (Get-SlopGateFileDigest -LiteralPath $stage)) { throw "Digest mismatch" }
        if (Test-Path -LiteralPath $dest) {
            $backup = Join-Path $destDir ("previous-" + [guid]::NewGuid() + ".exe")
            [IO.File]::Replace($stage, $dest, $backup)
            Write-Output "Preserved $backup"
        } else {
            [IO.File]::Move($stage, $dest)
        }
    } finally {
        if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage }
    }
    if (!$NoPath) {
        $userPath = [Environment]::GetEnvironmentVariable("Path","User")
        if (($userPath -split ";") -notcontains $destDir) {
            $nextPath = if ($userPath) { "$userPath;$destDir" } else { $destDir }
            [Environment]::SetEnvironmentVariable("Path",$nextPath,"User")
            [IO.File]::WriteAllText((Join-Path $destDir ".path-added"),$destDir)
        }
    }
}
if ($HostName) {
    $hookArgs = @("--root",$repo,"install-hook","--host",$HostName)
    if ($Uninstall) { $hookArgs += "--uninstall" }
    & $dest @hookArgs
    if ($LASTEXITCODE) { throw "Registration failed. Existing client settings were preserved." }
}
if ($Uninstall -and (Test-Path -LiteralPath $dest)) {
    Remove-Item -LiteralPath $dest
    $marker = Join-Path $destDir ".path-added"
    if (!$NoPath -and (Test-Path -LiteralPath $marker) -and ([IO.File]::ReadAllText($marker) -eq $destDir)) {
        $userPath = [Environment]::GetEnvironmentVariable("Path","User")
        $newPath = (($userPath -split ";") | Where-Object { $_ -ne $destDir }) -join ";"
        [Environment]::SetEnvironmentVariable("Path",$newPath,"User")
        Remove-Item -LiteralPath $marker
    }
}
