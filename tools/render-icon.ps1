# Draws the Ariadne icon at any size and returns it as PNG bytes. Used by make-icon.ps1 and build-msix.ps1.
Add-Type -AssemblyName System.Drawing
function Render($s) {
  $bmp = New-Object System.Drawing.Bitmap $s, $s
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.SmoothingMode = 'AntiAlias'; $g.Clear([System.Drawing.Color]::Transparent)
  $u = $s / 256.0
  $bg = New-Object System.Drawing.Drawing2D.LinearGradientBrush ([System.Drawing.PointF]::new(0,0)), ([System.Drawing.PointF]::new($s,$s)), ([System.Drawing.Color]::FromArgb(255,34,30,52)), ([System.Drawing.Color]::FromArgb(255,12,12,22))
  $g.FillEllipse($bg, 6*$u, 6*$u, 244*$u, 244*$u)
  $rim = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(255,196,160,86)), (7*$u)
  $g.DrawEllipse($rim, 10*$u, 10*$u, 236*$u, 236*$u)
  $pts = @(@(70,186),@(104,120),@(150,150),@(178,84),@(128,52))
  $thread = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(255,236,200,110)), (9*$u)
  $thread.LineJoin = 'Round'; $thread.StartCap='Round'; $thread.EndCap='Round'
  $p = $pts | ForEach-Object { [System.Drawing.PointF]::new($_[0]*$u, $_[1]*$u) }
  $g.DrawLines($thread, [System.Drawing.PointF[]]$p)
  $fill = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255,22,20,34))
  $edge = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(255,236,200,110)), (6*$u)
  foreach ($q in $pts) { $r = 15*$u; $g.FillEllipse($fill, $q[0]*$u-$r, $q[1]*$u-$r, 2*$r, 2*$r); $g.DrawEllipse($edge, $q[0]*$u-$r, $q[1]*$u-$r, 2*$r, 2*$r) }
  $g.Dispose()
  $ms = New-Object System.IO.MemoryStream; $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
  ,$ms.ToArray()
}
