#![windows_subsystem = "windows"]

#[path = "desktop/calc.rs"]
mod calc;
#[path = "desktop/clipboard.rs"]
mod clipboard;
#[path = "desktop/modes.rs"]
mod modes;
#[path = "desktop/native.rs"]
mod native;
#[path = "desktop/paint.rs"]
mod paint;
#[path = "desktop/preferences.rs"]
mod preferences;
#[path = "desktop/preview.rs"]
mod preview;
#[path = "desktop/settings.rs"]
mod settings;
#[path = "desktop/sheet.rs"]
mod sheet;
#[path = "desktop/site_icons.rs"]
mod site_icons;
#[path = "desktop/tools.rs"]
mod tools;
#[path = "desktop/updates.rs"]
mod updates;
use anyhow::{Context, Result, ensure};
use native::*;
use needle::{
    filters,
    history::{History, SCOPES, Scope},
    index::{self, Index},
    live::Live,
    locations::Locations,
    search::Hit,
    shortcuts::{Shortcuts, display_name, is_link},
};
use paint::{BG, Canvas, TEXT};
use preferences::Maintenance;
use preferences::{FALLBACK, Preferences, Shortcut, indexer};
use std::{
    mem::size_of,
    path::PathBuf,
    process::{Child, Command},
    ptr::{null, null_mut},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{
            LibraryLoader::GetModuleHandleW,
            ProcessStatus::{
                K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
            },
            Threading::{CreateMutexW, GetCurrentProcess},
        },
        UI::{
            Controls::{EM_LIMITTEXT, EM_SETMARGINS, EM_SETSEL, WM_MOUSELEAVE},
            HiDpi::*,
            Input::KeyboardAndMouse::*,
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const W: i32 = 640;
const EMPTY_EDIT_WIDTH: i32 = W - 270;
const HEADER: i32 = 56;
const BUTTON_LEFT: i32 = W - 82;
const BUTTON_SPLIT: i32 = W - 43;
const BUTTON_RIGHT: i32 = W - 12;
fn header_button((x, y): (i32, i32)) -> Option<u32> {
    if !(11..45).contains(&y) || !(BUTTON_LEFT..BUTTON_RIGHT).contains(&x) {
        return None;
    }
    Some(if x < BUTTON_SPLIT { CONFIGURE } else { MENU })
}
const BODY: i32 = HEADER + 12;
const ROW: i32 = 54;
const STAR: i32 = W - 151;
const VISIBLE: usize = 6;
const H: i32 = BODY + ROW * VISIBLE as i32 + 11;
const EDITED: u32 = WM_APP + 1;
const COMPLETE: u32 = WM_APP + 2;
const SHOW: u32 = WM_APP + 3;
const HIDE: u32 = WM_APP + 4;
const MENU: u32 = WM_APP + 5;
const CONFIGURE: u32 = WM_APP + 6;
const MISSED: u32 = WM_APP + 9;
const ICONS: u32 = WM_APP + 7;
const CHOOSE_FILTER: u32 = WM_APP + 8;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
thread_local! {static LIGHT:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
fn rgb(n: u32) -> u32 {
    let color = if LIGHT.get() {
        match n {
            BG => 0xFAFBFE,
            TEXT => 0x192336,
            0xA6ADBD | 0x969EAF | 0x9CA7BA => 0x53637A,
            0x2B3140 => 0xE2ECF9,
            0x4CC2FF => 0x0063B1,
            0x313747 => 0xCED6E1,
            0xD1D8E6 => 0x32465D,
            0xFFCE62 | 0xF1CB71 => 0xAA6100,
            _ => n,
        }
    } else {
        n
    };
    color.swap_bytes() >> 8
}
fn scale(v: i32, dpi: i32) -> i32 {
    (v * dpi + 48) / 96
}
fn comma(n: u64) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{},{:03}", comma(n / 1000), n % 1000)
    }
}

#[derive(Default)]
struct Page {
    similar: bool,
    upgrade: bool,
    query: String,
    hits: Vec<Hit>,
    elapsed: f64,
    count: u64,
    missed: bool,
}

struct Request {
    fuzzy: bool,
    alias: Option<PathBuf>,
    term: String,
    history: Arc<History>,
}

fn engine(
    window: usize,
    rx: mpsc::Receiver<Request>,
    tx: mpsc::Sender<Result<Page>>,
) -> Result<()> {
    let home = needle::data_dir()?;
    let mut dest = index::current(&home)?;
    let mut db = Some(Index::open_dir(&dest)?);
    let mut locations = Locations::read(db.as_ref().unwrap())?;
    let mut live = Live::start(&locations, &home, &dest)?;
    let mut shortcuts = Shortcuts::discover(&locations.excluded);
    let mut reported = false;
    let mut scanned = Instant::now();
    let mut last_search = Instant::now();
    loop {
        let mut request = match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(t) => t,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                live.poll();
                if live.missed() && !reported {
                    unsafe {
                        PostMessageW(window as HWND, MISSED, 0, 0);
                    }
                    reported = true;
                }
                // Keep the name-change readers alive, release mapped pages when idle.
                if last_search.elapsed() >= Duration::from_secs(45) {
                    db = None;
                }
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        for newer in rx.try_iter() {
            request = newer;
        }
        let Request {
            term,
            history,
            alias,
            fuzzy,
        } = request;
        let latest = index::current(&home)?;
        if latest != dest || db.is_none() {
            let next = Index::open_dir(&latest)?;
            if latest != dest {
                let updated = Locations::read(&next)?;
                if updated != locations {
                    live = Live::start(&updated, &home, &latest)?;
                    locations = updated;
                    shortcuts = Shortcuts::discover(&locations.excluded);
                    scanned = Instant::now();
                } else {
                    live.rebase(&latest);
                }
                reported = false;
                dest = latest;
            }
            db = Some(next);
        }
        let index = db.as_ref().unwrap();
        if scanned.elapsed() >= Duration::from_secs(30) {
            shortcuts = Shortcuts::discover(&locations.excluded);
            scanned = Instant::now();
        }
        live.poll();
        let started = Instant::now();
        let mut hits = history.results_excluding(&term, &locations.excluded, || {
            let mut hits = index.search(&term, false, Some(&live.hits)).hits;
            shortcuts.prioritize(&term, &mut hits);
            hits
        });
        let mut similar = false;
        let explicit = term.trim_start().starts_with('~');
        let plain = term.trim().to_ascii_lowercase();
        if needle::search::is_fuzzy_candidate(&term)
            && (explicit
                || (fuzzy
                    && !hits
                        .iter()
                        .any(|(p, d)| display_name(p, *d).to_lowercase().starts_with(&plain))))
        {
            if hits.is_empty() && !explicit {
                hits = index.suggestions(&term, true);
            }
            shortcuts.suggest(&term, &mut hits);
            similar = !hits.is_empty();
        }
        if let Some(path) = alias
            && !needle::locations::hidden(&path, &locations.excluded)
            && let Ok(meta) = path.symlink_metadata()
        {
            hits.retain(|(p, _)| !p.as_os_str().eq_ignore_ascii_case(path.as_os_str()));
            hits.insert(0, (path, meta.is_dir()));
            hits.truncate(needle::search::LIMIT);
            similar = false;
        }
        if !term.is_empty() {
            last_search = Instant::now();
        }
        let page = Page {
            similar,
            upgrade: index.needs_metadata(&term),
            query: term,
            hits,
            elapsed: started.elapsed().as_secs_f64() * 1000.,
            count: index.info["entries"].as_u64().unwrap_or(0),
            missed: live.missed(),
        };
        if tx.send(Ok(page)).is_err() {
            break;
        }
        // SAFETY: no references cross this boundary. Data travels through channels.
        unsafe {
            PostMessageW(window as HWND, COMPLETE, 0, 0);
        }
    }
    live.poll();
    if index::current(&home)? == dest {
        live.save()?;
    }
    Ok(())
}

#[derive(Default)]
struct View {
    mode: Option<modes::Mode>,
    chip_end: i32,
    literal: bool,
    tools: Vec<tools::Tool>,
    clips: clipboard::Clips,
    keyboard_selected: bool,
    binding: Option<String>,
    prefs: Preferences,
    history: Arc<History>,
    history_error: bool,
    page: Page,
    input: String,
    selected: usize,
    top: usize,
    pointer: Option<(i32, i32)>,
    pressed: Option<u32>,
    pending: bool,
    notice: String,
    refresh: Option<Child>,
    icons: Vec<Icon>,
    icon_range: std::ops::Range<usize>,
    generation: u64,
    last_elapsed: f64,
}

impl View {
    fn body(&self) -> &str {
        self.mode
            .as_ref()
            .and_then(|m| self.input.strip_prefix(&m.code))
            .unwrap_or(&self.input)
    }
    // The CLI always recognizes a leading !. If the desktop shortcut has
    // changed or the user dismissed its label, keep that character literal.
    fn literal_bang(&self) -> bool {
        self.mode.is_none()
            && (self.literal || self.prefs.search_keys[0] != "!")
            && self.input.trim_start().starts_with('!')
    }
    fn engine_query(&self) -> std::borrow::Cow<'_, str> {
        if self.literal_bang() {
            format!("\"!\"{}", &self.input.trim_start()[1..]).into()
        } else {
            self.input.as_str().into()
        }
    }
    fn remove_mode(&mut self, hwnd: HWND) {
        self.mode = None;
        self.literal = true;
        self.pending = true;
        unsafe {
            SetFocus(GetDlgItem(hwnd, 1));
            PostMessageW(hwnd, EDITED, 0, 0);
        }
    }
    fn read_input(&mut self, edit: HWND, canvas: &Canvas) {
        let raw = read_query(edit);
        if REPLACED.replace(false) {
            self.mode = None;
            self.literal = false;
        }
        if raw.is_empty() {
            self.literal = false;
        }
        let mut body = raw.as_str();
        if self.mode.is_none() && !self.literal {
            if let Some((mode, rest)) = modes::Mode::start(body, &self.prefs) {
                self.mode = Some(mode);
                body = rest;
            }
        } else if self.mode.is_some() && self.body().is_empty() {
            body = body.trim_start();
        }
        if body.len() != raw.len() {
            write_body(edit, body);
        }
        let before = self.chip_end;
        let empty = self.input.is_empty();
        self.chip_end = self.mode.as_ref().map_or(0, |m| canvas.chip_end(m.label()));
        self.input = if let Some(m) = &self.mode {
            format!("{}{body}", m.code)
        } else {
            body.into()
        };
        if before != self.chip_end || empty != self.input.is_empty() {
            let left = if self.mode.is_some() {
                self.chip_end + 12
            } else {
                64
            };
            let width = if self.input.is_empty() {
                EMPTY_EDIT_WIDTH
            } else {
                BUTTON_LEFT - 10 - left
            };
            unsafe {
                SetWindowPos(
                    edit,
                    null_mut(),
                    canvas.s(left),
                    canvas.s(16),
                    canvas.s(width),
                    canvas.s(26),
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
        }
    }
    fn len(&self) -> usize {
        self.page.hits.len() + self.tools.len()
    }
    fn finish_action(&self, hwnd: HWND) {
        hide(hwnd);
        // Keep a calculation or conversion available after copying its result.
        let calculation = self
            .tools
            .get(self.selected)
            .is_some_and(|tool| matches!(tool.action, tools::Operation::Copy(_)))
            && !self.mode.as_ref().is_some_and(|mode| mode.code == "clip:");
        if !calculation {
            unsafe {
                SetWindowTextW(GetDlgItem(hwnd, 1), w!(""));
            }
        }
    }
    fn copy(&mut self, hwnd: HWND) {
        if !self.can_act(hwnd) {
            return;
        }
        let path;
        let text = if let Some(tool) = self.tools.get(self.selected) {
            tool.value()
        } else if let Some((p, _)) = self.page.hits.get(self.selected) {
            path = p.to_string_lossy();
            &path
        } else {
            return;
        };
        if clipboard::copy(hwnd, text) {
            self.finish_action(hwnd);
        } else {
            self.notice = "Clipboard is busy. Try again.".into();
        }
    }
    fn preview(&self, hwnd: HWND) {
        if self.can_act(hwnd)
            && let Some(hit) = self.page.hits.get(self.selected)
        {
            preview::show(hwnd, hit);
        }
    }
    // Personal lists can exceed the normal ten matches. Load a screen on
    // each side of the visible rows instead of allocating icons for every entry.
    fn request_icons(&mut self, art: &mpsc::Sender<(u64, Vec<Hit>)>) {
        let len = self.page.hits.len();
        if len == 0
            || (self.icon_range.start <= self.top
                && (self.top + VISIBLE).min(len) <= self.icon_range.end)
        {
            return;
        }
        self.generation += 1;
        self.icons.clear();
        self.icon_range = self.top.saturating_sub(VISIBLE)..(self.top + 2 * VISIBLE).min(len);
        let _ = art.send((
            self.generation,
            self.page.hits[self.icon_range.clone()].to_vec(),
        ));
    }

    // Mouse and keyboard share a single selection. Only physical movement should
    // take it back from the keyboard or wheel after a redraw.
    fn hover(&mut self, point: (i32, i32)) -> bool {
        let previous = self.pointer.replace(point);
        if previous == Some(point) {
            return false;
        }
        let changed = previous.and_then(header_button) != header_button(point);
        let Some(row) = self.row_at(point) else {
            return changed;
        };
        if row == self.selected {
            return changed;
        }
        self.move_to(row);
        self.keyboard_selected = false;
        true
    }

    fn row_at(&self, (x, y): (i32, i32)) -> Option<usize> {
        if self.pending
            || self.status().is_some()
            || !(12..W - 14).contains(&x)
            || !(BODY..BODY + VISIBLE as i32 * ROW).contains(&y)
        {
            return None;
        }
        let index = self.top + ((y - BODY) / ROW) as usize;
        (index < self.len()).then_some(index)
    }

    fn move_to(&mut self, index: usize) {
        self.selected = index.min(self.len().saturating_sub(1));
        self.top = self
            .top
            .min(self.selected)
            .max((self.selected + 1).saturating_sub(VISIBLE));
    }
    fn status(&self) -> Option<&str> {
        if !self.notice.is_empty() {
            return Some(&self.notice);
        }
        if !self.tools.is_empty() {
            return None;
        }
        if let Some(mode) = &self.mode {
            if mode.code == "?" {
                return Some("No matching tool or website.");
            }
            if mode.web
                || self.body().is_empty()
                    && !matches!(mode.code.as_str(), "clip:" | "fav:" | "recent:")
            {
                return None;
            }
        }
        if !self.pending && self.page.upgrade {
            return Some("Choose Refresh index once to enable size and date filters.");
        }
        if self
            .input
            .to_ascii_lowercase()
            .trim_start()
            .starts_with("clip:")
        {
            return Some("No matching clipboard text in this session.");
        }
        if self.input.trim().is_empty() && self.page.hits.is_empty() {
            if self.refresh.is_some() {
                return Some("Refreshing the index…  You can still search.");
            }
            if self.page.missed {
                return Some("Some changes were missed. Use the menu to refresh the index.");
            }
        } else if self.page.hits.is_empty() && !self.pending {
            return Some(match Scope::split(&self.input) {
                (Scope::Favorites, "") => {
                    "No favorites yet. Click a star or press Ctrl+D on a result."
                }
                (Scope::Recent, "") => "Items you open with Needle will appear here.",
                (Scope::Favorites, _) => "No matching favorites.",
                (Scope::Recent, _) => "No matching recent items.",
                _ => "No matches. Try a shorter name or refresh the index.",
            });
        }
        None
    }
    fn height(&self) -> i32 {
        let rows = if self.status().is_some() {
            1
        } else {
            self.len().min(VISIBLE)
        };
        if rows == 0 {
            HEADER
        } else {
            BODY + rows as i32 * ROW + 11
        }
    }
    fn selected_website(&self) -> Option<String> {
        if !self.mode.as_ref().is_some_and(modes::Mode::web_picker) {
            return None;
        }
        let index = self.tools.get(self.selected)?.provider?;
        let site = self.prefs.web.get(index)?;
        (self.selected != 0).then(|| format!("{}{}", modes::gesture(&site.key), self.body()))
    }
    fn completion(&self) -> Option<String> {
        let query = self.input.trim_start();
        let typed = if self.literal_bang() {
            query
        } else {
            filters::name_part(Scope::split(query).1)
        };
        if self.pending || typed.is_empty() {
            return None;
        }
        let (path, dir) = self.page.hits.get(self.selected)?;
        let name = display_name(path, *dir);
        let prefix = name.get(..typed.len())?;
        (name.len() > typed.len() && prefix.to_lowercase() == typed.to_lowercase())
            .then(|| format!("{}{name}", &query[..query.len() - typed.len()]))
    }
    fn save_history(&mut self) {
        self.history_error = self.history.save().is_err();
    }

    fn can_act(&self, hwnd: HWND) -> bool {
        // The edit control can be one message ahead of EDITED. Never open or
        // star a previous result while the user is typing over the home list.
        !self.pending
            && self.status().is_none()
            && self.body() == read_query(unsafe { GetDlgItem(hwnd, 1) })
    }

    fn toggle_favorite(&mut self, hwnd: HWND) {
        if !self.can_act(hwnd) {
            return;
        }
        if let Some(hit) = self.page.hits.get(self.selected) {
            Arc::make_mut(&mut self.history).toggle(hit);
            self.save_history();
            // Don't shuffle a normal search underneath the pointer.
            if self.input.trim().is_empty() || Scope::split(&self.input).0 == Scope::Favorites {
                unsafe {
                    PostMessageW(hwnd, EDITED, 0, 0);
                }
            }
        }
    }

    fn open(&mut self, hwnd: HWND, action: Action) {
        if !self.can_act(hwnd) {
            return;
        }
        if let Some(tool) = self.tools.get(self.selected) {
            if action != Action::Launch {
                return;
            }
            match &tool.action {
                tools::Operation::Insert(text) => set_query(hwnd, text),
                tools::Operation::Settings => unsafe {
                    PostMessageW(hwnd, CONFIGURE, 0, 0);
                },
                _ => {
                    if tool.activate(hwnd) {
                        self.finish_action(hwnd);
                        if matches!(tool.action, tools::Operation::Web(_))
                            && let Some(site) =
                                tool.provider.and_then(|index| self.prefs.web.get(index))
                        {
                            site_icons::after_open(site.host());
                        }
                    } else {
                        self.notice = "Could not complete that action.".into();
                    }
                }
            }
            return;
        }
        if let Some(hit) = self.page.hits.get(self.selected) {
            if native::open(hwnd, hit, action) {
                self.finish_action(hwnd);
                if action == Action::Launch && self.prefs.remember {
                    let query = self.engine_query().into_owned();
                    Arc::make_mut(&mut self.history).record(&query, hit);
                    self.save_history();
                    if self.input.is_empty() {
                        unsafe {
                            PostMessageW(hwnd, EDITED, 0, 0);
                        }
                    }
                }
            } else {
                self.notice =
                    "Windows could not open this item. Refresh the index if it moved.".into();
            }
        }
    }
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: Windows invokes this on the UI thread. GWLP_USERDATA stores the memory
    // DC only while its owner lives. All events carrying app data use Rust channels.
    unsafe {
        match msg {
            WM_PAINT => {
                let mut p = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut p);
                let back = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as HDC;
                if !back.is_null() {
                    let r = p.rcPaint;
                    BitBlt(
                        dc,
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        back,
                        r.left,
                        r.top,
                        SRCCOPY,
                    );
                }
                EndPaint(hwnd, &p);
                0
            }
            WM_PRINTCLIENT => {
                let back = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as HDC;
                let mut rect = RECT::default();
                GetClientRect(hwnd, &mut rect);
                if !back.is_null() {
                    BitBlt(
                        wp as HDC,
                        0,
                        0,
                        rect.right,
                        rect.bottom,
                        back,
                        0,
                        0,
                        SRCCOPY,
                    );
                }
                0
            }
            WM_ERASEBKGND => 1,
            WM_CTLCOLOREDIT => {
                SetTextColor(wp as HDC, rgb(TEXT));
                SetBkColor(wp as HDC, rgb(BG));
                SetDCBrushColor(wp as HDC, rgb(BG));
                GetStockObject(DC_BRUSH) as isize
            }
            // Alt+F4 hides the launcher. Explicit Quit and --quit still exit.
            WM_SYSCOMMAND if wp & 0xfff0 == SC_CLOSE as usize => {
                hide(hwnd);
                0
            }
            WM_ACTIVATE if wp & 0xffff == WA_INACTIVE as usize => {
                PostMessageW(hwnd, HIDE, 0, 0);
                0
            }
            WM_SETFOCUS => {
                SetFocus(GetDlgItem(hwnd, 1));
                0
            }
            WM_COMMAND if (wp >> 16) as u32 == EN_CHANGE && !NORMALIZING.get() => {
                PostMessageW(hwnd, EDITED, 0, 0);
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

fn read_query(edit: HWND) -> String {
    unsafe {
        let mut buf = vec![0u16; GetWindowTextLengthW(edit) as usize + 1];
        let n = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

thread_local! {
    static NORMALIZING:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
    static REPLACED:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
}
fn write_body(edit: HWND, body: &str) {
    unsafe {
        NORMALIZING.set(true);
        SetWindowTextW(edit, wide(body).as_ptr());
        NORMALIZING.set(false);
        SendMessageW(edit, EM_SETSEL, body.encode_utf16().count(), -1);
    }
}
fn set_query(hwnd: HWND, value: &str) {
    unsafe {
        let edit = GetDlgItem(hwnd, 1);
        SetWindowTextW(edit, wide(value).as_ptr());
        SendMessageW(edit, EM_SETSEL, value.encode_utf16().count(), -1);
        SetFocus(edit);
    }
}
// The native edit field and the active mode survive a hide. There is no
// second copy of the draft and nothing to restore from disk.
fn hide(hwnd: HWND) {
    unsafe {
        ShowWindow(hwnd, SW_HIDE);
    }
}

fn pointer_position(lp: LPARAM, dpi: i32) -> (i32, i32) {
    let logical = |n: i16| (n as i32 * 96).div_euclid(dpi);
    (logical(lp as i16), logical((lp >> 16) as i16))
}

fn present(hwnd: HWND, canvas: &Canvas, view: &View) {
    let area = native::monitor();
    let x = area.left + (area.right - area.left - canvas.s(W)) / 2;
    let offset = ((area.bottom - area.top) / 5)
        .min(area.bottom - area.top - canvas.s(H))
        .max(0);
    unsafe {
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            area.top + offset,
            canvas.s(W),
            canvas.s(view.height()),
            SWP_SHOWWINDOW,
        );
        SetForegroundWindow(hwnd);
        let edit = GetDlgItem(hwnd, 1);
        SetFocus(edit);
        SendMessageW(edit, EM_SETSEL, 0, -1);
        if view.tools.is_empty() && (!view.input.is_empty() || !view.page.hits.is_empty()) {
            // Recheck local results, including searches which previously had no hits.
            PostMessageW(hwnd, EDITED, 0, 0);
        }
    }
}

fn run() -> Result<()> {
    if std::env::args().nth(1).as_deref() == Some("--quit") {
        return native::quit();
    }
    let background = std::env::args().any(|s| s == "--background");
    let configure = std::env::args().any(|s| s == "--settings");
    let Some(_instance) = Instance::claim(background, configure)? else {
        return Ok(());
    };
    let home = needle::data_dir()?;
    let _com = Com::init();
    let mut prefs = Preferences::load(&home).context("Check the Needle settings.json file.")?;
    let setup = !home.join("CURRENT").exists();
    // SAFETY: HWNDs, the back buffer and the native edit control live on this thread.
    // All notification payloads are channel messages, never pointers to another thread.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        if setup {
            if background {
                return Ok(());
            }
            let Some(saved) = settings::show(null_mut(), &home, &prefs, None, false)? else {
                return Ok(());
            };
            prefs = saved.prefs;
        }
        index::current(&home)?;
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(proc),
            hInstance: instance,
            hIcon: LoadIconW(instance, 101usize as _),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: CLASS,
            ..Default::default()
        };
        ensure!(
            RegisterClassW(&class) != 0,
            "Could not register the search window"
        );
        let area = native::monitor();
        let dpi = (GetDpiForSystem() as i32)
            .min((area.bottom - area.top - 8) * 96 / H)
            .min((area.right - area.left - 12) * 96 / W)
            .max(64);
        let s = |n| scale(n, dpi);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            CLASS,
            w!("Needle"),
            WS_POPUP | WS_CLIPCHILDREN,
            area.left,
            area.top,
            s(W),
            s(HEADER),
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        ensure!(!hwnd.is_null(), "Could not create the search window");
        LIGHT.set(prefs.light);
        for (attribute, value) in [
            (DWMWA_USE_IMMERSIVE_DARK_MODE, i32::from(!prefs.light)),
            (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND),
        ] {
            DwmSetWindowAttribute(hwnd, attribute as u32, (&value as *const i32).cast(), 4);
        }
        let canvas = Canvas::new(hwnd, dpi);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, canvas.dc as isize);
        let edit = CreateWindowExW(
            0,
            w!("EDIT"),
            null(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32,
            s(64),
            s(16),
            s(EMPTY_EDIT_WIDTH),
            s(26),
            hwnd,
            1usize as HMENU,
            instance,
            null(),
        );
        ensure!(!edit.is_null(), "Could not create the search field");
        SendMessageW(edit, WM_SETFONT, canvas.fonts[3] as usize, 1);
        SendMessageW(
            edit,
            EM_SETMARGINS,
            (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
            0,
        );
        SendMessageW(edit, EM_LIMITTEXT, 1024, 0);
        paint::install(edit);
        let mut binding = Binding::new(hwnd, prefs.shortcut);
        let window = hwnd as usize;
        let (queries, requests) = mpsc::channel();
        let (replies, pages) = mpsc::channel();
        let (art, fetch) = mpsc::channel();
        let (bitmaps, images) = mpsc::channel();
        std::thread::spawn(move || load_icons(window, fetch, bitmaps));
        let worker = std::thread::spawn(move || {
            if let Err(e) = engine(window, requests, replies.clone()) {
                let _ = replies.send(Err(e));
                PostMessageW(window as HWND, COMPLETE, 0, 0);
            }
        });
        let history = History::load(&home);
        let mut view = View {
            binding: binding.shortcut.map(Shortcut::label),
            prefs,
            history_error: history.is_err(),
            history: Arc::new(history.unwrap_or_default()),
            ..View::default()
        };
        let mut updater = updates::Updater::default();
        if !view.clips.listen(hwnd, view.prefs.clipboard) {
            view.prefs.clipboard = false;
        }
        canvas.draw(&view);
        paint::hint(edit, &view);
        if !background {
            present(hwnd, &canvas, &view);
        }
        PostMessageW(hwnd, EDITED, 0, 0);
        if !setup && (configure || binding.shortcut.is_none() && !background) {
            PostMessageW(hwnd, CONFIGURE, 0, 0);
        }
        let mut maintenance = Maintenance::new(&home, setup);
        SetTimer(hwnd, 2, 30000, None);
        let mut msg = MSG::default();
        let mut height = HEADER;
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            match msg.message {
                WM_HOTKEY if msg.wParam == binding.id as usize => {
                    if IsWindowVisible(hwnd) != 0 {
                        hide(hwnd);
                    } else {
                        present(hwnd, &canvas, &view);
                    }
                }
                HIDE => {
                    view.pressed = None;
                    view.pointer = None;
                    if GetForegroundWindow() != hwnd {
                        hide(hwnd);
                    }
                }
                SHOW => present(hwnd, &canvas, &view),
                CHOOSE_FILTER => {
                    if IsWindowVisible(hwnd) == 0 {
                        present(hwnd, &canvas, &view);
                    }
                    if let Some((query, caret)) = native::filter_menu(
                        hwnd,
                        if view.mode.as_ref().is_some_and(|m| m.web || m.code == "?") {
                            view.body()
                        } else {
                            &view.input
                        },
                        s(HEADER),
                        &view.prefs,
                    ) {
                        SetWindowTextW(edit, wide(&query).as_ptr());
                        SetFocus(edit);
                        SendMessageW(edit, EM_SETSEL, caret, caret as isize);
                    }
                }
                MISSED => view.page.missed = true,
                CONFIGURE => {
                    hide(hwnd);
                    match settings::show(
                        hwnd,
                        &home,
                        &view.prefs,
                        binding.shortcut,
                        view.refresh.is_some(),
                    ) {
                        Ok(Some(saved)) => {
                            // Don't silently redirect an existing web draft to another site.
                            if view.mode.as_ref().is_some_and(|mode| mode.web)
                                && view.prefs.web != saved.prefs.web
                            {
                                view.remove_mode(hwnd);
                            }
                            view.prefs = saved.prefs;
                            LIGHT.set(view.prefs.light);
                            let dark = i32::from(!view.prefs.light);
                            DwmSetWindowAttribute(
                                hwnd,
                                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                                (&dark as *const i32).cast(),
                                4,
                            );
                            if !view.clips.listen(hwnd, view.prefs.clipboard) {
                                view.prefs.clipboard = false;
                                MessageBoxW(
                                    hwnd,
                                    w!("Could not start clipboard history."),
                                    w!("Needle"),
                                    MB_ICONWARNING,
                                );
                            }
                            binding.change(hwnd, view.prefs.shortcut);
                            view.binding = binding.shortcut.map(Shortcut::label);
                            if let Some(child) = saved.build {
                                view.refresh = Some(child);
                                SetTimer(hwnd, 1, 1000, None);
                            }
                            PostMessageW(hwnd, EDITED, 0, 0);
                        }
                        Ok(None) => {}
                        Err(e) => {
                            MessageBoxW(
                                hwnd,
                                wide(&format!("{e:#}")).as_ptr(),
                                w!("Needle settings"),
                                MB_ICONWARNING,
                            );
                        }
                    }
                    present(hwnd, &canvas, &view);
                }
                WM_CLIPBOARDUPDATE => {
                    view.clips.update(hwnd);
                    if view
                        .input
                        .trim_start()
                        .to_ascii_lowercase()
                        .starts_with("clip:")
                    {
                        PostMessageW(hwnd, EDITED, 0, 0);
                    }
                    continue;
                }
                MENU => match native::menu(hwnd, &view) {
                    HELP => set_query(hwnd, "?"),
                    CHECK_UPDATES => {
                        if !updater.check(&home, true) {
                            view.notice = "Could not start the update check.".into();
                        }
                    }
                    CLEAR_CLIPS => {
                        view.clips.items.clear();
                        PostMessageW(hwnd, EDITED, 0, 0);
                    }
                    SETTINGS => {
                        PostMessageW(hwnd, CONFIGURE, 0, 0);
                    }
                    FILTER_MENU => {
                        PostMessageW(hwnd, CHOOSE_FILTER, 0, 0);
                    }
                    FAVORITE => view.toggle_favorite(hwnd),
                    CLEAR_RECENT => {
                        if MessageBoxW(
                            hwnd,
                            w!(
                                "Clear recent items and learned rankings? Your favorites will stay."
                            ),
                            w!("Needle"),
                            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
                        ) == IDYES
                        {
                            Arc::make_mut(&mut view.history).clear_recent();
                            view.save_history();
                            PostMessageW(hwnd, EDITED, 0, 0);
                        }
                    }
                    QUIT => {
                        DestroyWindow(hwnd);
                        continue;
                    }
                    REFRESH if view.refresh.is_none() => match indexer(None) {
                        Ok(child) => {
                            view.refresh = Some(child);
                            SetTimer(hwnd, 1, 1000, None);
                        }
                        Err(_) => view.notice = "Could not start the indexer.".into(),
                    },
                    _ => {}
                },
                EDITED => {
                    // Keep an arrow-key choice while typing in the same picker.
                    // A new query or incidental mouse hover should start at the default.
                    view.keyboard_selected = view.keyboard_selected
                        && !REPLACED.get()
                        && view.mode.as_ref().is_some_and(modes::Mode::web_picker);
                    view.read_input(edit, &canvas);
                    view.pending = true;
                    view.notice.clear();
                    view.tools.clear();
                    if view.input.is_empty() && !view.page.query.is_empty() {
                        view.page.hits.clear();
                        view.icons.clear();
                    }
                    let blank_scope = view.mode.as_ref().is_some_and(|m| {
                        !m.web
                            && !matches!(
                                m.code.as_str(),
                                "fav:" | "recent:" | "?" | "cmd:" | "clip:"
                            )
                            && view.body().is_empty()
                    });
                    let local = if blank_scope {
                        Some(vec![])
                    } else if view.literal {
                        None
                    } else {
                        tools::results(&view.input, &view.prefs, &view.clips.items)
                    };
                    if let Some(rows) = local {
                        view.tools = rows;
                        view.pending = false;
                        view.page.hits.clear();
                        view.page.similar = false;
                        view.page.upgrade = false;
                        view.page.query = view.input.clone();
                        view.generation += 1;
                        view.icons.clear();
                        view.icon_range = 0..0;
                        if !view.keyboard_selected {
                            view.move_to(0);
                        }
                    } else if queries
                        .send(Request {
                            fuzzy: view.prefs.fuzzy,
                            alias: tools::alias(&view.prefs.aliases, &view.input),
                            term: view.engine_query().into_owned(),
                            history: view.history.clone(),
                        })
                        .is_err()
                    {
                        view.notice = "Index unavailable. Reopen Needle.".into();
                    }
                }
                COMPLETE => {
                    while let Ok(reply) = pages.try_recv() {
                        match reply {
                            Ok(page) if page.query == view.engine_query() => {
                                if !page.query.is_empty() {
                                    view.last_elapsed = page.elapsed;
                                }
                                view.page = page;
                                view.pending = false;
                                view.move_to(0);
                                view.notice.clear();
                                view.generation += 1;
                                view.icons.clear();
                                view.icon_range = 0..0;
                            }
                            Err(e) => {
                                view.notice = format!("{e:#}");
                                view.pending = false;
                            }
                            _ => {}
                        }
                    }
                }
                ICONS => {
                    while let Ok((generation, icons)) = images.try_recv() {
                        if generation == view.generation {
                            view.icons = icons;
                        }
                    }
                }
                WM_SYSKEYDOWN | WM_KEYDOWN if msg.wParam == VK_F10 as usize => {
                    if msg.lParam & (1 << 30) == 0 {
                        PostMessageW(hwnd, MENU, 0, 0);
                    }
                }
                WM_KEYDOWN => {
                    let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
                    let shift = GetKeyState(VK_SHIFT as i32) < 0;
                    match msg.wParam as u16 {
                        VK_BACK
                            if view.mode.is_some()
                                && SendMessageW(
                                    edit,
                                    windows_sys::Win32::UI::Controls::EM_GETSEL,
                                    0,
                                    0,
                                ) == 0 =>
                        {
                            view.remove_mode(hwnd)
                        }
                        VK_ESCAPE => hide(hwnd),
                        VK_C if ctrl && GetKeyState(VK_MENU as i32) >= 0 => {
                            let range = SendMessageW(
                                edit,
                                windows_sys::Win32::UI::Controls::EM_GETSEL,
                                0,
                                0,
                            ) as u32;
                            if range & 65535 != range >> 16 {
                                SendMessageW(edit, WM_COPY, 0, 0);
                            } else {
                                view.copy(hwnd);
                            }
                        }
                        VK_F3 => view.preview(hwnd),
                        VK_SPACE
                            if !ctrl
                                && (view.keyboard_selected || view.input.is_empty())
                                && !view.page.hits.is_empty() =>
                        {
                            if msg.lParam & (1 << 30) == 0 {
                                view.preview(hwnd);
                            }
                        }
                        VK_D if ctrl && GetKeyState(VK_MENU as i32) >= 0 => {
                            if msg.lParam & (1 << 30) == 0 {
                                view.toggle_favorite(hwnd)
                            }
                        }
                        VK_OEM_COMMA if ctrl => {
                            PostMessageW(hwnd, CONFIGURE, 0, 0);
                        }
                        VK_F1 => {
                            PostMessageW(hwnd, CHOOSE_FILTER, 0, 0);
                        }
                        VK_UP => {
                            view.move_to(view.selected.saturating_sub(1));
                            view.keyboard_selected = true;
                        }
                        VK_DOWN => {
                            view.move_to(view.selected + 1);
                            view.keyboard_selected = true;
                        }
                        VK_RETURN => view.open(
                            hwnd,
                            if ctrl && shift {
                                Action::Terminal
                            } else if ctrl {
                                Action::Reveal
                            } else {
                                Action::Launch
                            },
                        ),
                        VK_TAB => {
                            if let Some(query) = view.selected_website() {
                                if view.can_act(hwnd) {
                                    set_query(hwnd, &query);
                                }
                            } else if let Some(name) = view.completion() {
                                let body = view
                                    .mode
                                    .as_ref()
                                    .and_then(|m| name.strip_prefix(&m.code))
                                    .unwrap_or(&name);
                                write_body(edit, body);
                                PostMessageW(hwnd, EDITED, 0, 0);
                            }
                        }
                        VK_A if ctrl => {
                            SendMessageW(edit, EM_SETSEL, 0, -1);
                        }
                        _ => {
                            TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                            continue;
                        }
                    }
                }
                WM_MOUSEWHEEL => {
                    if ((msg.wParam >> 16) as i16) < 0 {
                        view.move_to(view.selected + 1);
                    } else {
                        view.move_to(view.selected.saturating_sub(1));
                    }
                }
                WM_MOUSEMOVE if msg.hwnd == hwnd => {
                    let point = pointer_position(msg.lParam, dpi);
                    if header_button(point).is_some() {
                        SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                        if view.pointer.and_then(header_button).is_none() {
                            let mut tracking = TRACKMOUSEEVENT {
                                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            TrackMouseEvent(&mut tracking);
                        }
                    }
                    if !view.hover(point) {
                        continue;
                    }
                }
                WM_MOUSELEAVE if msg.hwnd == hwnd => {
                    if view.pointer.take().and_then(header_button).is_none() {
                        continue;
                    }
                }
                WM_MOUSEMOVE if msg.hwnd == edit => {
                    let hot = view.pointer.take().and_then(header_button);
                    DispatchMessageW(&msg);
                    if hot.is_none() {
                        continue;
                    }
                }
                WM_LBUTTONUP if msg.hwnd == hwnd && view.pressed.is_some() => {
                    let target = view.pressed.take();
                    ReleaseCapture();
                    if let Some(command) = header_button(pointer_position(msg.lParam, dpi))
                        && target == Some(command)
                    {
                        view.pointer = None;
                        PostMessageW(hwnd, command, 0, 0);
                    }
                }
                WM_RBUTTONUP if msg.hwnd == hwnd => {
                    if let Some(n) = view.row_at(pointer_position(msg.lParam, dpi))
                        && let Some(hit) = view.page.hits.get(n)
                    {
                        let favorite = view.history.is_favorite(hit);
                        view.move_to(n);
                        match native::context_menu(hwnd, favorite) {
                            OPEN_HIT => view.open(hwnd, Action::Launch),
                            REVEAL => view.open(hwnd, Action::Reveal),
                            TERMINAL => view.open(hwnd, Action::Terminal),
                            COPY_PATH => view.copy(hwnd),
                            PREVIEW => view.preview(hwnd),
                            FAVORITE => view.toggle_favorite(hwnd),
                            _ => {}
                        }
                    }
                }
                WM_LBUTTONDOWN if msg.hwnd == hwnd => {
                    let (x, y) = pointer_position(msg.lParam, dpi);
                    if let Some(command) = header_button((x, y)) {
                        view.pointer = Some((x, y));
                        view.pressed = Some(command);
                        SetCapture(hwnd);
                    } else if y < HEADER && view.mode.is_some() && (56..=view.chip_end).contains(&x)
                    {
                        view.remove_mode(hwnd);
                    } else if y < HEADER && x < 60 {
                        PostMessageW(hwnd, CHOOSE_FILTER, 0, 0);
                    } else if let Some(n) = view.row_at((x, y)) {
                        let action = if !view.tools.is_empty() {
                            Some(Action::Launch)
                        } else if (STAR..STAR + 41).contains(&x)
                            && (n == view.selected || view.history.is_favorite(&view.page.hits[n]))
                        {
                            None
                        } else if n == view.selected && (W - 105..W - 64).contains(&x) {
                            Some(Action::Reveal)
                        } else if n == view.selected && (W - 59..W - 17).contains(&x) {
                            Some(Action::Terminal)
                        } else {
                            Some(Action::Launch)
                        };
                        view.move_to(n);
                        if let Some(action) = action {
                            view.open(hwnd, action);
                        } else {
                            view.toggle_favorite(hwnd);
                        }
                    } else {
                        SetFocus(edit);
                    }
                }
                WM_TIMER if msg.wParam == 2 => {
                    if view.prefs.check_updates
                        && view.refresh.is_none()
                        && IsWindowVisible(hwnd) == 0
                    {
                        updater.check(&home, false);
                    }
                    if view.prefs.automatic
                        && view.refresh.is_none()
                        && IsWindowVisible(hwnd) == 0
                        && maintenance.ready(view.page.missed, view.page.count)
                        && preferences::system_idle()
                    {
                        maintenance.attempted();
                        if let Ok(child) = indexer(None) {
                            view.refresh = Some(child);
                            SetTimer(hwnd, 1, 1000, None);
                        }
                    }
                    continue;
                }
                WM_TIMER if msg.wParam == 1 => {
                    if let Some(child) = &mut view.refresh
                        && let Ok(Some(status)) = child.try_wait()
                    {
                        KillTimer(hwnd, 1);
                        view.refresh = None;
                        if status.success() {
                            maintenance.finished();
                            PostMessageW(hwnd, EDITED, 0, 0);
                        } else {
                            view.notice =
                                "Refresh failed. The previous index is still available.".into();
                        }
                    }
                }
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                    continue;
                }
            }
            view.request_icons(&art);
            canvas.draw(&view);
            if height != view.height() {
                height = view.height();
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    0,
                    0,
                    s(W),
                    s(height),
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            paint::hint(edit, &view);
            InvalidateRect(hwnd, null(), 0);
        }
        view.clips.listen(hwnd, false);
        drop(queries);
        drop(art);
        worker
            .join()
            .map_err(|_| anyhow::anyhow!("Search thread failed"))?;
    }
    Ok(())
}
fn main() {
    let arg = std::env::args().nth(1);
    if matches!(
        arg.as_deref(),
        Some("--enable-startup" | "--disable-startup")
    ) {
        if preferences::set_startup(arg.as_deref() == Some("--enable-startup")).is_err() {
            std::process::exit(1);
        }
        return;
    }
    if matches!(arg.as_deref(), Some("index" | "refresh")) {
        if needle::cli().is_err() {
            std::process::exit(1);
        }
        return;
    }
    if let Err(err) = run() {
        // SAFETY: both wide strings remain valid through the call.
        unsafe {
            MessageBoxW(
                null_mut(),
                wide(&format!("{err:#}")).as_ptr(),
                w!("Needle"),
                MB_ICONERROR,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_paints_a_gold_star_for_the_selected_favorite() {
        let mut view = results();
        view.input.clear();
        Arc::make_mut(&mut view.history).toggle(&view.page.hits[0]);
        let canvas = Canvas::new(null_mut(), 120);
        canvas.draw(&view);
        let gold = (canvas.s(STAR)..canvas.s(STAR + 38))
            .flat_map(|x| (canvas.s(BODY)..canvas.s(BODY + ROW)).map(move |y| (x, y)))
            .filter(|&(x, y)| unsafe { GetPixel(canvas.dc, x, y) == rgb(0xFFCE62) })
            .count();
        assert!(
            gold > 30,
            "Expected a filled star, found {gold} gold pixels"
        );
    }

    fn results() -> View {
        let mut view = View {
            input: "path".into(),
            ..View::default()
        };
        view.page.hits = (0..10)
            .map(|i| (PathBuf::from(format!(r"C:\Root{i}\Path {i}")), true))
            .collect();
        view
    }

    #[test]
    fn remapped_folder_shortcut_preserves_bang_in_filenames() {
        let mut v = results();
        v.prefs.search_keys[0] = "#".into();
        v.input = "!Ex".into();
        v.page.hits[0] = (PathBuf::from(r"C:\Root\!Example.txt"), false);
        assert_eq!(v.engine_query(), "\"!\"Ex");
        assert_eq!(v.completion().as_deref(), Some("!Example.txt"));
        v.mode = modes::Mode::start("#Ex", &v.prefs).map(|(m, _)| m);
        assert_eq!(v.engine_query(), "!Ex");
    }

    #[test]
    fn tab_preserves_search_filters() {
        let mut view = results();
        for (input, want) in [
            ("!pa", "!Path 0"),
            ("! pa", "! Path 0"),
            ("folder:Pa", "folder:Path 0"),
            ("doc:pa", "doc:Path 0"),
            ("ext:txt pa", "ext:txt Path 0"),
            ("*.pdf pa", "*.pdf Path 0"),
            ("fav:pa", "fav:Path 0"),
            ("recent: ! pa", "recent: ! Path 0"),
        ] {
            view.input = input.into();
            assert_eq!(view.completion().as_deref(), Some(want));
        }
        view.input = "!".into();
        assert!(view.completion().is_none());
    }

    #[test]
    fn picker_tab_preserves_body_for_custom_word_shortcuts() {
        let mut view = results();
        view.prefs.web[2].key = "video".into();
        view.input = "@c++ and rust".into();
        view.mode = modes::Mode::start(&view.input, &view.prefs).map(|(m, _)| m);
        view.tools = tools::results(&view.input, &view.prefs, &[]).unwrap();
        view.page.hits.clear();
        assert!(view.selected_website().is_none());
        view.move_to(2);
        assert_eq!(
            view.selected_website().as_deref(),
            Some("video c++ and rust")
        );
    }

    #[test]
    fn header_buttons_have_distinct_hit_targets_and_hover() {
        let mut view = results();
        assert_eq!(header_button((BUTTON_LEFT, 11)), Some(CONFIGURE));
        assert_eq!(header_button((BUTTON_SPLIT, 44)), Some(MENU));
        assert_eq!(header_button((BUTTON_RIGHT, 40)), None);
        assert_eq!(header_button((BUTTON_SPLIT, BODY)), None);
        assert!(view.hover((BUTTON_LEFT + 6, 25)));
        assert!(!view.hover((BUTTON_LEFT + 7, 25)));
        assert!(view.hover((BUTTON_SPLIT + 7, 25)));
        assert!(view.hover((BUTTON_SPLIT + 7, BODY + 3)));
    }

    #[test]
    fn home_supports_mouse_selection_and_loads_only_nearby_icons() {
        let mut view = results();
        view.input.clear();
        assert_eq!(view.height(), H);
        assert!(view.hover((STAR + 20, BODY + ROW + 10)));
        assert_eq!(view.selected, 1);
        assert!(view.completion().is_none());
        view.page.hits = view.page.hits.into_iter().cycle().take(120).collect();
        let (art, fetch) = mpsc::channel();
        view.request_icons(&art);
        assert_eq!(fetch.try_recv().unwrap().1.len(), 2 * VISIBLE);
        view.move_to(55);
        view.request_icons(&art);
        assert_eq!(fetch.try_recv().unwrap().1.len(), 3 * VISIBLE);
        assert!(view.icon_range.contains(&view.selected));
        view.move_to(56);
        view.request_icons(&art);
        assert!(fetch.try_recv().is_err());
    }

    #[test]
    fn moving_from_fourth_to_second_selects_the_hovered_path() {
        let mut view = results();
        view.move_to(3);
        let second = (158, BODY + ROW + 32);
        assert!(view.hover(second));
        assert_eq!(view.selected, 1);
        assert_eq!(view.completion().as_deref(), Some("Path 1"));
        assert_eq!(
            view.page.hits[view.selected].0,
            PathBuf::from(r"C:\Root1\Path 1")
        );
        assert!(!view.hover((W - 43, second.1)));
        // A keyboard or scroll change remains in effect through a stationary mouse event.
        view.move_to(4);
        assert!(!view.hover((W - 43, second.1)));
        assert_eq!(view.selected, 4);
        assert!(view.hover((W - 42, second.1)));
        assert_eq!(view.selected, 1);
    }

    #[test]
    fn hover_respects_scroll_offset_scale_and_list_bounds() {
        let mut view = results();
        view.move_to(9);
        assert_eq!(view.top, 4);
        for dpi in [96, 120, 144, 192] {
            let point = pointer_position(
                ((scale(BODY + ROW + 20, dpi) as isize) << 16) | scale(80, dpi) as isize,
                dpi,
            );
            assert_eq!(view.row_at(point), Some(5));
        }
        assert!(view.hover((80, BODY + ROW + 20)));
        assert_eq!(view.selected, 5);
        for point in [
            (100, HEADER - 1),
            (100, BODY - 1),
            (W - 6, BODY + 5),
            (100, H - 5),
        ] {
            assert!(!view.hover(point));
        }
        view.pending = true;
        assert!(!view.hover((80, BODY + 5)));
        view.pending = false;
        view.notice = "Unavailable".into();
        assert!(!view.hover((80, BODY + 10)));
        assert_eq!(view.selected, 5);
    }
}
