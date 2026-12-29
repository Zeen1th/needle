use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    thread,
    time::Instant,
};

use anyhow::{Context, Result, ensure};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

pub const DIRECTORY: u16 = 0x8000;

pub fn can_descend(metadata: &fs::Metadata) -> bool {
    metadata.is_dir() && (metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
}

pub fn roots(args: &[String]) -> Result<Vec<PathBuf>> {
    ensure!(
        !args.is_empty(),
        "specify at least one directory or drive root"
    );
    let mut paths: Vec<PathBuf> = Vec::new();
    for arg in args {
        let full = std::path::absolute(arg)?;
        ensure!(
            can_descend(&full.metadata()?),
            "expected a directory: {arg}"
        );
        let path = PathBuf::from(full.to_str().context("invalid Unicode root")?);
        for existing in &paths {
            let a = PathBuf::from(existing.to_string_lossy().to_lowercase());
            let b = PathBuf::from(path.to_string_lossy().to_lowercase());
            ensure!(
                !a.starts_with(&b) && !b.starts_with(&a),
                "overlapping roots"
            );
        }
        paths.push(path);
    }
    Ok(paths)
}

#[derive(Default)]
pub struct Stats {
    pub entries: u64,
    pub folders: u32,
    pub skipped: u64,
    pub links: u64,
}
fn record(out: &mut impl Write, parent: u32, name: &str, directory: bool) -> Result<()> {
    ensure!(name.len() < DIRECTORY as usize, "name too long");
    let flags = name.len() as u16 | if directory { DIRECTORY } else { 0 };
    out.write_all(&parent.to_le_bytes())?;
    out.write_all(&flags.to_le_bytes())?;
    out.write_all(name.as_bytes())?;
    Ok(())
}

// Directory numbers are assigned at discovery. The stack only holds pending directories.
fn scan(root: &Path, dest: &Path, ignore: &Path, excluded: &[PathBuf]) -> Result<Stats> {
    let start = Instant::now();
    let mut out = BufWriter::with_capacity(1 << 20, File::create_new(dest)?);
    let mut stats = Stats {
        folders: 1,
        ..Default::default()
    };
    record(&mut out, 0, root.to_str().unwrap(), true)?;
    let rules: Vec<_> = excluded.iter().filter(|p| !p.is_absolute()).collect();
    let mut stack = vec![(root.to_path_buf(), 1u32)];
    while let Some((dir, parent)) = stack.pop() {
        let children = match fs::read_dir(&dir) {
            Ok(children) => children,
            Err(e) if parent == 1 => return Err(e).context("cannot read root"),
            Err(_) => {
                stats.skipped += 1;
                continue;
            }
        };
        for item in children {
            let Ok(entry) = item else {
                stats.skipped += 1;
                continue;
            };
            let Ok(data) = entry.metadata() else {
                stats.skipped += 1;
                continue;
            };
            let Ok(name) = entry.file_name().into_string() else {
                stats.skipped += 1;
                continue;
            };
            if rules
                .iter()
                .any(|rule| crate::locations::ignores_name(&name, rule))
            {
                continue;
            }
            if data.is_dir() {
                let path = entry.path();
                if path == ignore || crate::locations::hidden(&path, excluded) {
                    continue;
                }
                stats.folders += 1;
                if can_descend(&data) {
                    stack.push((entry.path(), stats.folders));
                } else {
                    stats.links += 1;
                }
            }
            record(&mut out, parent, &name, data.is_dir())?;
            out.write_all(&crate::attributes::pack(&data))?;
            stats.entries += 1;
            if stats.entries.is_multiple_of(1_000_000) {
                eprintln!(
                    "{} {} entries in {:.1}s",
                    root.display(),
                    stats.entries,
                    start.elapsed().as_secs_f64()
                );
            }
        }
    }
    out.flush()?;
    eprintln!(
        "{} {} entries, {} skipped, {} linked directories not followed, {:.1}s",
        root.display(),
        stats.entries,
        stats.skipped,
        stats.links,
        start.elapsed().as_secs_f64()
    );
    Ok(stats)
}

pub fn spool(locations: &crate::locations::Locations, dest: &Path) -> Result<()> {
    let paths = &locations.roots;
    fs::create_dir_all(dest)?;
    let ignore = dest.parent().unwrap();
    let rows = thread::scope(|scope| -> Result<Vec<Stats>> {
        let workers: Vec<_> = paths
            .iter()
            .enumerate()
            .map(|(i, path)| {
                scope.spawn(move || {
                    scan(
                        path,
                        &dest.join(format!("{i}.raw")),
                        ignore,
                        &locations.excluded,
                    )
                })
            })
            .collect();
        workers.into_iter().map(|w| w.join().unwrap()).collect()
    })?;
    let report: Vec<_> = rows.iter().zip(paths).map(|(s, path)| {
        serde_json::json!({"root":path,"entries":s.entries,"folders":s.folders,"skipped":s.skipped,"links":s.links})
    }).collect();
    fs::write(dest.join("scan.json"), serde_json::to_vec_pretty(&report)?)?;
    Ok(())
}
