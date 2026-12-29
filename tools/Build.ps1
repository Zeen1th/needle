$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $root
try {
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'Rust build failed' }
    [void][IO.Directory]::CreateDirectory("$root\dist")
    Copy-Item -LiteralPath .\target\release\needle.exe -Destination .\dist\needle.exe -Force
    Copy-Item -LiteralPath .\target\release\needle-desktop.exe -Destination '.\dist\Needle Search.exe' -Force
    Write-Output "Built $root\dist\Needle Search.exe and needle.exe"
} finally { Pop-Location }
