# <img src="assets/needle.png" width="42" alt=""> Needle

A fast, keyboard-first file launcher for Windows x64, written in Rust. Press **Ctrl+Shift+Space**, type part of a name and hit **Enter**. Needle searches local filenames, folders and app shortcuts, remembers what you open and keeps favorites one keystroke away.

**[Download for Windows x64](https://github.com/Zeen1th/needle/releases/latest)** · [Search reference](#search-reference) · [CLI and integration](docs/CLI.md) · [Memory and benchmarks](BENCHMARK.md) · [Build from source](docs/DEVELOPMENT.md)

<p align="center">
  <img src="docs/needle.png" width="640" alt="Needle home view with starred items above recent files and folders, rendered with sample paths">
</p>

The standalone launcher uses native Windows controls and a disk-backed index. It works independently of Everything and PowerToys. It runs without a tray icon, a system service, a network listener or telemetry. Start with Windows is optional.

## Get started

1. Download the Windows x64 ZIP from [Releases](https://github.com/Zeen1th/needle/releases/latest) and extract it into a folder you want to keep. The executables are unsigned. Each release includes a SHA-256 checksum alongside the ZIP.
2. Double-click **Needle Search.exe**. On the first run, keep your user folder or choose the folders and drives you want to search. Remove overlapping locations. Add any folders to exclude.
3. Select **Build index**. The search bar opens when the scan finishes. Whole drives can take several minutes. Press **Esc** to hide the launcher.

## Settings

Open the search bar and press **Ctrl+,** or choose **… → Settings**. You can also double-click the EXE to reach a running launcher. The app stays out of the notification area.

- **Search in** and **Exclude folders** apply to entire folder trees. Saving new locations starts a background rebuild. The previous index remains available until the replacement succeeds. Changing the folder list leaves favorites and history intact. Matching exclusions hide items in both personal lists and the additional shortcut search.
- **Open Needle** sets the shortcut. Choose a modifier combination and a key, or use **Reset** for Ctrl+Shift+Space. If another app owns the preferred shortcut at launch, Needle tries Ctrl+Alt+F. The search bar shows the active binding. If both are busy, open the EXE and change the shortcut.
- **Start with Windows** launches Needle silently for your account at sign-in. Keep the extracted files in a stable location. Turn this off before moving or deleting the app and turn it back on at the new location. This control is unavailable in a custom `NEEDLE_HOME` session.
- **Remember what I open** controls whether new launches are recorded. Disable it to pause learning. Clear previous choices separately from the menu.
- **Refresh automatically** lets Needle catch changes from when it was closed. Windows notifications handle ordinary file changes. Reconciliation waits for the launcher to be hidden and the computer to be idle. See [the maintenance schedule](docs/DEVELOPMENT.md#automatic-maintenance). Use **… → Refresh index** for an immediate rescan.

The [optional CLI](docs/CLI.md) also supports `.\needle.exe index "$HOME" --exclude "$HOME\Downloads"`.

## Controls

| Key or action | Result |
| --- | --- |
| Ctrl+Shift+Space | Show or hide the launcher |
| Ctrl+, | Open settings |
| F1 or magnifying glass | Pick a filter, Favorites or Recent items |
| Up, Down, mouse wheel or hover | Select a result |
| Enter or click | Open the selected file, folder or app |
| Tab | Accept the inline name suggestion and keep the filter |
| Ctrl+D or star | Add or remove a favorite |
| Ctrl+Enter or folder button | Reveal the result in File Explorer |
| Ctrl+Shift+Enter or terminal button | Open Command Prompt in the folder or containing directory |
| Ctrl+A | Select the search text |
| Esc or click outside | Clear the search and hide the window |
| Three dots | Check memory and search time, manage history, refresh or quit |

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

- **Local data** lives in `%LOCALAPPDATA%\NeedleSearch` by default. The index contains names, paths and exclusions. `settings.json` holds your shortcut, maintenance and learning preferences. `history.json` contains starred paths and the last 256 successful opens with their search text. Anyone with access to these files can read them. Keep them out of bug reports.
- **What appears** includes accessible entries under your chosen roots and matching Desktop and Start menu shortcuts. The latter can appear outside those roots. Missing permissions, directory links, invalid Unicode and concurrent changes can affect coverage.
- **Keeping it fresh** relies on Windows directory notifications while Needle runs. Refresh after substantial moves, missed-change warnings or changes made while it was closed. The desktop switches to the completed index and replaces its folder watchers when necessary.
- **Memory** in the menu shows the process working set, with the private portion where Windows exposes it. Resident mapped pages can increase during broad searches. The launcher releases its index mapping after roughly 45–50 seconds without a query. [See measured examples](BENCHMARK.md).
- **Updating** means choosing **… → Quit Needle** and replacing the extracted programs. If the index format changes, rebuild with `index`.
- **Removing** means turning off Start with Windows, quitting Needle and deleting its extracted folder. To erase the index and preferences too, remove the Needle data folder after checking its location. If you configured `NEEDLE_HOME`, remove only data created by Needle in that directory.

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| First-run setup reappears | Finish the initial scan. Check that the data directory is writable and the selected drives are connected. |
| A new file is missing | Refresh the index. Check the configured folders and skipped entries with `.\needle.exe stats`. |
| The shortcut stopped working | Open Needle Search.exe again, then use **… → Settings** to choose another combination. |
| A favorite disappears | Check that the path still exists and the drive is connected. Star the new location if it moved. |
| Preferences last one session | Check write access and back up `history.json` before repairing an unreadable file. |
| The build cannot replace the EXE | Use **… → Quit Needle** or run `& '.\Needle Search.exe' --quit`. |

For scripting, see the [CLI and JSON protocol](docs/CLI.md). For the index design, build instructions, tests, release packaging and optional PowerToys Run adapter, see the [developer guide](docs/DEVELOPMENT.md).
