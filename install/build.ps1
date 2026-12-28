[CmdletBinding()]
param(
    [ValidateSet("Auto","GNU","MSVC")] [string]$Toolchain = "Auto",
    [switch]$Test
)
$ErrorActionPreference = "Stop"
$oldPath = $env:PATH
$oldToolchain = $env:RUSTUP_TOOLCHAIN
Push-Location (Join-Path $PSScriptRoot "..")
try {
    if ($Toolchain -eq "Auto") {
        $Toolchain = if ((Get-Command cl.exe -ErrorAction SilentlyContinue) -or !(Get-Command gcc.exe -ErrorAction SilentlyContinue)) {"MSVC"} else {"GNU"}
    }
    if ($Toolchain -eq "GNU") {
        $gcc = Get-Command gcc.exe -All | Where-Object { $_.Source -match "WinLibs" } | Select-Object -First 1
        if ($gcc) { $env:PATH = (Split-Path $gcc.Source) + ";" + $oldPath }
        $env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-gnu"
    } else {
        $env:RUSTUP_TOOLCHAIN = "1.100.1-x86_64-pc-windows-msvc"
    }
    & rustc --version
    if ($LASTEXITCODE) { throw "Requested Rust toolchain unavailable" }
    if ($Test) {
        & cargo fmt --all -- --check
        if ($LASTEXITCODE) { throw "Formatting failed" }
        & cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
        if ($LASTEXITCODE) { throw "Clippy failed" }
        & cargo test --locked --workspace --all-features
        if ($LASTEXITCODE) { throw "Tests failed" }
    }
    & cargo build --release --locked
    if ($LASTEXITCODE) { throw "Build failed" }
    Get-FileHash -Algorithm SHA256 -LiteralPath "target/release/slopgate.exe"
} finally {
    Pop-Location
    $env:PATH = $oldPath
    $env:RUSTUP_TOOLCHAIN = $oldToolchain
}
