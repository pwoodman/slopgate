$ErrorActionPreference = 'Stop'
Write-Host 'Paste the NVIDIA API key into this masked prompt, then press Enter.'
$taskSecureKey = Read-Host 'NVIDIA API key' -AsSecureString
$taskPointer = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($taskSecureKey)
try {
    $taskKeyValue = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($taskPointer).Trim()
    if ($taskKeyValue.Length -lt 12 -or $taskKeyValue.Length -gt 512 -or $taskKeyValue -cnotmatch '^[\x21-\x7E]+$') {
        throw 'The value is empty or contains invalid characters. Copy the complete key and try again.'
    }
    [Environment]::SetEnvironmentVariable('NVIDIA_API_KEY', $taskKeyValue, 'User')
    Write-Host 'NVIDIA_API_KEY was saved in your Windows user environment. Its value was not printed.'
} catch {
    Write-Host ('The key was not saved: ' + $_.Exception.Message)
} finally {
    [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($taskPointer)
    $taskKeyValue = $null
    $taskSecureKey.Dispose()
}
Read-Host 'Press Enter to close this window' | Out-Null
