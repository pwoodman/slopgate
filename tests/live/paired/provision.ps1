# Project-local benchmark clients. This does not enable virtualization or start any VMs.
$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path (Join-Path $PSScriptRoot '../../..')).Path
$Base = Join-Path $Root 'target/q4study/external'
New-Item -ItemType Directory -Force -Path $Base | Out-Null
$Versions = @{harbor = '0.30.0'; swebench = '5.0.2'}
foreach ($Package in $Versions.Keys) {
    $EnvPath = Join-Path $Base $Package
    $Python = Join-Path $EnvPath 'Scripts/python.exe'
    if (!(Test-Path -LiteralPath $Python)) {
        & uv venv $EnvPath --python 3.12
        if ($LASTEXITCODE) { throw "Failed to create $Package environment" }
    }
    & uv pip install --link-mode copy --python $Python "$Package==$($Versions[$Package])"
    if ($LASTEXITCODE) { throw "Failed to install $Package" }
    & uv pip check --python $Python
    if ($LASTEXITCODE) { throw "Dependency conflict for $Package" }
    & uv pip freeze --python $Python | Set-Content -Encoding ascii (Join-Path $Base "$Package.txt")
}
& (Join-Path $Base 'harbor/Scripts/harbor.exe') --version
if ($LASTEXITCODE) { throw 'Harbor CLI failed' }
& (Join-Path $Base 'swebench/Scripts/python.exe') -m swebench.harness.run_evaluation --help | Out-Null
if ($LASTEXITCODE) { throw 'SWE-bench evaluation CLI failed' }
$Tools = @{}
foreach ($Name in @('docker','podman','vmrun','VBoxManage','qemu-system-x86_64')) {
    $Tools[$Name] = (Get-Command $Name -ErrorAction SilentlyContinue).Source
}
$Linux = $false
if ($Tools['docker']) {
    $OS = & docker info --format '{{.OSType}}'
    $Linux = ($LASTEXITCODE -eq 0 -and $OS -eq 'linux')
}
$Status = [ordered]@{
    clients = $Versions
    tools = $Tools
    linuxDocker = $Linux
    firmwareVirtualization = (Get-CimInstance Win32_Processor | Select-Object -First 1).VirtualizationFirmwareEnabled
    hypervisor = (Get-CimInstance Win32_ComputerSystem).HypervisorPresent
    desktopSnapshot = 'unverified'
    scored = $false
}
$Status | ConvertTo-Json | Set-Content -Encoding utf8 (Join-Path $Base 'readiness.json')
$Status
