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

# The runner's screen starts at 1024 by 768; the layout tests need a usual laptop's.
Set-DisplayResolution -Width 1920 -Height 1080 -Force

$env:AIFRS_APP = Join-Path $installed 'AIFRS.exe'
$env:AIFRS_SETUP = Join-Path $root 'dist\setup.exe'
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
    # Pictures of the screens, readable from the job's log.
    foreach ($shot in Get-ChildItem (Join-Path $results 'shots') -Filter *.jpg -ErrorAction SilentlyContinue) {
        $text = [Convert]::ToBase64String([IO.File]::ReadAllBytes($shot.FullName))
        for ($i = 0; $i -lt $text.Length; $i += 4000) {
            Write-Host "SHOT|$($shot.BaseName)|$($text.Substring($i, [Math]::Min(4000, $text.Length - $i)))"
        }
    }
}

# Installing over the top keeps the app working.
function Start-Setup($exe) {
    $p = Start-Process $exe -PassThru -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
    if (-not $p.WaitForExit(180000)) { $p.Kill(); throw "$exe did not finish" }
    return $p.ExitCode
}
$code = Start-Setup (Join-Path $root 'dist\setup.exe')
if ($code -ne 0) { throw "installing over the top exited with $code" }

# While AIFRS is open, neither setup nor uninstall may touch it.
$env:AIFRS_DATA_DIR = Join-Path $env:TEMP 'aifrs-upgrade-data'
$env:AIFRS_SOURCES = 'http://127.0.0.1:9'
$app = Start-Process (Join-Path $installed 'AIFRS.exe') -PassThru
$open = $null
foreach ($i in 1..60) {
    if ([System.Threading.Mutex]::TryOpenExisting('AIFRS-running', [ref]$open)) { break }
    Start-Sleep 1
}
if (-not $open) { throw 'AIFRS did not say it was running' }
$open.Dispose()
if ((Start-Setup (Join-Path $root 'dist\setup.exe')) -eq 0) { throw 'setup ran while AIFRS was open' }
Start-Setup (Join-Path $installed 'unins000.exe') | Out-Null
Start-Sleep 10
if ($app.HasExited) { throw 'AIFRS was closed' }
if (-not (Test-Path (Join-Path $installed 'AIFRS.exe'))) { throw 'AIFRS was uninstalled while open' }
$app.CloseMainWindow() | Out-Null
if (-not $app.WaitForExit(30000)) { throw 'AIFRS did not close' }

$uninstall = Start-Process (Join-Path $installed 'unins000.exe') -Wait -PassThru -ArgumentList `
    '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
if ($uninstall.ExitCode -ne 0) { throw "uninstall exited with $($uninstall.ExitCode)" }
# The uninstaller hands over to a copy of itself, which finishes a moment later.
foreach ($i in 1..60) { if (-not (Test-Path (Join-Path $installed 'AIFRS.exe'))) { break }; Start-Sleep 1 }
if (Test-Path (Join-Path $installed 'AIFRS.exe')) { throw 'AIFRS.exe is still there after uninstalling' }
