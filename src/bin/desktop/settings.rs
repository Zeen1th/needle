//! Settings are edited as a draft and written only on Save. All controls and
//! graphics resources are destroyed with the modal dialog.
use super::*;
use preferences::*;
use sheet::{FOOT, HEIGHT, LEFT, Palette, RIGHT, SIDEBAR, Sheet, Style, WIDTH};
use std::{cell::RefCell, path::Path};
use windows_sys::Win32::{
    System::Com::CoTaskMemFree,
    UI::{
        Controls::{DRAWITEMSTRUCT, EM_SETCUEBANNER},
        Shell::*,
    },
};

const GENERAL: usize = 0;
const SEARCH: usize = 1;
const WEB: usize = 2;
const LOCATIONS: usize = 3;
const ALIASES: usize = 4;
const COMMANDS: usize = 5;
const PAGES: [(&str, &str, &str); 6] = [
    (
        "General",
        "\u{E713}",
        "Customize how Needle looks and starts.",
    ),
    (
        "Search modes",
        "\u{E721}",
        "Use a symbol instantly, or type a word followed by Space.",
    ),
    (
        "Web search",
        "\u{E774}",
        "Assign @ to a website to put it first in web search.",
    ),
    (
        "Locations",
        "\u{E8B7}",
        "Choose where Needle searches for files and folders.",
    ),
    (
        "Aliases",
        "\u{E71B}",
        "Pin a result to a short name. An exact match puts it first.",
    ),
    (
        "Commands",
        "\u{E756}",
        "Type cmd: to find a saved command. You confirm before it runs.",
    ),
];
const CLOSE: i32 = 9;
const NAV: i32 = 300;
const MODS: i32 = 140;
const KEY: i32 = 141;
const RESET: i32 = 142;
const START: i32 = 150;
const REMEMBER: i32 = 151;
const AUTOMATIC: i32 = 152;
const IGNORE: i32 = 155;
const LIGHT_BTN: i32 = 156;
const DARK_BTN: i32 = 166;
const FUZZY: i32 = 157;
const CLIPS: i32 = 158;
const UPDATES: i32 = 159;
const NAME: i32 = 200;
const TRIGGER: i32 = 201;
const TARGET: i32 = 202;
const PREV: i32 = 205;
const NEXT: i32 = 206;
const ADD: i32 = 207;
const DELETE: i32 = 208;
const INCLUDE: i32 = 209;
const EXCLUDE: i32 = 210;
const SHORTCUT: i32 = 220;
const ROW_ID: i32 = 400;
const PER_PAGE: usize = 6;
const DISPATCH: u32 = WM_APP + 100;
const REFOCUS: u32 = WM_APP + 101;

pub struct Saved {
    pub prefs: Preferences,
    pub build: Option<Child>,
}

#[derive(Default)]
struct Editor {
    index: Option<usize>,
    name: String,
    key: String,
    target: String,
}

struct Dialog<'a> {
    home: &'a Path,
    initial: &'a Preferences,
    prefs: Preferences,
    bound: Option<Shortcut>,
    original: Option<Locations>,
    locations: Locations,
    ignore: String,
    startup: Option<bool>,
    start: bool,
    busy: bool,
    build: Option<Child>,
    page: usize,
    offset: usize,
    exclude: bool,
    editor: Option<Editor>,
    error: String,
    ui: Option<Sheet>,
}
impl<'a> Dialog<'a> {
    fn new(
        home: &'a Path,
        prefs: &'a Preferences,
        bound: Option<Shortcut>,
        busy: bool,
    ) -> Result<Self> {
        let original = if home.join("CURRENT").exists() {
            Some(Locations::read(&Index::open_dir(&index::current(home)?)?)?)
        } else {
            None
        };
        let mut locations = original.clone().unwrap_or_else(|| Locations {
            roots: std::env::var_os("USERPROFILE")
                .map(PathBuf::from)
                .filter(|p| p.is_dir())
                .into_iter()
                .collect(),
            ..Locations::default()
        });
        let ignore = locations
            .excluded
            .iter()
            .filter(|p| !p.is_absolute())
            .filter_map(|p| p.to_str())
            .collect::<Vec<_>>()
            .join("; ");
        locations.excluded.retain(|p| p.is_absolute());
        let startup = if std::env::var_os("NEEDLE_HOME").is_some() {
            None
        } else {
            startup_enabled().ok()
        };
        let page = if original.is_some() {
            GENERAL
        } else {
            LOCATIONS
        };
        Ok(Self {
            home,
            initial: prefs,
            prefs: prefs.clone(),
            bound,
            original,
            locations,
            ignore,
            startup,
            start: startup.unwrap_or(false),
            busy,
            build: None,
            page,
            offset: 0,
            exclude: false,
            editor: None,
            error: String::new(),
            ui: None,
        })
    }
    fn entries(&self) -> Vec<(&str, &str)> {
        let raw = if self.page == ALIASES {
            &self.prefs.aliases
        } else {
            &self.prefs.commands
        };
        raw.lines()
            .filter_map(|line| line.split_once('='))
            .map(|(k, v)| (k.trim(), v.trim()))
            .collect()
    }
    fn paths(&self) -> &[PathBuf] {
        if self.exclude {
            &self.locations.excluded
        } else {
            &self.locations.roots
        }
    }
    fn page_size(&self) -> usize {
        if self.page == LOCATIONS { 4 } else { PER_PAGE }
    }
    fn count(&self) -> usize {
        match self.page {
            WEB => self.prefs.web.len(),
            LOCATIONS => self.paths().len(),
            ALIASES | COMMANDS => self.entries().len(),
            _ => 0,
        }
    }
    fn layout(&self, ui: &mut Sheet) {
        use Style::*;
        let p = Palette::new(self.prefs.light);
        ui.p = p;
        ui.items.clear();
        ui.c.fill([0, 0, WIDTH, HEIGHT], p.panel);
        ui.c.fill([0, 0, SIDEBAR, HEIGHT], p.side);
        ui.c.fill([SIDEBAR - 1, 0, SIDEBAR, HEIGHT], p.rule);
        unsafe {
            let icon = LoadIconW(GetModuleHandleW(null()), 101usize as _);
            DrawIconEx(
                ui.c.dc,
                ui.c.s(23),
                ui.c.s(26),
                icon,
                ui.c.s(35),
                ui.c.s(35),
                0,
                null_mut(),
                DI_NORMAL,
            );
        }
        ui.text([69, 24, 210, 61], "Needle", 8, p.ink);
        ui.text(
            [27, HEIGHT - 56, 215, HEIGHT - 18],
            concat!("Version ", env!("CARGO_PKG_VERSION")),
            0,
            p.secondary,
        );
        let building = self.build.is_some() && self.original.is_none();
        for (i, (title, icon, _)) in PAGES.iter().enumerate() {
            let y = 92 + 46 * i as i32 + if i >= ALIASES { 28 } else { 0 };
            ui.add(
                NAV + i as i32,
                [14, y, SIDEBAR - 14, y + 42],
                title,
                icon,
                Nav(self.page == i),
            );
            ui.enable(!building && self.editor.is_none());
        }
        ui.c.fill([28, 287, SIDEBAR - 28, 288], p.rule);
        if building {
            ui.text([LEFT, 170, RIGHT, 214], "Building your index", 6, p.ink);
            ui.text(
                [LEFT, 224, RIGHT, 262],
                "Needle will open when your files are ready.",
                5,
                p.secondary,
            );
            ui.round([LEFT, 295, RIGHT, 299], 2, p.stroke);
            let x = windows_sys_tick();
            ui.round([x, 295, x + 110, 299], 2, p.accent);
            return;
        }
        ui.button(CLOSE, [WIDTH - 50, 12, WIDTH - 12, 50], "Close", Close);
        let (title, _, sub) = PAGES[self.page];
        let setup = self.original.is_none();
        if let Some(e) = &self.editor {
            self.edit_layout(ui, e);
        } else {
            let title = if setup && self.page == LOCATIONS {
                "Set up Needle"
            } else {
                title
            };
            ui.text([LEFT, 25, RIGHT - 34, 63], title, 6, p.ink);
            ui.text([LEFT, 65, RIGHT, 89], sub, 7, p.secondary);
            match self.page {
                GENERAL => {
                    let m = MODIFIERS
                        .iter()
                        .find(|s| s.0 == self.prefs.shortcut.0)
                        .map_or("Ctrl+Shift", |s| s.1);
                    ui.label(
                        122,
                        "Open Needle",
                        if self.bound.is_some() && self.bound != Some(self.initial.shortcut) {
                            "Saved shortcut is in use"
                        } else {
                            "Global keyboard shortcut"
                        },
                        485,
                    );
                    ui.button(MODS, [505, 125, 628, 161], m, Drop);
                    ui.center([629, 125, 652, 161], "+", 5, p.secondary);
                    ui.button(
                        KEY,
                        [654, 125, 742, 161],
                        &key_name(self.prefs.shortcut.1),
                        Drop,
                    );
                    ui.button(RESET, [750, 125, RIGHT, 161], "Reset", Quiet);
                    ui.rule(177);
                    ui.label(188, "Appearance", "Applies to search and settings", 570);
                    ui.add(
                        LIGHT_BTN,
                        [601, 192, 700, 228],
                        "Light",
                        "\u{E706}",
                        Choice(self.prefs.light),
                    );
                    ui.add(
                        DARK_BTN,
                        [708, 192, RIGHT, 228],
                        "Dark",
                        "\u{E708}",
                        Choice(!self.prefs.light),
                    );
                    ui.rule(243);
                    ui.toggle(
                        START,
                        254,
                        "Start with Windows",
                        if self.startup.is_some() {
                            "Keep Needle ready when you sign in."
                        } else {
                            "Unavailable with a custom data folder."
                        },
                        self.start,
                    );
                    ui.enable(self.startup.is_some());
                    ui.rule(308);
                    ui.toggle(
                        REMEMBER,
                        319,
                        "Remember what I open",
                        "Rank frequently opened files and apps higher.",
                        self.prefs.remember,
                    );
                    ui.rule(373);
                    ui.toggle(
                        CLIPS,
                        384,
                        "Clipboard history",
                        "Keep 20 text copies in memory until you quit.",
                        self.prefs.clipboard,
                    );
                    ui.rule(438);
                    ui.toggle(
                        UPDATES,
                        449,
                        "Check for updates",
                        "Check GitHub daily and ask before installing.",
                        self.prefs.check_updates,
                    );
                }
                SEARCH => {
                    for (idx, (title, _, icon)) in modes::FILTERS.iter().enumerate() {
                        let y = 114 + 66 * idx as i32;
                        ui.center([LEFT, y, LEFT + 30, y + 40], icon, 4, p.secondary);
                        ui.text([LEFT + 45, y, LEFT + 260, y + 40], title, 1, p.ink);
                        ui.field(
                            SHORTCUT + idx as i32,
                            [RIGHT - 142, y, RIGHT, y + 39],
                            title,
                            &self.prefs.search_keys[idx],
                        );
                        ui.rule(y + 52);
                    }
                    ui.toggle(
                        FUZZY,
                        379,
                        "Suggest similar names",
                        "Find close matches for a single mistyped word.",
                        self.prefs.fuzzy,
                    );
                    ui.text(
                        [LEFT, 445, RIGHT - 146, 481],
                        "Backspace at the start removes a mode.",
                        0,
                        p.secondary,
                    );
                    ui.button(
                        RESET,
                        [RIGHT - 145, 445, RIGHT, 481],
                        "Reset shortcuts",
                        Button,
                    );
                }
                LOCATIONS => self.locations_layout(ui),
                _ => self.collection_layout(ui),
            }
        }
        ui.c.fill([SIDEBAR, FOOT, WIDTH, FOOT + 1], p.rule);
        let y = FOOT + 18;
        if !self.error.is_empty() {
            ui.c.text(
                [LEFT, y, RIGHT - 238, FOOT + 68],
                &self.error,
                0,
                p.warning,
                DT_WORDBREAK | DT_END_ELLIPSIS,
            );
        } else if self.editor.as_ref().is_some_and(|e| e.index.is_some()) {
            ui.button(DELETE, [LEFT, y, LEFT + 82, y + 38], "Remove", Danger);
        } else if self.editor.is_some() {
            ui.text(
                [LEFT, y, RIGHT - 250, y + 38],
                "Save changes after adding the entry.",
                0,
                p.secondary,
            );
        } else if self.page == WEB {
            ui.button(
                RESET,
                [LEFT, y, LEFT + 130, y + 38],
                "Restore defaults",
                Quiet,
            );
        } else if setup {
            ui.text(
                [LEFT, y, RIGHT - 250, y + 38],
                "You can change these settings later.",
                0,
                p.secondary,
            );
        }
        ui.button(
            IDCANCEL,
            [RIGHT - 226, y, RIGHT - 136, y + 38],
            "Cancel",
            Button,
        );
        let action = if self.editor.is_some() {
            "Done"
        } else if setup {
            "Build index"
        } else {
            "Save changes"
        };
        ui.button(IDOK, [RIGHT - 126, y, RIGHT, y + 38], action, Primary);
    }
    fn pagination(&self, ui: &mut Sheet, y: i32) {
        use Style::Button;
        let count = self.count();
        let limit = self.page_size();
        if count <= limit {
            return;
        }
        ui.button(PREV, [LEFT, y, LEFT + 86, y + 32], "Previous", Button);
        ui.enable(self.offset > 0);
        ui.center(
            [LEFT + 90, y, LEFT + 194, y + 32],
            &format!("{} of {}", self.offset / limit + 1, count.div_ceil(limit)),
            0,
            ui.p.secondary,
        );
        ui.button(NEXT, [LEFT + 198, y, LEFT + 260, y + 32], "Next", Button);
        ui.enable(self.offset + limit < count);
    }
    fn locations_layout(&self, ui: &mut Sheet) {
        use Style::*;
        let p = ui.p;
        ui.add(
            INCLUDE,
            [LEFT, 111, LEFT + 137, 147],
            "Search in",
            "\u{E8B7}",
            Choice(!self.exclude),
        );
        ui.add(
            EXCLUDE,
            [LEFT + 146, 111, LEFT + 280, 147],
            "Excluded",
            "\u{E711}",
            Choice(self.exclude),
        );
        ui.button(ADD, [RIGHT - 119, 111, RIGHT, 147], "+  Add folder", Button);
        ui.enable(!self.busy);
        let paths = self.paths();
        if paths.is_empty() {
            ui.center(
                [LEFT, 182, RIGHT, 292],
                if self.exclude {
                    "No folders excluded"
                } else {
                    "Add a folder or drive to search"
                },
                7,
                p.secondary,
            );
        }
        for (i, path) in paths.iter().skip(self.offset).take(4).enumerate() {
            let y = 158 + 39 * i as i32;
            ui.center([LEFT, y, LEFT + 30, y + 36], "\u{E8B7}", 9, p.secondary);
            ui.c.text(
                [LEFT + 36, y, RIGHT - 46, y + 36],
                &path.to_string_lossy(),
                7,
                p.ink,
                DT_PATH_ELLIPSIS,
            );
            ui.button(
                ROW_ID + i as i32,
                [RIGHT - 38, y, RIGHT, y + 36],
                &format!("Remove {}", path.display()),
                Remove,
            );
            ui.enable(!self.busy);
        }
        self.pagination(ui, 318);
        ui.rule(358);
        ui.label(
            370,
            "Ignore names",
            "Separate rules with semicolons.",
            LEFT + 246,
        );
        ui.field(
            IGNORE,
            [LEFT + 250, 373, RIGHT, 411],
            "Ignore names",
            &self.ignore,
        );
        ui.enable(!self.busy);
        ui.rule(428);
        ui.toggle(
            AUTOMATIC,
            441,
            "Refresh automatically",
            if self.busy {
                "Indexing now. Location changes are paused."
            } else {
                "Check for missed changes while your PC is idle."
            },
            self.prefs.automatic,
        );
    }
    fn collection_layout(&self, ui: &mut Sheet) {
        use Style::*;
        let p = ui.p;
        let (label, add) = match self.page {
            WEB => ("Websites", "+  Add website"),
            ALIASES => ("Saved aliases", "+  Add alias"),
            _ => ("Saved commands", "+  Add command"),
        };
        ui.text([LEFT, 109, LEFT + 300, 145], label, 1, p.secondary);
        ui.button(ADD, [RIGHT - 150, 109, RIGHT, 145], add, Button);
        let entries = self.entries();
        if self.count() == 0 {
            let (a, b) = match self.page {
                ALIASES => ("No aliases yet", "Add a name like uh for Unity Hub."),
                WEB => (
                    "No websites yet",
                    "Add a site or restore the built-in searches.",
                ),
                _ => ("No commands yet", "Add a program or script you use often."),
            };
            ui.center([LEFT, 231, RIGHT, 267], PAGES[self.page].1, 4, p.secondary);
            ui.center([LEFT, 269, RIGHT, 299], a, 2, p.ink);
            ui.center([LEFT, 300, RIGHT, 330], b, 7, p.secondary);
        }
        for (i, n) in (self.offset..self.count()).take(PER_PAGE).enumerate() {
            let y = 155 + i as i32 * 50;
            if i != 0 {
                ui.rule(y);
            }
            if self.page == WEB {
                let site = &self.prefs.web[n];
                ui.add(
                    ROW_ID + i as i32,
                    [LEFT, y + 1, RIGHT, y + 50],
                    &site.name,
                    "\u{E774}",
                    Row {
                        website: true,
                        shortcut: modes::key_label(&site.key),
                        detail: site.host().to_owned(),
                    },
                );
            } else {
                let (key, value) = entries[n];
                let path = Path::new(value.split('|').next().unwrap_or_default().trim());
                let name = path.file_name().and_then(|x| x.to_str()).unwrap_or(value);
                ui.add(
                    ROW_ID + i as i32,
                    [LEFT, y + 1, RIGHT, y + 50],
                    name,
                    PAGES[self.page].1,
                    Row {
                        website: false,
                        shortcut: key.to_owned(),
                        detail: path.parent().unwrap_or(path).display().to_string(),
                    },
                );
            }
        }
        self.pagination(ui, 465);
    }
    fn edit_layout(&self, ui: &mut Sheet, e: &Editor) {
        let p = ui.p;
        let kind = match self.page {
            WEB => "website",
            ALIASES => "alias",
            _ => "command",
        };
        let adding = e.index.is_none();
        ui.text(
            [LEFT, 25, RIGHT - 34, 63],
            &format!("{} {kind}", if adding { "Add" } else { "Edit" }),
            6,
            p.ink,
        );
        let web = self.page == WEB;
        ui.text(
            [LEFT, 67, RIGHT, 89],
            match self.page {
                WEB => "Choose a shortcut and the address of the search page.",
                ALIASES => "Use a short name to find a file, folder or application.",
                _ => "Save a trusted program or script and its fixed arguments.",
            },
            7,
            p.secondary,
        );
        if web {
            ui.text([LEFT, 119, RIGHT, 142], "Website name", 1, p.ink);
            ui.field(NAME, [LEFT, 151, RIGHT, 191], "Website name", &e.name);
        }
        let y = if web { 214 } else { 121 };
        ui.text(
            [LEFT, y, RIGHT, y + 24],
            if web { "Shortcut" } else { "Name" },
            1,
            p.ink,
        );
        ui.field(
            TRIGGER,
            [LEFT, y + 30, LEFT + 190, y + 70],
            "Shortcut",
            &e.key,
        );
        ui.text(
            [LEFT + 207, y + 30, RIGHT, y + 70],
            match self.page {
                WEB => "Try @, yt: or a word followed by Space.",
                ALIASES => "For example, uh",
                _ => "For example, build",
            },
            0,
            p.secondary,
        );
        let y = y + 94;
        let (title, example) = match self.page {
            WEB => ("Search URL", "Use {query} where the search text belongs."),
            ALIASES => ("File or folder path", r"Example    C:\Apps\Unity Hub.exe"),
            _ => (
                "Program and arguments",
                r"Example    C:\Tools\build.ps1 | release",
            ),
        };
        ui.text([LEFT, y, RIGHT, y + 24], title, 1, p.ink);
        ui.field(TARGET, [LEFT, y + 30, RIGHT, y + 70], title, &e.target);
        ui.text([LEFT, y + 77, RIGHT, y + 102], example, 0, p.secondary);
        if self.page == COMMANDS {
            ui.text(
                [LEFT, y + 110, RIGHT, y + 136],
                "Use | before each argument. Supported files include EXE, PS1, BAT and CMD.",
                0,
                p.secondary,
            );
        }
        if web {
            ui.text(
                [LEFT, y + 105, RIGHT, y + 128],
                "Example    https://www.google.com/search?q={query}",
                0,
                p.secondary,
            );
        }
    }

    fn rebuild(&mut self, hwnd: HWND, focus: i32) {
        let mut ui = self.ui.take().unwrap();
        unsafe {
            for child in &ui.items {
                let ctrl = GetDlgItem(hwnd, child.id);
                if !ctrl.is_null() {
                    DestroyWindow(ctrl);
                }
            }
        }
        self.layout(&mut ui);
        ui.mount(hwnd, focus);
        self.ui = Some(ui);
        unsafe {
            let dark = i32::from(!self.prefs.light);
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&dark as *const i32).cast(),
                4,
            );
            let field = GetDlgItem(hwnd, IGNORE);
            if !field.is_null() {
                SendMessageW(
                    field,
                    EM_SETCUEBANNER,
                    0,
                    w!("node_modules; .git; *.tmp") as isize,
                );
            }
            InvalidateRect(hwnd, null(), 0);
        }
    }
    fn sync(&mut self, hwnd: HWND) {
        let value = |id| {
            read_query(unsafe { GetDlgItem(hwnd, id) })
                .trim()
                .to_owned()
        };
        if let Some(e) = self.editor.as_mut() {
            e.name = value(NAME);
            e.key = value(TRIGGER);
            e.target = value(TARGET);
        } else if self.page == SEARCH {
            for (i, k) in self.prefs.search_keys.iter_mut().enumerate() {
                *k = value(SHORTCUT + i as i32);
            }
        } else if self.page == LOCATIONS && !self.busy {
            self.ignore = value(IGNORE);
        }
    }
    fn edit_entry(&mut self, n: Option<usize>) {
        let mut e = Editor {
            index: n,
            ..Default::default()
        };
        if let Some(i) = n {
            if self.page == WEB {
                let s = &self.prefs.web[i];
                e.name = s.name.clone();
                e.key = s.key.clone();
                e.target = s.url.clone();
            } else {
                let (k, v) = self.entries()[i];
                e.key = k.to_owned();
                e.target = v.to_owned();
            }
        }
        self.editor = Some(e);
    }
    fn apply_entry(&mut self, delete: bool) -> Result<()> {
        let e = self.editor.as_ref().context("No active editor")?;
        if self.page == WEB {
            let mut draft = self.prefs.clone();
            let new = modes::Site {
                name: e.name.clone(),
                key: e.key.clone(),
                url: e.target.clone(),
            };
            if let Some(i) = e.index {
                if delete {
                    draft.web.remove(i);
                } else {
                    draft.web[i] = new;
                }
            } else {
                draft.web.push(new);
            }
            modes::validate(&draft)?;
            self.prefs.web = draft.web;
        } else {
            let mut lines: Vec<_> = self
                .entries()
                .into_iter()
                .map(|(k, v)| format!("{k} = {v}"))
                .collect();
            let entry = format!("{} = {}", e.key, e.target);
            if let Some(i) = e.index {
                if delete {
                    lines.remove(i);
                } else {
                    lines[i] = entry;
                }
            } else {
                lines.push(entry);
            }
            let result = lines.join("\r\n");
            tools::validate(&result, self.page == COMMANDS)?;
            if self.page == COMMANDS {
                self.prefs.commands = result;
            } else {
                self.prefs.aliases = result;
            }
        }
        self.offset = e
            .index
            .unwrap_or_else(|| self.count().saturating_sub(1))
            .min(self.count().saturating_sub(1))
            / PER_PAGE
            * PER_PAGE;
        self.editor = None;
        Ok(())
    }
    fn save(&mut self, hwnd: HWND) -> Result<()> {
        let mut locations = self.locations.clone();
        for name in self
            .ignore
            .split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            ensure!(
                needle::locations::valid_rule(name),
                "Enter a name or *.extension on Locations."
            );
            locations.excluded.push(name.into());
        }
        let changed = !self.busy && self.original.as_ref() != Some(&locations);
        if changed {
            locations.validate()?;
        }
        modes::validate(&self.prefs)?;
        let shortcut = self.prefs.shortcut;
        if self.bound != Some(shortcut)
            && (self.original.is_none() || shortcut != self.initial.shortcut)
        {
            ensure!(
                shortcut.register(hwnd, 94),
                "{} is in use. Choose another shortcut.",
                shortcut.label()
            );
            unsafe {
                UnregisterHotKey(hwnd, 94);
            }
        }
        if let Some(was) = self.startup
            && was != self.start
        {
            set_startup(self.start)?;
            self.startup = Some(self.start);
        }
        self.prefs.save(self.home)?;
        if changed {
            self.build = Some(indexer(Some(&locations))?);
        }
        unsafe {
            if self.original.is_some() {
                EndDialog(hwnd, IDOK as isize);
            } else {
                SetTimer(hwnd, 3, 60, None);
                self.rebuild(hwnd, 0);
            }
        }
        Ok(())
    }
    fn command(&mut self, hwnd: HWND, id: i32) -> Result<()> {
        if self.build.is_some() {
            return Ok(());
        }
        self.sync(hwnd);
        self.error.clear();
        let mut focus = id;
        match id {
            IDCANCEL | CLOSE => {
                if self.editor.take().is_some() {
                    focus = ADD;
                } else {
                    unsafe {
                        EndDialog(hwnd, IDCANCEL as isize);
                    }
                    return Ok(());
                }
            }
            IDOK if self.editor.is_some() => {
                self.apply_entry(false)?;
                focus = ADD;
            }
            IDOK => return self.save(hwnd),
            DELETE if self.editor.is_some() => {
                self.apply_entry(true)?;
                focus = ADD;
            }
            _ if self.editor.is_some() => return Ok(()),
            i if (NAV..NAV + PAGES.len() as i32).contains(&i) => {
                if self.page == SEARCH {
                    modes::validate(&self.prefs)?;
                }
                self.page = (i - NAV) as usize;
                self.offset = 0;
            }
            START if self.startup.is_some() => self.start = !self.start,
            REMEMBER => self.prefs.remember ^= true,
            UPDATES => self.prefs.check_updates ^= true,
            AUTOMATIC => self.prefs.automatic ^= true,
            FUZZY => self.prefs.fuzzy ^= true,
            LIGHT_BTN | DARK_BTN => self.prefs.light = id == LIGHT_BTN,
            CLIPS => {
                if self.prefs.clipboard
                    || unsafe {
                        MessageBoxW(
                            hwnd,
                            w!(
                                "Keep the last 20 short text copies in memory until cleared or you quit? Copied text may include passwords and private messages."
                            ),
                            w!("Clipboard history"),
                            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
                        )
                    } == IDYES
                {
                    self.prefs.clipboard ^= true;
                }
            }
            MODS => {
                let labels: Vec<_> = MODIFIERS.iter().map(|m| m.1.to_owned()).collect();
                if let Some(i) = choose(
                    hwnd,
                    MODS,
                    &labels,
                    MODIFIERS.iter().position(|s| s.0 == self.prefs.shortcut.0),
                ) {
                    self.prefs.shortcut.0 = MODIFIERS[i].0;
                }
            }
            KEY => {
                let labels: Vec<_> = keys().map(key_name).collect();
                if let Some(i) = choose(
                    hwnd,
                    KEY,
                    &labels,
                    keys().position(|k| k == self.prefs.shortcut.1),
                ) {
                    self.prefs.shortcut.1 = keys().nth(i).unwrap();
                }
            }
            RESET if self.page == GENERAL => self.prefs.shortcut = PRIMARY,
            RESET if self.page == SEARCH => self.prefs.search_keys = modes::default_keys(),
            RESET if self.page == WEB => {
                if unsafe {
                    MessageBoxW(
                        hwnd,
                        w!(
                            "Replace your website list with the five original searches? Cancel Settings to undo."
                        ),
                        w!("Restore websites"),
                        MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
                    )
                } == IDYES
                {
                    self.prefs.web = modes::defaults();
                    self.offset = 0;
                }
            }
            INCLUDE | EXCLUDE => {
                self.exclude = id == EXCLUDE;
                self.offset = 0;
            }
            ADD if self.page == LOCATIONS && !self.busy => {
                if let Some(path) = pick_folder(hwnd) {
                    let limit = self.page_size();
                    let paths = if self.exclude {
                        &mut self.locations.excluded
                    } else {
                        &mut self.locations.roots
                    };
                    if !paths.contains(&path) {
                        paths.push(path);
                    }
                    self.offset = (paths.len() - 1) / limit * limit;
                }
            }
            ADD if matches!(self.page, WEB | COMMANDS | ALIASES) => {
                self.edit_entry(None);
                focus = if self.page == WEB { NAME } else { TRIGGER };
            }
            PREV => self.offset = self.offset.saturating_sub(self.page_size()),
            NEXT if self.offset + self.page_size() < self.count() => {
                self.offset += self.page_size()
            }
            n if (ROW_ID..ROW_ID + PER_PAGE as i32).contains(&n) => {
                let index = self.offset + (n - ROW_ID) as usize;
                if index >= self.count() {
                    return Ok(());
                }
                if self.page == LOCATIONS && !self.busy {
                    let paths = if self.exclude {
                        &mut self.locations.excluded
                    } else {
                        &mut self.locations.roots
                    };
                    paths.remove(index);
                    if self.offset >= paths.len() {
                        self.offset = self.offset.saturating_sub(self.page_size());
                    }
                    focus = ADD;
                } else if self.page != LOCATIONS {
                    self.edit_entry(Some(index));
                    focus = if self.page == WEB { NAME } else { TRIGGER };
                }
            }
            _ => return Ok(()),
        }
        self.rebuild(hwnd, focus);
        Ok(())
    }
    fn tick(&mut self, hwnd: HWND) -> Result<()> {
        let Some(child) = self.build.as_mut() else {
            return Ok(());
        };
        let Some(status) = child.try_wait()? else {
            if let Some(ui) = &self.ui {
                let x = windows_sys_tick();
                ui.round([LEFT, 295, RIGHT, 299], 2, ui.p.stroke);
                ui.round([x, 295, x + 110, 299], 2, ui.p.accent);
                unsafe {
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            return Ok(());
        };
        self.build = None;
        unsafe {
            KillTimer(hwnd, 3);
        }
        ensure!(
            status.success(),
            "Indexing failed. Check storage and folder access."
        );
        unsafe {
            EndDialog(hwnd, IDOK as isize);
        }
        Ok(())
    }
}
fn windows_sys_tick() -> i32 {
    let phase = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount() } / 6 % 880;
    LEFT + phase.min(880 - phase) as i32
}
fn choose(hwnd: HWND, id: i32, labels: &[String], selected: Option<usize>) -> Option<usize> {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        let mut rect = RECT::default();
        GetWindowRect(GetDlgItem(hwnd, id), &mut rect);
        for (i, label) in labels.iter().enumerate() {
            let mut flags = if Some(i) == selected {
                MF_CHECKED
            } else {
                MF_STRING
            };
            if i > 0 && i % 15 == 0 {
                flags |= MF_MENUBREAK;
            }
            AppendMenuW(menu, flags, i + 1, wide(label).as_ptr());
        }
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY,
            rect.left,
            rect.bottom,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(menu);
        (choice as usize)
            .checked_sub(1)
            .filter(|i| *i < labels.len())
    }
}

pub fn show(
    owner: HWND,
    home: &Path,
    prefs: &Preferences,
    bound: Option<Shortcut>,
    busy: bool,
) -> Result<Option<Saved>> {
    let state = RefCell::new(Dialog::new(home, prefs, bound, busy)?);
    // SAFETY: the borrowed state outlives this synchronous dialog and its controls.
    let result = unsafe {
        DialogBoxParamW(
            GetModuleHandleW(null()),
            102usize as _,
            owner,
            Some(dialog_proc),
            (&state as *const RefCell<Dialog>) as isize,
        )
    };
    if result == -1 {
        return Err(std::io::Error::last_os_error().into());
    }
    let state = state.into_inner();
    Ok((result == IDOK as isize).then_some(Saved {
        prefs: state.prefs,
        build: state.build,
    }))
}

unsafe extern "system" fn dialog_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    unsafe {
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<Dialog>;
        if ptr.is_null() {
            return 0;
        }
        let cell = &*ptr;
        match msg {
            WM_INITDIALOG => {
                let mut state = cell.borrow_mut();
                SetWindowTextW(
                    hwnd,
                    if state.original.is_none() {
                        w!("Set up Needle")
                    } else {
                        w!("Needle settings")
                    },
                );
                let icon = LoadIconW(GetModuleHandleW(null()), 101usize as _);
                SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, icon as isize);
                state.ui = Some(Sheet::new(hwnd, state.prefs.light));
                let focus = NAV + state.page as i32;
                SendMessageW(
                    hwnd,
                    WM_CHANGEUISTATE,
                    (UIS_SET | (UISF_HIDEFOCUS << 16)) as usize,
                    0,
                );
                state.rebuild(hwnd, focus);
                0
            }
            WM_COMMAND => {
                let id = (wp & 65535) as i32;
                let code = (wp >> 16) as u32;
                if code == BN_CLICKED && (lp == 0 || GetDlgCtrlID(lp as HWND) == id) {
                    PostMessageW(hwnd, DISPATCH, id as usize, 0);
                } else if matches!(code, EN_SETFOCUS | EN_KILLFOCUS) {
                    PostMessageW(hwnd, REFOCUS, 0, 0);
                }
                1
            }
            WM_CLOSE => {
                PostMessageW(hwnd, DISPATCH, IDCANCEL as usize, 0);
                1
            }
            WM_LBUTTONDOWN if ((lp >> 16) as i16) < 70 => {
                ReleaseCapture();
                SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, lp);
                1
            }
            WM_TIMER if wp == 3 => {
                dispatch(hwnd, cell, None);
                1
            }
            DISPATCH => {
                dispatch(hwnd, cell, Some(wp as i32));
                1
            }
            WM_ERASEBKGND => 1,
            WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
                let Ok(state) = cell.try_borrow() else {
                    return 0;
                };
                let Some(ui) = state.ui.as_ref() else {
                    return 0;
                };
                let dc = wp as HDC;
                SetTextColor(dc, rgb(ui.p.ink));
                SetBkColor(dc, rgb(ui.p.control));
                SetDCBrushColor(dc, rgb(ui.p.control));
                GetStockObject(DC_BRUSH) as isize
            }
            REFOCUS | WM_DRAWITEM | WM_PAINT | WM_PRINTCLIENT => {
                let Ok(state) = cell.try_borrow() else {
                    return 0;
                };
                let Some(ui) = state.ui.as_ref() else {
                    return 0;
                };
                if msg == REFOCUS {
                    ui.refresh_fields(hwnd);
                    InvalidateRect(hwnd, null(), 0);
                } else if msg == WM_DRAWITEM {
                    if lp != 0 {
                        ui.draw_child(&*(lp as *const DRAWITEMSTRUCT));
                    }
                } else {
                    let mut ps = PAINTSTRUCT::default();
                    let dc = if msg == WM_PAINT {
                        BeginPaint(hwnd, &mut ps)
                    } else {
                        wp as HDC
                    };
                    BitBlt(
                        dc,
                        0,
                        0,
                        ui.c.s(WIDTH),
                        ui.c.s(HEIGHT),
                        ui.c.dc,
                        0,
                        0,
                        SRCCOPY,
                    );
                    if msg == WM_PAINT {
                        EndPaint(hwnd, &ps);
                    }
                }
                1
            }
            _ => 0,
        }
    }
}
fn dispatch(hwnd: HWND, cell: &RefCell<Dialog>, id: Option<i32>) {
    let Ok(mut state) = cell.try_borrow_mut() else {
        return;
    };
    let result = match id {
        Some(id) => state.command(hwnd, id),
        None => state.tick(hwnd),
    };
    if let Err(e) = result {
        state.error = e.to_string();
        let focus = if state.editor.is_some() {
            TRIGGER
        } else if state.page == SEARCH {
            SHORTCUT
        } else {
            NAV + state.page as i32
        };
        state.rebuild(hwnd, focus);
    }
}

fn pick_folder(hwnd: HWND) -> Option<PathBuf> {
    let mut path = vec![0u16; 32768];
    // SAFETY: the Shell allocates the item ID list and we free it on both paths.
    unsafe {
        let info = BROWSEINFOW {
            hwndOwner: hwnd,
            lpszTitle: w!("Choose a folder or drive"),
            ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_EDITBOX,
            ..Default::default()
        };
        let id = SHBrowseForFolderW(&info);
        if id.is_null() {
            return None;
        }
        let ok = SHGetPathFromIDListEx(id, path.as_mut_ptr(), path.len() as u32, GPFIDL_DEFAULT);
        CoTaskMemFree(id.cast());
        if ok == 0 {
            return None;
        }
    }
    let len = path.iter().position(|&n| n == 0)?;
    Some(PathBuf::from(String::from_utf16(&path[..len]).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dialog_renders_and_releases_native_controls() {
        let dir = tempfile::tempdir().unwrap();
        let p = Preferences::default();
        let state = RefCell::new(Dialog::new(dir.path(), &p, None, false).unwrap());
        unsafe {
            let hwnd = CreateDialogParamW(
                GetModuleHandleW(null()),
                102usize as _,
                null_mut(),
                Some(dialog_proc),
                (&state as *const RefCell<Dialog>) as isize,
            );
            assert!(!hwnd.is_null());
            assert_eq!(IsWindowVisible(hwnd), 0);
            assert_eq!(read_query(GetDlgItem(hwnd, IDOK)), "Build index");
            assert!(!GetDlgItem(hwnd, IGNORE).is_null());
            dispatch(hwnd, &state, Some(NAV + GENERAL as i32));
            dispatch(hwnd, &state, Some(LIGHT_BTN));
            assert!(state.borrow().prefs.light);
            dispatch(hwnd, &state, Some(NAV + WEB as i32));
            dispatch(hwnd, &state, Some(ADD));
            for (id, value) in [
                (NAME, "Docs"),
                (TRIGGER, "@"),
                (TARGET, "https://docs.rs/?q={query}"),
            ] {
                SetDlgItemTextW(hwnd, id, wide(value).as_ptr());
            }
            dispatch(hwnd, &state, Some(IDOK));
            assert_eq!(state.borrow().prefs.web.len(), 6);
            assert_eq!(p.web.len(), 5);
            dispatch(hwnd, &state, Some(NAV + SEARCH as i32));
            SetDlgItemTextW(hwnd, SHORTCUT, wide("#").as_ptr());
            dispatch(hwnd, &state, Some(NAV + LOCATIONS as i32));
            assert_eq!(state.borrow().prefs.search_keys[0], "#");
            assert_eq!(state.borrow().prefs.web[5].key, "@");
            assert!(!dir.path().join("settings.json").exists());
            DestroyWindow(hwnd);
        }
    }
}
