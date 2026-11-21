# Contact sheet of a ui-shot burst: crops (X, Y, W, H) of name_0.png …
# name_(N-1).png placed side by side (wrapping after -Cols), saved as -Out.
param([string]$Prefix, [int]$Count, [int]$X = 0, [int]$Y = 0, [int]$W = 1300, [int]$H = 820,
      [int]$Cols = 3, [string]$Out)
Add-Type -AssemblyName System.Drawing
$rows = [math]::Ceiling($Count / $Cols)
$sheet = New-Object System.Drawing.Bitmap ($W * $Cols + 4 * ($Cols - 1)), ($H * $rows + 4 * ($rows - 1))
$g = [System.Drawing.Graphics]::FromImage($sheet)
$g.Clear([System.Drawing.Color]::Magenta)
for ($i = 0; $i -lt $Count; $i++) {
  $img = [System.Drawing.Bitmap]::FromFile("$($Prefix)_$i.png")
  $dx = ($i % $Cols) * ($W + 4); $dy = [math]::Floor($i / $Cols) * ($H + 4)
  $g.DrawImage($img, (New-Object System.Drawing.Rectangle $dx, $dy, $W, $H),
    (New-Object System.Drawing.Rectangle $X, $Y, $W, $H), [System.Drawing.GraphicsUnit]::Pixel)
  $img.Dispose()
}
$sheet.Save($Out)
