//! Hidden-window regression tests. Run separately while the launcher is closed.
use needle::history::History;
use std::{
    fs,
    os::windows::io::AsRawHandle,
    path::Path,
    process::{Child, Command},
    ptr::null_mut,
    thread::sleep,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::HWND,
        System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};

struct Launcher {
    child: Child,
    window: HWND,
    edit: HWND,
    binding: (u32, u16),
}

fn available((mods, vk): (u32, u16)) -> bool {
    unsafe {
        if RegisterHotKey(null_mut(), 182, mods | MOD_NOREPEAT, vk.into()) == 0 {
            return false;
        }
        assert_ne!(UnregisterHotKey(null_mut(), 182), 0);
        true
    }
}

static EXCLUSIVE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[track_caller]
fn wait_until(mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "Window did not respond in time"
        );
        sleep(Duration::from_millis(25));
    }
}

impl Launcher {
    fn start(home: &Path) -> Self {
        let preferred = (MOD_CONTROL | MOD_SHIFT, VK_SPACE);
        let binding = if available(preferred) {
            println!("Testing Ctrl+Shift+Space");
            preferred
        } else {
            println!("Testing Ctrl+Alt+F");
            let fallback = (MOD_CONTROL | MOD_ALT, VK_F);
            assert!(available(fallback), "Both shortcuts are taken");
            fallback
        };
        let previous = (MOD_CONTROL, VK_SPACE);
        let old_available = available(previous);
        let mut child = Command::new(env!("CARGO_BIN_EXE_needle-desktop"))
            .env("NEEDLE_HOME", home)
            .arg("--background")
            .spawn()
            .unwrap();
        let mut window = null_mut();
        let mut edit = null_mut();
        // Only send messages to the process this test started, never to an existing launcher.
        unsafe {
            wait_until(|| {
                assert!(
                    child.try_wait().unwrap().is_none(),
                    "Close the running launcher before testing"
                );
                window = FindWindowW(w!("NeedleLocalSearch"), w!("Needle"));
                let mut pid = 0;
                GetWindowThreadProcessId(window, &mut pid);
                if pid != child.id() {
                    return false;
                }
                edit = GetDlgItem(window, 1);
                !edit.is_null()
            });
            assert_eq!(IsWindowVisible(window), 0);
        }
        sleep(Duration::from_millis(350));
        let app = Self {
            child,
            window,
            edit,
            binding,
        };
        assert!(
            !available(binding),
            "Launcher did not register its shortcut"
        );
        assert_eq!(old_available, available(previous), "Ctrl+Space changed");
        app
    }

    fn sample(&self, label: &str) {
        let mut info = PROCESS_MEMORY_COUNTERS_EX2::default();
        // SAFETY: the child process owns a valid query handle during this call.
        let ok = unsafe {
            K32GetProcessMemoryInfo(
                self.child.as_raw_handle(),
                (&mut info as *mut PROCESS_MEMORY_COUNTERS_EX2).cast(),
                size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
            )
        };
        assert_ne!(ok, 0);
        let mib = |bytes: usize| bytes as f64 / 1048576.;
        println!(
            "{label} — {:.2} MiB private resident, {:.2} MiB total resident, {:.2} MiB private commit, {:.2} MiB peak working set",
            mib(info.PrivateWorkingSetSize),
            mib(info.WorkingSetSize),
            mib(info.PrivateUsage),
            mib(info.PeakWorkingSetSize)
        );
    }

    fn type_query(&self, text: &str) {
        let text: Vec<_> = text.encode_utf16().chain([0]).collect();
        unsafe {
            assert_ne!(
                SendMessageW(self.edit, WM_SETTEXT, 0, text.as_ptr() as isize),
                0
            );
        }
        sleep(Duration::from_millis(200));
    }

    fn key(&self, vk: usize) {
        unsafe {
            assert_ne!(PostMessageW(self.edit, WM_KEYDOWN, vk, 0), 0);
        }
    }

    fn expect_tab(&self, query: &str, expected: &str) {
        println!("Testing completion of {query} to {expected}");
        self.type_query(query);
        self.complete_selection(expected);
    }

    fn complete_selection(&self, expected: &str) {
        self.key(9);
        self.expect_text(expected);
    }

    fn expect_text(&self, expected: &str) {
        wait_until(|| {
            let mut text = [0u16; 256];
            let len = unsafe {
                SendMessageW(
                    self.edit,
                    WM_GETTEXT,
                    text.len(),
                    text.as_mut_ptr() as isize,
                )
            };
            String::from_utf16_lossy(&text[..len as usize]) == expected
        });
    }

    fn star(&self) {
        unsafe {
            let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
            let mut rect = windows_sys::Win32::Foundation::RECT::default();
            GetClientRect(self.window, &mut rect);
            let px = |n: isize| n * rect.right as isize / 640;
            let point = (px(95) << 16) | px(508);
            let posted = PostMessageW(self.window, WM_LBUTTONDOWN, 0, point);
            SetThreadDpiAwarenessContext(old);
            assert_ne!(posted, 0);
        }
    }
}

impl Drop for Launcher {
    fn drop(&mut self) {
        unsafe {
            PostMessageW(self.window, WM_CLOSE, 0, 0);
        }
        wait_until(|| self.child.try_wait().unwrap().is_some());
        if !std::thread::panicking() {
            assert!(self.child.wait().unwrap().success());
            assert!(available(self.binding), "Shortcut was not released");
        }
    }
}

#[test]
#[ignore = "needs exclusive access to Needle and its shortcut"]
fn opens_a_test_stub_then_recalls_and_stars_it_across_restarts() {
    let _exclusive = EXCLUSIVE.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("index");
    let root = dir.path().join("apps");
    fs::create_dir(&root).unwrap();
    let src = dir.path().join("stub.rs");
    fs::write(
        &src,
        r#"#![windows_subsystem = "windows"]
        fn main() {
            std::fs::write(std::env::current_exe().unwrap().with_extension("opened"), []).unwrap();
        }"#,
    )
    .unwrap();
    let stub = dir.path().join("stub.exe");
    assert!(
        Command::new("rustc")
            .arg(src)
            .arg("-o")
            .arg(&stub)
            .status()
            .unwrap()
            .success()
    );
    let hub = (root.join("Unity Hub.exe"), false);
    fs::copy(&stub, root.join("Unity A.exe")).unwrap();
    fs::copy(&stub, &hub.0).unwrap();
    fs::create_dir(root.join("Unity Project")).unwrap();
    assert!(
        Command::new(env!("CARGO_BIN_EXE_needle"))
            .env("NEEDLE_HOME", &home)
            .arg("index")
            .arg(&root)
            .status()
            .unwrap()
            .success()
    );

    fs::write(
        home.join("settings.json"),
        serde_json::to_vec(&serde_json::json!({
            "aliases":format!("uh = {}",hub.0.display()),"light":true
        }))
        .unwrap(),
    )
    .unwrap();
    let app = Launcher::start(&home);
    app.expect_text("");
    app.type_query("25-2");
    // Queue edits after Escape to prove that the draft survived the hide.
    app.key(VK_ESCAPE as usize);
    app.key(VK_END as usize);
    for c in "+7".encode_utf16() {
        unsafe {
            assert_ne!(PostMessageW(app.edit, WM_CHAR, c as usize, 0), 0);
        }
    }
    app.expect_text("25-2+7");
    assert!(!History::load(&home).unwrap().has_recent());
    app.type_query("");
    app.sample("Temporary index before web icons");
    app.type_query("@");
    app.expect_text("");
    app.sample("Temporary index with five website icons");
    // Only the body of a scoped search belongs to the native edit field.
    for (query, body) in [
        ("!", ""),
        ("!unity", "unity"),
        ("?google", "google"),
        ("yt:demo", "demo"),
        ("@", ""),
        ("@rust tutorial", "rust tutorial"),
    ] {
        app.type_query(query);
        app.expect_text(body);
    }
    app.type_query("uh");
    app.star();
    wait_until(|| History::load(&home).unwrap().is_favorite(&hub));
    app.star();
    wait_until(|| !History::load(&home).unwrap().is_favorite(&hub));
    app.expect_tab("! uni", "Unity Project");
    app.expect_tab("exe:unity", "Unity A.exe");
    app.type_query("exe:unity");
    app.key(40);
    app.complete_selection("Unity Hub.exe");
    app.type_query("exe:unity");
    app.key(40);
    unsafe {
        let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        let dpi = GetDpiForWindow(app.window) as isize;
        let point = ((95 * dpi / 96) << 16) | (110 * dpi / 96);
        PostMessageW(app.window, WM_MOUSEMOVE, 0, point);
        SetThreadDpiAwarenessContext(old);
    }
    app.complete_selection("Unity A.exe");
    assert!(!History::load(&home).unwrap().has_recent());
    // exe: restricts the only launch in this test to the isolated test binaries.
    app.type_query("exe:unity");
    app.key(40);
    app.key(13);
    println!("Waiting for the test app to open");
    wait_until(|| hub.0.with_extension("opened").exists());
    wait_until(|| History::load(&home).unwrap().has_recent());
    app.expect_text("");
    app.expect_tab("unity", "Unity Hub.exe");
    app.expect_tab("recent: uni", "Unity Hub.exe");
    app.type_query("exe:unity");
    app.star();
    wait_until(|| History::load(&home).unwrap().is_favorite(&hub));
    drop(app);

    let app = Launcher::start(&home);
    app.expect_text("");
    app.expect_tab("fav:uni", "Unity Hub.exe");
    app.type_query("");
    app.star();
    wait_until(|| !History::load(&home).unwrap().is_favorite(&hub));
    app.expect_tab("exe:unity", "Unity Hub.exe");
    let next = dir.path().join("next");
    fs::create_dir_all(next.join("Replacement folder")).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_needle-desktop"))
        .env("NEEDLE_HOME", &home)
        .arg("index")
        .arg(&next)
        .arg("--exclude")
        .arg(&root)
        .output()
        .unwrap();
    assert!(result.status.success());
    app.expect_tab("! replace", "Replacement folder");
    fs::create_dir(next.join("Fresh project")).unwrap();
    sleep(Duration::from_millis(200));
    app.expect_tab("! fresh", "Fresh project");
    drop(app);
}

#[test]
#[ignore = "requires a local index and exclusive access to the launcher"]
fn measure_local_index() {
    let _exclusive = EXCLUSIVE.lock().unwrap();
    let home = needle::data_dir().unwrap();
    needle::index::current(&home).expect("Build an index first");
    let app = Launcher::start(&home);
    app.sample("Startup");
    assert!(
        Command::new(env!("CARGO_BIN_EXE_needle-desktop"))
            .env("NEEDLE_HOME", &home)
            .arg("--background")
            .status()
            .unwrap()
            .success()
    );
    app.type_query("unity");
    app.sample("One search");
    for term in include_str!("../tools/queries.txt").lines() {
        app.type_query(term);
    }
    app.type_query("powertoys.powerlauncher.exe");
    app.type_query("PowerToys");
    app.sample("After searches");
    app.key(27);
    wait_until(|| unsafe { IsWindowVisible(app.window) == 0 });
    app.expect_text("PowerToys");
    if std::env::var_os("NEEDLE_MEASURE_IDLE").is_some() {
        sleep(Duration::from_secs(52));
        app.sample("After 52 s idle");
        let current = needle::index::current(&home).unwrap();
        let db = needle::index::Index::open_dir(&current).unwrap();
        assert!(
            !db.needs_metadata("size:>1gb"),
            "Refresh the old index before measuring the new filters"
        );
        drop(db);
        for term in [
            "uinty",
            "~uinty",
            "size:>1gb",
            "modified:today",
            "10 km to mi",
            "=2^10",
            "?",
        ] {
            app.type_query(term);
        }
        app.sample("After tools and filters");
    }
}
