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

### Resume a search

Hide Needle with **Ctrl+Shift+Space**, **Esc**, **Alt+F4** or a click outside. Reopen it to see your last search and active mode. The text is selected. Type to replace it or press **End** to keep editing. For example, type `25-2`, hide Needle and reopen it. Press **End** and type `+7` to change the result from 23 to 30.

Copying a calculation or conversion keeps the expression available. Opening a file or website clears the completed query. Unfinished searches stay in memory until you clear them or quit Needle. They are separate from the history of successful file launches.

## Settings

Open the search bar and press **Ctrl+,** or click the **gear**. The arrow beside it opens the menu, also available with **F10**. You can also double-click the EXE to reach a running launcher. The app stays out of the notification area.

<p align="center">
  <img src="docs/settings.png" width="760" alt="Web search settings with Google assigned to @ and the other built-in sites">
</p>

### Search modes

Type `!` at the start of a search. A **Folders** label appears and the cursor moves next to it. Type a name immediately or add a space first. **Ctrl+A** selects just the name. Click the label or press **Backspace** at the start of the name to remove the mode and keep your text.

<p align="center">
  <img src="docs/folders.png" width="640" alt="The Folders label beside an empty search box">
</p>

Open **Settings → Search modes** to change the shortcuts for folders, files, favorites and recent items. For example, use `#` for folders or set the shortcut to `dir` and type `dir` followed by Space. Symbols and prefixes ending in a colon activate immediately. Word shortcuts wait for a space, so `directory` still works as a normal search. **F1** and **?** show the shortcuts you chose. The [CLI](docs/CLI.md) keeps its standard syntax.

### Web search

Type `@` to see your saved websites. Google appears first on a fresh installation. Press **Enter** to open the default homepage, or type a query like `@rust tutorial` and press **Enter** to search.

<p align="center">
  <img src="docs/web-picker.png" width="640" alt="The Web label and saved websites with Google selected as the default">
</p>

- Choose a website with **↑** or **↓**. You can do this before or after typing your query.
- With a query, **Enter** or a click searches the selected site in your browser. Press **Tab** on another website to keep editing the query in that site's search mode.
- With no query, click another site or select it and press **Enter** to start typing there.
- Use a direct shortcut like `yt:rust tutorial` to skip the list. Needle sends nothing to a website as you type.

<p align="center">
  <img src="docs/web-search.png" width="640" alt="A YouTube search ready to open in the browser">
</p>

Open **Settings → Web search** and choose a website to change its shortcut, name or URL. Assign `@` to your preferred site to put it first. If `@` is free, the picker uses the `web:` site. If you assigned `@` to a file or history mode, that assignment takes priority. To add another site, choose **Add website** and fill in these three fields.

| Field | Example |
| --- | --- |
| Website name | Rust documentation |
| Shortcut | `rs` |
| Search URL | `https://docs.rs/releases/search?query={query}` |

Choose **Done**, then **Save changes**. Type `rs serde` to try the example. Use an HTTPS address with one `{query}` placeholder. Needle encodes the text before opening the URL. Use **Remove** in a site's editor to delete it. **Restore defaults** replaces the list with the five built-in sites. **Cancel** closes the editor or discards the settings draft.

#### Website icons

Google, DuckDuckGo, YouTube, GitHub and Wikipedia use their [own icons](assets/sites/NOTICE.txt), bundled with the launcher. They work offline in the website list, direct searches, tools and Settings.

When you open a custom website, Needle can fetch its `/favicon.ico` directly from the same host in the background. The icon request omits your search text, cookies and credentials. Needle reuses the local copy on later visits. A globe appears when an icon is unavailable. To clear downloaded icons, quit Needle and remove the `site-icons` folder inside its data directory.

### General and locations

- **Search in** and **Excluded** on the Locations page apply to entire folder trees. Saving new locations starts a background rebuild. The previous index remains available until the replacement succeeds. Changing the folder list leaves favorites and history intact. Matching exclusions hide items in both personal lists and the additional shortcut search.
- **Open Needle** sets the shortcut. Choose a modifier combination and a key, or use **Reset** for Ctrl+Shift+Space. If another app owns the preferred shortcut at launch, Needle tries Ctrl+Alt+F. The search bar shows the active binding. If both are busy, open the EXE and change the shortcut.
- **Start with Windows** launches Needle silently for your account at sign-in. Keep the extracted files in a stable location. Turn this off before moving or deleting the app and turn it back on at the new location. This control is unavailable in a custom `NEEDLE_HOME` session.
- **Remember what I open** controls whether new launches are recorded. Disable it to pause learning. Clear previous choices separately from the menu.
- **Refresh automatically** lets Needle catch changes from when it was closed. Windows notifications handle ordinary file changes. Reconciliation waits for the launcher to be hidden and the computer to be idle. See [the maintenance schedule](docs/DEVELOPMENT.md#automatic-maintenance). Use **F10 → Refresh index** for an immediate rescan.
- **Ignore names** hides matching entries at any depth. Use `node_modules; .git; *.tmp` to skip dependency folders, Git data and temporary files. Matching a folder skips its entire subtree. These rules apply during indexing and to live, shortcut and history results. Leave blank to keep all names.
- **Appearance** switches between light and dark for the launcher and settings. The default is dark. System menus and prompts use Windows colors.
- **Suggest similar names** enables typo suggestions in ordinary searches. Turn it off to keep unquoted searches literal.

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
| Ctrl+C | Copy selected query text, otherwise copy the selected result's full path or tool value |
| F3 | Preview the selected result |
| Space | Preview after Up or Down or on the home list. Type spaces normally while searching. |
| Right-click a result | Open, preview, copy its path, reveal, open a terminal or toggle favorite |
| ? | Browse tools, search providers and example filters |
| Ctrl+A | Select the search text |
| Backspace at the beginning | Remove the active search mode and keep the text |
| Esc, Alt+F4 or click outside | Hide the window and keep your current search |
| Gear | Open Settings |
| Arrow beside the gear or F10 | Check memory and search time, manage history, refresh or quit |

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
| `~uinty` | Single-word typo suggestions such as Unity |
| `size:>1gb` | Files over 1 GiB |
| `size:>=500kb size:<2mb ext:pdf` | PDF files in a size range |
| `modified:today` or `modified:yesterday` | Changes on that local calendar day |
| `modified:7d` or `modified:week` | Today and the six preceding days |
| `modified:2026-01-15` | Changes on a particular local date |

The examples use the default shortcuts. A leading `!` selects folders. Quote a literal leading exclamation mark, as in `"!Example"`. You can combine a category with a narrower extension list. See [the exact extension groups](src/filters.rs). The `*.ext` form is an extension shortcut. General glob patterns, regex and content searches are outside this version.

**Upgrading an index from before v0.3.0** requires one **F10 → Refresh index** to enable size and date filters. These filters use the last scan plus new live entries. Refresh to catch files modified in place since that scan. Supported size comparisons are `>`, `>=`, `<`, `<=` and `=`. Bare numbers mean bytes. KB through TB use powers of 1024 for file size searches.

For one unquoted word of 4–32 ASCII letters or digits, Needle can suggest an app when no result starts with your input. If no literal results appear, it also tries indexed name prefixes. It considers one insertion, deletion, substitution or pair of transposed adjacent characters. Quote the word to require a literal match. Use `~` to request suggestions directly. The result list is bounded.

## Tools and shortcuts

Type **?** to browse tools, then type a few letters to filter the list. Use the arrow keys and Enter to choose a tool or website. The list includes your custom websites and search modes.

| Input | Action |
| --- | --- |
| `=(8+4)*3` or `2^10` | Calculate locally. Enter copies the result. Supports parentheses, decimal numbers, powers, arithmetic and postfix percent. |
| `10 km to mi`, `32 f to c`, `1 GiB in MiB` | Convert length, mass, time, temperature, volume, speed or data units. Data conversions distinguish decimal MB and binary MiB. |
| `@` or `@rust` | Show saved websites or search with the default site |
| `web: rust`, `ddg: rust` | Search Google or DuckDuckGo |
| `yt: rust`, `gh: rust`, `wiki: rust` | Search YouTube, GitHub or Wikipedia |
| `clip: invoice` | Filter saved clipboard text and press Enter to copy again |
| `cmd: build` | Select a configured command and confirm before running |

Web searches open the encoded query in your default browser only when you select the action. The calculator uses floating-point arithmetic. Quote a filename such as `"2026-01"` to search for it literally.

**Aliases** let you choose a short name for an application, file or folder. Open **Settings → Aliases**, add an alias named `uh` and enter the full path to Unity Hub on your PC without quotes. Choose **Done**, then **Save changes**. Typing `uh` puts that target first.

**Commands** work with a trusted EXE, PS1, CMD or BAT file. In **Settings → Commands**, use a name like `build` and enter `C:\Tools\build.ps1 | release` to pass one fixed argument. Separate additional arguments with `|`. Search text only narrows the list. Needle asks before running a command. Settings are local plain text, so keep secrets out of arguments.

**Preview** shows path, modification time, size for files and a read-only sample for text, common images and folders. It reads up to 16 KiB of text or 64 folder names. Image previews support PNG, JPEG, GIF, BMP and TIFF below 16 MiB and up to 24 megapixels. Linked and offline entries show metadata only.

**Clipboard history** is opt-in. Needle keeps the last 20 distinct Unicode text copies of up to 4,096 UTF-16 code units in memory. It skips common clipboard privacy markers. Unmarked copies can include passwords and other sensitive text. Use **F10 → Clear clipboard history**, disable the setting or quit to drop the list. The Windows clipboard and its own history are separate.

**Updates** are available from **F10 → Check for updates**. Opt into daily GitHub checks in Settings to receive a prompt when a newer release is available. A temporary Windows PowerShell process queries the latest stable release, asks before installation, checks the ZIP against GitHub's SHA-256 digest and replaces the installed executables. The digest verifies the download against the published asset. The binaries are unsigned. Manual ZIP installation is also supported.

## Favorites and learned ranking

An empty search shows favorites in the order you starred them, newest first, followed by up to ten other recent items. Use `fav:` or `recent:` to browse either list, including items beyond the home view. Both prefixes work in the desktop launcher.

Try typing `unity hub` and opening Unity Hub. Next time, typing `unity` can bring it back even if it would have missed the first page. Repeatedly choosing the same result for `unity` strengthens that association. Matching favorites take priority, followed by choices for the same query, overall frequency and recency. Up to five personal results can lead a regular search. File, folder and extension filters still apply.

Only a successful open through Needle trains ranking. Hovering, accepting a suggestion, revealing an item and opening a terminal leave it unchanged. **F10 → Clear recent items and ranking** keeps favorites.

## Index, privacy and removal

- **Local data** lives in `%LOCALAPPDATA%\NeedleSearch` by default. The index contains names, paths, sizes, modification times and exclusions. `settings.json` holds your keyboard shortcut, theme, search modes, website templates, aliases, commands, maintenance and learning preferences. `history.json` contains starred paths and the last 256 successful opens with their search text. Anyone with access to these files can read them. Keep them out of bug reports.
- **What appears** includes accessible entries under your chosen roots and matching Desktop and Start menu shortcuts. The latter can appear outside those roots. Missing permissions, directory links, invalid Unicode and concurrent changes can affect coverage.
- **Keeping it fresh** relies on Windows directory notifications while Needle runs. Refresh after substantial moves, missed-change warnings or changes made while it was closed. The desktop switches to the completed index and replaces its folder watchers when necessary.
- **Memory** in the menu shows the process working set, with the private portion where Windows exposes it. Resident mapped pages can increase during broad searches. The launcher releases its index mapping after roughly 45–50 seconds without a query. [See measured examples](BENCHMARK.md).
- **Updating** means choosing **F10 → Quit Needle** and replacing the extracted programs. If the index format changes, rebuild with `index`.
- **Removing** means turning off Start with Windows, quitting Needle and deleting its extracted folder. To erase the index and preferences too, remove the Needle data folder after checking its location. If you configured `NEEDLE_HOME`, remove only data created by Needle in that directory.

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| First-run setup reappears | Finish the initial scan. Check that the data directory is writable and the selected drives are connected. |
| A new file is missing | Refresh the index. Check the configured folders and skipped entries with `.\needle.exe stats`. |
| The shortcut stopped working | Open Needle Search.exe again, then click the **gear** to choose another combination. |
| A favorite disappears | Check that the path still exists and the drive is connected. Star the new location if it moved. |
| Preferences last one session | Check write access and back up `history.json` before repairing an unreadable file. |
| The build cannot replace the EXE | Use **F10 → Quit Needle** or run `& '.\Needle Search.exe' --quit`. |

For scripting, see the [CLI and JSON protocol](docs/CLI.md). For the index design, build instructions, tests, release packaging and optional PowerToys Run adapter, see the [developer guide](docs/DEVELOPMENT.md).
