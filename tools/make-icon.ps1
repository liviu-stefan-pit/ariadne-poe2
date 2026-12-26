# Generates installer/ariadne.ico: an original icon (a golden thread linking passive-tree style nodes). Run once; the .ico is committed.
$out = Join-Path $PSScriptRoot '..\installer\ariadne.ico'
. (Join-Path $PSScriptRoot 'render-icon.ps1')
$sizes = 16,24,32,48,64,128,256
$imgs = $sizes | ForEach-Object { ,(Render $_) }
$fs = [System.IO.File]::Create($out); $bw = New-Object System.IO.BinaryWriter $fs
$bw.Write([uint16]0); $bw.Write([uint16]1); $bw.Write([uint16]$sizes.Count)
$off = 6 + 16*$sizes.Count
for ($i=0; $i -lt $sizes.Count; $i++) {
  $s = $sizes[$i]; $d = if ($s -ge 256) { 0 } else { $s }
  $bw.Write([byte]$d); $bw.Write([byte]$d); $bw.Write([byte]0); $bw.Write([byte]0)
  $bw.Write([uint16]1); $bw.Write([uint16]32); $bw.Write([uint32]$imgs[$i].Length); $bw.Write([uint32]$off)
  $off += $imgs[$i].Length
}
foreach ($b in $imgs) { $bw.Write($b) }
$bw.Close()
"wrote $out"
