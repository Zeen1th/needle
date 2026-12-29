# Run under PowerShell 7 with a runtime at least as recent as the launcher.
param([string]$PowerToys = "$env:LOCALAPPDATA\PowerToys")
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dest = Join-Path $root 'dist\Needle'
$hostApi = [Reflection.Assembly]::LoadFrom("$PowerToys\Wox.Plugin.dll")
[void][Reflection.Assembly]::LoadFrom("$dest\Needle.PowerToys.dll")
$adapter = [Needle.PowerToys.Main]::new()
try {
    $q = [Wox.Plugin.Query]::new('ns cargo.toml','ns')
    $hits = $adapter.Query($q)
    if (!$hits.Count -or !($hits[0].Title -like '*cargo.toml*')) { throw 'Expected an index containing Cargo.toml.' }
    $menus = $adapter.LoadContextMenus($hits[0])
    $known = $adapter.Query([Wox.Plugin.Query]::new('ns powertoys.powerlauncher.exe','ns'))
    $missing = $adapter.Query([Wox.Plugin.Query]::new('ns needle-no-such-name-87159842','ns'))
    if (!$known.Count -or $known[0].Title -ne 'PowerToys.PowerLauncher.exe' -or $missing.Count -ne 0 -or $menus.Count -ne 2) {
        throw 'Check that the PowerToys installation is indexed and the expected results are available.'
    }
    "Wox.Plugin $($hostApi.GetName().Version) returned $($hits.Count) common results, $($known.Count) launcher results, $($missing.Count) missing results and $($menus.Count) context actions."
} finally { $adapter.Dispose() }
