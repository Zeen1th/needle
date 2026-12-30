use super::*;
use serde::{Deserialize, Serialize};
use std::{fs, io, os::windows::process::CommandExt, path::Path};
use windows_sys::Win32::System::{Registry::*, Threading::BELOW_NORMAL_PRIORITY_CLASS};

pub const MODIFIERS: &[(u32, &str)] = &[
    (MOD_CONTROL | MOD_SHIFT, "Ctrl+Shift"),
    (MOD_CONTROL | MOD_ALT, "Ctrl+Alt"),
    (MOD_ALT | MOD_SHIFT, "Alt+Shift"),
    (MOD_CONTROL, "Ctrl"),
    (MOD_ALT, "Alt"),
];
pub fn keys() -> impl Iterator<Item = u16> {
    [VK_SPACE]
        .into_iter()
        .chain(VK_A..=VK_Z)
        .chain(VK_0..=VK_9)
        .chain(VK_F1..=VK_F11)
}
pub fn key_name(vk: u16) -> String {
    match vk {
        VK_SPACE => "Space".into(),
        VK_F1..=VK_F11 => format!("F{}", vk - VK_F1 + 1),
        _ => (vk as u8 as char).to_string(),
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut(pub u32, pub u16);

pub const PRIMARY: Shortcut = Shortcut(MOD_CONTROL | MOD_SHIFT, VK_SPACE);
pub const FALLBACK: Shortcut = Shortcut(MOD_CONTROL | MOD_ALT, VK_F);
impl Shortcut {
    pub fn valid(self) -> bool {
        MODIFIERS.iter().any(|p| p.0 == self.0) && keys().any(|k| k == self.1)
    }
    pub fn label(self) -> String {
        let name = MODIFIERS
            .iter()
            .find(|p| p.0 == self.0)
            .map_or("?", |p| p.1);
        format!("{}+{}", name, key_name(self.1))
    }
    pub fn register(self, hwnd: HWND, id: i32) -> bool {
        unsafe { RegisterHotKey(hwnd, id, self.0 | MOD_NOREPEAT, self.1.into()) != 0 }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub shortcut: Shortcut,
    pub automatic: bool,
    pub remember: bool,
    pub light: bool,
    pub fuzzy: bool,
    pub clipboard: bool,
    pub check_updates: bool,
    pub aliases: String,
    pub commands: String,
    pub web: Vec<modes::Site>,
    pub search_keys: [String; 4],
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            shortcut: PRIMARY,
            automatic: true,
            remember: true,
            light: false,
            fuzzy: true,
            clipboard: false,
            check_updates: false,
            aliases: String::new(),
            commands: String::new(),
            web: modes::defaults(),
            search_keys: modes::default_keys(),
        }
    }
}

impl Preferences {
    pub fn load(home: &Path) -> Result<Self> {
        let bytes = match fs::read(home.join("settings.json")) {
            Ok(data) => data,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        let prefs: Self = serde_json::from_slice(&bytes)?;
        ensure!(prefs.shortcut.valid(), "Invalid shortcut in settings.json");
        modes::validate(&prefs)?;
        Ok(prefs)
    }
    pub fn save(&self, home: &Path) -> Result<()> {
        fs::create_dir_all(home)?;
        let tmp = home.join("settings.json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(tmp, home.join("settings.json"))?;
        Ok(())
    }
}

// Only this per-user value belongs to Needle. No service or scheduled task.
const RUN: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: *const u16 = w!("Needle Search");
fn command(exe: &Path) -> Result<String> {
    let text = exe.to_str().context("Invalid executable path")?;
    let command = format!("\"{text}\" --background");
    ensure!(
        command.encode_utf16().count() < 260,
        "Move Needle to a shorter path to start with Windows."
    );
    Ok(command)
}
fn startup_value() -> Result<Option<String>> {
    let mut buf = [0u16; 1024];
    let mut size = size_of_val(&buf) as u32;
    // SAFETY: registry returns a byte count including the terminating NUL.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32).into());
    }
    let end = buf.iter().position(|&x| x == 0).unwrap_or(buf.len());
    Ok(Some(String::from_utf16(&buf[..end])?))
}
pub fn startup_enabled() -> Result<bool> {
    Ok(startup_value()?.as_deref() == Some(command(&std::env::current_exe()?)?.as_str()))
}
pub fn set_startup(enabled: bool) -> Result<()> {
    ensure!(
        std::env::var_os("NEEDLE_HOME").is_none(),
        "Windows startup is only available with the default data directory."
    );
    let value = command(&std::env::current_exe()?)?;
    let existing = startup_value()?;
    if existing.as_deref() == Some(&value) && enabled || existing.is_none() && !enabled {
        return Ok(());
    }
    if let Some(old) = existing {
        ensure!(
            old == value
                || old
                    .to_lowercase()
                    .ends_with(r#"\needle search.exe" --background"#),
            "Another application is using the Needle Search startup entry."
        );
    }
    // SAFETY: both keys are NUL-terminated constants. Keep the REG_SZ live through the call.
    let status = unsafe {
        if enabled {
            let data = wide(&value);
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME)
        }
    };
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32).into());
    }
    ensure!(
        startup_enabled()? == enabled,
        "Could not verify the Windows startup entry."
    );
    Ok(())
}

pub fn indexer(locations: Option<&Locations>) -> Result<Child> {
    let mut cmd = Command::new(std::env::current_exe()?);
    cmd.creation_flags(BELOW_NORMAL_PRIORITY_CLASS);
    if let Some(loc) = locations {
        loc.validate()?;
        cmd.arg("index").args(&loc.roots);
        for dir in &loc.excluded {
            cmd.arg(if dir.is_absolute() {
                "--exclude"
            } else {
                "--ignore"
            })
            .arg(dir);
        }
    } else {
        cmd.arg("refresh");
    }
    Ok(cmd.spawn()?)
}

pub fn system_idle() -> bool {
    let mut input = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    unsafe {
        GetLastInputInfo(&mut input) != 0
            && windows_sys::Win32::System::SystemInformation::GetTickCount()
                .wrapping_sub(input.dwTime)
                >= 60_000
    }
}

// Watchers cover an open session. Reconcile a gap once, with a longer
// minimum age for large indexes, and back off after a failed attempt.
pub struct Maintenance {
    started: Instant,
    age: Duration,
    pending: bool,
    next: Instant,
}

impl Maintenance {
    pub fn new(home: &Path, setup: bool) -> Self {
        let age = fs::metadata(home.join("CURRENT"))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|time| time.elapsed().ok())
            .unwrap_or_default();
        let started = Instant::now();
        Self {
            age,
            started,
            pending: !setup,
            next: started + Duration::from_secs(90),
        }
    }
    fn due(&self, now: Instant, missed: bool, count: u64) -> bool {
        let minimum = Duration::from_secs(if count >= 250_000 { 86400 } else { 300 });
        now >= self.next
            && (missed || self.pending && self.age + now.duration_since(self.started) >= minimum)
    }
    pub fn ready(&self, missed: bool, count: u64) -> bool {
        self.due(Instant::now(), missed, count)
    }
    pub fn attempted(&mut self) {
        self.next = Instant::now() + Duration::from_secs(3600);
    }
    pub fn finished(&mut self) {
        self.pending = false;
        self.next = Instant::now() + Duration::from_secs(6 * 3600);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn automatic_refresh_is_throttled() {
        let dir = tempfile::tempdir().unwrap();
        let mut m = Maintenance::new(dir.path(), false);
        let start = m.started;
        assert!(!m.due(start, true, 10));
        assert!(m.due(start + Duration::from_secs(95), true, 10));
        assert!(m.due(start + Duration::from_secs(301), false, 10));
        assert!(!m.due(start + Duration::from_secs(301), false, 10_000_000));
        assert!(m.due(start + Duration::from_secs(86401), false, 10_000_000));
        m.attempted();
        assert!(!m.due(start + Duration::from_secs(200), true, 10));
        m.finished();
        assert!(!m.due(start + Duration::from_secs(86401), false, 10_000_000));
    }
    #[test]
    fn quoted_windows_startup_command() {
        assert_eq!(
            command(Path::new(r"C:\Apps\Needle Search.exe")).unwrap(),
            r#""C:\Apps\Needle Search.exe" --background"#
        );
    }
    #[test]
    fn preferences_are_local_and_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = Preferences::load(dir.path()).unwrap();
        assert_eq!(p.shortcut.label(), "Ctrl+Shift+Space");
        p.shortcut = Shortcut(MOD_ALT | MOD_SHIFT, VK_F6);
        p.automatic = false;
        p.remember = false;
        p.save(dir.path()).unwrap();
        assert_eq!(Preferences::load(dir.path()).unwrap(), p);
        assert_eq!(p.shortcut.label(), "Alt+Shift+F6");
        assert!(!Shortcut(0, VK_A).valid());
    }
}
