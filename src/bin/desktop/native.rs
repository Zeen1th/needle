use super::*;
use std::os::windows::process::CommandExt;
use windows_sys::Win32::{
    Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL},
    System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
    UI::Shell::*,
};

pub const OPEN: u32 = 1;
pub const REFRESH: u32 = 2;
pub const QUIT: u32 = 3;
pub const FILTER_MENU: u32 = 4;
pub const FAVORITE: u32 = 5;
pub const CLEAR_RECENT: u32 = 6;
pub const TRAY: u32 = WM_APP + 6;
pub const HOTKEY: i32 = 82;
pub const CLASS: *const u16 = w!("NeedleLocalSearch");

pub fn quit() -> Result<()> {
    // Use the same single-instance window and shutdown path as the tray menu.
    unsafe {
        let other = FindWindowW(CLASS, w!("Needle"));
        if !other.is_null() {
            ensure!(
                PostMessageW(other, WM_CLOSE, 0, 0) != 0,
                "Unable to close Needle."
            );
        }
    }
    Ok(())
}

fn memory_label() -> String {
    // EX2 appends the private working set to the standard process counters.
    // On older Windows versions the extended fields may be unavailable.
    let mut info = PROCESS_MEMORY_COUNTERS_EX2::default();
    let ptr = (&mut info as *mut PROCESS_MEMORY_COUNTERS_EX2).cast();
    let mib = |bytes: usize| bytes as f64 / 1048576.;
    unsafe {
        let process = GetCurrentProcess();
        if K32GetProcessMemoryInfo(
            process,
            ptr,
            size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        ) == 0
            && K32GetProcessMemoryInfo(process, ptr, size_of::<PROCESS_MEMORY_COUNTERS>() as u32)
                == 0
        {
            return "Memory unavailable".into();
        }
    }
    if info.PrivateWorkingSetSize > 0 {
        format!(
            "{:.1} MiB private    ·    {:.1} MiB total resident",
            mib(info.PrivateWorkingSetSize),
            mib(info.WorkingSetSize)
        )
    } else {
        format!("{:.1} MiB total resident", mib(info.WorkingSetSize))
    }
}

fn bind(hwnd: HWND) -> Option<&'static str> {
    let second = (MOD_CONTROL | MOD_ALT, VK_F, "Ctrl+Alt+F");
    [
        (MOD_CONTROL | MOD_SHIFT, VK_SPACE, "Ctrl+Shift+Space"),
        second,
    ]
    .into_iter()
    .find_map(|(mods, key, label)| {
        // RegisterHotKey leaves bindings owned by other programs intact.
        let ok = unsafe { RegisterHotKey(hwnd, HOTKEY, mods | MOD_NOREPEAT, key as u32) };
        (ok != 0).then_some(label)
    })
}

pub struct Com(bool);
impl Com {
    pub fn init() -> Self {
        // SAFETY: shell operations run on an initialized apartment on this thread.
        Self(unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) } >= 0)
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() }
        }
    }
}

pub struct Instance(HANDLE);
impl Instance {
    pub fn claim(background: bool) -> Result<Option<Self>> {
        // SAFETY: all handles are local to this interactive Windows session.
        unsafe {
            let handle = CreateMutexW(null(), 0, w!("Local\\Needle.Search.85C521AA8416495D"));
            let err = GetLastError();
            ensure!(!handle.is_null(), "Could not initialize Needle");
            let owner = Self(handle);
            if err != ERROR_ALREADY_EXISTS {
                return Ok(Some(owner));
            }
            if !background {
                for _ in 0..40 {
                    let other = FindWindowW(CLASS, w!("Needle"));
                    if !other.is_null() {
                        let mut pid = 0;
                        GetWindowThreadProcessId(other, &mut pid);
                        if pid != 0 {
                            AllowSetForegroundWindow(pid);
                        }
                        PostMessageW(other, SHOW, 0, 0);
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
            }
            Ok(None)
        }
    }
}
impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

// Icon handles may be drawn by another thread in this process. Each handle has one owner.
pub struct Icon(usize);
impl Icon {
    pub fn get(&self) -> HICON {
        self.0 as HICON
    }
    fn for_hit((path, dir): &Hit) -> Self {
        let actual = !dir
            && (is_link(path)
                || path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe")));
        let mut info = SHFILEINFOW::default();
        let flags = SHGFI_ICON | SHGFI_LARGEICON | if actual { 0 } else { SHGFI_USEFILEATTRIBUTES };
        let attr = if *dir {
            FILE_ATTRIBUTE_DIRECTORY
        } else {
            FILE_ATTRIBUTE_NORMAL
        };
        // SAFETY: the shell writes to a stack-allocated SHFILEINFO. No files are launched.
        unsafe {
            SHGetFileInfoW(
                wide(&path.to_string_lossy()).as_ptr(),
                attr,
                &mut info,
                size_of::<SHFILEINFOW>() as u32,
                flags,
            );
        }
        Self(info.hIcon as usize)
    }
}
impl Drop for Icon {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                DestroyIcon(self.get());
            }
        }
    }
}

pub type Icons = (u64, Vec<Icon>);
pub fn load_icons(
    window: usize,
    requests: mpsc::Receiver<(u64, Vec<Hit>)>,
    replies: mpsc::Sender<Icons>,
) {
    let _com = Com::init();
    while let Ok(mut next) = requests.recv() {
        for newer in requests.try_iter() {
            next = newer;
        }
        let (id, rows) = next;
        let icons = rows.iter().map(Icon::for_hit).collect();
        if replies.send((id, icons)).is_err() {
            return;
        }
        unsafe {
            PostMessageW(window as HWND, ICONS, 0, 0);
        }
    }
}

pub struct Tray {
    data: NOTIFYICONDATAW,
    _icon: Icon,
    pub binding: Option<&'static str>,
    pub restarted: u32,
}
impl Tray {
    pub fn attach(hwnd: HWND) -> Self {
        unsafe {
            let binding = bind(hwnd);
            let mut stock = SHSTOCKICONINFO {
                cbSize: size_of::<SHSTOCKICONINFO>() as u32,
                ..Default::default()
            };
            SHGetStockIconInfo(SIID_FIND, SHGSI_ICON | SHGSI_SMALLICON, &mut stock);
            let mut data = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: TRAY,
                hIcon: stock.hIcon,
                ..Default::default()
            };
            let tip = wide(&format!("Needle  ·  {}", binding.unwrap_or("Show search")));
            data.szTip[..tip.len()].copy_from_slice(&tip);
            Shell_NotifyIconW(NIM_ADD, &data);
            Self {
                data,
                _icon: Icon(stock.hIcon as usize),
                binding,
                restarted: RegisterWindowMessageW(w!("TaskbarCreated")),
            }
        }
    }
    pub fn restore(&self) {
        unsafe {
            Shell_NotifyIconW(NIM_ADD, &self.data);
        }
    }
    pub fn menu(&self, view: &View) -> u32 {
        unsafe {
            let mut point = POINT::default();
            GetCursorPos(&mut point);
            let hwnd = self.data.hWnd;
            let menu = CreatePopupMenu();
            let label = format!(
                "{} indexed    ·    {:.2} ms",
                comma(view.page.count),
                view.last_elapsed
            );
            AppendMenuW(menu, MF_GRAYED, 0, wide(&label).as_ptr());
            AppendMenuW(menu, MF_GRAYED, 0, wide(&memory_label()).as_ptr());
            if view.history_error {
                AppendMenuW(
                    menu,
                    MF_GRAYED,
                    0,
                    w!("Favorites and history are available for this session only"),
                );
            }
            if view.page.missed {
                AppendMenuW(
                    menu,
                    MF_GRAYED,
                    0,
                    w!("Some changes were missed. Refresh the index."),
                );
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            let show = format!(
                "Show Needle\t{}",
                self.binding.unwrap_or("Shortcut unavailable")
            );
            AppendMenuW(menu, MF_STRING, OPEN as usize, wide(&show).as_ptr());
            AppendMenuW(
                menu,
                MF_STRING,
                FILTER_MENU as usize,
                w!("Search filters\tF1"),
            );
            let selected =
                view.page.hits.get(view.selected).filter(|_| {
                    IsWindowVisible(hwnd) != 0 && !view.pending && view.status().is_none()
                });
            AppendMenuW(
                menu,
                if selected.is_some() {
                    MF_STRING
                } else {
                    MF_GRAYED
                },
                FAVORITE as usize,
                if selected.is_some_and(|hit| view.history.is_favorite(hit)) {
                    w!("Remove from favorites\tCtrl+D")
                } else {
                    w!("Add to favorites\tCtrl+D")
                },
            );
            AppendMenuW(
                menu,
                if view.history.has_recent() {
                    MF_STRING
                } else {
                    MF_GRAYED
                },
                CLEAR_RECENT as usize,
                w!("Clear recent items and ranking…"),
            );
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            let refresh = if view.refresh.is_some() {
                "Refreshing index…"
            } else {
                "Refresh index"
            };
            AppendMenuW(
                menu,
                if view.refresh.is_some() {
                    MF_GRAYED
                } else {
                    MF_STRING
                },
                REFRESH as usize,
                wide(refresh).as_ptr(),
            );
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, QUIT as usize, w!("Quit Needle"));
            SetForegroundWindow(hwnd);
            let choice = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                point.x,
                point.y,
                0,
                hwnd,
                null(),
            );
            DestroyMenu(menu);
            PostMessageW(hwnd, WM_NULL, 0, 0);
            choice as u32
        }
    }
}

pub fn filter_menu(hwnd: HWND, raw: &str, header: i32) -> Option<(String, usize)> {
    let (scope, body) = Scope::split(raw);
    let current = filters::split(body).map(|(f, _)| f.token);
    // Native menus own a copy of each item's label. The return value is the
    // selected command, 0 for cancel and 1 for an unfiltered search.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect);
        let checked = |active| if active { MF_CHECKED } else { MF_STRING };
        AppendMenuW(
            menu,
            checked(scope == Scope::All && current.is_none()),
            1,
            w!("All results"),
        );
        let first_scope = filters::FILTERS.len() + 2;
        for (i, &(id, prefix, title)) in SCOPES.iter().enumerate() {
            let label = format!("{title}\t{prefix}");
            AppendMenuW(
                menu,
                checked(scope == id),
                first_scope + i,
                wide(&label).as_ptr(),
            );
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        for (i, f) in filters::FILTERS.iter().enumerate() {
            let label = format!("{}\t{}", f.label, f.token);
            AppendMenuW(
                menu,
                checked(scope == Scope::All && current == Some(f.token)),
                i + 2,
                wide(&label).as_ptr(),
            );
        }
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY,
            rect.left + 12,
            rect.top + header,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(menu);
        if choice == 0 {
            return None;
        }
        if choice as usize >= first_scope {
            let (_, token, _) = SCOPES.get(choice as usize - first_scope)?;
            let query = format!("{token} {body}");
            return Some((query.clone(), query.encode_utf16().count()));
        }
        let filter = if choice == 1 {
            None
        } else {
            Some(filters::FILTERS.get(choice as usize - 2)?)
        };
        Some(filters::replace(body, filter))
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            if self.binding.is_some() {
                UnregisterHotKey(self.data.hWnd, HOTKEY);
            }
            Shell_NotifyIconW(NIM_DELETE, &self.data);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Launch,
    Reveal,
    Terminal,
}
pub fn open(hwnd: HWND, hit: &Hit, action: Action) -> bool {
    let (path, dir) = hit;
    if !path.is_absolute() || !path.exists() {
        return false;
    }
    let windows = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    match action {
        Action::Launch => unsafe {
            ShellExecuteW(
                hwnd,
                null(),
                wide(&path.to_string_lossy()).as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            ) as usize
                > 32
        },
        Action::Reveal => Command::new(windows.join("explorer.exe"))
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .spawn()
            .is_ok(),
        Action::Terminal => {
            let cwd = if *dir {
                path.as_path()
            } else {
                path.parent().unwrap_or(path)
            };
            Command::new(windows.join("System32\\cmd.exe"))
                .arg("/d")
                .current_dir(cwd)
                .creation_flags(0x10)
                .spawn()
                .is_ok()
        }
    }
}

pub fn monitor() -> RECT {
    unsafe {
        let mut cursor = POINT::default();
        GetCursorPos(&mut cursor);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(
            MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST),
            &mut info,
        );
        info.rcWork
    }
}
