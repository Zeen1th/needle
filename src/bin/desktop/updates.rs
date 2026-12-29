//! No resident updater. A manual request or an opted-in daily check starts one helper.
use super::*;
use std::{os::windows::process::CommandExt, path::Path};
pub fn powershell() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()))
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
}
#[derive(Default)]
pub struct Updater {
    running: Option<Child>,
    last: Option<Instant>,
}
impl Updater {
    pub fn check(&mut self, home: &Path, manual: bool) -> bool {
        if let Some(p) = &mut self.running
            && !matches!(p.try_wait(), Ok(Some(_)))
        {
            return true;
        }
        let marker = home.join("last-update-check");
        if !manual
            && (self.last.is_some_and(|t| t.elapsed().as_secs() < 86400)
                || std::fs::metadata(&marker)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|m| m.elapsed().ok())
                    .is_some_and(|d| d.as_secs() < 86400))
        {
            return true;
        }
        self.last = Some(Instant::now());
        let Ok(path) = std::env::current_exe() else {
            return false;
        };
        let Ok(child) = Command::new(powershell())
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                include_str!("../../../tools/Update.ps1"),
            ])
            .env("NEEDLE_UPDATE_EXE", path)
            .env("NEEDLE_UPDATE_PID", std::process::id().to_string())
            .env("NEEDLE_UPDATE_VERSION", env!("CARGO_PKG_VERSION"))
            .env("NEEDLE_UPDATE_MANUAL", if manual { "1" } else { "0" })
            .creation_flags(0x08000000)
            .spawn()
        else {
            return false;
        };
        self.running = Some(child);
        let _ = std::fs::write(marker, []);
        true
    }
}
