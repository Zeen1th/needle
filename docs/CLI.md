# Command line and JSON interface

Run commands in PowerShell from the extracted release directory. From a source checkout, build first and run them from `dist`. The CLI shares the desktop index. Desktop favorites, recent items, learned order and the additional shortcut scan apply only to the desktop launcher.

## Commands

| Command | Behavior |
| --- | --- |
| `.\needle.exe --help` or `-h` | Show usage |
| `.\needle.exe --version` or `-V` | Show the package version |
| `.\needle.exe index ROOT...` | Build an index for one or more existing, non-overlapping directories or drive roots |
| `.\needle.exe index ROOT --exclude FOLDER` | Skip a folder and its descendants. Repeat `--exclude` to skip several folders. |
| `.\needle.exe index ROOT --ignore NAME` | Ignore a name such as `.git` or a suffix such as `*.tmp` anywhere. Repeat for additional rules. |
| `.\needle.exe refresh` | Rescan the same roots and exclusions in a new generation |
| `.\needle.exe stats` | Print JSON metadata, including paths, counts, skipped entries and directory links |
| `.\needle.exe search QUERY` | Print up to ten matching paths from the current snapshot and exit |
| `.\needle.exe interactive` or no arguments | Keep the index open and watch for changes. Type `:q` or close stdin to quit. |
| `.\needle.exe serve` | Read one query per line and return snapshot results as JSON |
| `.\needle.exe serve --live` | Include live name changes and check returned paths |
| `.\needle.exe serve --count` | Count every matching snapshot entry while returning up to ten paths |
| `& '.\Needle Search.exe' --background` | Run silently with an existing index and no tray icon |
| `& '.\Needle Search.exe' --settings` | Open settings in the current or a new launcher |
| `& '.\Needle Search.exe' --enable-startup` | Register this EXE to start silently at sign-in for the current Windows user |
| `& '.\Needle Search.exe' --disable-startup` | Remove Needle's sign-in entry |
| `& '.\Needle Search.exe' --quit` | Request a clean shutdown of the running launcher in this Windows session |

The sign-in setting uses a quoted path and `--background` in the current user's Windows Run key. It is unavailable with a custom `NEEDLE_HOME`. A manual `index` replaces the root and exclusion lists together. Use `refresh` to retain both.

The desktop runs one instance per interactive Windows session. Launching the desktop EXE again without arguments reveals the existing window. The quit request is asynchronous. Wait for the desktop process to exit before replacing it. The CLI does not require a running desktop process.

## Examples

```powershell
.\needle.exe index C:\ D:\
.\needle.exe search 'ext:pdf;docx report'
.\needle.exe search '! projects'
.\needle.exe search '"D:\My Projects\" main.rs'
.\needle.exe stats | ConvertFrom-Json
'readme', 'folder:photos' | .\needle.exe serve | ForEach-Object {
    ($_ | ConvertFrom-Json).hits
}
```

Quote an entire CLI query in single quotes to preserve double quotes and semicolons. See [the filter reference](../README.md#search-reference).

Use `.\needle.exe refresh` once on an older index for size and date filters. Try `.\needle.exe search 'ext:pdf size:>1mb modified:7d'` or `.\needle.exe search '~uinty'`. The tilde form returns up to ten suggestions, including in count mode. The desktop alone adds automatic suggestions, aliases, previews, history and tools.

### Isolated data folder

Set `NEEDLE_HOME` to a dedicated writable directory before launching a process. This changes the location for both the index and history. Use the same setting for every process sharing an index. A running desktop instance keeps its original setting.

```powershell
$env:NEEDLE_HOME = Join-Path $env:LOCALAPPDATA 'NeedleSandbox'
.\needle.exe index "$HOME"
.\needle.exe search 'readme'
```

Open a new PowerShell session to return to your usual environment. Use a trusted local directory. Index files contain binary offsets, and desktop history contains paths you can open. Do not load someone else's index or history.

## Protocol

Keep the process running, write a single UTF-8 line to stdin and flush. Read exactly one JSON line from stdout per request. Diagnostics go to stderr. A sample response to `report` follows.

```json
{"elapsed_us":820,"refresh_recommended":false,"matches":2,"hits":[["C:\\Docs\\Report.pdf",false],["D:\\Reports",true]]}
```

- `hits` is an ordered list of `[absolute_path, is_directory]` pairs. The directory flag is a JSON boolean.
- `matches` is the returned page length in regular and live mode. In `--count` mode it is the total number of matches. The two modes cannot be combined.
- `elapsed_us` measures engine time in microseconds, excluding client transport, rendering and icon resolution.
- `refresh_recommended` can become true if live notifications were missed or an old index needs to be refreshed for a size or date query. Run `refresh` to rebuild.
- Close stdin to exit normally. On index replacement a live process can exit before answering the next request. Reopen the process and retry the pending query. Snapshot processes keep their original mapping until exit.

A snapshot can include stale paths. Verify existence before acting on a result. Check the process exit status and stderr on failure. Treat `stats` and returned paths as private when recording logs.
