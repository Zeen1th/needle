//! Native modal dialog. The controls and folder picker exist only while in use.
use super::*;
use preferences::*;
use std::{cell::RefCell, path::Path};
use windows_sys::Win32::{
    System::Com::CoTaskMemFree,
    UI::{Controls::*, Shell::*},
};

const FOLDERS: i32 = 120;
const EXCLUDED: i32 = 130;
const MODS: i32 = 140;
const KEY: i32 = 141;
const START: i32 = 150;
const REMEMBER: i32 = 151;
const AUTOMATIC: i32 = 152;
const STATUS: i32 = 153;
const PROGRESS: i32 = 154;
const IGNORE: i32 = 155;
const LIGHT: i32 = 156;
const FUZZY: i32 = 157;
const CLIPS: i32 = 158;
const UPDATES: i32 = 159;
const CUSTOM: i32 = 160;

struct Dialog<'a> {
    home: &'a Path,
    prefs: Preferences,
    bound: Option<Shortcut>,
    original: Option<Locations>,
    locations: Locations,
    startup: Option<bool>,
    busy: bool,
    build: Option<Child>,
}

pub struct Saved {
    pub prefs: Preferences,
    pub build: Option<Child>,
}

pub fn show(
    owner: HWND,
    home: &Path,
    prefs: &Preferences,
    bound: Option<Shortcut>,
    busy: bool,
) -> Result<Option<Saved>> {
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
    locations.excluded.retain(|p| p.is_absolute());
    let state = RefCell::new(Dialog {
        home,
        prefs: prefs.clone(),
        locations,
        bound,
        original,
        busy,
        build: None,
        startup: if std::env::var_os("NEEDLE_HOME").is_some() {
            None
        } else {
            startup_enabled().ok()
        },
    });
    // SAFETY: DialogBoxParamW runs a nested loop synchronously. No pointer to
    // the borrowed dialog state is retained beyond destruction of the dialog.
    let result = unsafe {
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_PROGRESS_CLASS,
        });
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

fn label(hwnd: HWND, id: i32, text: &str) {
    unsafe {
        SetDlgItemTextW(hwnd, id, wide(text).as_ptr());
    }
}
fn enable(hwnd: HWND, id: i32, on: bool) {
    unsafe {
        EnableWindow(GetDlgItem(hwnd, id), on as i32);
    }
}
fn send(hwnd: HWND, id: i32, msg: u32, wp: usize, lp: isize) -> isize {
    unsafe { SendDlgItemMessageW(hwnd, id, msg, wp, lp) }
}
fn selected(hwnd: HWND, id: i32) -> Option<usize> {
    usize::try_from(send(hwnd, id, LB_GETCURSEL, 0, 0)).ok()
}
fn set_shortcut(hwnd: HWND, shortcut: Shortcut) {
    let m = MODIFIERS
        .iter()
        .position(|p| p.0 == shortcut.0)
        .unwrap_or(0);
    let k = keys().position(|vk| vk == shortcut.1).unwrap_or(0);
    send(hwnd, MODS, CB_SETCURSEL, m, 0);
    send(hwnd, KEY, CB_SETCURSEL, k, 0);
}

impl Dialog<'_> {
    fn list(&self, hwnd: HWND, id: i32, select: usize) {
        let rows = if id == FOLDERS {
            &self.locations.roots
        } else {
            &self.locations.excluded
        };
        send(hwnd, id, LB_RESETCONTENT, 0, 0);
        let mut width = 0;
        unsafe {
            let list = GetDlgItem(hwnd, id);
            let dc = GetDC(list);
            let old = SelectObject(dc, SendMessageW(list, WM_GETFONT, 0, 0) as HFONT);
            for row in rows {
                let text = wide(&row.to_string_lossy());
                send(hwnd, id, LB_ADDSTRING, 0, text.as_ptr() as isize);
                let mut size = SIZE::default();
                GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32 - 1, &mut size);
                width = width.max(size.cx + 10);
            }
            SelectObject(dc, old);
            ReleaseDC(list, dc);
        }
        send(hwnd, id, LB_SETHORIZONTALEXTENT, width as usize, 0);
        send(
            hwnd,
            id,
            LB_SETCURSEL,
            select.min(rows.len().saturating_sub(1)),
            0,
        );
        enable(hwnd, id + 1, !self.busy);
        enable(hwnd, id + 2, !self.busy && !rows.is_empty());
    }
    fn init(&self, hwnd: HWND) {
        unsafe {
            let icon = LoadIconW(GetModuleHandleW(null()), 101usize as _);
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, icon as isize);
            if self.original.is_none() {
                SetWindowTextW(hwnd, w!("Set up Needle"));
                label(hwnd, 111, "Where should Needle search?");
                label(
                    hwnd,
                    112,
                    "Start with your user folder or choose your own locations.",
                );
                label(hwnd, IDOK, "Build index");
                label(
                    hwnd,
                    STATUS,
                    "Needle indexes names, paths, sizes and modification dates.",
                );
            } else if self.busy {
                label(
                    hwnd,
                    STATUS,
                    "Indexing is in progress. Locations can be changed when it finishes.",
                );
            } else if self.bound != Some(self.prefs.shortcut) {
                label(
                    hwnd,
                    STATUS,
                    "The saved shortcut is unavailable. Choose a different shortcut.",
                );
            }
            ShowWindow(GetDlgItem(hwnd, PROGRESS), SW_HIDE);
            for &(_, name) in MODIFIERS {
                send(hwnd, MODS, CB_ADDSTRING, 0, wide(name).as_ptr() as isize);
            }
            for vk in keys() {
                send(
                    hwnd,
                    KEY,
                    CB_ADDSTRING,
                    0,
                    wide(&key_name(vk)).as_ptr() as isize,
                );
            }
            set_shortcut(hwnd, self.prefs.shortcut);
            for (id, on) in [
                (START, self.startup.unwrap_or(false)),
                (AUTOMATIC, self.prefs.automatic),
                (LIGHT, self.prefs.light),
                (FUZZY, self.prefs.fuzzy),
                (CLIPS, self.prefs.clipboard),
                (UPDATES, self.prefs.check_updates),
                (REMEMBER, self.prefs.remember),
            ] {
                CheckDlgButton(hwnd, id, on as u32);
            }
            if let Some(orig) = &self.original {
                label(
                    hwnd,
                    IGNORE,
                    &orig
                        .excluded
                        .iter()
                        .filter(|p| !p.is_absolute())
                        .filter_map(|p| p.to_str())
                        .collect::<Vec<_>>()
                        .join("; "),
                );
            }
            enable(hwnd, IGNORE, !self.busy);
            enable(hwnd, START, self.startup.is_some());
        }
        self.list(hwnd, FOLDERS, 0);
        self.list(hwnd, EXCLUDED, 0);
    }

    fn save(&mut self, hwnd: HWND) -> Result<()> {
        let mut locations = self.locations.clone();
        let names = read_query(unsafe { GetDlgItem(hwnd, IGNORE) });
        for name in names.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            ensure!(
                needle::locations::valid_rule(name),
                "Ignore rules accept a name or *.extension. Separate rules with semicolons."
            );
            locations.excluded.push(name.into());
        }
        let changed = !self.busy && self.original.as_ref() != Some(&locations);
        if changed {
            locations.validate()?;
        }
        let shortcut = Shortcut(
            MODIFIERS
                .get(send(hwnd, MODS, CB_GETCURSEL, 0, 0) as usize)
                .context("Choose a modifier")?
                .0,
            keys()
                .nth(send(hwnd, KEY, CB_GETCURSEL, 0, 0) as usize)
                .context("Choose a key")?,
        );
        if self.bound != Some(shortcut)
            && (self.original.is_none() || shortcut != self.prefs.shortcut)
        {
            ensure!(
                shortcut.register(hwnd, 94),
                "{} is already in use. Choose another shortcut.",
                shortcut.label()
            );
            unsafe {
                UnregisterHotKey(hwnd, 94);
            }
        }
        let checked = |id| unsafe { IsDlgButtonChecked(hwnd, id) == BST_CHECKED };
        let prefs = Preferences {
            shortcut,
            automatic: checked(AUTOMATIC),
            remember: checked(REMEMBER),
            light: checked(LIGHT),
            fuzzy: checked(FUZZY),
            clipboard: checked(CLIPS),
            check_updates: checked(UPDATES),
            ..self.prefs.clone()
        };
        if prefs.clipboard
            && !self.prefs.clipboard
            && unsafe {
                MessageBoxW(
                    hwnd,
                    w!(
                        "Keep the last 20 short text copies in memory until you clear them or quit? Copied text can include passwords and private messages."
                    ),
                    w!("Clipboard history"),
                    MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
                )
            } != IDYES
        {
            unsafe {
                CheckDlgButton(hwnd, CLIPS, BST_UNCHECKED);
            }
            return Ok(());
        }
        let startup = checked(START);
        if let Some(was) = self.startup
            && was != startup
        {
            set_startup(startup)?;
            self.startup = Some(startup);
        }
        prefs.save(self.home)?;
        self.prefs = prefs;
        if changed {
            self.build = Some(indexer(Some(&locations))?);
        }
        if self.original.is_some() {
            unsafe {
                EndDialog(hwnd, IDOK as isize);
            }
        } else {
            self.progress(hwnd, true);
        }
        Ok(())
    }

    fn progress(&self, hwnd: HWND, on: bool) {
        for id in [
            120, 121, 122, 130, 131, 132, 140, 141, 142, 150, 151, 152, IGNORE, LIGHT, FUZZY,
            CLIPS, UPDATES, CUSTOM, IDOK, IDCANCEL,
        ] {
            enable(hwnd, id, !on);
        }
        unsafe {
            ShowWindow(
                GetDlgItem(hwnd, PROGRESS),
                if on { SW_SHOW } else { SW_HIDE },
            );
            send(hwnd, PROGRESS, PBM_SETMARQUEE, on as usize, 35);
            if on {
                label(
                    hwnd,
                    STATUS,
                    "Indexing names and folders. Needle will open when ready.",
                );
                SetTimer(hwnd, 3, 400, None);
            } else {
                KillTimer(hwnd, 3);
                enable(hwnd, START, self.startup.is_some());
                self.list(hwnd, FOLDERS, 0);
                self.list(hwnd, EXCLUDED, 0);
                label(
                    hwnd,
                    STATUS,
                    "Indexing failed. Check free space, folder access and other builds.",
                );
            }
        }
    }

    fn message(&mut self, hwnd: HWND, msg: u32, wp: usize) -> Result<bool> {
        if msg == WM_INITDIALOG {
            self.init(hwnd);
            return Ok(true);
        }
        if msg == WM_TIMER && wp == 3 {
            if let Some(child) = self.build.as_mut()
                && let Some(status) = child.try_wait()?
            {
                self.build = None;
                if status.success() {
                    unsafe {
                        EndDialog(hwnd, IDOK as isize);
                    }
                } else {
                    self.progress(hwnd, false);
                }
            }
            return Ok(true);
        }
        let id = if msg == WM_CLOSE {
            IDCANCEL
        } else if msg == WM_COMMAND {
            (wp & 0xffff) as i32
        } else {
            return Ok(false);
        };
        if self.build.is_some() {
            return Ok(true);
        }
        match id {
            IDCANCEL => unsafe {
                EndDialog(hwnd, IDCANCEL as isize);
            },
            IDOK => self.save(hwnd)?,
            142 => set_shortcut(hwnd, PRIMARY),
            CUSTOM => unsafe {
                let fields =
                    RefCell::new((self.prefs.aliases.clone(), self.prefs.commands.clone()));
                let result = DialogBoxParamW(
                    GetModuleHandleW(null()),
                    103usize as _,
                    hwnd,
                    Some(custom_proc),
                    &fields as *const _ as isize,
                );
                if result == IDOK as isize {
                    (self.prefs.aliases, self.prefs.commands) = fields.into_inner();
                } else if result == -1 {
                    return Err(std::io::Error::last_os_error().into());
                }
            },
            121 | 131 | 122 | 132 if !self.busy => {
                let list = if id < 130 { FOLDERS } else { EXCLUDED };
                let paths = if list == FOLDERS {
                    &mut self.locations.roots
                } else {
                    &mut self.locations.excluded
                };
                let index = if id == list + 1 {
                    let Some(path) = pick_folder(hwnd) else {
                        return Ok(true);
                    };
                    if !paths.contains(&path) {
                        paths.push(path);
                    }
                    paths.len().saturating_sub(1)
                } else {
                    let Some(i) = selected(hwnd, list) else {
                        return Ok(true);
                    };
                    if i < paths.len() {
                        paths.remove(i);
                    }
                    i
                };
                self.list(hwnd, list, index);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

unsafe extern "system" fn custom_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    unsafe {
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
        }
        let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<(String, String)>;
        if p.is_null() {
            return 0;
        }
        if msg == WM_INITDIALOG {
            label(hwnd, 171, &(*p).borrow().0);
            label(hwnd, 172, &(*p).borrow().1);
            return 1;
        }
        if msg != WM_COMMAND {
            return 0;
        }
        match (wp & 65535) as i32 {
            IDCANCEL => {
                EndDialog(hwnd, IDCANCEL as isize);
            }
            IDOK => {
                let fields = (
                    read_query(GetDlgItem(hwnd, 171)),
                    read_query(GetDlgItem(hwnd, 172)),
                );
                if let Err(err) =
                    tools::validate(&fields.0, false).and_then(|_| tools::validate(&fields.1, true))
                {
                    MessageBoxW(
                        hwnd,
                        wide(&err.to_string()).as_ptr(),
                        w!("Check your shortcuts"),
                        MB_ICONWARNING,
                    );
                    return 1;
                }
                *(*p).borrow_mut() = fields;
                EndDialog(hwnd, IDOK as isize);
            }
            _ => return 0,
        }
        1
    }
}

unsafe extern "system" fn dialog_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    if !matches!(msg, WM_COMMAND | WM_INITDIALOG | WM_CLOSE | WM_TIMER) {
        return 0;
    }
    // SAFETY: show owns this state for the duration of DialogBoxParamW. Nested
    // notifications from the picker cannot take a second mutable borrow.
    unsafe {
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<Dialog>;
        if ptr.is_null() {
            return 0;
        }
        let Ok(mut state) = (*ptr).try_borrow_mut() else {
            return 0;
        };
        match state.message(hwnd, msg, wp) {
            Ok(handled) => handled as isize,
            Err(e) => {
                MessageBoxW(
                    hwnd,
                    wide(&format!("{e:#}")).as_ptr(),
                    w!("Needle settings"),
                    MB_ICONWARNING,
                );
                1
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_setup_uses_the_real_dialog_and_keeps_list_order() {
        let dir = tempfile::tempdir().unwrap();
        let state = RefCell::new(Dialog {
            home: dir.path(),
            prefs: Preferences::default(),
            bound: None,
            original: None,
            locations: Locations {
                roots: vec![PathBuf::from(r"D:\Work"), PathBuf::from(r"C:\Photos")],
                excluded: vec![PathBuf::from(r"D:\Work\Out")],
            },
            startup: None,
            busy: false,
            build: None,
        });
        // This modeless dialog uses the release template without making it visible.
        unsafe {
            InitCommonControlsEx(&INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_PROGRESS_CLASS,
            });
            let hwnd = CreateDialogParamW(
                GetModuleHandleW(null()),
                102usize as _,
                null_mut(),
                Some(dialog_proc),
                (&state as *const RefCell<Dialog>) as isize,
            );
            assert!(!hwnd.is_null(), "{:?}", std::io::Error::last_os_error());
            assert_eq!(IsWindowVisible(hwnd), 0);
            assert_eq!(read_query(GetDlgItem(hwnd, IDOK)), "Build index");
            assert_eq!(IsWindowEnabled(GetDlgItem(hwnd, START)), 0);
            assert_eq!(IsDlgButtonChecked(hwnd, AUTOMATIC), BST_CHECKED);
            assert_eq!(send(hwnd, FOLDERS, LB_GETCOUNT, 0, 0), 2);
            assert_eq!(send(hwnd, EXCLUDED, LB_GETCOUNT, 0, 0), 1);
            let mut text = [0u16; 64];
            let n = send(hwnd, FOLDERS, LB_GETTEXT, 0, text.as_mut_ptr() as isize);
            assert_eq!(String::from_utf16_lossy(&text[..n as usize]), r"D:\Work");
            SendMessageW(hwnd, WM_COMMAND, 122, 0);
            assert_eq!(
                state.borrow().locations.roots,
                [PathBuf::from(r"C:\Photos")]
            );
            assert_eq!(send(hwnd, MODS, CB_GETCURSEL, 0, 0), 0);
            set_shortcut(hwnd, FALLBACK);
            assert_eq!(send(hwnd, MODS, CB_GETCURSEL, 0, 0), 1);
            SendMessageW(hwnd, WM_COMMAND, 142, 0);
            assert_eq!(send(hwnd, MODS, CB_GETCURSEL, 0, 0), 0);
            assert_eq!(send(hwnd, KEY, CB_GETCURSEL, 0, 0), 0);
            assert!(!LoadIconW(GetModuleHandleW(null()), 101usize as _).is_null());
            DestroyWindow(hwnd);
        }
    }
}
