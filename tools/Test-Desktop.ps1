# The hidden Windows tests send messages only to their own child process.
param([switch]$MeasureIdle)
$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
$previous = $env:NEEDLE_MEASURE_IDLE
try {
    if (Get-Process -Name 'Needle Search','needle-desktop' -ErrorAction SilentlyContinue) {
        throw 'Quit Needle before testing the launcher and global shortcuts.'
    }
    if ($MeasureIdle) { $env:NEEDLE_MEASURE_IDLE = '1' }
    cargo test --release --locked --test personal_desktop -- --ignored --nocapture --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw 'Desktop tests failed' }
} finally {
    $env:NEEDLE_MEASURE_IDLE = $previous
    Pop-Location
}
