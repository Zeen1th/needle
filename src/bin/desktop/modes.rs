//! Desktop shortcuts are input gestures. Only the text to the right of the
//! active label belongs to the edit control. The CLI syntax stays stable.
use super::*;
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Site {
    pub name: String,
    pub key: String,
    pub url: String,
}
impl Site {
    pub fn host(&self) -> &str {
        self.url
            .strip_prefix("https://")
            .and_then(|s| s.split(['/', '?', '#']).next())
            .unwrap_or("")
    }
}
pub fn defaults() -> Vec<Site> {
    [
        ("Google", "web:", "https://www.google.com/search?q={query}"),
        ("DuckDuckGo", "ddg:", "https://duckduckgo.com/?q={query}"),
        (
            "YouTube",
            "yt:",
            "https://www.youtube.com/results?search_query={query}",
        ),
        ("GitHub", "gh:", "https://github.com/search?q={query}"),
        (
            "Wikipedia",
            "wiki:",
            "https://en.wikipedia.org/wiki/Special:Search?search={query}",
        ),
    ]
    .into_iter()
    .map(|(name, key, url)| Site {
        name: name.into(),
        key: key.into(),
        url: url.into(),
    })
    .collect()
}
pub const FILTERS: [(&str, &str, &str); 4] = [
    ("Folders", "!", "\u{E8B7}"),
    ("Files", "file:", "\u{E8A5}"),
    ("Favorites", "fav:", "\u{E734}"),
    ("Recent", "recent:", "\u{E823}"),
];
pub fn default_keys() -> [String; 4] {
    FILTERS.map(|(_, k, _)| k.to_owned())
}
const BUILTINS: [(&str, &str, &str); 5] = [
    ("Tools", "?", "\u{E80A}"),
    ("Clipboard", "clip:", "\u{E77F}"),
    ("Commands", "cmd:", "\u{E756}"),
    ("Calculator", "=", "\u{E8EF}"),
    ("Similar", "~", "\u{E721}"),
];
fn word(k: &str) -> bool {
    k.ends_with(|c: char| c.is_ascii_alphanumeric())
}
pub fn gesture(k: &str) -> String {
    if word(k) {
        format!("{k} ")
    } else {
        k.to_string()
    }
}
pub fn key_label(k: &str) -> String {
    if word(k) {
        format!("{k} + Space")
    } else {
        k.to_owned()
    }
}
fn take<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    if key.is_empty() || !text.get(..key.len())?.eq_ignore_ascii_case(key) {
        return None;
    }
    let rest = &text[key.len()..];
    if word(key) && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    Some(rest.trim_start())
}
pub fn validate(p: &Preferences) -> Result<()> {
    let mut used = std::collections::HashSet::new();
    for (i, key) in p
        .search_keys
        .iter()
        .chain(p.web.iter().map(|s| &s.key))
        .enumerate()
    {
        let letters = key.strip_suffix(':').unwrap_or(key);
        let named = !letters.is_empty()
            && letters.bytes().all(|b| b.is_ascii_alphanumeric())
            && letters.as_bytes()[0].is_ascii_alphabetic()
            && !(key.ends_with(':') && letters.len() == 1);
        ensure!(
            key.len() <= 14 && (named || (key.len() == 1 && "!@#$%&;+".contains(key))),
            "Choose a word, a prefix like find: or a symbol like ! or @."
        );
        let code = key.to_ascii_lowercase();
        ensure!(
            used.insert(code.clone()),
            "“{key}” is already in use. Choose a different shortcut."
        );
        ensure!(
            !BUILTINS.iter().any(|b| code == b.1)
                && !matches!(code.as_str(), "folder:" | "size:" | "modified:")
                && !filters::FILTERS.iter().skip(2).any(|f| code == f.token)
                && !FILTERS
                    .iter()
                    .enumerate()
                    .any(|(n, (_, k, _))| *k == code && n != i),
            "{key} is already used by a built-in filter."
        );
    }
    for site in &p.web {
        ensure!(
            !site.name.is_empty()
                && site.name.chars().count() <= 36
                && !site.name.chars().any(char::is_control),
            "Enter a site name of up to 36 characters."
        );
        let host = site.host();
        ensure!(
            !host.is_empty()
                && host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
                && !host.starts_with(['.', '-'])
                && !host.ends_with(['.', '-'])
                && site.url.matches("{query}").count() == 1
                && !site.url.contains(['\\', '"', '<', '>'])
                && !site
                    .url
                    .chars()
                    .any(|c| c.is_control() || c.is_whitespace()),
            "Use an HTTPS URL with one {{query}} in the path or search parameters."
        );
    }
    Ok(())
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mode {
    pub name: String,
    pub code: String,
    pub icon: &'static str,
    pub web: bool,
}
impl Mode {
    pub fn start<'a>(text: &'a str, p: &Preferences) -> Option<(Self, &'a str)> {
        let text = text.trim_start();
        let make = |name: &str, code: &str, icon, web| Self {
            name: name.into(),
            code: code.into(),
            icon,
            web,
        };
        for (name, key, icon) in BUILTINS {
            if let Some(body) = take(text, key) {
                return Some((make(name, key, icon, false), body));
            }
        }
        for (i, (name, code, icon)) in FILTERS.into_iter().enumerate() {
            if let Some(body) = take(text, &p.search_keys[i])
                .or_else(|| take(text, if i == 0 { "folder:" } else { code }))
            {
                return Some((make(name, code, icon, false), body));
            }
        }
        if let Some((provider, body)) = site(text, p) {
            let key = if text.starts_with('@') {
                "@".into()
            } else {
                gesture(&provider.key)
            };
            return Some((make(&provider.name, &key, "\u{E774}", true), body));
        }
        for f in filters::FILTERS.iter().skip(2) {
            if f.kind != filters::Kind::Extension
                && let Some(body) = take(text, f.token)
            {
                return Some((make(f.label, f.token, "\u{E8A5}", false), body));
            }
        }
        None
    }
    pub fn web_picker(&self) -> bool {
        self.web && self.code == "@"
    }
    pub fn label(&self) -> &str {
        if self.web_picker() { "Web" } else { &self.name }
    }
    pub fn hint(&self) -> String {
        if self.web_picker() {
            return format!("Search {} or choose a site…", self.name);
        }
        if self.web {
            return format!("Search {}…", self.name);
        }
        match self.code.as_str() {
            "?" => "Find a tool or website…".into(),
            "=" => "Enter a calculation or conversion…".into(),
            "~" => "Type a similar name…".into(),
            "cmd:" => "Find a saved command…".into(),
            "clip:" => "Search clipboard history…".into(),
            _ => format!("Search {}…", self.name.to_lowercase()),
        }
    }
}
pub fn site<'a, 'b>(text: &'a str, p: &'b Preferences) -> Option<(&'b Site, &'a str)> {
    // An explicit @ assignment wins. On a new installation web: also
    // supplies the default for the picker without changing saved shortcuts.
    if let Some(body) = take(text, "@") {
        if p.search_keys.iter().any(|key| key == "@") {
            return None;
        }
        let provider = p
            .web
            .iter()
            .find(|s| s.key == "@")
            .or_else(|| p.web.iter().find(|s| s.key.eq_ignore_ascii_case("web:")))?;
        return Some((provider, body));
    }
    p.web
        .iter()
        .find_map(|s| take(text, &s.key).map(|body| (s, body)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modes_preserve_names_and_wait_for_words() {
        let mut p = Preferences::default();
        validate(&p).unwrap();
        for (s, expected) in [
            ("!Folder", "Folder"),
            ("!  🦀", "🦀"),
            ("folder: Design", "Design"),
            ("!", ""),
        ] {
            let (m, b) = Mode::start(s, &p).unwrap();
            assert_eq!(m.name, "Folders");
            assert_eq!(b, expected);
        }
        for s in [r#"C:\!Sample"#, r#""!Sample""#, "hello!", r"G:\Music"] {
            assert!(Mode::start(s, &p).is_none());
        }
        p.search_keys[0] = "#".into();
        p.web[0].key = "g".into();
        validate(&p).unwrap();
        assert!(Mode::start("!a", &p).is_none());
        assert_eq!(Mode::start("#a", &p).unwrap().1, "a");
        p.search_keys[1] = "files".into();
        assert_eq!(Mode::start("files diary", &p).unwrap().1, "diary");
        assert_eq!(Mode::start("file:diary", &p).unwrap().0.name, "Files");
        for s in ["g", "game", "G:\\Test"] {
            assert!(Mode::start(s, &p).is_none());
        }
        assert_eq!(Mode::start("G game", &p).unwrap().1, "game");
        p.web[1].key = "G".into();
        assert!(validate(&p).is_err());
        p.web[1].key = "G:".into();
        assert!(validate(&p).is_err());
    }
    #[test]
    fn picker_respects_existing_shortcuts() {
        let mut p = Preferences::default();
        let (mode, term) = Mode::start("@  demo", &p).unwrap();
        assert!(mode.web_picker());
        assert_eq!((mode.name.as_str(), term), ("Google", "demo"));
        assert!(!Mode::start("web:test", &p).unwrap().0.web_picker());
        p.web[2].key = "@".into();
        assert_eq!(Mode::start("@", &p).unwrap().0.name, "YouTube");
        p.web[2].key = "yt:".into();
        p.search_keys[0] = "@".into();
        assert!(site("@", &p).is_none());
        assert_eq!(Mode::start("@", &p).unwrap().0.name, "Folders");
        p.search_keys[0] = "!".into();
        p.web.clear();
        assert!(Mode::start("@", &p).is_none());
    }
    #[test]
    fn website_templates_are_http_searches_only() {
        for invalid in [
            "file:///c:/{query}",
            "javascript:{query}",
            "https://{query}.test/",
            "https://example.com",
            "https://example.com/{query}{query}",
            "https://bad\\path/{query}",
        ] {
            let mut p = Preferences::default();
            p.web[0].url = invalid.into();
            assert!(validate(&p).is_err());
        }
    }
}
