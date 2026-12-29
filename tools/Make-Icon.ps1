# Build the multi-resolution application icon from vector shapes.
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Drawing
$assets=Join-Path (Split-Path -Parent $PSScriptRoot) 'assets'
[void][IO.Directory]::CreateDirectory($assets)
function New-NeedleImage([int]$size) {
    $bmp=[Drawing.Bitmap]::new($size,$size)
    $g=[Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode='AntiAlias'
    $g.ScaleTransform($size/256.0,$size/256.0)
    $shape=[Drawing.Drawing2D.GraphicsPath]::new()
    foreach($a in @(@(8,8,180),@(128,8,270),@(128,128,0),@(8,128,90))) {
        $shape.AddArc($a[0],$a[1],120,120,$a[2],90)
    }
    $shape.CloseFigure()
    $tile=[Drawing.Drawing2D.LinearGradientBrush]::new([Drawing.Point]::new(26,10),[Drawing.Point]::new(210,245),[Drawing.Color]::FromArgb(34,69,107),[Drawing.Color]::FromArgb(15,22,42))
    $g.FillPath($tile,$shape)
    $ring=[Drawing.Drawing2D.LinearGradientBrush]::new([Drawing.Point]::new(44,35),[Drawing.Point]::new(186,171),[Drawing.Color]::FromArgb(108,240,224),[Drawing.Color]::FromArgb(64,159,254))
    $pen=[Drawing.Pen]::new($ring,22)
    $pen.StartCap='Round'
    $pen.EndCap='Round'
    $g.DrawArc($pen,49,49,126,126,77,296)
    $pen.Color=[Drawing.Color]::FromArgb(72,177,249)
    $g.DrawLine($pen,159,159,206,206)
    $g.FillPolygon([Drawing.Brushes]::White,[Drawing.Point[]]@([Drawing.Point]::new(71,193),[Drawing.Point]::new(97,104),[Drawing.Point]::new(143,78),[Drawing.Point]::new(132,126)))
    $g.FillPolygon($ring,[Drawing.Point[]]@([Drawing.Point]::new(71,193),[Drawing.Point]::new(143,78),[Drawing.Point]::new(132,126)))
    $buf=[IO.MemoryStream]::new()
    $bmp.Save($buf,[Drawing.Imaging.ImageFormat]::Png)
    if($size -eq 256){[IO.File]::WriteAllBytes("$assets/needle.png",$buf.ToArray())}
    $result=$buf.ToArray()
    foreach($obj in @($g,$pen,$tile,$ring,$shape,$bmp,$buf)){$obj.Dispose()}
    return ,$result
}
$sizes=16,20,24,32,40,48,64,128,256
$images=@{}
$offset=6+16*$sizes.Count
$out=[IO.BinaryWriter]::new([IO.File]::Create("$assets/needle.ico"))
try {
    $out.Write([uint16]0);$out.Write([uint16]1);$out.Write([uint16]$sizes.Count)
    foreach($size in $sizes){
        $bytes=New-NeedleImage $size
        $images[$size]=$bytes
        $out.Write([byte]($size%256));$out.Write([byte]($size%256));$out.Write([uint16]0)
        $out.Write([uint16]1);$out.Write([uint16]32)
        $out.Write([int]$bytes.Length);$out.Write([int]$offset)
        $offset+=$bytes.Length
    }
    foreach($size in $sizes){$out.Write([byte[]]$images[$size])}
} finally {$out.Dispose()}
