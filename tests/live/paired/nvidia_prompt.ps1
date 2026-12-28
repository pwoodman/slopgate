$ErrorActionPreference = 'Stop'
$taskRoot = (Resolve-Path (Join-Path $PSScriptRoot '../../..')).Path
Set-Location -LiteralPath $taskRoot
Write-Host 'Paste your NVIDIA API key into this masked prompt, not into chat.'
$taskSecureKey = Read-Host 'NVIDIA API key' -AsSecureString
$taskKeyPointer = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($taskSecureKey)
try {
    $env:NVIDIA_API_KEY = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($taskKeyPointer)
    $taskGroup = 'nvidia-nim-' + (Get-Date -Format 'yyyyMMdd-HHmmss')
    python tests/live/paired/nvidia_trial.py --group $taskGroup
    $taskExit = $LASTEXITCODE
    Write-Host "Trial process exited with code $taskExit."
    $taskFolder = Join-Path $taskRoot ('target/repair-20261223-2344/' + $taskGroup)
    $taskCalibration = Join-Path $taskFolder 'calibration.json'
    $taskReady = (Test-Path -LiteralPath $taskCalibration) -and ((Get-Content -LiteralPath $taskCalibration -Raw | ConvertFrom-Json).tool_call_correct -eq $true)
    if ($taskReady) {
        $taskSignal = Join-Path $taskFolder 'retest-go'
        New-Item -ItemType File -Path (Join-Path $taskFolder 'ready-for-retest') -Force | Out-Null
        Write-Host 'Waiting up to 10 minutes for the requested follow-up test; the key remains in this process only.'
        $taskDeadline = (Get-Date).AddMinutes(10)
        while ((Get-Date) -lt $taskDeadline) {
            if (Test-Path -LiteralPath $taskSignal) {
                Remove-Item -LiteralPath $taskSignal -Force
                python tests/live/paired/nvidia_trial.py --group ($taskGroup + '-after')
                break
            }
            Start-Sleep -Seconds 2
        }
    }
} finally {
    [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($taskKeyPointer)
    Remove-Item Env:NVIDIA_API_KEY -ErrorAction SilentlyContinue
    $taskSecureKey.Dispose()
}
Write-Host 'The key was removed from this process environment. This window may be closed.'
Read-Host 'Press Enter to close' | Out-Null
