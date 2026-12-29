use serde_json::Value;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
};

fn needle(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_needle"));
    cmd.env("NEEDLE_HOME", home);
    cmd
}
fn index(home: &Path, roots: &[&Path]) {
    let result = needle(home).arg("index").args(roots).output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
struct Client(Child, BufReader<ChildStdout>);
impl Client {
    fn new(home: &Path, mode: &str) -> Self {
        let mut c = needle(home);
        c.arg("serve");
        if !mode.is_empty() {
            c.arg(mode);
        }
        let mut child = c
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self(child, stdout)
    }
    fn ask(&mut self, term: &str) -> Value {
        writeln!(self.0.stdin.as_mut().unwrap(), "{term}").unwrap();
        let mut line = String::new();
        self.1.read_line(&mut line).unwrap();
        let data: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(data["refresh_recommended"], false);
        data
    }
    fn wait_for(&mut self, term: &str, expected: &[&Path]) {
        let start = Instant::now();
        loop {
            let r = self.ask(term);
            let paths: Vec<_> = r["hits"]
                .as_array()
                .unwrap()
                .iter()
                .map(|h| PathBuf::from(h[0].as_str().unwrap()))
                .collect();
            if paths == expected {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{term}: {paths:?} != {expected:?}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        assert!(self.0.wait().unwrap().success());
    }
}

#[test]
fn fuzzy_suggestions_are_explicit_and_handle_typos() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("files");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("Unity Hub.exe"), []).unwrap();
    fs::write(root.join("SDA Uinty"), []).unwrap();
    let home = dir.path().join("data");
    index(&home, &[&root]);
    let mut c = Client::new(&home, "");
    for q in ["~uinty", "~unty", "~unityy", "~unlty", "~unity"] {
        assert!(
            c.ask(q)["hits"][0][0]
                .as_str()
                .unwrap()
                .ends_with("Unity Hub.exe"),
            "{q}"
        );
    }
    assert!(
        c.ask("uinty")["hits"][0][0]
            .as_str()
            .unwrap()
            .ends_with("SDA Uinty")
    );
    assert_eq!(c.ask("~abc")["matches"], 0);
}

#[test]
fn sizes_dates_and_name_rules_survive_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("project");
    let home = dir.path().join("data");
    for folder in [
        "src/.git",
        "node_modules",
        "nested/node_modules",
        "node_modules2",
    ] {
        fs::create_dir_all(root.join(folder)).unwrap();
        fs::write(root.join(folder).join("fixture.md"), vec![42u8; 1024]).unwrap();
    }
    fs::write(root.join("note.txt"), "one").unwrap();
    fs::write(root.join("scratch.TMP"), "").unwrap();
    let old = fs::File::create(root.join("before.txt")).unwrap();
    old.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000))
        .unwrap();
    assert!(
        needle(&home)
            .arg("index")
            .arg(&root)
            .args([
                "--ignore",
                ".git",
                "--ignore",
                "NODE_MODULES",
                "--ignore",
                "*.tmp"
            ])
            .output()
            .unwrap()
            .status
            .success()
    );
    for refresh in [false, true] {
        if refresh {
            assert!(
                needle(&home)
                    .arg("refresh")
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
        }
        let mut c = Client::new(&home, "--count");
        for (q, count) in [
            ("fixture", 1),
            ("scratch", 0),
            ("size:>=1kb", 1),
            ("size:3", 1),
            ("size:>0 size:<1kb", 1),
            ("modified:today ext:txt", 1),
            ("modified:7d ext:md", 1),
            ("modified:yesterday before", 0),
            ("modified:today before", 0),
            ("size:>1gb", 0),
            ("size:invalid", 0),
            ("modified:2021-02-29", 0),
            ("size:>=0", 3),
        ] {
            assert_eq!(c.ask(q)["matches"], count, "{q}");
        }
        assert_eq!(
            c.ask("size:1kb ext:md")["hits"][0][0],
            root.join("node_modules2")
                .join("fixture.md")
                .to_str()
                .unwrap()
        );
    }
    let mut live = Client::new(&home, "--live");
    live.ask("warmup");
    fs::write(root.join("after.Tmp"), "").unwrap();
    fs::write(root.join("node_modules").join("after.txt"), "").unwrap();
    let added = root.join("after.txt");
    fs::write(&added, "new").unwrap();
    live.wait_for("after", &[&added]);
    live.wait_for("size:3 after modified:today", &[&added]);
}

#[test]
fn excluded_folders_stay_out_of_live_updates_and_refreshes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let excluded = root.join("Temp");
    let keep = root.join("Templates");
    let home = temp.path().join("index");
    fs::create_dir_all(&excluded).unwrap();
    fs::create_dir_all(&keep).unwrap();
    fs::write(excluded.join("initial.txt"), "").unwrap();
    let expected = keep.join("initial.txt");
    fs::write(&expected, "").unwrap();
    let result = needle(&home)
        .arg("index")
        .arg(&root)
        .arg("--exclude")
        .arg(root.join("TEMP"))
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    {
        let mut live = Client::new(&home, "--live");
        live.wait_for("initial", &[&expected]);
        fs::write(excluded.join("secret.md"), "").unwrap();
        fs::create_dir(excluded.join("secret-folder")).unwrap();
        let visible = keep.join("visible.md");
        fs::write(&visible, "").unwrap();
        live.wait_for("visible", &[&visible]);
        live.wait_for("secret", &[]);
    }
    assert!(
        needle(&home)
            .arg("refresh")
            .output()
            .unwrap()
            .status
            .success()
    );
    let current = fs::read_to_string(home.join("CURRENT")).unwrap();
    let bad = needle(&home)
        .arg("index")
        .arg(&root)
        .arg("--exclude")
        .arg(&root)
        .output()
        .unwrap();
    assert!(!bad.status.success());
    assert_eq!(fs::read_to_string(home.join("CURRENT")).unwrap(), current);
    let mut base = Client::new(&home, "--count");
    base.wait_for("secret", &[]);
    base.wait_for("initial", &[&expected]);
}

#[test]
fn text_filters_duplicates_and_reload() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("alpha");
    let other = dir.path().join("beta");
    let home = dir.path().join("data");
    fs::create_dir_all(root.join("nested")).unwrap();
    fs::create_dir_all(&other).unwrap();
    fs::write(root.join("nested").join("Report 42.PdF"), "one").unwrap();
    fs::write(other.join("report 42.pdf"), "two").unwrap();
    fs::write(other.join("résumé 世界.txt"), "unicode").unwrap();
    fs::write(other.join("aaaaaaa.log"), "").unwrap();
    fs::write(other.join("zz-last-file"), "").unwrap();
    index(&home, &[&root, &other]);
    let mut c = Client::new(&home, "--count");
    assert_eq!(c.ask("RePoRt")["matches"], 2);
    assert_eq!(c.ask("file:42 ext:TXT;pdf report")["matches"], 2);
    assert_eq!(c.ask("folder:report")["matches"], 0);
    assert_eq!(c.ask("folder:nested")["hits"][0][1], true);
    assert_eq!(c.ask("file:nested")["matches"], 0);
    assert_eq!(
        c.ask(r#"nested\ "report 42""#)["hits"][0][0],
        root.join("nested/Report 42.PdF")
            .to_str()
            .unwrap()
            .replace('/', "\\")
    );
    assert_eq!(c.ask("alpha\\nested\\report")["matches"], 1);
    assert_eq!(c.ask("RÉSUMÉ 世界")["matches"], 1);
    assert_eq!(c.ask("aaa")["matches"], 1);
    assert_eq!(c.ask("zz-last")["matches"], 1);
    assert_eq!(c.ask("")["matches"], 0);
    assert_eq!(c.ask("report\0")["matches"], 0);
    fs::write(root.join("added-after.txt"), "").unwrap();
    assert!(
        needle(&home)
            .arg("refresh")
            .output()
            .unwrap()
            .status
            .success()
    );
    assert_eq!(c.ask("added-after")["matches"], 0);
    let mut new = Client::new(&home, "");
    assert_eq!(new.ask("added-after")["matches"], 1);
    assert!(
        !needle(&home)
            .arg("index")
            .arg(&root)
            .arg(root.join("nested"))
            .output()
            .unwrap()
            .status
            .success()
    );
    assert_eq!(Client::new(&home, "").ask("added-after")["matches"], 1);
}

#[test]
fn empty_and_large_result_sets() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    let home = dir.path().join("data");
    fs::create_dir(&root).unwrap();
    index(&home, &[&root]);
    assert_eq!(Client::new(&home, "").ask("missing")["matches"], 0);
    for i in 0..32 {
        let folder = root.join(i.to_string());
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("common.txt"), "").unwrap();
    }
    index(&home, &[&root]);
    let mut counter = Client::new(&home, "--count");
    let response = counter.ask("common");
    assert_eq!(response["matches"], 32);
    assert_eq!(response["hits"].as_array().unwrap().len(), 10);
    assert_eq!(Client::new(&home, "").ask("common")["matches"], 10);
}

#[test]
fn ranking_partitions_preserve_all_matches() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    let home = dir.path().join("data");
    fs::create_dir(&root).unwrap();
    let names = [
        "alpha.dat",
        "a-compass.log",
        "compass",
        "Compass.exe",
        "compass.txt",
        "compass.exe.ini",
        "compassZ",
        "compass!",
        "é-compass",
        "zulu",
    ];
    for name in names {
        fs::write(root.join(name), "").unwrap();
    }
    index(&home, &[&root]);
    let mut client = Client::new(&home, "--count");
    let r = client.ask("compass");
    assert_eq!(r["hits"][0][0], root.join("Compass.exe").to_str().unwrap());
    assert_eq!(r["hits"][1][0], root.join("compass").to_str().unwrap());
    for term in [
        "compass",
        "a",
        r#""!""#,
        "c",
        "compass.exe",
        ".",
        "é",
        "z",
        "zulu",
        "zz",
        "compass!",
        "ext:exe",
    ] {
        let response = client.ask(term);
        let mut expected = names
            .into_iter()
            .filter(|n| {
                if term == "ext:exe" {
                    n.ends_with(".exe")
                } else {
                    n.to_lowercase().contains(term.trim_matches('"'))
                }
            })
            .collect::<Vec<_>>();
        let mut actual = response["hits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|pair| {
                Path::new(pair[0].as_str().unwrap())
                    .file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
            })
            .collect::<Vec<_>>();
        actual.sort_unstable();
        expected.sort_unstable();
        assert_eq!(actual, expected, "term {term}");
        assert_eq!(response["matches"], expected.len());
    }
}

#[test]
fn folder_prefix_and_everything_filters_are_independent_of_file_ranking() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    let home = dir.path().join("data");
    fs::create_dir_all(root.join("Path Planner 2")).unwrap();
    fs::create_dir(root.join("!Sample")).unwrap();
    fs::create_dir(root.join("art.png")).unwrap();
    let groups = [
        ("audio", "FLAC"),
        ("zip", "7z"),
        ("doc", "PDF"),
        ("exe", "ps1"),
        ("pic", "png"),
        ("video", "mp4"),
    ];
    for (_, ext) in groups {
        fs::write(root.join(format!("Path Planner 2.{ext}")), "").unwrap();
    }
    fs::write(root.join("Path Planner 2.url"), "").unwrap();
    fs::write(root.join("!Sample").join("example.rs"), "").unwrap();
    index(&home, &[&root]);
    let mut client = Client::new(&home, "--count");
    for query in [
        "!path",
        "! path",
        "!\"path planner\"",
        "folder:path",
        "!path planner 2",
    ] {
        let r = client.ask(query);
        assert_eq!(r["matches"], 1, "{query}");
        assert_eq!(r["hits"][0][1], true);
        assert_eq!(
            r["hits"][0][0],
            root.join("Path Planner 2").to_str().unwrap()
        );
    }
    assert_eq!(client.ask("!")["matches"], 3);
    assert_eq!(client.ask("file:path")["matches"], 7);
    assert_eq!(client.ask("! file:path")["matches"], 0);
    assert_eq!(client.ask("! pic:art")["matches"], 0);
    assert_eq!(client.ask(r#""!Sample""#)["matches"], 1);
    assert_eq!(client.ask(r"root\!Sample\example.rs")["matches"], 1);
    assert_eq!(client.ask("!sample")["matches"], 1);
    for (alias, ext) in groups {
        for query in [
            format!("{alias}:path"),
            format!("{}: planner", alias.to_uppercase()),
            format!("path {alias}:"),
            format!("*.{ext}"),
        ] {
            let r = client.ask(&query);
            assert_eq!(r["matches"], 1, "{query}");
            assert_eq!(
                r["hits"][0][0],
                root.join(format!("Path Planner 2.{ext}")).to_str().unwrap()
            );
            assert_eq!(r["hits"][0][1], false);
        }
    }
    assert_eq!(client.ask("ext:png;mp4")["matches"], 2);
    assert_eq!(client.ask("pic: ext:png;mp4")["matches"], 1);
    assert_eq!(client.ask("doc: ext:mp4")["matches"], 0);
    let mut live = Client::new(&home, "--live");
    std::thread::sleep(Duration::from_millis(100));
    fs::create_dir(root.join("new match")).unwrap();
    fs::write(root.join("new match.png"), "").unwrap();
    live.wait_for("!new match", &[&root.join("new match")]);
    live.wait_for("pic:new match", &[&root.join("new match.png")]);
}

#[test]
fn installed_executable_precedes_installer_copy() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    let home = dir.path().join("data");
    for relative in ["installer", "local"] {
        let subdir = root.join(relative);
        fs::create_dir_all(&subdir).unwrap();
        fs::write(subdir.join("foo.exe"), "").unwrap();
    }
    index(&home, &[&root]);
    let mut c = Client::new(&home, "--count");
    let hits = c.ask("foo");
    assert_eq!(hits["matches"], 2);
    assert_eq!(
        hits["hits"][0][0],
        root.join("local").join("foo.exe").to_str().unwrap()
    );
}

#[test]
fn watches_files_and_directory_moves_without_admin() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("watched");
    let home = dir.path().join("data");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("old.txt"), "").unwrap();
    index(&home, &[&root]);
    let mut c = Client::new(&home, "--live");
    c.wait_for("old.txt", &[&root.join("old.txt")]);
    std::thread::sleep(Duration::from_millis(100));
    fs::remove_file(root.join("old.txt")).unwrap();
    c.wait_for("old.txt", &[]);
    fs::write(root.join("live.txt"), "").unwrap();
    c.wait_for("live.txt", &[&root.join("live.txt")]);
    fs::rename(root.join("live.txt"), root.join("renamed.txt")).unwrap();
    c.wait_for("live.txt", &[]);
    c.wait_for("renamed.txt", &[&root.join("renamed.txt")]);
    fs::create_dir(dir.path().join("incoming")).unwrap();
    fs::write(dir.path().join("incoming").join("child.md"), "").unwrap();
    fs::rename(dir.path().join("incoming"), root.join("arrived")).unwrap();
    c.wait_for("child.md", &[&root.join("arrived").join("child.md")]);
    drop(c);
    let mut c = Client::new(&home, "--live");
    c.wait_for("renamed.txt", &[&root.join("renamed.txt")]);
    fs::remove_file(root.join("renamed.txt")).unwrap();
    c.wait_for("renamed.txt", &[]);
}
