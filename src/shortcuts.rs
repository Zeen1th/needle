//! The launcher also sees shortcuts on redirected Desktops (including OneDrive)
//! that can fall outside a normal drive scan. It never resolves their targets here.
use crate::{
    crawl::can_descend,
    search::{Hit, LIMIT, Query},
};
use std::{
    fs,
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_sys::Win32::UI::Shell::{
    CSIDL_COMMON_DESKTOPDIRECTORY, CSIDL_COMMON_PROGRAMS, CSIDL_DESKTOPDIRECTORY, CSIDL_PROGRAMS,
    SHGetFolderPathW,
};

#[derive(Default)]
pub struct Shortcuts(Vec<(String, PathBuf)>);

pub fn is_link(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("lnk") || s.eq_ignore_ascii_case("url"))
}

pub fn display_name(path: &Path, directory: bool) -> String {
    let name = if !directory && is_link(path) {
        path.file_stem()
    } else {
        path.file_name()
    };
    name.unwrap_or_default().to_string_lossy().into_owned()
}

impl Shortcuts {
    pub fn discover(excluded: &[PathBuf]) -> Self {
        let mut shortcuts = Self::default();
        for (id, recurse) in [
            (CSIDL_DESKTOPDIRECTORY, false),
            (CSIDL_COMMON_DESKTOPDIRECTORY, false),
            (CSIDL_PROGRAMS, true),
            (CSIDL_COMMON_PROGRAMS, true),
        ] {
            let mut buffer = [0u16; 260];
            // SAFETY: SHGetFolderPathW requires a writable MAX_PATH buffer.
            if unsafe {
                SHGetFolderPathW(null_mut(), id as i32, null_mut(), 0, buffer.as_mut_ptr())
            } != 0
            {
                continue;
            }
            if let Some(n) = buffer.iter().position(|&c| c == 0)
                && n != 0
            {
                shortcuts.collect(
                    PathBuf::from(String::from_utf16_lossy(&buffer[..n])),
                    recurse,
                    excluded,
                );
            }
        }
        shortcuts
    }

    fn collect(&mut self, root: PathBuf, recurse: bool, excluded: &[PathBuf]) {
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            if crate::locations::hidden(&dir, excluded) {
                continue;
            }
            let Ok(entries) = fs::read_dir(dir) else {
                continue;
            };
            for item in entries.flatten() {
                let Ok(meta) = item.metadata() else { continue };
                if recurse && can_descend(&meta) {
                    stack.push(item.path());
                } else if meta.is_file()
                    && is_link(&item.path())
                    && !crate::locations::hidden(&item.path(), excluded)
                {
                    self.0.push((
                        item.file_name().to_string_lossy().to_lowercase(),
                        item.path(),
                    ));
                }
            }
        }
    }

    pub fn suggest(&self, raw: &str, hits: &mut Vec<Hit>) {
        let Some(word) = crate::search::fuzzy_word(raw) else {
            return;
        };
        let mut matches = vec![];
        for (name, path) in &self.0 {
            let first = name
                .split(|c: char| !c.is_ascii_alphanumeric())
                .next()
                .unwrap_or("");
            if let Some(rank) = crate::search::typo_rank(word.as_bytes(), first.as_bytes()) {
                matches.push((rank, name.len(), path));
            }
        }
        matches.sort_unstable();
        for (_, _, path) in matches.into_iter().take(3).rev() {
            if path.is_file() {
                hits.retain(|(p, _)| p != path);
                hits.insert(0, (path.clone(), false));
            }
        }
        hits.truncate(LIMIT);
    }
    pub fn prioritize(&self, raw: &str, hits: &mut Vec<Hit>) {
        let Some(query) = Query::parse(raw) else {
            return;
        };
        let typed = crate::filters::name_part(raw).trim_end().to_lowercase();
        let mut matches: Vec<_> = self
            .0
            .iter()
            .filter(|(name, path)| {
                query.filename_matches(name.as_bytes(), 0) && query.path_matches(path, false)
            })
            .collect();
        matches.sort_by_key(|(name, _)| {
            let stem = name.rsplit_once('.').unwrap().0;
            (
                if stem == typed {
                    0
                } else if stem.starts_with(&typed) {
                    1
                } else {
                    2
                },
                stem.len(),
                name.as_str(),
            )
        });
        let mut results: Vec<Hit> = Vec::with_capacity(LIMIT);
        for (_, path) in matches {
            if path.is_file() && !results.iter().any(|(p, _)| p == path) {
                results.push((path.clone(), false));
                if results.len() == 5 {
                    break;
                }
            }
        }
        if results.is_empty() {
            return;
        }
        for hit in hits.drain(..) {
            if results.len() == LIMIT {
                break;
            }
            if !results.contains(&hit) {
                results.push(hit);
            }
        }
        *hits = results;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_link_beats_matching_folders_and_respects_filters() {
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("Path Finder.url");
        std::fs::write(&link, b"").unwrap();
        let mut shortcuts = Shortcuts::default();
        shortcuts.collect(dir.path().to_path_buf(), false, &[]);
        let folder = (PathBuf::from(r"C:\Path"), true);
        let mut hits = vec![folder.clone(), (link.clone(), false)];
        shortcuts.prioritize("path", &mut hits);
        assert_eq!(hits, vec![(link.clone(), false), folder.clone()]);
        assert_eq!(display_name(&link, false), "Path Finder");
        for query in [
            "folder:path",
            "!path",
            "! path",
            "doc:path",
            "exe: path",
            "ext:pdf path",
            "unrelated",
        ] {
            let mut hits = vec![folder.clone()];
            shortcuts.prioritize(query, &mut hits);
            assert_eq!(hits, vec![folder.clone()]);
        }
    }
}
