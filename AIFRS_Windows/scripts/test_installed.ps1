# Installs dist\setup.exe silently, drives the installed app, then uninstalls it.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = Split-Path -Parent $PSScriptRoot
$installed = Join-Path $env:LOCALAPPDATA 'Programs\AIFRS'
$results = Join-Path $root 'dist\test-results'
New-Item -ItemType Directory -Force $results | Out-Null

$setup = Start-Process (Join-Path $root 'dist\setup.exe') -Wait -PassThru -ArgumentList `
    '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/LOG=$results\install.log"
if ($setup.ExitCode -ne 0) { throw "setup.exe exited with $($setup.ExitCode)" }
if (-not (Test-Path (Join-Path $installed 'AIFRS.exe'))) { throw 'AIFRS.exe was not installed' }

$env:AIFRS_APP = Join-Path $installed 'AIFRS.exe'
$env:AIFRS_SCREENSHOTS = $results
$env:AIFRS_FAKES_EXE = Join-Path $root 'backend\target\release\examples\fakes.exe'
try {
    dotnet test (Join-Path $root 'app\AIFRS.UITests\AIFRS.UITests.csproj') -c Release `
        --logger "trx;LogFileName=ui.trx" --logger "console;verbosity=normal" --results-directory $results
    python (Join-Path $root 'scripts\gate.py') check-trx (Join-Path $results 'ui.trx')
}
finally {
    # What went wrong in a window that closed at once is only in the event log.
    Get-WinEvent -FilterHashtable @{ LogName = 'Application'; StartTime = (Get-Date).AddMinutes(-15) } -ErrorAction SilentlyContinue |
        Where-Object { $_.ProviderName -match '\.NET Runtime|Application Error' } |
        Format-List TimeCreated, ProviderName, Message | Out-File (Join-Path $results 'events.txt')
    Get-Content (Join-Path $results 'events.txt') | Select-Object -First 80
}

$uninstall = Start-Process (Join-Path $installed 'unins000.exe') -Wait -PassThru -ArgumentList `
    '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
if ($uninstall.ExitCode -ne 0) { throw "uninstall exited with $($uninstall.ExitCode)" }
# The uninstaller hands over to a copy of itself, which finishes a moment later.
foreach ($i in 1..60) { if (-not (Test-Path (Join-Path $installed 'AIFRS.exe'))) { break }; Start-Sleep 1 }
if (Test-Path (Join-Path $installed 'AIFRS.exe')) { throw 'AIFRS.exe is still there after uninstalling' }
