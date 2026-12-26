# Builds the release exe, then compiles dist/Ariadne-Setup-<version>.exe with Inno Setup 6.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
$version = (Select-String -Path 'Cargo.toml' -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if (-not $version) { throw 'could not read version from Cargo.toml' }

$iscc = (Get-Command iscc -ErrorAction SilentlyContinue).Source
if (-not $iscc) {
  $iscc = @("$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe") |
    Where-Object { Test-Path $_ } | Select-Object -First 1
}
if (-not $iscc) { throw 'Inno Setup not found. Install: winget install --id JRSoftware.InnoSetup -e --silent' }

cargo build -p app --release
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
& "$PSScriptRoot\check-exe.ps1" target\release\poe2-planner.exe

& $iscc "/DAppVersion=$version" "/DExeSource=$root\target\release\poe2-planner.exe" "$root\installer\ariadne.iss"
if ($LASTEXITCODE -ne 0) { throw 'iscc failed' }
$out = Get-Item "$root\dist\Ariadne-Setup-$version.exe"
"{0} ({1:N1} MB)" -f $out.FullName, ($out.Length / 1MB)
