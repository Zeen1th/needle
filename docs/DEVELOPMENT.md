# Development

## Build

Use Windows x64, stable Rust with the MSVC toolchain, Visual Studio C++ build tools, a Windows SDK and PowerShell 7. The desktop and CLI use Rust 2024 and Win32. The optional PowerToys bridge has separate requirements.

```powershell
git clone https://github.com/Zeen1th/needle.git
Set-Location needle
.\tools\Build.ps1
.\dist\needle.exe index "$HOME"
& '.\dist\Needle Search.exe'
```

The build script places `needle.exe` and `Needle Search.exe` in `dist`. Quit the tray app before overwriting it. The release profile strips debug information. The project uses a committed Cargo lockfile.

## Tests

```powershell
cargo fmt --check
cargo test --release --locked
cargo clippy --all-targets --locked -- -D warnings
```

The default suite covers the index, live changes, filtering, ranking, favorites, persistence, mouse selection, completion and rendering. The two hidden desktop tests are separate because they need the session's single launcher instance and a free shortcut. Quit the tray app first.

```powershell
.\tools\Test-Desktop.ps1 -MeasureIdle
```

The first test samples a real configured index with [fixed queries](../tools/queries.txt), checks the registered shortcut and verifies that a duplicate instance exits. The optional idle sample waits 52 seconds. The other test builds a temporary index with two tiny generated test apps, opens one, then checks ranking, starring and restart behavior. It uses a temporary data folder. To run only that test without indexing your files, use the following command.

```powershell
cargo test --release --locked --test personal_desktop opens_a_test_stub -- --ignored --nocapture
```

## How a query reaches a result

1. [The scanner](../src/crawl.rs) walks each configured root using the signed-in user's permissions. It writes name and parent records and skips traversal into directory reparse points.
2. [The index builder](../src/index.rs) sorts bounded batches of lowercase names, then merges them. A sorted, NUL-delimited name stream holds each distinct name once. Separate tables associate names with occurrences, original spelling and parents. Offsets are little-endian 32-bit values. Each generation supports less than 4 GiB of raw row records.
3. [The query engine](../src/search.rs) parses quoted phrases, words, paths and [extension groups](../src/filters.rs). Binary lookup identifies executable stems, exact names and prefixes. Substring scanning covers the rest. It reconstructs paths for candidates and prefers installed executables to common cache copies.
4. [The watcher](../src/live.rs) reads Windows directory change notifications. It bounds recent changes to 16,384 entries and 5 MiB of path bytes. Overflows set a refresh recommendation. Scans, moves and disconnected drives can leave gaps until a rebuild.
5. [The desktop](../src/bin/needle-desktop.rs) searches on a worker thread, drops obsolete queued searches and loads nearby icons separately. [Shortcuts](../src/shortcuts.rs) add Desktop and Start menu entries. [History](../src/history.rs) adds matching personal choices even outside the first page. [The Windows interface](../src/bin/desktop/native.rs) owns the hotkey, tray, menus and launch actions. [The renderer](../src/bin/desktop/paint.rs) draws the result list.

### Files on disk

The data directory defaults to `%LOCALAPPDATA%\NeedleSearch`. See [the CLI guide](CLI.md#isolated-data-folder) for an override.

| File | Purpose |
| --- | --- |
| `CURRENT` | Name of the published `gen-<number>` directory |
| `building.lock` | File lock that serializes index builders |
| `names`, `groups`, `hits` | Searchable name bytes, occurrence ranges and row references |
| `rows`, `dirs` | Original records and directory offsets |
| `scan.json`, `info.json` | Scan report, index format version and root metadata |
| `updates.json` | Best-effort live changes and missed-event flag |
| `history.json` | Favorites and successful opens, outside the generation |

A rebuild validates a new generation before replacing `CURRENT`. Existing readers can keep their previous mapping while files are retired. The launcher detects a replacement on its next query. Changing roots requires reopening the desktop so that its file watchers use the new configuration. Refreshes require free disk space for both generations and intermediate sorted runs.

## Optional PowerToys Run adapter

The standalone release requires neither PowerToys nor .NET. For PowerToys Run users, the [C# bridge](../plugin/Main.cs) starts a persistent `needle.exe serve --live` process on demand. The adapter uses the `ns` keyword. It shares the CLI's results and offers open, reveal in Explorer and copy full path actions. It has no desktop history or favorite management.

Install the .NET SDK and PowerToys with PowerToys Run available. Build against the directory containing `Wox.Plugin.dll` and its runtime assemblies. The default path is `$env:LOCALAPPDATA\PowerToys`. Supply `-PowerToys 'C:\path\to\PowerToys'` to the build and test scripts for another location.

```powershell
.\tools\Build-Plugin.ps1
.\tools\Test-Plugin.ps1
.\tools\Install-Plugin.ps1 -WhatIf
```

The optional test needs a PowerShell runtime compatible with the installed host and an index covering both `Cargo.toml` and `PowerToys.PowerLauncher.exe`. Review the dry run, then run `.\tools\Install-Plugin.ps1` to install. The installer copies four files to `%LOCALAPPDATA%\Microsoft\PowerToys\PowerToys Run\Plugins\Needle` and refuses to overwrite an existing directory. Enable PowerToys Run and restart PowerToys to use `ns readme`. To remove the adapter, quit PowerToys, remove only the installed Needle plugin directory and restart PowerToys. Use a different shortcut for PowerToys Run if using both launchers.

## Package a release

Run `.\tools\Package.ps1` with PowerShell 7 and the MSVC x64 Rust toolchain including `rust-docs`. It remaps local build paths, compiles with `--locked`, assembles third-party notices and packages the two executables and [first-run guide](START-HERE.txt). Output goes to `dist` with a SHA-256 sidecar. The archive excludes the optional adapter, developer tools, personal data and benchmarks.

Inspect the ZIP contents and use `Get-FileHash -Algorithm SHA256` to check the published digest. Test a fresh extraction with a separate `NEEDLE_HOME` before publishing. See [the benchmark notes](../BENCHMARK.md) for reproducible timing and memory checks.
