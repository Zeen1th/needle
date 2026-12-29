# Needle

A fast, keyboard-first file launcher for Windows x64, written in Rust. Press **Ctrl+Shift+Space**, type part of a name and hit **Enter**. Needle searches local filenames, folders and app shortcuts, remembers what you open and keeps favorites one keystroke away.

**[Download for Windows x64](https://github.com/Zeen1th/needle/releases/latest)** · [Search reference](#search-reference) · [CLI and integration](docs/CLI.md) · [Memory and benchmarks](BENCHMARK.md) · [Build from source](docs/DEVELOPMENT.md)

<p align="center">
  <img src="docs/needle.png" width="640" alt="Needle home view with starred items above recent files and folders, rendered with sample paths">
</p>

The standalone launcher uses native Windows controls and a disk-backed index. It works independently of Everything and PowerToys. It adds no startup entry, system service, network listener or telemetry.

## Get started

1. Download the Windows x64 ZIP from [Releases](https://github.com/Zeen1th/needle/releases/latest) and extract it into a folder you want to keep. The executables are unsigned. Each release includes a SHA-256 checksum alongside the ZIP.
2. Open PowerShell in the extracted folder. Build your first index with **one** of the examples below.
3. Wait for `Ready`, then double-click **Needle Search.exe**. Close the search bar with **Esc**. Needle stays in the notification area.

Index your Windows user folder, including subfolders you can access.

```powershell
.\needle.exe index "$HOME"
```

Or choose several existing, non-overlapping folders or drives.

```powershell
.\needle.exe index "C:\Projects" "D:\Photos"
```

Running `index` again replaces the previous list of roots. Quit Needle first when changing roots. For everyday rescans, use **… → Refresh index**. Whole-drive scans can take minutes and need space for a new index alongside the old one.

**Shortcut already in use?** Needle tries **Ctrl+Alt+F** if another app owns **Ctrl+Shift+Space** at launch. Check the empty search bar or tray menu for the active shortcut. If both are busy, click the tray icon. After freeing a shortcut, quit and reopen Needle.

## Controls

| Key or action | Result |
| --- | --- |
| Ctrl+Shift+Space | Show or hide the launcher |
| F1 or magnifying glass | Pick a filter, Favorites or Recent items |
| Up, Down, mouse wheel or hover | Select a result |
| Enter or click | Open the selected file, folder or app |
| Tab | Accept the inline name suggestion and keep the filter |
| Ctrl+D or star | Add or remove a favorite |
| Ctrl+Enter or folder button | Reveal the result in File Explorer |
| Ctrl+Shift+Enter or terminal button | Open Command Prompt in the folder or containing directory |
| Ctrl+A | Select the search text |
| Esc or click outside | Clear the search and hide the window |
| Three dots or right-click the tray icon | Check memory and search time, manage history, refresh or quit |

## Search reference

Search ignores case. Unquoted words can occur in any order. Quotes hold a phrase together. A regular search shows up to ten results, with six visible at a time. Scroll to reach the rest.

| Try | Find |
| --- | --- |
| `invoice march` | Names containing both words |
| `"release notes"` | A phrase in a name |
| `!projects` or `folder: projects` | Folders only |
| `file: readme` | Files only |
| `doc:report` | Documents, text and source files |
| `pic:logo` | Images and graphics |
| `audio:mix` or `video:clip` | Audio or video files |
| `zip:backup` | Archives |
| `exe:setup` | Executables, installers and scripts |
| `ext:pdf;docx draft` | A draft in either format |
| `*.pdf report` | Same as `ext:pdf report` |
| `"D:\My Projects\" main.rs` | A filename with a path restriction |
| `fav: ! projects` | Favorite folders matching projects |
| `recent: doc: report` | Recent documents matching report |

A leading `!` selects folders. Quote a literal leading exclamation mark, as in `"!Example"`. You can combine a category with a narrower extension list. See [the exact extension groups](src/filters.rs). The `*.ext` form is an extension shortcut. General glob patterns, regex, content, date and size searches are outside this version.

## Favorites and learned ranking

An empty search shows favorites in the order you starred them, newest first, followed by up to ten other recent items. Use `fav:` or `recent:` to browse either list, including items beyond the home view. Both prefixes work in the desktop launcher.

Try typing `unity hub` and opening Unity Hub. Next time, typing `unity` can bring it back even if it would have missed the first page. Repeatedly choosing the same result for `unity` strengthens that association. Matching favorites take priority, followed by choices for the same query, overall frequency and recency. Up to five personal results can lead a regular search. File, folder and extension filters still apply.

Only a successful open through Needle trains ranking. Hovering, accepting a suggestion, revealing an item and opening a terminal leave it unchanged. **… → Clear recent items and ranking** keeps favorites.

## Index, privacy and removal

- **Local data** lives in `%LOCALAPPDATA%\NeedleSearch` by default. The index contains names and paths. `history.json` contains starred paths and the last 256 successful opens with their search text. Anyone with access to these files can read them. Keep them out of bug reports.
- **What appears** includes accessible entries under your chosen roots and matching Desktop and Start menu shortcuts. The latter can appear outside those roots. Missing permissions, directory links, invalid Unicode and concurrent changes can affect coverage.
- **Keeping it fresh** relies on Windows directory notifications while Needle runs. Refresh after substantial moves, missed-change warnings or changes made while it was closed. The desktop switches to a completed refresh while keeping your favorites.
- **Memory** in the menu shows the process working set, with the private portion where Windows exposes it. Resident mapped pages can increase during broad searches. The launcher releases its index mapping after roughly 45–50 seconds without a query. [See measured examples](BENCHMARK.md).
- **Updating** means quitting the tray app and replacing the extracted programs. If the index format changes, rebuild with `index`.
- **Removing** means quitting Needle and deleting its extracted folder. To erase the index and preferences too, remove the Needle data folder after checking its location. If you configured `NEEDLE_HOME`, remove only data created by Needle in that directory.

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| The launcher asks for an index | Run `.\needle.exe index "$HOME"` first. Use the same account and data directory. |
| A new file is missing | Refresh the index. Check the configured folders and skipped entries with `.\needle.exe stats`. |
| The app asks to reopen after changing drives | Quit from the tray and reopen to start watchers for the new roots. |
| A favorite disappears | Check that the path still exists and the drive is connected. Star the new location if it moved. |
| Preferences last one session | Check write access and back up `history.json` before repairing an unreadable file. |
| The build cannot replace the EXE | Quit the running launcher first. |

For scripting, see the [CLI and JSON protocol](docs/CLI.md). For the index design, build instructions, tests, release packaging and optional PowerToys Run adapter, see the [developer guide](docs/DEVELOPMENT.md).
