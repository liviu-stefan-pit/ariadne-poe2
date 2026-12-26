# Fails if the exe needs the Visual C++ runtime, which a clean Windows PC does not have.
# .cargo/config.toml links it in; a RUSTFLAGS environment variable would silently undo that.
param([Parameter(Mandatory)][string]$Exe)
$text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes((Resolve-Path $Exe)))
if ($text -match '(?i)(vcruntime|msvcp)\d+[_\d]*\.dll') { throw "$Exe needs $($Matches[0]): build without RUSTFLAGS so .cargo/config.toml applies" }
"$Exe needs no extra runtime"
