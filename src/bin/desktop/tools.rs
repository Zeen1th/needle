//! Explicit launcher modes. No network activity, execution or clipboard writes while typing.
use super::*;
use std::path::Path;
use windows_sys::Win32::UI::Shell::ShellExecuteW;

pub struct Tool {
    pub title: String,
    pub detail: String,
    pub icon: &'static str,
    pub action: Operation,
    // Keep the source of website actions separate from their display text.
    pub provider: Option<usize>,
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
            provider: None,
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
fn websites(prefs: &Preferences, default: &modes::Site, term: &str) -> Vec<Tool> {
    let encoded = encode(term);
    let mut rows = Vec::with_capacity(prefs.web.len());
    for (index, site) in prefs.web.iter().enumerate() {
        let primary = site.key == default.key;
        let host = site.host();
        let (detail, action) = if !term.is_empty() {
            (
                host.to_owned(),
                Operation::Web(site.url.replace("{query}", &encoded)),
            )
        } else if primary {
            (
                format!("Open {host}"),
                Operation::Web(format!("https://{host}/")),
            )
        } else {
            (
                host.to_owned(),
                Operation::Insert(modes::gesture(&site.key)),
            )
        };
        let mut row = Tool::new(&site.name, &detail, "\u{E774}", action);
        row.provider = Some(index);
        if primary {
            rows.insert(0, row);
        } else {
            rows.push(row);
        }
    }
    rows
}

pub fn results(raw: &str, prefs: &Preferences, clips: &[String]) -> Option<Vec<Tool>> {
    use Operation::*;
    if let Some((site, term)) = modes::site(raw.trim_start(), prefs) {
        let term = term.trim_end();
        if raw.trim_start().starts_with('@') {
            return Some(websites(prefs, site, term));
        }
        if term.is_empty() {
            return Some(vec![]);
        }
        let url = site.url.replace("{query}", &encode(term));
        let mut result = Tool::new(
            term,
            &format!("Search {} in your browser", site.name),
            "\u{E774}",
            Web(url),
        );
        result.provider = prefs.web.iter().position(|s| s.key == site.key);
        return Some(vec![result]);
    }
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let lower = raw.to_lowercase();
    if let Some(filter) = lower.strip_prefix('?') {
        let filter = filter.trim();
        let mut out = vec![];
        let mut entry =
            |title: &str, detail: &str, icon: &'static str, action: String, provider| {
                if title.to_lowercase().contains(filter) || detail.to_lowercase().contains(filter) {
                    let mut tool = Tool::new(title, detail, icon, Insert(action));
                    tool.provider = provider;
                    out.push(tool);
                }
            };
        for (title, prefix, icon) in [
            ("Calculator", "=", "\u{E8EF}"),
            ("Unit conversion", "10 km to mi", "\u{E8AB}"),
            ("Clipboard history", "clip:", "\u{E77F}"),
            ("Saved commands", "cmd:", "\u{E756}"),
        ] {
            entry(title, prefix, icon, prefix.into(), None);
        }
        for (index, site) in prefs.web.iter().enumerate() {
            entry(
                &format!("Search {}", site.name),
                &modes::key_label(&site.key),
                "\u{E774}",
                modes::gesture(&site.key),
                Some(index),
            );
        }
        for (idx, (title, _, icon)) in modes::FILTERS.iter().enumerate() {
            let k = &prefs.search_keys[idx];
            entry(title, &modes::key_label(k), icon, modes::gesture(k), None);
        }
        for (title, prefix) in [
            ("Similar names", "~"),
            ("Large files", "size:>1gb "),
            ("Modified today", "modified:today "),
        ] {
            entry(title, prefix, "\u{E721}", prefix.into(), None);
        }
        return Some(out);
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
                "Settings   ·   Commands",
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
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picker_offers_every_site_and_keeps_the_assigned_one_first() {
        let mut p = Preferences::default();
        p.web.push(modes::Site {
            name: "Docs".into(),
            key: "rs".into(),
            url: "https://docs.rs/?q={query}".into(),
        });
        p.web[3].key = "@".into();
        let empty = results("@", &p, &[]).unwrap();
        assert_eq!(
            empty
                .iter()
                .map(|t| t.provider.unwrap())
                .collect::<Vec<_>>(),
            [3, 0, 1, 2, 4, 5]
        );
        assert_eq!(empty[0].value(), "https://github.com/");
        assert!(matches!(&empty[3].action,Operation::Insert(s) if s == "yt:"));
        assert_eq!(empty[5].value(), "rs ");
        let typed = results("@ C++ & 猫", &p, &[]).unwrap();
        assert_eq!(
            typed[0].value(),
            "https://github.com/search?q=C%2B%2B%20%26%20%E7%8C%AB"
        );
        assert_eq!(
            typed[3].value(),
            "https://www.youtube.com/results?search_query=C%2B%2B%20%26%20%E7%8C%AB"
        );
        assert_eq!(
            typed[5].value(),
            "https://docs.rs/?q=C%2B%2B%20%26%20%E7%8C%AB"
        );
        assert_eq!(results("yt:cats", &p, &[]).unwrap().len(), 1);
        assert_eq!(results("web:cats", &p, &[]).unwrap().len(), 1);
        p.web.remove(3);
        assert_eq!(results("@", &p, &[]).unwrap()[0].title, "Google");
        p.web.clear();
        assert!(results("@term", &p, &[]).is_none());
    }
    #[test]
    fn custom_sites_work_in_tools_and_use_encoded_terms() {
        let mut p = Preferences::default();
        p.web[0] = modes::Site {
            name: "Docs".into(),
            key: "d".into(),
            url: "https://docs.rs/releases/search?query={query}&lang=en".into(),
        };
        assert_eq!(
            results("d foo & bar", &p, &[]).unwrap()[0].value(),
            "https://docs.rs/releases/search?query=foo%20%26%20bar&lang=en"
        );
        assert_eq!(results("d foo", &p, &[]).unwrap()[0].provider, Some(0));
        assert_eq!(results("?docs", &p, &[]).unwrap()[0].provider, Some(0));
        assert!(
            results("?calculator", &p, &[]).unwrap()[0]
                .provider
                .is_none()
        );
        assert!(results("d ", &p, &[]).unwrap().is_empty());
        assert!(results("web:old", &p, &[]).is_none());
        assert_eq!(results("?docs", &p, &[]).unwrap()[0].value(), "d ");
    }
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
