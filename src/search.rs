use crate::{
    filters::{self, Kind},
    index::Index,
};
use memchr::{memchr, memmem::Finder, memrchr};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub const LIMIT: usize = 10;
pub type Hit = (PathBuf, bool);

fn executable_order(hit: &Hit) -> (u8, usize) {
    let path = hit.0.to_string_lossy().to_lowercase();
    let rank = if path.contains("\\installer\\")
        || path.contains("\\winsxs\\")
        || path.contains("\\temp\\")
        || path.contains("\\package cache\\")
    {
        2
    } else if path.contains("\\program files\\")
        || path.contains("\\program files (x86)\\")
        || path.contains("\\appdata\\local\\programs\\")
        || path.contains("\\windows\\system32\\")
        || path.ends_with("\\windows\\explorer.exe")
    {
        0
    } else {
        1
    };
    (rank, path.len())
}

// Keep fuzzy lookups out of exact filters and the count protocol. One word,
// one edit. The common transposition case is considered first.
pub fn is_fuzzy_candidate(text: &str) -> bool {
    fuzzy_word(text).is_some()
}
pub(crate) fn fuzzy_word(raw: &str) -> Option<String> {
    let w = raw
        .trim()
        .strip_prefix('~')
        .unwrap_or(raw.trim())
        .trim_start();
    ((4..=32).contains(&w.len()) && w.bytes().all(|b| b.is_ascii_alphanumeric()))
        .then(|| w.to_ascii_lowercase())
}
pub(crate) fn typo_rank(typed: &[u8], word: &[u8]) -> Option<u8> {
    if typed.len().abs_diff(word.len()) > 1 {
        return None;
    }
    let i = typed.iter().zip(word).take_while(|(a, b)| a == b).count();
    let (a, b) = (&typed[i..], &word[i..]);
    if a == b {
        return Some(0);
    }
    if a.len() == b.len() {
        if a.len() >= 2 && a[0] == b[1] && a[1] == b[0] && a[2..] == b[2..] {
            return Some(1);
        }
        if a[1..] == b[1..] {
            return Some(3);
        }
    } else if (a.len() > b.len() && a[1..] == *b) || (b.len() > a.len() && b[1..] == *a) {
        return Some(2);
    }
    None
}

#[derive(Default)]
pub(crate) struct Query {
    conditions: crate::attributes::Conditions,
    terms: Vec<String>,
    phrase: Option<String>,
    paths: Vec<String>,
    ext: HashSet<String>,
    directory: Option<bool>,
}

impl Query {
    fn set_kind(&mut self, directory: bool) -> Option<()> {
        if self.directory.is_some_and(|current| current != directory) {
            return None;
        }
        self.directory = Some(directory);
        Some(())
    }

    fn extensions(&mut self, list: &str) -> Option<()> {
        self.set_kind(false)?;
        let allowed: HashSet<String> = list
            .split(';')
            .map(|ext| ext.trim_start_matches('.'))
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        if self.ext.is_empty() {
            self.ext = allowed;
        } else {
            self.ext.retain(|ext| allowed.contains(ext));
        }
        (!self.ext.is_empty()).then_some(())
    }

    pub(crate) fn parse(raw: &str) -> Option<Self> {
        if raw.contains('\0') {
            return None;
        }
        let mut q = Self::default();
        // Only a leading, unquoted bang is special. C:\!Sample and "!Sample" are literal.
        let mut raw = raw.trim();
        if let Some(body) = raw.strip_prefix('!') {
            q.set_kind(true)?;
            raw = body;
        }
        let mut part = String::new();
        let mut quoted = false;
        let mut literal = false;
        for c in raw.to_lowercase().chars().chain(['\0']) {
            if c == '"' {
                if part.is_empty() && !quoted {
                    literal = true;
                }
                quoted = !quoted;
                continue;
            }
            if c != '\0' && (quoted || !c.is_whitespace()) {
                part.push(c);
                continue;
            }
            let mut word = std::mem::take(&mut part);
            if !literal {
                if let Some(value) = word.strip_prefix("size:") {
                    q.set_kind(false)?;
                    q.conditions.size(value)?;
                    continue;
                }
                if let Some(value) = word.strip_prefix("modified:") {
                    q.conditions.modified(value)?;
                    continue;
                }
            }
            if !std::mem::take(&mut literal)
                && !word.starts_with('!')
                && let Some((filter, rest)) = filters::split(&word)
            {
                match filter.kind {
                    Kind::Folders => q.set_kind(true)?,
                    Kind::Files => q.set_kind(false)?,
                    Kind::Group(list) => q.extensions(list)?,
                    Kind::Extension => {
                        q.extensions(rest)?;
                        continue;
                    }
                }
                word = rest.to_owned();
            }
            if word.is_empty() {
                continue;
            }
            if word.contains(['\\', '/']) || word.ends_with(':') {
                let segment = word.replace('/', "\\");
                if let Some((_, name)) = segment.rsplit_once('\\')
                    && !name.is_empty()
                {
                    q.terms.push(name.to_owned());
                }
                q.paths.push(segment);
            } else {
                q.terms.push(word);
            }
        }
        if q.terms.is_empty()
            && q.paths.is_empty()
            && q.ext.is_empty()
            && q.directory.is_none()
            && !q.conditions.active()
        {
            return None;
        }
        // A trailing separator by itself looks up the folder. Reconstructing
        // millions of paths while a user is still typing a drive is wasteful.
        if q.terms.is_empty() && q.ext.is_empty() && !q.paths.is_empty() {
            let path = q.paths.last_mut()?;
            *path = path.trim_end_matches('\\').to_owned();
            let name = path.rsplit('\\').next()?;
            if name.is_empty() || name.ends_with(':') {
                return None;
            }
            q.terms.push(name.to_string());
            q.set_kind(true)?;
        }
        // Rank the phrase as typed before unordered word matches. The scan
        // can still use the longest individual term as its fast anchor.
        if q.terms.len() > 1 {
            q.phrase = Some(q.terms.join(" "));
        }
        if q.ext.len() == 1
            && let Some(ext) = q.ext.iter().next()
            && q.terms.iter().all(|t| t.len() <= ext.len())
        {
            q.terms.push(format!(".{ext}"));
        }
        q.terms.sort_unstable_by_key(|s| std::cmp::Reverse(s.len()));
        Some(q)
    }

    pub(crate) fn filename_matches(&self, folded: &[u8], skip: usize) -> bool {
        self.terms
            .iter()
            .skip(skip)
            .all(|t| memchr::memmem::find(folded, t.as_bytes()).is_some())
            && (self.ext.is_empty()
                || memrchr(b'.', folded)
                    .and_then(|i| std::str::from_utf8(&folded[i + 1..]).ok())
                    .is_some_and(|ext| self.ext.contains(ext)))
    }

    pub(crate) fn path_matches(&self, path: &Path, dir: bool) -> bool {
        self.basic_path(path, dir)
            && (!self.conditions.active()
                || path
                    .symlink_metadata()
                    .is_ok_and(|m| self.conditions.matches(&crate::attributes::pack(&m))))
    }
    fn basic_path(&self, path: &Path, dir: bool) -> bool {
        if self.directory.is_some_and(|d| dir != d) {
            return false;
        }
        if self.paths.is_empty() {
            return true;
        }
        let folded = path.to_string_lossy().to_lowercase();
        self.paths.iter().all(|p| folded.contains(p))
    }
}

pub struct Results {
    pub hits: Vec<Hit>,
    pub count: usize,
}

// Binary search the sorted NUL-delimited strings without paging in a second index.
fn lower_bound(data: &[u8], key: &[u8]) -> usize {
    let (mut lo, mut hi) = (0, data.len());
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let start = memrchr(0, &data[lo..mid]).map_or(lo, |i| lo + i + 1);
        let end = mid + memchr(0, &data[mid..hi]).unwrap();
        if &data[start..end] < key {
            lo = end + 1;
        } else {
            hi = start;
        }
    }
    lo
}

// Visit disjoint ranges. Exact filenames and executable stems precede
// prefixes, followed by ordinary substring hits. Every name is visited at most once.
fn ranked_ranges(data: &[u8], term: Option<&String>) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::with_capacity(6);
    let Some(term) = term else {
        ranges.push(0..data.len());
        return ranges;
    };
    let key = term.as_bytes();
    let start = lower_bound(data, key);
    if !data[start..].starts_with(key) {
        ranges.push(0..data.len());
        return ranges;
    }
    let exact = if data[start + key.len()] == 0 {
        start + key.len() + 1
    } else {
        start
    };
    let exe_key = format!("{term}.exe\0");
    let exe_start = lower_bound(data, &exe_key.as_bytes()[..exe_key.len() - 1]);
    let exe_end = if data[exe_start..].starts_with(exe_key.as_bytes()) {
        exe_start + exe_key.len()
    } else {
        exe_start
    };
    let mut upper = key.to_vec();
    upper.push(255);
    let end = lower_bound(data, &upper);
    ranges.extend([
        exe_start..exe_end,
        start..exact,
        exact..exe_start,
        exe_end..end,
        0..start,
        end..data.len(),
    ]);
    ranges
}

impl Index {
    /// Search only the sorted prefixes that are one edit away. No dictionary
    /// or second in-memory name index is needed.
    pub fn suggestions(&self, raw: &str, live: bool) -> Vec<Hit> {
        let Some(word) = fuzzy_word(raw) else {
            return vec![];
        };
        let data = &self.names[..self.info["name_bytes"].as_u64().unwrap() as usize];
        let mut keys = HashSet::new();
        let mut possible = Vec::new();
        let w = word.as_bytes();
        let mut consider = |key: &[u8]| {
            if !keys.insert(key.to_vec()) {
                return;
            }
            let rank = typo_rank(w, key).unwrap();
            let mut i = lower_bound(data, key);
            for _ in 0..24 {
                if !data[i..].starts_with(key) {
                    break;
                }
                let end = i + memchr(0, &data[i..]).unwrap();
                let tail = &data[i + key.len()..end];
                if tail.first().is_none_or(|c| !c.is_ascii_alphanumeric()) {
                    let weight = match tail {
                        b".exe" | b".lnk" | b".url" => 0,
                        b"" => 1,
                        _ => 2,
                    };
                    possible.push((rank, weight, tail.len(), i));
                }
                i = end + 1;
            }
        };
        consider(w);
        for i in 0..=w.len() {
            let mut v = w.to_vec();
            if i + 1 < w.len() {
                v.swap(i, i + 1);
                consider(&v);
                v.swap(i, i + 1);
            }
            if i < w.len() {
                v.remove(i);
                consider(&v);
                v.insert(i, w[i]);
            }
            for &c in b"abcdefghijklmnopqrstuvwxyz0123456789" {
                v.insert(i, c);
                consider(&v);
                v.remove(i);
                if i < w.len() {
                    v[i] = c;
                    consider(&v);
                    v[i] = w[i];
                }
            }
        }
        possible.sort_unstable();
        let mut hits = vec![];
        for (_, _, _, i) in possible.into_iter().take(64) {
            for id in self.range(i).take(8) {
                let hit = self.path(id);
                if !live || hit.0.symlink_metadata().is_ok_and(|m| m.is_dir() == hit.1) {
                    hits.push(hit);
                    break;
                }
            }
            if hits.len() == LIMIT {
                break;
            }
        }
        hits
    }

    // Return the first page, or count all results as well for coverage comparisons.
    pub fn search(&self, raw: &str, count_all: bool, changes: Option<&[Hit]>) -> Results {
        if raw.trim_start().starts_with('~') && fuzzy_word(raw).is_some() {
            let hits = self.suggestions(raw, changes.is_some());
            return Results {
                count: hits.len(),
                hits,
            };
        }
        let mut result = Results {
            hits: Vec::with_capacity(LIMIT),
            count: 0,
        };
        let Some(q) = Query::parse(raw) else {
            return result;
        };
        let add = |result: &mut Results, hit: Hit| {
            if if changes.is_some() {
                q.path_matches(&hit.0, hit.1)
            } else {
                q.basic_path(&hit.0, hit.1)
            } {
                if changes.is_some()
                    && (result.hits.contains(&hit)
                        || !hit.0.symlink_metadata().is_ok_and(|m| m.is_dir() == hit.1))
                {
                    return false;
                }
                result.count += 1;
                if result.hits.len() < LIMIT {
                    result.hits.push(hit);
                }
            }
            !count_all && result.hits.len() == LIMIT
        };
        if let Some(new) = changes {
            for hit in new.iter().rev() {
                if let Some(name) = hit.0.file_name()
                    && q.filename_matches(name.to_string_lossy().to_lowercase().as_bytes(), 0)
                    && add(&mut result, hit.clone())
                {
                    return result;
                }
            }
        }
        let matches_attr = |id: usize| {
            let offset = id * crate::attributes::WIDTH;
            self.attributes
                .as_ref()
                .is_some_and(|map| q.conditions.matches(&map[offset..]))
        };
        if q.conditions.active() {
            if self.attributes.is_none() {
                return result;
            }
            if q.terms.is_empty() && q.ext.is_empty() {
                for id in 0..self.info["entries"].as_u64().unwrap() as usize {
                    if matches_attr(id) && add(&mut result, self.path(id)) {
                        break;
                    }
                }
                return result;
            }
        }
        let anchor = q.terms.first().map(|s| Finder::new(s.as_bytes()));
        let skip = usize::from(anchor.is_some());
        let data = &self.names[..self.info["name_bytes"].as_u64().unwrap() as usize];
        for span in ranked_ranges(data, q.phrase.as_ref().or_else(|| q.terms.first())) {
            let mut cursor = span.start;
            let data = &data[..span.end];
            while cursor < data.len() {
                let (start, pos) = if let Some(finder) = &anchor {
                    let Some(offset) = finder.find(&data[cursor..]) else {
                        break;
                    };
                    let pos = cursor + offset;
                    let start = memrchr(0, &data[cursor..pos]).map_or(cursor, |i| cursor + i + 1);
                    (start, pos)
                } else {
                    (cursor, cursor)
                };
                let end = pos + memchr(0, &data[pos..]).unwrap();
                cursor = end + 1;
                if !q.filename_matches(&data[start..end], skip) {
                    continue;
                }
                let range = self.range(start);
                if q.conditions.active() {
                    for id in range {
                        if matches_attr(id) && add(&mut result, self.path(id)) {
                            return result;
                        }
                    }
                    continue;
                }
                if q.directory == Some(true) {
                    for id in range {
                        if self.is_directory(id) && add(&mut result, self.path(id)) {
                            return result;
                        }
                    }
                    continue;
                }
                // Prefer installed applications over cached installer copies. Bound
                // the number of path lookups even for widely duplicated tools.
                if result.hits.len() < LIMIT
                    && data[start..end].ends_with(b".exe")
                    && (2..=128).contains(&range.len())
                {
                    let mut candidates = range.map(|id| self.path(id)).collect::<Vec<_>>();
                    candidates.sort_by_cached_key(executable_order);
                    for hit in candidates {
                        if add(&mut result, hit) {
                            return result;
                        }
                    }
                    continue;
                }
                if count_all && q.paths.is_empty() && q.directory.is_none() && q.ext.is_empty() {
                    result.count += range.len();
                    result.hits.extend(
                        range
                            .take(LIMIT - result.hits.len())
                            .map(|id| self.path(id)),
                    );
                    continue;
                }
                for id in range {
                    if add(&mut result, self.path(id)) {
                        return result;
                    }
                }
            }
        }
        result
    }
}
