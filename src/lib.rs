pub mod attributes;
mod crawl;
pub mod filters;
pub mod history;
pub mod index;
pub mod live;
pub mod locations;
use locations::Locations;
pub mod search;
pub mod shortcuts;

use anyhow::{Context, Result, bail, ensure};
use std::{
    env, fs,
    path::{Path, PathBuf},
    time::{Instant, SystemTime},
};

pub fn data_dir() -> Result<PathBuf> {
    if let Some(p) = env::var_os("NEEDLE_HOME") {
        return Ok(std::path::absolute(p)?);
    }
    Ok(
        PathBuf::from(env::var_os("LOCALAPPDATA").context("missing LOCALAPPDATA")?)
            .join("NeedleSearch"),
    )
}

fn rebuild(home: &Path, locations: &Locations) -> Result<()> {
    locations.validate()?;
    let started = Instant::now();
    fs::create_dir_all(home)?;
    let _lock = lock(home)?;
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_nanos();
    let dest = home.join(format!("gen-{stamp}"));
    fs::create_dir(&dest)?;
    let mut live = live::Live::start(locations, home, &dest)?;
    crawl::spool(locations, &dest)?;
    live.poll();
    live.save()?;
    index::build(home, &dest, &locations.excluded)?;
    live.poll();
    live.save()?;
    eprintln!("Ready in {:.1}s", started.elapsed().as_secs_f64());
    Ok(())
}

fn lock(home: &Path) -> Result<fs::File> {
    let file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(home.join("building.lock"))?;
    file.try_lock().context("another indexer is running")?;
    Ok(file)
}

fn serve(home: &Path, count_all: bool, watch: bool, interactive: bool) -> Result<()> {
    use std::io::{self, BufRead, Write};
    let dest = index::current(home)?;
    let db = index::Index::open_dir(&dest)?;
    let roots = Locations::read(&db)?;
    let mut changes = watch
        .then(|| live::Live::start(&roots, home, &dest))
        .transpose()?;
    let mut out = io::stdout().lock();
    if interactive {
        writeln!(out, "\n  Needle    {} indexed items", db.info["entries"])?;
        writeln!(
            out,
            "  Search by name, try ext:pdf report or folder:projects. Enter :q to quit.\n"
        )?;
        write!(out, "  > ")?;
        out.flush()?;
    }
    for line in io::stdin().lock().lines() {
        let line = line?;
        if interactive && line.trim() == ":q" {
            break;
        }
        let t = Instant::now();
        if let Some(live) = &mut changes {
            if index::current(home)? != dest {
                return Ok(());
            }
            live.poll();
        }
        let result = db.search(
            &line,
            count_all,
            changes.as_ref().map(|l| l.hits.as_slice()),
        );
        let elapsed = t.elapsed();
        let missed = changes.as_ref().is_some_and(live::Live::missed) || db.needs_metadata(&line);
        if interactive {
            for (path, is_dir) in &result.hits {
                writeln!(
                    out,
                    "    {}{}",
                    path.display(),
                    if *is_dir { "\\" } else { "" }
                )?;
            }
            writeln!(
                out,
                "  {} shown in {:.2} ms",
                result.hits.len(),
                elapsed.as_secs_f64() * 1000.
            )?;
            if missed {
                writeln!(out, "  Some changes were missed. Run needle refresh.")?;
            }
            write!(out, "\n  > ")?;
        } else {
            let response = serde_json::json!({"elapsed_us": elapsed.as_micros(),
                "refresh_recommended":missed,"matches":result.count,"hits":result.hits});
            writeln!(out, "{response}")?;
        }
        out.flush()?;
    }
    if let Some(mut live) = changes {
        live.poll();
        live.save()?;
    }
    Ok(())
}

pub fn cli() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--help" | "-h") => {
            println!(
                r#"Needle {}  ·  Windows filename search

  needle index ROOT... [--exclude FOLDER] [--ignore PATTERN]   Build or replace the index
  needle refresh                Rebuild the current roots
  needle stats                  Print index metadata and roots as JSON
  needle interactive            Watch for changes and search until :q or EOF
  needle search QUERY           Print up to ten paths from the snapshot
  needle serve [--live|--count] Read UTF-8 queries and write one JSON line per query

Try needle search "!project" or needle search "ext:pdf report".
Start Needle Search.exe for favorites, recents and Ctrl+Shift+Space."#,
                env!("CARGO_PKG_VERSION")
            );
            return Ok(());
        }
        Some("--version" | "-V") => {
            println!("needle {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => {}
    }
    let home = data_dir()?;
    match args.first().map(String::as_str) {
        None | Some("interactive") => serve(&home, false, true, true),
        Some("serve") => {
            let mode = args.get(1).map(String::as_str);
            ensure!(
                args.len() <= 2 && matches!(mode, None | Some("--live" | "--count")),
                "usage: needle serve [--count|--live]"
            );
            serve(
                &home,
                mode == Some("--count"),
                mode == Some("--live"),
                false,
            )
        }
        Some("search") => {
            ensure!(args.len() > 1, "supply a query");
            let db = index::Index::open_dir(&index::current(&home)?)?;
            let query = args[1..].join(" ");
            ensure!(
                !db.needs_metadata(&query),
                "Run needle refresh once to enable size and date filters."
            );
            for (path, _) in db.search(&query, false, None).hits {
                println!("{}", path.display());
            }
            Ok(())
        }
        Some("index") => rebuild(&home, &Locations::parse(&args[1..])?),
        Some("refresh") => {
            // Retain the published exclusions.
            let locations = Locations::read(&index::Index::open_dir(&index::current(&home)?)?)?;
            rebuild(&home, &locations)
        }
        Some("stats") => {
            ensure!(args.len() == 1, "usage: needle stats");
            println!(
                "{}",
                fs::read_to_string(index::current(&home)?.join("info.json"))?
            );
            Ok(())
        }
        _ => bail!(
            "usage: needle index ROOT... | refresh | stats | interactive | search WORDS... | serve [--count|--live]"
        ),
    }
}
