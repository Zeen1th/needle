param([string]$PowerToys = "$env:LOCALAPPDATA\PowerToys")
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not (Test-Path -LiteralPath "$PowerToys\Wox.Plugin.dll")) {
    throw "Use -PowerToys to supply the directory containing Wox.Plugin.dll."
}
Push-Location -LiteralPath $root
try {
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'Rust build failed' }
    $dest = Join-Path $root 'dist\Needle'
    [void][IO.Directory]::CreateDirectory($dest)
    $sdk = dotnet --list-sdks | Select-Object -Last 1
    if ($sdk -notmatch '^(\S+) \[(.*)\]$') { throw 'Install the .NET SDK to compile the PowerToys adapter.' }
    $csc = Join-Path $Matches[2] "$($Matches[1])\Roslyn\bincore\csc.dll"
    # Compile against the exact API and framework assemblies bundled with the installed launcher.
    $references = @('System.Private.CoreLib', 'System.Runtime', 'System.Console', 'System.Threading', 'System.Collections',
        'System.Text.Json', 'System.Diagnostics.Process', 'System.ComponentModel.Primitives',
        'System.ComponentModel.TypeConverter', 'System.IO.FileSystem', 'System.Memory', 'PresentationCore',
        'WindowsBase', 'PresentationFramework', 'Wox.Plugin') | ForEach-Object { "-r:$PowerToys\$_.dll" }
    dotnet $csc -nologo -nostdlib -target:library -optimize+ -deterministic "-out:$dest\Needle.PowerToys.dll" @references .\plugin\Main.cs
    if ($LASTEXITCODE -ne 0) { throw 'Plugin build failed' }
    Copy-Item -LiteralPath .\plugin\plugin.json, .\target\release\needle.exe -Destination $dest -Force
    Add-Type -AssemblyName System.Drawing
    $bmp = [Drawing.Bitmap]::new(64,64)
    $g = [Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $brush = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml('#116360'))
    $pen = [Drawing.Pen]::new([Drawing.Color]::White, 4.5)
    try {
        $g.FillEllipse($brush,1,1,62,62)
        $g.DrawEllipse($pen,14,13,27,27)
        $pen.EndCap = 'Round'
        $g.DrawLine($pen,37,36,49,48)
        $g.FillPolygon([Drawing.Brushes]::Aquamarine, [Drawing.Point[]]@(
            [Drawing.Point]::new(22,33), [Drawing.Point]::new(25,24),
            [Drawing.Point]::new(34,20), [Drawing.Point]::new(30,30)))
        $bmp.Save("$dest\needle.png",[Drawing.Imaging.ImageFormat]::Png)
    } finally { $g.Dispose(); $brush.Dispose(); $pen.Dispose(); $bmp.Dispose() }
    Write-Output "Built $dest"
} finally { Pop-Location }
