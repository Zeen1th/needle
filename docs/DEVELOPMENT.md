# Development

## Build

Use Windows x64, stable Rust with the MSVC toolchain, Visual Studio C++ build tools, a Windows SDK and PowerShell 7. The desktop and CLI use Rust 2024 and Win32. The optional PowerToys bridge has separate requirements.

```powershell
git clone https://github.com/Zeen1th/needle.git
Set-Location needle
.\tools\Build.ps1
& '.\dist\Needle Search.exe'
```

The build uses `build.rs` and the Windows SDK resource compiler for the setup dialog, version metadata and application icon. The committed multi-resolution icon can be regenerated with `tools/Make-Icon.ps1`.

The build script places `needle.exe` and `Needle Search.exe` in `dist`. Choose **F10 → Quit Needle** before overwriting it. The release profile strips debug information. The project uses a committed Cargo lockfile.

## Tests

```powershell
cargo fmt --check
cargo test --release --locked
cargo clippy --all-targets --locked -- -D warnings
```

The default suite covers the index, live changes, filtering, ranking, favorites, persistence, mouse selection, completion and rendering. The two hidden desktop tests are separate because they need the session's single launcher instance and a free shortcut. Quit Needle first.

```powershell
.\tools\Test-Desktop.ps1 -MeasureIdle
```

The first test samples a real configured index with [fixed queries](../tools/queries.txt), checks the registered shortcut and verifies that a duplicate instance exits. The optional idle sample waits 52 seconds before exercising the new tools and filters. Use a current index with size and date data for this test. Run a refresh first when upgrading. The other test builds a temporary index with two tiny generated test apps, opens one, then checks ranking, starring and restart behavior. It uses a temporary data folder. To run only that test without indexing your files, use the following command.

```powershell
cargo test --release --locked --test personal_desktop opens_a_test_stub -- --ignored --nocapture
```

## How a query reaches a result

1. [The scanner](../src/crawl.rs) walks each configured root using the signed-in user's permissions. It writes name and parent records and skips traversal into directory reparse points.
2. [The index builder](../src/index.rs) sorts bounded batches of lowercase names, then merges them. A sorted, NUL-delimited name stream holds each distinct name once. Separate tables associate names with occurrences, original spelling and parents. Offsets are little-endian 32-bit values. Each generation supports less than 4 GiB of raw row records.
3. [The query engine](../src/search.rs) parses quoted phrases, words, paths and [extension groups](../src/filters.rs). Binary lookup identifies executable stems, exact names and prefixes. Substring scanning covers the rest. It reconstructs paths for candidates and prefers installed executables to common cache copies.
4. [The watcher](../src/live.rs) reads Windows directory change notifications. It bounds recent changes to 16,384 entries and 5 MiB of path bytes. Overflows set a refresh recommendation. Scans, moves and disconnected drives can leave gaps until a rebuild.
5. [The desktop](../src/bin/needle-desktop.rs) searches on a worker thread, drops obsolete queued searches and loads nearby icons separately. [Shortcuts](../src/shortcuts.rs) add Desktop and Start menu entries. [History](../src/history.rs) adds matching personal choices even outside the first page. [The Windows interface](../src/bin/desktop/native.rs) owns the hotkey, menus and launch actions. [Settings](../src/bin/desktop/settings.rs) edits a draft in a native dialog. Its [drawing surface and child controls](../src/bin/desktop/sheet.rs) exist only while the dialog is open. [The renderer](../src/bin/desktop/paint.rs) draws the result list.

### Files on disk

The data directory defaults to `%LOCALAPPDATA%\NeedleSearch`. See [the CLI guide](CLI.md#isolated-data-folder) for an override.

| File | Purpose |
| --- | --- |
| `attrs` | Size and modification time in hit order. Each 12-byte record stores a u64 byte count or directory sentinel and a u32 Unix timestamp in seconds. Only filtered queries touch these pages. |
| `last-update-check` | Timestamp marker for the opt-in GitHub check |
| `CURRENT` | Name of the published `gen-<number>` directory |
| `building.lock` | File lock that serializes index builders |
| `names`, `groups`, `hits` | Searchable name bytes, occurrence ranges and row references |
| `rows`, `dirs` | Original records and directory offsets |
| `scan.json`, `info.json` | Scan report, index format version and root metadata |
| `updates.json` | Best-effort live changes and missed-event flag |
| `settings.json` | Desktop shortcut, search keys, websites, aliases, commands, theme, history and maintenance preferences |
| `history.json` | Favorites and successful opens, outside the generation |
| `site-icons/site-<host>.ico` | Cached custom website icons, outside the generation |

A rebuild validates a new generation before replacing `CURRENT`. Existing readers can keep their previous mapping while files are retired. The launcher detects a replacement on its next query. The desktop replaces its cancellable directory watchers when the roots or exclusions change. Refreshes require free disk space for both generations and intermediate sorted runs.

## Automatic maintenance

The desktop checks every 30 seconds while running. It waits at least 90 seconds after launch, at least 60 seconds without Windows input and a hidden launcher. After a restart it schedules one catch-up pass once the index reaches five minutes old for smaller indexes, or 24 hours old at 250,000 entries and above. The age threshold avoids scanning millions of entries at each sign-in. The first setup scan counts as the current session's catch-up.

If the watcher reports missed events, the age threshold can be bypassed. After a successful refresh there is a six-hour cooldown for missed-event rescans. A failed automatic attempt waits an hour before retrying. Manual refresh is available at any time unless a build is already running. A separate below-normal-priority process handles the scan and exits when done. Settings can disable automatic maintenance independently of live notifications.

## Desktop tools

[Search modes](../src/bin/desktop/modes.rs) match a leading gesture and separate the mode label from the native edit field. The launcher reconstructs the standard query for the search worker, history and completion. Website shortcuts expand into HTTPS search templates and open through the Windows shell on activation. The renderer and tools menu read the same definitions. Existing preferences inherit default shortcuts and websites through Serde. The `@` picker uses the explicitly assigned website or falls back to the `web:` entry if `@` is free. An explicit file or history shortcut takes priority. The launcher draws local website icons and opens a URL only when a result is activated. No index schema change is required for v0.4.2.

[Website icons](../src/bin/desktop/site_icons.rs) use the Windows resources in [assets/sites](../assets/sites/NOTICE.txt) for the five built-ins. The UI thread shares a cache of up to 16 entries between the launcher and Settings. Eviction releases the associated icon handle. A successful browser launch can start a short-lived worker for a missing custom icon. WinHTTP is delay-loaded. The worker requests `/favicon.ico` over HTTPS and permits one redirect on the same host. It accepts ICO or square PNG data, checks the 128 KiB limit and tests the temporary file with the Windows icon loader before renaming it. Failed lookups use a globe.

The ordinary test suite works offline. To explicitly test the docs.rs favicon download, redirect and temporary cache, run `cargo test --release --locked --bin needle-desktop site_icons::tests::live_custom_icon -- --ignored`.

[Tool dispatch](../src/bin/desktop/tools.rs) routes the calculator, web providers, clipboard and named commands outside file history. [Clipboard history](../src/bin/desktop/clipboard.rs) attaches a Windows listener only when enabled. [Preview](../src/bin/desktop/preview.rs) uses GDI+ on demand. The [update helper](../tools/Update.ps1) is embedded in the desktop executable. The confirmation prompt precedes the download. The helper extracts only named binaries, checks the desktop version and keeps rollback copies during replacement.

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
