# Only adds a separate Needle directory. Never edit launcher settings or restart PowerToys.
[CmdletBinding(SupportsShouldProcess)]
param()
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$src = Join-Path $root 'dist\Needle'
$dest = Join-Path $env:LOCALAPPDATA 'Microsoft\PowerToys\PowerToys Run\Plugins\Needle'
$files = 'plugin.json', 'Needle.PowerToys.dll', 'needle.exe', 'needle.png'
foreach ($name in $files) {
    if (-not (Test-Path -LiteralPath (Join-Path $src $name) -PathType Leaf)) { throw 'Build the plugin with tools\Build-Plugin.ps1 first.' }
}
if (Test-Path -LiteralPath $dest) { throw "A plugin folder already exists at $dest. No files were changed." }
if ($PSCmdlet.ShouldProcess($dest, 'Add the separate Needle plugin')) {
    [void][IO.Directory]::CreateDirectory($dest)
    foreach ($name in $files) { [IO.File]::Copy((Join-Path $src $name), (Join-Path $dest $name), $false) }
    Write-Output 'Needle will be available after your next PowerToys restart. Try ns readme.'
}
