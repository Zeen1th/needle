//! A search scope travels with its published index. Failed rebuilds never change it.
use crate::{crawl, index::Index};
use anyhow::{Result, ensure};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Locations {
    pub roots: Vec<PathBuf>,
    pub excluded: Vec<PathBuf>,
}

pub fn under(path: &Path, parent: &Path) -> bool {
    if path.starts_with(parent) {
        return true;
    }
    let mut components = path.components();
    parent.components().all(|part| {
        components.next().is_some_and(|p| {
            let a = p.as_os_str();
            let b = part.as_os_str();
            a.eq_ignore_ascii_case(b)
                || ((!a.is_ascii() || !b.is_ascii())
                    && a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase())
        })
    })
}

// Absolute paths exclude subtrees. Single-component rules match any level.
pub fn ignores_name(name: &str, rule: &Path) -> bool {
    let Some(pattern) = rule.to_str() else {
        return false;
    };
    if let Some(end) = pattern.strip_prefix('*') {
        name.get(name.len().saturating_sub(end.len())..)
            .is_some_and(|s| s.eq_ignore_ascii_case(end))
    } else {
        name.eq_ignore_ascii_case(pattern)
    }
}

pub fn valid_rule(rule: &str) -> bool {
    let name = rule.strip_prefix("*.").unwrap_or(rule);
    !name.is_empty()
        && !matches!(name, "." | "..")
        && !name.contains(['*', '?', ':', '/', '\\', '<', '>', '|', '"', ';', '\0'])
}

pub fn hidden(path: &Path, excluded: &[PathBuf]) -> bool {
    excluded.iter().any(|folder| {
        if folder.is_absolute() {
            under(path, folder)
        } else {
            path.iter()
                .any(|p| p.to_str().is_some_and(|s| ignores_name(s, folder)))
        }
    })
}

impl Locations {
    pub fn read(index: &Index) -> Result<Self> {
        let excluded = index
            .info
            .get("excluded")
            .map(|v| serde_json::from_value(v.clone()))
            .transpose()?
            .unwrap_or_default();
        Ok(Self {
            roots: index.roots(),
            excluded,
        })
    }

    pub fn parse(args: &[String]) -> Result<Self> {
        let mut iter = args.iter();
        let mut roots = Vec::new();
        let mut excluded = Vec::new();
        while let Some(arg) = iter.next() {
            if arg == "--ignore" {
                let name = iter
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("Missing pattern after --ignore"))?;
                ensure!(valid_rule(name), "Expected a name or *.extension");
                excluded.push(PathBuf::from(name));
            } else if arg == "--exclude" {
                let path = iter
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("Missing folder after --exclude"))?;
                ensure!(!path.is_empty(), "Missing folder after --exclude");
                excluded.push(std::path::absolute(path)?);
            } else {
                roots.push(arg.clone());
            }
        }
        let locations = Self {
            roots: crawl::roots(&roots)?,
            excluded,
        };
        locations.validate()?;
        Ok(locations)
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(!self.roots.is_empty(), "Add a drive or folder to search.");
        for (i, root) in self.roots.iter().enumerate() {
            ensure!(
                root.is_absolute() && root.is_dir(),
                "Folder unavailable. Check {}",
                root.display()
            );
            ensure!(
                !hidden(root, &self.excluded),
                "A search location is excluded. Check {}",
                root.display()
            );
            ensure!(
                !self.roots[..i]
                    .iter()
                    .any(|r| under(root, r) || under(r, root)),
                "Search locations overlap. Check {}",
                root.display()
            );
        }
        for path in &self.excluded {
            ensure!(
                if path.is_absolute() {
                    !path.is_file()
                } else {
                    path.to_str().is_some_and(valid_rule)
                },
                "Expected a folder, name or *.extension. Check {}",
                path.display()
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclusions_are_case_insensitive_component_prefixes() {
        let folders = vec![PathBuf::from(r"C:\Work\Temp"), PathBuf::from(r"D:\Résumé")];
        assert!(hidden(Path::new(r"c:\Work\TEMP\a.md"), &folders));
        assert!(hidden(Path::new(r"D:\résumé\page"), &folders));
        assert!(!hidden(Path::new(r"C:\Work\Templates"), &folders));
        assert!(!hidden(Path::new(r"E:\Work\Temp"), &folders));
    }
}
