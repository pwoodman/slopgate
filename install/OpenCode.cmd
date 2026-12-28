@echo off
setlocal DisableDelayedExpansion
set "SG_EXE=%~dp0slopgate.exe"
if not exist "%SG_EXE%" set "SG_EXE=%~dp0..\target\release\slopgate.exe"
set "SG_PLUGIN=%~dp0slopgate.mjs"
set "SG_CHECK="
set "SG_REPAIR_PLUGIN=%~dp0repair.mjs"
set "SG_MODE=%SLOPGATE_PROFILE%"
if /i "%~1"=="--general" set "SG_MODE=general"
if /i "%~2"=="--general" set "SG_MODE=general"
if /i "%~1"=="--check" set "SG_CHECK=1"
if /i "%~2"=="--check" set "SG_CHECK=1"
if /i "%~1"=="--repair" set "SG_MODE=repair"
if /i "%~2"=="--repair" set "SG_MODE=repair"
powershell.exe -NoProfile -STA -Command "$ErrorActionPreference='Stop'; $cli=Get-Command -Name opencode.exe,opencode.cmd -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1; if(!$cli){throw 'Install the OpenCode CLI first.'}; $bin=(Resolve-Path -LiteralPath $env:SG_EXE).Path; if($env:OPENCODE_CONFIG_CONTENT){throw 'Inline OpenCode settings already exist. Preserved them. Use the Python launcher to merge.'}; if(!$env:SG_CHECK){Add-Type -AssemblyName System.Windows.Forms; $dialog=New-Object System.Windows.Forms.FolderBrowserDialog; $dialog.Description='Choose a trusted project for OpenCode'; $dialog.ShowNewFolderButton=$false; if($dialog.ShowDialog() -ne 'OK'){exit 0}; Set-Location -LiteralPath $dialog.SelectedPath}; $root=(Get-Location).Path; $mode=$env:SG_MODE; if(!$mode){$response=& $bin --root $root --json workflow; if($LASTEXITCODE){throw 'Check the project policy and directory access'}; $mode=($response|ConvertFrom-Json).profile}; Write-Host 'SlopGate workflow' $mode; $version=& $cli.Source --version; if($LASTEXITCODE -or $version -notmatch '\bv?(\d+)\.\d+\.'){throw 'Cannot determine OpenCode version'}; $v2=[int]$Matches[1] -ge 2; if($mode -ne 'native'){   $server=@{type='local';command=@($bin,'--root',$root,'serve');environment=@{SLOPGATE_PROFILE=$mode}};   if($v2){     $server.codemode=$false; $config=@{plugins=@((Join-Path (Split-Path $env:SG_PLUGIN) 'opencode-v2'));mcp=@{servers=@{slopgate=$server}}}   } else {     if($mode -eq 'repair'){$env:SG_PLUGIN=$env:SG_REPAIR_PLUGIN}; $server.enabled=$true; $config=@{plugin=@(([uri]$env:SG_PLUGIN).AbsoluteUri);mcp=@{slopgate=$server}}   };   $env:OPENCODE_CONFIG_CONTENT=ConvertTo-Json -Depth 7 -Compress -InputObject $config }; if($v2 -and $env:SG_CHECK){if($mode -eq 'native'){Write-Host 'Native workflow. No SlopGate server injected.';exit 0}; $ErrorActionPreference='Continue'; $logs=& $cli.Source debug agents --standalone --print-logs 2>&1 | Out-String; if($LASTEXITCODE -or $logs -notmatch 'mcp connected. server=slopgate tools=([1-9]\d*)\b'){Write-Error 'Could not confirm SlopGate tool discovery in OpenCode.';exit 1}; Write-Host 'SlopGate connected with' $Matches[1] 'tools';exit 0}; $cliArgs=@(); if($env:SG_CHECK){$cliArgs+=@('mcp','list')}; if($v2){$cliArgs+='--standalone'}; & $cli.Source @cliArgs; exit $LASTEXITCODE"
set "SG_RESULT=%ERRORLEVEL%"
if not defined SG_CHECK if not "%SG_RESULT%"=="0" pause
exit /b %SG_RESULT%
