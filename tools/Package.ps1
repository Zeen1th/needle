# Build an x64 standalone archive from an explicit set of files.
# Requires PowerShell 7, the MSVC Rust toolchain and rust-docs.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$previousFlags = $env:CARGO_ENCODED_RUSTFLAGS
Push-Location -LiteralPath $root
try {
    if (-not ((rustc -vV) -contains 'host: x86_64-pc-windows-msvc')) {
        throw 'Use the x86_64-pc-windows-msvc Rust toolchain.'
    }
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    # Use the unit separator so paths containing spaces remain one compiler argument.
    $env:CARGO_ENCODED_RUSTFLAGS = @(
        "--remap-path-prefix=$env:USERPROFILE=/user",
        "--remap-path-prefix=$cargoHome=/cargo",
        "--remap-path-prefix=$root=/needle"
    ) -join [char]31
    cargo build --release --locked --target-dir target/package
    if ($LASTEXITCODE) { throw 'Build failed' }
    $metadata = cargo metadata --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Could not inspect dependencies' }
    $tree = cargo tree --locked --edges normal --prefix none --format '{p}' --no-dedupe
    if ($LASTEXITCODE) { throw 'Could not read the release dependency tree' }
    $version = ($metadata.packages | Where-Object name -eq 'needle').version
    $name = "Needle-v$version-windows-x64"
    $stage = Join-Path $root "target/package/$name-$([Guid]::NewGuid().ToString('N'))"
    [void][IO.Directory]::CreateDirectory($stage)
    [void][IO.Directory]::CreateDirectory("$root/dist")
    Copy-Item -LiteralPath 'target/package/release/needle-desktop.exe' -Destination "$stage/Needle Search.exe"
    Copy-Item -LiteralPath 'target/package/release/needle.exe','docs/START-HERE.txt' -Destination $stage
    $notices = @('Third-party notices for Needle', 'The licenses below apply to the named dependencies.', '')
    foreach ($dep in ($tree | Sort-Object -Unique)) {
        if ($dep -notmatch '^([^ ]+) v([^ ]+)') { throw "Unrecognized dependency $dep" }
        $crate = $Matches[1]
        $ver = $Matches[2]
        if ($crate -eq 'needle') { continue }
        $package = $metadata.packages | Where-Object { $_.name -eq $crate -and $_.version -eq $ver }
        $base = Split-Path -Parent $package.manifest_path
        $files = Get-ChildItem -LiteralPath $base -File | Where-Object { $_.Name -in 'LICENSE-MIT','LICENSE-UNICODE' }
        if (!$files -or $package.license -notmatch 'MIT') { throw "Review the license for $crate" }
        $notices += "==== $crate $ver ===="
        foreach ($file in $files) { $notices += Get-Content -LiteralPath $file.FullName -Raw }
    }
    $notices += Get-Content -LiteralPath 'assets/sites/NOTICE.txt' -Raw
    $notices | Set-Content -LiteralPath "$stage/THIRD-PARTY.txt" -Encoding utf8NoBOM
    Copy-Item -LiteralPath "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" -Destination "$stage/RUST-LIBRARY.html"
    foreach ($entry in Get-ChildItem -LiteralPath $stage -File) {
        $data = [IO.File]::ReadAllBytes($entry.FullName)
        foreach ($encoding in [Text.Encoding]::UTF8, [Text.Encoding]::Unicode) {
            $text = $encoding.GetString($data)
            foreach ($path in $env:USERPROFILE, $root, $cargoHome) {
                if ($text.Contains($path,[StringComparison]::OrdinalIgnoreCase)) {
                    throw "Local build path in $($entry.Name)"
                }
            }
        }
    }
    $zip = Join-Path $root "dist/$name.zip"
    [IO.Compression.ZipFile]::CreateFromDirectory($stage, "$stage.zip")
    Copy-Item -LiteralPath "$stage.zip" -Destination $zip -Force
    $hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $name.zip" | Set-Content -LiteralPath "$zip.sha256" -Encoding ascii
    Write-Output "$zip  $hash"
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags
    Pop-Location
}
