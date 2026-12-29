use needle::{
    history::History,
    search::{Hit, LIMIT},
};
use std::{fs, path::Path, slice::from_ref};

fn file(home: &Path, name: &str) -> Hit {
    let path = home.join(name);
    fs::write(&path, []).unwrap();
    (path, false)
}

fn personal(history: &History, text: &str) -> Vec<Hit> {
    history.results(text, || {
        panic!("Personal lists should skip the drive index")
    })
}

#[test]
fn learns_a_query_specific_preference_outside_the_first_ten() {
    let home = tempfile::tempdir().unwrap();
    let mut history = History::load(home.path()).unwrap();
    let hub = file(home.path(), "Unity Hub.lnk");
    let editor = file(home.path(), "Unity Editor.exe");
    let initial: Vec<_> = (0..LIMIT)
        .map(|i| file(home.path(), &format!("Unity {i}.exe")))
        .collect();
    assert_eq!(history.results("unity", || initial.clone()), initial);
    history.record("Unity Hub", &hub);
    assert_eq!(history.results("unity", || initial.clone())[0], hub);
    history.record(" Unity  ", &hub);
    history.record("UNITY", &hub);
    history.record("unity", &editor);
    for _ in 0..4 {
        history.record("uni", &editor);
    }
    history.save().unwrap();
    let history = History::load(home.path()).unwrap();
    let ranked = history.results("unity", || initial.clone());
    assert_eq!(ranked.len(), LIMIT);
    assert_eq!(ranked[0], hub);
    assert_eq!(ranked[1], editor);
    assert_eq!(ranked[2..], initial[..LIMIT - 2]);
    assert_eq!(history.results("Uni", || vec![hub.clone()]), [editor, hub]);
    assert_eq!(history.results("other", Vec::new), []);
}

#[test]
fn home_and_scoped_lists_are_unique_and_most_recent_first() {
    let home = tempfile::tempdir().unwrap();
    let mut history = History::load(home.path()).unwrap();
    let one = file(home.path(), "One.txt");
    let two = file(home.path(), "Two.txt");
    let three = file(home.path(), "Three.txt");
    history.record("t", &two);
    history.record("o", &one);
    history.record("", &two);
    history.toggle(&one);
    history.toggle(&three);
    assert_eq!(
        personal(&history, " "),
        [three.clone(), one.clone(), two.clone()]
    );
    assert_eq!(personal(&history, "FAV:"), [three.clone(), one.clone()]);
    assert_eq!(personal(&history, "recent:"), [two.clone(), one.clone()]);
    assert_eq!(personal(&history, "recent: T"), [two.clone(), one.clone()]);
    assert_eq!(personal(&history, "fav:Th"), from_ref(&three));
    assert_eq!(personal(&history, "recent: Tw"), [two]);
    history.toggle(&three);
    assert_eq!(personal(&history, "fav:"), [one]);
}

#[test]
fn favorites_survive_restart_and_clearing_learning() {
    let home = tempfile::tempdir().unwrap();
    let mut history = History::load(home.path()).unwrap();
    let hub = file(home.path(), "Unity Hub.lnk");
    let editor = file(home.path(), "Unity Editor.exe");
    history.record("unity", &editor);
    history.toggle(&hub);
    history.save().unwrap();
    let mut history = History::load(home.path()).unwrap();
    assert!(history.is_favorite(&hub));
    assert_eq!(
        history.results("unity", || vec![editor.clone(), hub.clone()]),
        [hub.clone(), editor.clone()]
    );
    history.clear_recent();
    history.save().unwrap();
    let mut history = History::load(home.path()).unwrap();
    assert!(!history.has_recent());
    assert_eq!(personal(&history, ""), from_ref(&hub));
    history.toggle(&hub);
    assert_eq!(history.results("unity", || vec![editor.clone()]), [editor]);
    assert!(personal(&history, "").is_empty());
}

#[test]
fn stale_items_and_conflicting_filters_never_promote_an_item() {
    let home = tempfile::tempdir().unwrap();
    let mut history = History::load(home.path()).unwrap();
    let hub = file(home.path(), "Unity Hub.lnk");
    let project = (home.path().join("Unity Project"), true);
    fs::create_dir(&project.0).unwrap();
    for item in [&hub, &project] {
        history.toggle(item);
        history.record("unity", item);
    }
    for query in ["!unity", "folder:unity", "fav: !unity", "recent: !unity"] {
        assert_eq!(history.results(query, Vec::new), from_ref(&project));
    }
    for query in [
        "ext:lnk unity",
        "file:unity",
        "fav: *.lnk",
        "recent: file:Unity",
    ] {
        assert_eq!(history.results(query, Vec::new), from_ref(&hub));
    }
    for query in [
        "exe:unity",
        "pic:Unity",
        "! file:unity",
        "fav: ! file:unity",
        r"unrelated\ unity",
        r#""Hub Unity""#,
    ] {
        assert!(history.results(query, Vec::new).is_empty(), "{query}");
    }
    fs::remove_file(&hub.0).unwrap();
    fs::remove_dir(&project.0).unwrap();
    fs::write(&project.0, []).unwrap();
    assert!(personal(&history, "").is_empty());
    assert!(history.results("unity", Vec::new).is_empty());
}

#[test]
fn bounded_history_drops_old_launches_without_evicting_favorites() {
    let home = tempfile::tempdir().unwrap();
    let mut history = History::load(home.path()).unwrap();
    let old = file(home.path(), "Old.txt");
    let new = file(home.path(), "New.txt");
    history.toggle(&old);
    history.record("", &old);
    for _ in 0..256 {
        history.record("", &new);
    }
    assert_eq!(personal(&history, "recent:"), [new]);
    assert_eq!(personal(&history, "fav:"), [old]);
}

#[test]
fn excluded_items_cannot_return_through_history_or_stars() {
    let dir = tempfile::tempdir().unwrap();
    let mut history = History::load(dir.path()).unwrap();
    let hit = file(dir.path(), "Personal.txt");
    history.toggle(&hit);
    history.record("personal", &hit);
    for term in ["", "recent:", "fav:", "personal"] {
        let hits = history.results_excluding(term, &[dir.path().to_path_buf()], Vec::new);
        assert!(hits.is_empty(), "{term}");
    }
    assert!(history.is_favorite(&hit));
}

#[test]
fn unreadable_data_is_not_overwritten() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("history.json");
    fs::write(&path, b"{").unwrap();
    assert!(History::load(home.path()).is_err());
    let history = History::load(home.path()).unwrap_or_default();
    assert!(history.save().is_err());
    assert_eq!(fs::read(path).unwrap(), b"{");
}
