//! Personal results belong to the desktop launcher, independently of the index.
use crate::search::{Hit, LIMIT, Query};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

const MAX_LAUNCHES: usize = 256;
const HOME_RECENTS: usize = 10;
const PROMOTED: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    All,
    Favorites,
    Recent,
}

pub const SCOPES: &[(Scope, &str, &str)] = &[
    (Scope::Favorites, "fav:", "Favorites"),
    (Scope::Recent, "recent:", "Recent items"),
];

impl Scope {
    pub fn split(raw: &str) -> (Self, &str) {
        let raw = raw.trim_start();
        for &(scope, token, _) in SCOPES {
            if raw
                .get(..token.len())
                .is_some_and(|p| p.eq_ignore_ascii_case(token))
            {
                return (scope, raw[token.len()..].trim_start());
            }
        }
        (Scope::All, raw)
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Launch {
    query: String,
    hit: Hit,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct History {
    #[serde(skip)]
    file: Option<PathBuf>,
    #[serde(skip)]
    starred: HashSet<String>,
    favorites: Vec<Hit>,
    launches: Vec<Launch>,
}

fn key(hit: &Hit) -> String {
    hit.0.to_string_lossy().to_lowercase()
}

fn matches(hit: &Hit, query: Option<&Query>) -> bool {
    let (path, dir) = hit;
    path.is_absolute()
        && query.is_none_or(|q| {
            q.path_matches(path, *dir)
                && path.file_name().is_some_and(|name| {
                    q.filename_matches(name.to_string_lossy().to_lowercase().as_bytes(), 0)
                })
        })
}

impl History {
    pub fn load(home: &Path) -> Result<Self> {
        let file = home.join("history.json");
        let mut history: Self = match fs::read(&file) {
            Ok(data) => serde_json::from_slice(&data)?,
            Err(e) if e.kind() == ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e.into()),
        };
        history.launches.truncate(MAX_LAUNCHES);
        history.starred = history.favorites.iter().map(key).collect();
        history.file = Some(file);
        Ok(history)
    }

    pub fn save(&self) -> Result<()> {
        // A read error leaves the launcher usable, but never overwrites the unreadable data.
        let file = self.file.as_ref().context("History unavailable")?;
        let temp = file.with_extension("json.tmp");
        fs::write(&temp, serde_json::to_vec(self)?)?;
        fs::rename(temp, file)?;
        Ok(())
    }

    pub fn is_favorite(&self, hit: &Hit) -> bool {
        !self.starred.is_empty() && self.starred.contains(&key(hit))
    }

    pub fn toggle(&mut self, hit: &Hit) {
        let path = key(hit);
        if self.starred.remove(&path) {
            self.favorites.retain(|item| key(item) != path);
        } else {
            self.starred.insert(path);
            self.favorites.insert(0, hit.clone());
        }
    }

    pub fn record(&mut self, raw: &str, hit: &Hit) {
        self.launches.insert(
            0,
            Launch {
                query: Scope::split(raw).1.trim_end().to_lowercase(),
                hit: hit.clone(),
            },
        );
        self.launches.truncate(MAX_LAUNCHES);
    }

    pub fn has_recent(&self) -> bool {
        !self.launches.is_empty()
    }

    pub fn clear_recent(&mut self) {
        self.launches.clear();
    }

    /// Also consider choices outside the index's first page. Check the same name,
    /// type and path constraints before doing any filesystem IO for these items.
    pub fn results(&self, raw: &str, search: impl FnOnce() -> Vec<Hit>) -> Vec<Hit> {
        self.results_excluding(raw, &[], search)
    }

    pub fn results_excluding(
        &self,
        raw: &str,
        excluded: &[PathBuf],
        search: impl FnOnce() -> Vec<Hit>,
    ) -> Vec<Hit> {
        let (scope, text) = Scope::split(raw);
        let text = text.trim_end();
        let regular = scope == Scope::All && !text.is_empty();
        if regular && self.favorites.is_empty() && !self.has_recent() {
            return search();
        }
        let query = if text.is_empty() {
            None
        } else if let Some(q) = Query::parse(text) {
            Some(q)
        } else {
            return Vec::new();
        };
        let mut seen = HashSet::new();
        let mut eligible = |hit: &Hit| {
            matches(hit, query.as_ref())
                && !crate::locations::hidden(&hit.0, excluded)
                && seen.insert(key(hit))
                && hit
                    .0
                    .symlink_metadata()
                    .is_ok_and(|meta| meta.is_dir() == hit.1)
        };
        let mut hits = Vec::new();
        if !regular {
            if scope != Scope::Recent {
                hits.extend(self.favorites.iter().filter(|h| eligible(h)).cloned());
            }
            if scope != Scope::Favorites {
                let limit = if scope == Scope::All {
                    HOME_RECENTS
                } else {
                    MAX_LAUNCHES
                };
                hits.extend(
                    self.launches
                        .iter()
                        .map(|l| &l.hit)
                        .filter(|h| eligible(h))
                        .take(limit)
                        .cloned(),
                );
            }
            return hits;
        }

        // Exact query choices win over general popularity. Recency breaks ties.
        // The list is newest first, so the first occurrence has the lowest index.
        #[derive(Default)]
        struct Score {
            starred: bool,
            exact: usize,
            total: usize,
            first: usize,
        }
        let text = text.to_lowercase();
        let mut candidates = HashMap::new();
        for (i, hit) in self.favorites.iter().enumerate() {
            candidates.insert(
                key(hit),
                (
                    hit,
                    Score {
                        starred: true,
                        first: i,
                        ..Score::default()
                    },
                ),
            );
        }
        for (i, launch) in self.launches.iter().enumerate() {
            let (_, score) = candidates.entry(key(&launch.hit)).or_insert_with(|| {
                (
                    &launch.hit,
                    Score {
                        first: i,
                        ..Score::default()
                    },
                )
            });
            score.total += 1;
            score.exact += usize::from(launch.query == text);
        }
        let mut ranked: Vec<_> = candidates.into_values().collect();
        ranked.sort_unstable_by_key(|(_, s)| {
            (
                Reverse(s.starred),
                Reverse(s.exact),
                Reverse(s.total),
                s.first,
            )
        });
        // Reserve at least half a normal page for discovering other results.
        hits.extend(
            ranked
                .into_iter()
                .map(|(hit, _)| hit)
                .filter(|hit| eligible(hit))
                .take(PROMOTED)
                .cloned(),
        );
        if hits.is_empty() {
            return search();
        }
        // A stale personal entry must not hide an indexed file of a new type.
        seen.clear();
        seen.extend(hits.iter().map(key));
        for hit in search() {
            if hits.len() >= LIMIT {
                break;
            }
            if seen.insert(key(&hit)) {
                hits.push(hit);
            }
        }
        hits
    }
}
