# Builds dist/Ariadne-<version>-x64.msix, the package to upload to the Microsoft Store.
# It is unsigned on purpose: the Store signs it. Steps for a release: docs/microsoft-store.md
param(
  [string]$Version,   # x.y.z; default: Cargo.toml
  [switch]$SkipBuild  # use the existing target/release/poe2-planner.exe
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
if (-not $Version) {
  $Version = (Select-String -Path 'Cargo.toml' -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
}
if ($Version -notmatch '^(\d+)\.(\d+)\.(\d+)$') { throw "version '$Version' is not x.y.z" }
# Store rules: the first number may not be 0 and the fourth must be 0. So 0.y.z ships as 1.y.z.0
# and x.y.z from 1.0.0 on as (x+1).y.z.0, which always counts up.
$pkgVersion = "$([int]$Matches[1] + 1).$($Matches[2]).$($Matches[3]).0"

$sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" -ErrorAction SilentlyContinue |
  Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $sdk) { throw 'Windows SDK not found (makeappx.exe). Install: winget install --id Microsoft.WindowsSDK.10.0.22621 -e' }
$makepri = Join-Path $sdk.DirectoryName 'makepri.exe'

if (-not $SkipBuild) {
  cargo build -p app --release
  if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
}
& "$PSScriptRoot\check-exe.ps1" target\release\poe2-planner.exe

$stage = "$root\target\msix"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory "$stage\Assets" -Force | Out-Null
New-Item -ItemType Directory "$root\dist" -Force | Out-Null
Copy-Item target\release\poe2-planner.exe "$stage\Ariadne.exe"
Copy-Item LICENSE-MIT, LICENSE-APACHE $stage

$id = Get-Content installer\msix\identity.json -Raw -Encoding UTF8 | ConvertFrom-Json
$xml = Get-Content installer\msix\AppxManifest.xml -Raw -Encoding UTF8
$fields = @{ Name = $id.name; Publisher = $id.publisher; PublisherDisplayName = $id.publisherDisplayName; Version = $pkgVersion }
foreach ($k in $fields.Keys) { $xml = $xml.Replace("{$k}", [Security.SecurityElement]::Escape($fields[$k])) }
[IO.File]::WriteAllText("$stage\AppxManifest.xml", $xml)

# Tile and taskbar images: the app icon, centred.
. "$PSScriptRoot\render-icon.ps1"
function Save-Asset($name, [int]$w, [int]$h, [int]$icon) {
  $bmp = New-Object System.Drawing.Bitmap $w, $h
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $img = [System.Drawing.Image]::FromStream([IO.MemoryStream]::new([byte[]](Render $icon)))
  $g.DrawImage($img, [int](($w - $icon) / 2), [int](($h - $icon) / 2), $icon, $icon)
  $g.Dispose(); $img.Dispose()
  $bmp.Save("$stage\Assets\$name.png", [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
}
foreach ($s in 100, 200) {
  $k = $s / 100
  Save-Asset "StoreLogo.scale-$s" (50 * $k) (50 * $k) (50 * $k)
  Save-Asset "Square44x44Logo.scale-$s" (44 * $k) (44 * $k) (44 * $k)
  Save-Asset "Square150x150Logo.scale-$s" (150 * $k) (150 * $k) (100 * $k)
  Save-Asset "Wide310x150Logo.scale-$s" (310 * $k) (150 * $k) (100 * $k)
}
foreach ($t in 16, 24, 32, 48, 256) {
  Save-Asset "Square44x44Logo.targetsize-$t" $t $t $t
  Save-Asset "Square44x44Logo.targetsize-${t}_altform-unplated" $t $t $t
}
# Listing icon for Partner Center (300 x 300), not part of the package.
[IO.File]::WriteAllBytes("$root\dist\store-icon-300.png", [byte[]](Render 300))

$cfg = "$root\target\priconfig.xml"
& $makepri createconfig /cf $cfg /dq en-US /o | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'makepri createconfig failed' }
& $makepri new /pr $stage /cf $cfg /mn "$stage\AppxManifest.xml" /of "$stage\resources.pri" /o | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'makepri new failed' }

$out = "$root\dist\Ariadne-$Version-x64.msix"
& $sdk.FullName pack /d $stage /p $out /o | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'makeappx failed (run it without Out-Null to see why)' }
"{0} ({1:N1} MB, package version {2})" -f $out, ((Get-Item $out).Length / 1MB), $pkgVersion
if ($id.publisher -like '*Placeholder*') { Write-Warning 'installer/msix/identity.json still has placeholders: fine for a local check, not for the Store.' }
