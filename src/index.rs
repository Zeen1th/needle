use crate::{
    attributes::{Packed, WIDTH},
    crawl::DIRECTORY,
};
use anyhow::{Context, Result, ensure};
use memmap2::Mmap;
use std::{
    cmp::{Ordering, Reverse},
    collections::BinaryHeap,
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, BufWriter, Read, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::Instant,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ};

// The names stream is the only data scanned per query. Other files are paged in for hits.
// All offsets are little-endian u32. Directory id 0 marks a root's parent.
const PARTS: &[&str] = &[
    "attrs",
    "names",
    "groups",
    "hits",
    "rows",
    "dirs",
    "scan.json",
    "info.json",
    "updates.json",
];

fn map(path: &Path) -> Result<Mmap> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
        .open(path)
        .with_context(|| format!("cannot open {}", path.display()))?;
    // SAFETY: Generation files are immutable once published. Deny concurrent writers on
    // Windows. A replaced generation can be unlinked but the section retains its contents.
    Ok(unsafe { Mmap::map(&file)? })
}

fn read_u32(data: &[u8], pos: usize) -> u32 {
    u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap())
}

fn output(path: &Path, name: &str) -> Result<BufWriter<File>> {
    Ok(BufWriter::with_capacity(
        1 << 20,
        File::create_new(path.join(name))?,
    ))
}

struct Row<'a> {
    parent: u32,
    dir: bool,
    name: &'a str,
}

fn row(data: &[u8], pos: usize) -> Row<'_> {
    let parent = read_u32(data, pos);
    let flags = u16::from_le_bytes(data[pos + 4..pos + 6].try_into().unwrap());
    let size = (flags & !DIRECTORY) as usize;
    let name = std::str::from_utf8(&data[pos + 6..pos + 6 + size]).expect("invalid index name");
    Row {
        parent,
        name,
        dir: flags & DIRECTORY != 0,
    }
}

#[derive(Copy, Clone)]
struct Key {
    prefix: u64,
    start: u32,
    offset: u32,
    attrs: Packed,
}

impl Key {
    fn name<'a>(&self, pool: &'a [u8]) -> &'a [u8] {
        let tail = &pool[self.start as usize..];
        &tail[..memchr::memchr(0, tail).unwrap()]
    }
    fn cmp_name(&self, other: &Self, pool: &[u8]) -> Ordering {
        self.prefix
            .cmp(&other.prefix)
            .then_with(|| self.name(pool).cmp(other.name(pool)))
    }
}

pub fn current(home: &Path) -> Result<PathBuf> {
    let id = fs::read_to_string(home.join("CURRENT")).context("run needle index first")?;
    ensure!(
        id.strip_prefix("gen-")
            .is_some_and(|n| n.parse::<u128>().is_ok()),
        "invalid generation"
    );
    Ok(home.join(id))
}

// Sort bounded batches, then merge their streams. The whole name pool never
// needs to coexist with the finished index in memory.
const BATCH: usize = 500_000;
const POOL_LIMIT: usize = 24 << 20;

#[derive(Default)]
struct Batch {
    pool: Vec<u8>,
    keys: Vec<Key>,
    runs: usize,
}

impl Batch {
    fn push(&mut self, name: &str, offset: u32, attrs: Packed, dest: &Path) -> Result<()> {
        let start = self.pool.len();
        if name.is_ascii() {
            self.pool.extend_from_slice(name.as_bytes());
            self.pool[start..].make_ascii_lowercase();
        } else {
            self.pool.extend_from_slice(name.to_lowercase().as_bytes());
        }
        let mut prefix = [0; 8];
        let len = 8.min(self.pool.len() - start);
        prefix[..len].copy_from_slice(&self.pool[start..start + len]);
        self.keys.push(Key {
            prefix: u64::from_be_bytes(prefix),
            start: start as u32,
            offset,
            attrs,
        });
        self.pool.push(0);
        if self.keys.len() >= BATCH || self.pool.len() >= POOL_LIMIT {
            self.flush(dest)?;
        }
        Ok(())
    }

    fn flush(&mut self, dest: &Path) -> Result<()> {
        if self.keys.is_empty() {
            return Ok(());
        }
        let mut out = output(dest, &format!("{}.run", self.runs))?;
        self.keys
            .sort_unstable_by(|a, b| a.cmp_name(b, &self.pool).then(a.offset.cmp(&b.offset)));
        for key in &self.keys {
            out.write_all(&key.offset.to_le_bytes())?;
            out.write_all(&key.attrs)?;
            out.write_all(key.name(&self.pool))?;
            out.write_all(&[0])?;
        }
        out.flush()?;
        self.runs += 1;
        self.keys.clear();
        self.pool.clear();
        Ok(())
    }
}

fn create_runs(dest: &Path, root_count: usize) -> Result<usize> {
    let mut batch = Batch::default();
    let mut dirs = output(dest, "dirs")?;
    let mut rows = output(dest, "rows")?;
    let (mut base, mut folders, mut offset) = (0u32, 0u32, 0u32);
    let mut name = vec![0u8; DIRECTORY as usize];
    for root in 0..root_count {
        let path = dest.join(format!("{root}.raw"));
        let mut input = BufReader::with_capacity(1 << 20, File::open(&path)?);
        while !input.fill_buf()?.is_empty() {
            let mut head = [0; 6];
            input.read_exact(&mut head)?;
            let id = read_u32(&head, 0);
            let flags = u16::from_le_bytes([head[4], head[5]]);
            let bytes = &mut name[..(flags & !DIRECTORY) as usize];
            input.read_exact(bytes)?;
            if flags & DIRECTORY != 0 {
                dirs.write_all(&offset.to_le_bytes())?;
                folders += 1;
            }
            if id != 0 {
                let mut attrs = [0; WIDTH];
                input.read_exact(&mut attrs)?;
                batch.push(std::str::from_utf8(bytes)?, offset, attrs, dest)?;
                head[..4].copy_from_slice(&(base + id).to_le_bytes());
            }
            rows.write_all(&head)?;
            rows.write_all(bytes)?;
            offset = offset
                .checked_add(6 + bytes.len() as u32)
                .context("row store exceeds 4 GiB")?;
        }
        drop(input);
        fs::remove_file(path)?;
        base = folders;
    }
    dirs.flush()?;
    rows.flush()?;
    batch.flush(dest)?;
    Ok(batch.runs)
}

type Head = Reverse<(Vec<u8>, u32, usize, Packed)>;

fn advance(
    reader: &mut BufReader<File>,
    run: usize,
    mut key: Vec<u8>,
    heap: &mut BinaryHeap<Head>,
) -> Result<()> {
    if !reader.fill_buf()?.is_empty() {
        let mut buf = [0; 4];
        reader.read_exact(&mut buf)?;
        let mut attrs = [0; WIDTH];
        reader.read_exact(&mut attrs)?;
        key.clear();
        reader.read_until(0, &mut key)?;
        ensure!(key.pop() == Some(0), "incomplete sorted batch");
        heap.push(Reverse((key, u32::from_le_bytes(buf), run, attrs)));
    }
    Ok(())
}

fn merge(dest: &Path, runs: usize, count: usize) -> Result<(usize, u32)> {
    let mut readers = Vec::new();
    let mut heap = BinaryHeap::new();
    for i in 0..runs {
        let mut reader =
            BufReader::with_capacity(64 << 10, File::open(dest.join(format!("{i}.run")))?);
        advance(&mut reader, i, Vec::new(), &mut heap)?;
        readers.push(reader);
    }
    let mut names = output(dest, "names")?;
    let mut groups = output(dest, "groups")?;
    let mut hits = output(dest, "hits")?;
    let mut attributes = output(dest, "attrs")?;
    let mut previous = Vec::new();
    let (mut seen, mut unique, mut size) = (0u32, 0usize, 0u32);
    while let Some(Reverse((key, offset, run, attrs))) = heap.pop() {
        if key != previous {
            groups.write_all(&size.to_le_bytes())?;
            groups.write_all(&seen.to_le_bytes())?;
            names.write_all(&key)?;
            names.write_all(&[0])?;
            previous.clone_from(&key);
            unique += 1;
            size = size
                .checked_add(key.len() as u32 + 1)
                .context("name store exceeds 4 GiB")?;
        }
        hits.write_all(&offset.to_le_bytes())?;
        attributes.write_all(&attrs)?;
        seen += 1;
        advance(&mut readers[run], run, key, &mut heap)?;
    }
    ensure!(seen as usize == count, "incomplete scan");
    // A sentinel ends the last group. Windows cannot map a zero-length file.
    groups.write_all(&size.to_le_bytes())?;
    groups.write_all(&seen.to_le_bytes())?;
    if size == 0 {
        names.write_all(&[0])?;
        hits.write_all(&[0; 4])?;
        attributes.write_all(&[0; WIDTH])?;
    }
    names.flush()?;
    groups.flush()?;
    hits.flush()?;
    attributes.flush()?;
    drop(readers);
    for i in 0..runs {
        fs::remove_file(dest.join(format!("{i}.run")))?;
    }
    Ok((unique, size))
}

pub fn build(home: &Path, dest: &Path, excluded: &[PathBuf]) -> Result<()> {
    let start = Instant::now();
    let report: Vec<serde_json::Value> =
        serde_json::from_slice(&fs::read(dest.join("scan.json"))?)?;
    let count: usize = report
        .iter()
        .map(|r| r["entries"].as_u64().unwrap() as usize)
        .sum();
    let runs = create_runs(dest, report.len())?;
    eprintln!("Merging {runs} sorted batches for {count} entries");
    let (unique, size) = merge(dest, runs, count)?;
    let info = serde_json::json!({"version":1,"attributes":true, "entries": count, "unique":unique, "name_bytes":size, "roots":report,"excluded":excluded});
    fs::write(dest.join("info.json"), serde_json::to_vec_pretty(&info)?)?;
    let _check = Index::open_dir(dest)?;
    let old = current(home).ok();
    let id = dest.file_name().unwrap().to_str().unwrap();
    let pointer = home.join(format!("{id}.current"));
    fs::write(&pointer, id)?;
    fs::rename(&pointer, home.join("CURRENT"))?;
    if let Some(old) = old
        && old != dest
        && fs::symlink_metadata(&old).is_ok_and(|m| crate::crawl::can_descend(&m))
    {
        for name in PARTS {
            let _ = fs::remove_file(old.join(name));
        }
        let _ = fs::remove_dir(old);
    }
    eprintln!(
        "{unique} distinct names, {:.1} MiB searchable text, packed in {:.2}s",
        size as f64 / 1048576.,
        start.elapsed().as_secs_f64()
    );
    Ok(())
}

pub struct Index {
    pub info: serde_json::Value,
    pub names: Mmap,
    pub(crate) attributes: Option<Mmap>,
    groups: Mmap,
    hits: Mmap,
    rows: Mmap,
    dirs: Mmap,
}

impl Index {
    pub fn needs_metadata(&self, text: &str) -> bool {
        self.attributes.is_none()
            && text.split_whitespace().any(|word| {
                let word = word.to_ascii_lowercase();
                word.starts_with("size:") || word.starts_with("modified:")
            })
    }
    pub fn roots(&self) -> Vec<PathBuf> {
        self.info["roots"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| PathBuf::from(r["root"].as_str().unwrap()))
            .collect()
    }
    pub fn open_dir(dir: &Path) -> Result<Self> {
        let info: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("info.json"))?)?;
        ensure!(
            info["version"] == 1,
            "rebuild the index to update its format"
        );
        let get = |name: &str| map(&dir.join(name));
        let attributes = if info["attributes"] == true {
            let data = get("attrs")?;
            ensure!(
                data.len()
                    == (info["entries"].as_u64().context("missing entry count")? as usize).max(1)
                        * WIDTH,
                "incomplete attributes"
            );
            Some(data)
        } else {
            None
        };
        let index = Self {
            attributes,
            info,
            names: get("names")?,
            groups: get("groups")?,
            hits: get("hits")?,
            rows: get("rows")?,
            dirs: get("dirs")?,
        };
        ensure!(
            index.groups.len() == (index.info["unique"].as_u64().unwrap() as usize + 1) * 8
                && index.hits.len()
                    == (index.info["entries"].as_u64().unwrap() as usize).max(1) * 4
                && index.names.len()
                    == (index.info["name_bytes"].as_u64().unwrap() as usize).max(1),
            "incomplete index"
        );
        Ok(index)
    }
    pub fn range(&self, name_start: usize) -> std::ops::Range<usize> {
        let mut lo = 0;
        let mut hi = self.groups.len() / 8 - 1;
        while lo < hi {
            let mid = (lo + hi) / 2;
            if (read_u32(&self.groups, mid * 8) as usize) < name_start {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let pos = lo * 8 + 4;
        read_u32(&self.groups, pos) as usize..read_u32(&self.groups, pos + 8) as usize
    }
    // Directory offsets are emitted in increasing row order. Check this small
    // table before touching full file records for folder-only searches.
    pub(crate) fn is_directory(&self, hit: usize) -> bool {
        let offset = read_u32(&self.hits, hit * 4);
        self.dirs
            .as_chunks::<4>()
            .0
            .binary_search_by_key(&offset, |bytes| u32::from_le_bytes(*bytes))
            .is_ok()
    }
    pub fn path(&self, hit: usize) -> (PathBuf, bool) {
        let item = row(&self.rows, read_u32(&self.hits, 4 * hit) as usize);
        let mut parts = vec![item.name];
        let mut parent = item.parent;
        while parent != 0 {
            let d = row(
                &self.rows,
                read_u32(&self.dirs, (parent as usize - 1) * 4) as usize,
            );
            parts.push(d.name);
            assert!(d.parent < parent);
            parent = d.parent;
        }
        (parts.into_iter().rev().collect(), item.dir)
    }
}
