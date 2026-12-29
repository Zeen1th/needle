//! Explicit launcher modes. No network activity, execution or clipboard writes while typing.
use super::*;
use std::path::Path;
use windows_sys::Win32::UI::Shell::ShellExecuteW;

pub struct Tool {
    pub title: String,
    pub detail: String,
    pub icon: &'static str,
    pub action: Operation,
}
pub enum Operation {
    Copy(String),
    Web(String),
    Run(String),
    Insert(String),
    Settings,
}
impl Tool {
    fn new(title: &str, detail: &str, icon: &'static str, action: Operation) -> Self {
        Self {
            title: title.replace(['\r', '\n', '\t'], " "),
            detail: detail.to_owned(),
            icon,
            action,
        }
    }
    pub fn value(&self) -> &str {
        match &self.action {
            Operation::Copy(t) | Operation::Web(t) | Operation::Run(t) | Operation::Insert(t) => t,
            Operation::Settings => &self.title,
        }
    }
    pub fn activate(&self, hwnd: HWND) -> bool {
        match &self.action {
            Operation::Copy(s) => clipboard::copy(hwnd, s),
            Operation::Web(url) => unsafe {
                (ShellExecuteW(
                    hwnd,
                    w!("open"),
                    wide(url).as_ptr(),
                    null(),
                    null(),
                    SW_SHOWNORMAL,
                ) as usize)
                    > 32
            },
            Operation::Run(spec) => run(hwnd, spec),
            _ => false,
        }
    }
}
fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn lines(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines()
        .filter_map(|s| s.split_once('='))
        .map(|(a, b)| (a.trim(), b.trim()))
}
pub fn validate(text: &str, commands: bool) -> Result<()> {
    let mut seen = std::collections::HashSet::new();
    for line in text.lines().map(str::trim).filter(|s| !s.is_empty()) {
        let (a, b) = line
            .split_once('=')
            .context("Use a shortcut, an equals sign and a full path on each line.")?;
        let a = a.trim();
        ensure!(
            !a.is_empty()
                && a.len() <= 48
                && a.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c)),
            "Use letters, numbers, dashes or underscores for the shortcut."
        );
        ensure!(
            seen.insert(a.to_ascii_lowercase()),
            "Duplicate shortcut {a}"
        );
        let path = Path::new(b.split('|').next().unwrap().trim());
        ensure!(
            path.is_absolute() && !b.contains('\0'),
            "Use an absolute path without quotes for {a}."
        );
        if commands {
            ensure!(
                matches!(extension(path).as_str(), "exe" | "cmd" | "bat" | "ps1"),
                "Commands must point to an EXE, BAT, CMD or PS1 file."
            );
        } else {
            ensure!(
                !b.contains('|'),
                "Arguments are available for commands only."
            );
        }
    }
    Ok(())
}
fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}
pub fn alias(text: &str, input: &str) -> Option<PathBuf> {
    if input.trim().is_empty() {
        return None;
    }
    lines(text)
        .find(|(a, _)| a.eq_ignore_ascii_case(input.trim()))
        .map(|(_, p)| PathBuf::from(p))
        .filter(|p| p.is_absolute())
}
fn run(hwnd: HWND, spec: &str) -> bool {
    let mut parts = spec.split('|').map(str::trim);
    let path = PathBuf::from(parts.next().unwrap_or_default());
    if !path.is_absolute() || !path.is_file() {
        return false;
    }
    let mut command = match extension(&path).as_str() {
        "ps1" => {
            let mut cmd = Command::new(super::updates::powershell());
            cmd.arg("-NoProfile").arg("-File").arg(&path);
            cmd
        }
        "cmd" | "bat" | "exe" => Command::new(&path),
        _ => return false,
    };
    let detail = format!("Run this saved command?\n\n{spec}");
    if unsafe {
        MessageBoxW(
            hwnd,
            wide(&detail).as_ptr(),
            w!("Needle"),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
        )
    } != IDYES
    {
        return true;
    }
    if let Some(parent) = path.parent() {
        command.current_dir(parent);
    }
    command.args(parts).spawn().is_ok()
}
const WEB: &[(&str, &str, &str)] = &[
    ("web:", "Google", "https://www.google.com/search?q="),
    ("ddg:", "DuckDuckGo", "https://duckduckgo.com/?q="),
    (
        "yt:",
        "YouTube",
        "https://www.youtube.com/results?search_query=",
    ),
    ("gh:", "GitHub", "https://github.com/search?q="),
    (
        "wiki:",
        "Wikipedia",
        "https://en.wikipedia.org/wiki/Special:Search?search=",
    ),
];
pub fn results(raw: &str, prefs: &Preferences, clips: &[String]) -> Option<Vec<Tool>> {
    use Operation::*;
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let lower = raw.to_ascii_lowercase();
    if raw == "?" {
        return Some(
            [
                ("Calculator", "="),
                ("Unit conversion", "10 km to mi"),
                ("Clipboard history", "clip: "),
                ("Saved commands", "cmd: "),
                ("Web search", "web: "),
                ("YouTube", "yt: "),
                ("GitHub", "gh: "),
                ("Wikipedia", "wiki: "),
                ("DuckDuckGo", "ddg: "),
                ("Similar names", "~"),
                ("Large files", "size:>1gb "),
                ("Modified today", "modified:today "),
            ]
            .into_iter()
            .map(|(title, prefix)| Tool::new(title, prefix, "\u{E8A7}", Insert(prefix.into())))
            .collect(),
        );
    }
    if let Some(result) = calc::evaluate(raw) {
        return Some(vec![Tool::new(
            &result,
            "Enter to copy the result",
            "\u{E8EF}",
            Copy(result.clone()),
        )]);
    }
    if raw.starts_with('=') {
        return Some(vec![Tool::new(
            "Enter an expression or conversion",
            "Try =(8+4)*3 or 32 f to c",
            "\u{E8EF}",
            Insert("=".into()),
        )]);
    }
    if let Some(search) = lower.strip_prefix("clip:") {
        if !prefs.clipboard {
            return Some(vec![Tool::new(
                "Clipboard history is off",
                "Enter to open Settings and enable text history",
                "\u{E77F}",
                Settings,
            )]);
        }
        let search = search.trim().to_lowercase();
        return Some(
            clips
                .iter()
                .filter(|s| s.to_lowercase().contains(&search))
                .map(|s| {
                    Tool::new(
                        s,
                        "Enter to copy   ·   This session only",
                        "\u{E77F}",
                        Copy(s.clone()),
                    )
                })
                .collect(),
        );
    }
    if let Some(search) = lower.strip_prefix("cmd:") {
        let search = search.trim();
        let mut matches: Vec<_> = lines(&prefs.commands)
            .filter(|(k, _)| k.to_ascii_lowercase().starts_with(search))
            .collect();
        matches.sort_by_key(|(k, _)| k.len());
        if matches.is_empty() {
            return Some(vec![Tool::new(
                "Set up a command",
                "Settings   ·   Aliases and commands",
                "\u{E756}",
                Settings,
            )]);
        }
        return Some(
            matches
                .into_iter()
                .map(|(k, spec)| Tool::new(k, spec, "\u{E756}", Run(spec.to_owned())))
                .collect(),
        );
    }
    for &(prefix, engine, url) in WEB {
        if lower.starts_with(prefix) {
            let term = raw[prefix.len()..].trim();
            if term.is_empty() {
                return Some(vec![Tool::new(
                    &format!("Search {engine}"),
                    "Type a query, then press Enter to open your browser",
                    "\u{E774}",
                    Insert(format!("{prefix} ")),
                )]);
            }
            return Some(vec![Tool::new(
                term,
                &format!("Search {engine} in your browser"),
                "\u{E774}",
                Web(format!("{url}{}", encode(term))),
            )]);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn web_terms_are_encoded_and_commands_are_fixed() {
        let p = Preferences {
            commands: r"build = C:\Apps\Build.exe | --flag".into(),
            ..Default::default()
        };
        assert!(validate(&p.commands, true).is_ok());
        assert!(validate("run = cmd.exe", true).is_err());
        assert!(validate(r"build = C:\X.txt", true).is_err());
        assert_eq!(
            results("gh: C++ & 猫", &p, &[]).unwrap()[0].value(),
            "https://github.com/search?q=C%2B%2B%20%26%20%E7%8C%AB"
        );
        assert!(results(r"G:\Rec\Steam", &p, &[]).is_none());
        assert!(matches!(
            results("cmd: build & calc", &p, &[]).unwrap()[0].action,
            Operation::Settings
        ));
        assert!(matches!(
            results("clip:", &p, &["private".into()]).unwrap()[0].action,
            Operation::Settings
        ));
        assert_eq!(
            alias(r"uh = C:\Apps\Unity Hub.exe", "UH").unwrap(),
            Path::new(r"C:\Apps\Unity Hub.exe")
        );
    }
}
