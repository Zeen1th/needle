//! Website icons are keyed by HTTPS host, never by a search URL or display name.
//! Built-ins are Windows resources. Only opening an uncached custom site can
//! start an HTTP request. Rendering does not start a worker or contact a site.
use super::*;
use std::{
    cell::RefCell,
    collections::VecDeque,
    ffi::c_void,
    fs,
    io::Write,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::Networking::WinHttp::*;

const MAX_BYTES: usize = 128 * 1024;
const MAX_HANDLES: usize = 16;
const SIDE: i32 = 32;

fn resource(host: &str) -> Option<usize> {
    match host {
        "www.google.com" | "google.com" => Some(201),
        "www.youtube.com" | "youtube.com" => Some(202),
        "github.com" | "www.github.com" => Some(203),
        "duckduckgo.com" | "www.duckduckgo.com" => Some(204),
        "en.wikipedia.org" | "wikipedia.org" | "www.wikipedia.org" => Some(205),
        _ => None,
    }
}

fn custom_host(host: &str) -> bool {
    host.len() <= 190
        && host
            .rsplit_once('.')
            .is_some_and(|(_, tld)| tld.bytes().any(|b| b.is_ascii_alphabetic()))
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}

fn path(host: &str) -> Option<PathBuf> {
    if !custom_host(host) {
        return None;
    }
    Some(
        needle::data_dir()
            .ok()?
            .join("site-icons")
            .join(format!("site-{host}.ico")),
    )
}

fn from_file(file: &Path) -> Option<Icon> {
    let meta = file.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES as u64 {
        return None;
    }
    // LR_SHARED is intentionally absent. Icon::drop releases the private handle.
    let handle = unsafe {
        LoadImageW(
            null_mut(),
            wide(&file.to_string_lossy()).as_ptr(),
            IMAGE_ICON,
            SIDE,
            SIDE,
            LR_LOADFROMFILE,
        )
    };
    (!handle.is_null()).then_some(Icon(handle as usize))
}

fn load(host: &str) -> Option<Icon> {
    if let Some(id) = resource(host) {
        let handle = unsafe {
            LoadImageW(
                GetModuleHandleW(null()),
                id as _,
                IMAGE_ICON,
                SIDE,
                SIDE,
                LR_DEFAULTCOLOR,
            )
        };
        (!handle.is_null()).then_some(Icon(handle as usize))
    } else {
        from_file(&path(host)?)
    }
}

struct Entry {
    host: String,
    icon: Option<Icon>,
    requested: bool,
}

thread_local! {
    static CACHE: RefCell<VecDeque<Entry>> = const { RefCell::new(VecDeque::new()) };
}
static UPDATED: AtomicBool = AtomicBool::new(false);

fn cached<T>(host: &str, use_entry: impl FnOnce(&mut Entry) -> T) -> T {
    CACHE.with_borrow_mut(|cache| {
        if UPDATED.swap(false, Ordering::Relaxed) {
            // Only recheck previously missing icons after a successful download.
            for entry in cache.iter_mut().filter(|e| e.icon.is_none() && e.requested) {
                entry.icon = load(&entry.host);
            }
        }
        let entry = if let Some(i) = cache.iter().position(|e| e.host.eq_ignore_ascii_case(host)) {
            cache.remove(i).unwrap()
        } else {
            if cache.len() >= MAX_HANDLES {
                cache.pop_back();
            }
            let host = host.to_ascii_lowercase();
            Entry {
                icon: load(&host),
                host,
                requested: false,
            }
        };
        cache.push_front(entry);
        use_entry(cache.front_mut().unwrap())
    })
}

// Shared by the picker, direct website modes, tools and Settings.
pub fn draw(c: &Canvas, host: &str, cx: i32, cy: i32, side: i32) {
    cached(host, |entry| {
        if let Some(icon) = &entry.icon {
            let x = cx - side / 2;
            let y = cy - side / 2;
            let pad = if side >= 28 { 4 } else { 2 };
            let size = c.s(side - 2 * pad);
            // A light tile keeps dark transparent artwork readable in both themes.
            c.rounded([x, y, x + side, y + side], side / 2, 0xF7F9FC);
            unsafe {
                DrawIconEx(
                    c.dc,
                    c.s(x + pad),
                    c.s(y + pad),
                    icon.get(),
                    size,
                    size,
                    0,
                    null_mut(),
                    DI_NORMAL,
                );
            }
        } else {
            c.text(
                [cx - 16, cy - 15, cx + 16, cy + 15],
                "\u{E774}",
                4,
                0x8798AD,
                DT_CENTER,
            );
        }
    })
}

pub fn after_open(host: &str) {
    cached(host, |entry| {
        if entry.icon.is_some() || entry.requested || resource(&entry.host).is_some() {
            return;
        }
        let Some(file) = path(&entry.host) else {
            return;
        };
        let host = entry.host.clone();
        entry.requested = std::thread::Builder::new()
            .name("site-icon".into())
            .spawn(move || {
                if let Some(bytes) = download(&host)
                    && store(&file, bytes).is_some()
                {
                    UPDATED.store(true, Ordering::Relaxed);
                }
            })
            .is_ok();
    });
}

// Some /favicon.ico endpoints serve a PNG. Wrap the unchanged PNG in an ICO
// directory so Windows can decode both formats with the same native loader.
fn icon_bytes(bytes: Vec<u8>) -> Option<Vec<u8>> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
        let w = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
        let h = u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?);
        if w != h || !(1..=256).contains(&w) || bytes.len() + 22 > MAX_BYTES {
            return None;
        }
        let mut ico = vec![0, 0, 1, 0, 1, 0, w as u8, h as u8, 0, 0, 1, 0, 32, 0];
        ico.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        ico.extend_from_slice(&22u32.to_le_bytes());
        ico.extend_from_slice(&bytes);
        return Some(ico);
    }
    if !bytes.starts_with(&[0, 0, 1, 0]) {
        return None;
    }
    let count = u16::from_le_bytes(bytes.get(4..6)?.try_into().ok()?) as usize;
    if !(1..=32).contains(&count) {
        return None;
    }
    let end = 6 + 16 * count;
    for frame in bytes.get(6..end)?.chunks_exact(16) {
        let length = u32::from_le_bytes(frame[8..12].try_into().ok()?) as usize;
        let offset = u32::from_le_bytes(frame[12..16].try_into().ok()?) as usize;
        if length < 16 || offset < end || offset.checked_add(length)? > bytes.len() {
            return None;
        }
    }
    Some(bytes)
}

fn store(file: &Path, bytes: Vec<u8>) -> Option<()> {
    let bytes = icon_bytes(bytes)?;
    fs::create_dir_all(file.parent()?).ok()?;
    let part = file.with_extension(format!("{}.tmp.ico", std::process::id()));
    let mut stream = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&part)
        .ok()?;
    let written = stream.write_all(&bytes);
    drop(stream);
    if written.is_ok() && from_file(&part).is_some() && fs::rename(&part, file).is_ok() {
        return Some(());
    }
    let _ = fs::remove_file(part);
    None
}

struct Internet(*mut c_void);
impl Internet {
    fn wrap(p: *mut c_void) -> Option<Self> {
        if p.is_null() { None } else { Some(Self(p)) }
    }
}
impl Drop for Internet {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

fn redirect_path(host: &str, location: &str) -> Option<String> {
    let path = location
        .strip_prefix("https://")
        .map_or(Some(location), |absolute| absolute.strip_prefix(host))?;
    (path.starts_with('/')
        && !path.starts_with("//")
        && !path.contains('\\')
        && !path.chars().any(char::is_control))
    .then(|| path.to_owned())
}

fn download(host: &str) -> Option<Vec<u8>> {
    if !custom_host(host) {
        return None;
    }
    // Synchronous WinHTTP calls on the short-lived worker. Request handles drop
    // before their parents. Never forward cookies, credentials or the query.
    // Follow at most one local redirect using the very same HTTPS connection.
    unsafe {
        let session = Internet::wrap(WinHttpOpen(
            w!("Needle site icons"),
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(session.0, 3000, 3000, 3000, 3000) == 0 {
            return None;
        }
        let conn = Internet::wrap(WinHttpConnect(session.0, wide(host).as_ptr(), 443, 0))?;
        let mut object = "/favicon.ico".to_owned();
        for attempt in 0..=1 {
            let request = Internet::wrap(WinHttpOpenRequest(
                conn.0,
                w!("GET"),
                wide(&object).as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            ))?;
            let disabled = WINHTTP_DISABLE_REDIRECTS
                | WINHTTP_DISABLE_COOKIES
                | WINHTTP_DISABLE_AUTHENTICATION;
            if WinHttpSetOption(
                request.0,
                WINHTTP_OPTION_DISABLE_FEATURE,
                (&disabled as *const u32).cast(),
                4,
            ) == 0
                || WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) == 0
                || WinHttpReceiveResponse(request.0, null_mut()) == 0
            {
                return None;
            }
            let mut status = 0u32;
            let mut size = 4;
            if WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut status as *mut u32).cast(),
                &mut size,
                null_mut(),
            ) == 0
            {
                return None;
            }
            if attempt == 0 && matches!(status, 301 | 302 | 303 | 307 | 308) {
                let mut location = [0u16; 1024];
                let mut len = size_of_val(&location) as u32;
                if WinHttpQueryHeaders(
                    request.0,
                    WINHTTP_QUERY_LOCATION,
                    null(),
                    location.as_mut_ptr().cast(),
                    &mut len,
                    null_mut(),
                ) == 0
                {
                    return None;
                }
                let length = location.iter().position(|&c| c == 0)?;
                object = redirect_path(host, &String::from_utf16(&location[..length]).ok()?)?;
                continue;
            }
            if status != 200 {
                return None;
            }
            let start = Instant::now();
            let mut bytes = vec![];
            let mut chunk = [0u8; 8192];
            while start.elapsed() < Duration::from_secs(6) {
                let mut read = 0u32;
                if WinHttpReadData(
                    request.0,
                    chunk.as_mut_ptr().cast(),
                    chunk.len() as u32,
                    &mut read,
                ) == 0
                    || bytes.len() + read as usize > MAX_BYTES
                {
                    return None;
                }
                if read == 0 {
                    return Some(bytes);
                }
                bytes.extend_from_slice(&chunk[..read as usize]);
            }
            return None;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_hosts_match_the_assets_and_not_substrings() {
        for site in modes::defaults() {
            assert!(resource(site.host()).is_some());
        }
        assert!(resource("github.com.example.com").is_none());
        for host in [
            "",
            "localhost",
            "127.0.0.1",
            "..",
            "a.com/path",
            "a:443",
            "x.y\\z",
            "a..b",
            "b.%20",
        ] {
            assert!(!custom_host(host));
        }
        assert!(custom_host("docs.rs"));
        for target in [
            "https://other.site/x",
            "//other.site/x",
            "http://docs.rs/i",
            "/\\other.site/x",
            "https://docs.rs.example.net/x",
        ] {
            assert_eq!(redirect_path("docs.rs", target), None);
        }
        assert_eq!(
            redirect_path("docs.rs", "/-/static/favicon.ico").as_deref(),
            Some("/-/static/favicon.ico")
        );
        assert_eq!(
            redirect_path("docs.rs", "https://docs.rs/favicon2.png").as_deref(),
            Some("/favicon2.png")
        );
    }

    #[test]
    fn cached_icons_can_be_reopened_and_bad_data_never_replaces_a_good_icon() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("test.ico");
        let ico = include_bytes!("../../../assets/sites/google.ico");
        let png = &include_bytes!("../../../assets/sites/youtube.ico")[22..];
        for bytes in [ico.as_slice(), png] {
            assert!(store(&file, bytes.to_vec()).is_some());
            assert!(from_file(&file).is_some());
        }
        let good = fs::read(&file).unwrap();
        for bad in [
            vec![],
            b"<html>login</html>".to_vec(),
            ico[..30].to_vec(),
            vec![0; MAX_BYTES + 1],
        ] {
            assert!(store(&file, bad).is_none());
            assert_eq!(fs::read(&file).unwrap(), good);
        }
        let mut huge = png.to_vec();
        huge[16] = 255;
        assert!(icon_bytes(huge).is_none());
    }

    #[test]
    fn icon_cache_bounds_entries_and_reuses_live_handles() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("test.ico");
        fs::write(&file, include_bytes!("../../../assets/sites/google.ico")).unwrap();
        cached("example.invalid", |entry| entry.icon = from_file(&file));
        let handle = cached("EXAMPLE.invalid", |e| e.icon.as_ref().unwrap().get());
        for _ in 0..50 {
            assert_eq!(
                cached("example.invalid", |e| e.icon.as_ref().unwrap().get()),
                handle
            );
        }
        for i in 0..MAX_HANDLES {
            cached(&format!("test{i}"), |_| ());
        }
        CACHE.with_borrow(|cache| {
            assert_eq!(cache.len(), MAX_HANDLES);
            assert!(cache.iter().all(|entry| entry.host != "example.invalid"));
        });
    }

    #[test]
    #[ignore = "online check of the public docs.rs favicon, using a temporary cache"]
    fn live_custom_icon() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("site-docs.rs.ico");
        let bytes = download("docs.rs").expect("fetch icon");
        store(&file, bytes).expect("cache downloaded icon");
        assert!(from_file(&file).is_some());
    }
}
