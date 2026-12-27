# Builds dist\setup.exe. Needs Rust (MSVC), the .NET 10 SDK, Python 3 and Inno Setup 6.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = Split-Path -Parent $PSScriptRoot
$app = Join-Path $root 'dist\app'

if (Test-Path (Join-Path $root 'dist')) { Remove-Item -Recurse -Force (Join-Path $root 'dist') }

Push-Location (Join-Path $root 'backend')
cargo build --release --locked
cargo build --release --locked --example fakes --example statements
Pop-Location

dotnet publish (Join-Path $root 'app\AIFRS\AIFRS.csproj') -c Release -o $app

Copy-Item (Join-Path $root 'backend\target\release\aifrs-backend.exe') $app
Copy-Item (Join-Path $root '..\LICENSE'), (Join-Path $root '..\NOTICE') $app
Copy-Item (Join-Path $root 'legal\DISCLAIMER.txt') $app
python (Join-Path $root 'scripts\notices.py') --app $app --out (Join-Path $app 'THIRD-PARTY-NOTICES.txt')

# The C++ runtime, beside the app, so that a clean PC needs no separate redistributable.
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -property installationPath
$crt = Get-ChildItem (Join-Path $vs 'VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT') | Select-Object -Last 1
foreach ($dll in 'vcruntime140.dll', 'vcruntime140_1.dll', 'msvcp140.dll') {
    Copy-Item (Join-Path $crt.FullName $dll) $app -Force
}

$iscc = Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'
if (-not (Test-Path $iscc)) { $iscc = Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe' }
if (-not (Test-Path $iscc)) { throw 'Inno Setup 6 was not found.' }
& $iscc /Qp (Join-Path $root 'installer\aifrs.iss')
