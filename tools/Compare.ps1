param([int]$Rounds = 7)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'dist\needle.exe'
if (-not (Test-Path -LiteralPath $exe)) { $exe = Join-Path $root 'target\release\needle.exe' }
$everything = Get-Process -Name Everything | Where-Object { $_.SessionId -eq (Get-Process -Id $PID).SessionId } |
    Sort-Object PrivateMemorySize64 -Descending | Select-Object -First 1
if (-not $everything) { throw 'Start the Everything desktop application first.' }
foreach ($mode in 'live', 'count') {
    $out = Join-Path $root "bench-results\$mode.json"
    python "$PSScriptRoot\compare.py" --exe "$exe" --pid $everything.Id "--$mode" --rounds $Rounds --out "$out"
    if ($LASTEXITCODE -ne 0) { throw "Benchmark failed in $mode mode" }
}
