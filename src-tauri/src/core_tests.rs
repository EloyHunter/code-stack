use super::*;
use crate::providers::{Link, Project, Schedule, Snapshot, Thread};
use serde_json::json;

pub(super) fn fixture(provider: &str, root: &str, name: &str) -> Snapshot {
    let p = Project {
        id: "p".into(),
        name: name.into(),
        roots: vec![root.into()],
        section: "Work".into(),
        pinned: false,
    };
    let row = |id: &str, title: &str, updated, archived| Thread {
        id: id.into(),
        project: Some("p".into()),
        title: title.into(),
        cwd: root.into(),
        origin: String::new(),
        branch: "release/v2".into(),
        updated,
        archived,
        pinned: false,
        section: "Work".into(),
    };
    Snapshot {
        projects: vec![
            p,
            Project {
                id: "empty".into(),
                name: "Empty".into(),
                roots: vec![],
                section: String::new(),
                pinned: false,
            },
        ],
        threads: vec![
            row("a", "Launch checklist", 4, false),
            row("b", "Previous work", 2, true),
        ],
        links: vec![],
        schedules: vec![],
        note: format!("Synthetic {provider} data"),
    }
}
pub(super) fn query() -> Query {
    serde_json::from_value(json!({"text":"","mode":"browse","provider":"all","days":0,"project":"","section":"","tag":"","sort":"relevance","expanded":["*"],"all":[],"limit":80,"byApp":false,"org":{} })).unwrap()
}
fn scopes() -> Scopes {
    [Some("one".into()), Some("two".into())]
}

#[test]
fn grouping_scope_and_search() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().to_str().unwrap();
    let mut conn = database(&temp.path().join("test.db")).unwrap();
    for (provider, scope, name) in [("codex", "one", "Atlas"), ("claude", "two", "Other name")] {
        replace(
            &mut conn,
            provider,
            scope,
            &fixture(provider, root, name),
            false,
        )
        .unwrap();
    }
    let mut q = query();
    let page = page(&conn, &scopes(), &q).unwrap();
    assert_eq!(page.total, 2);
    assert_eq!(page.projects.len(), 3);
    let group = page.projects.iter().find(|p| p.name == "Atlas").unwrap();
    assert_eq!(group.members.len(), 2);
    assert_eq!(group.threads.len(), 2);
    let key = group.key.clone();
    q.org.aliases.insert(key.clone(), "Lunar".into());
    q.org.tags.insert(key, vec!["priority".into()]);
    q.text = "lunar launch".into();
    assert_eq!(super::page(&conn, &scopes(), &q).unwrap().total, 2);
    q.text = "vious".into();
    assert_eq!(super::page(&conn, &scopes(), &q).unwrap().total, 0);
    q.mode = "archive".into();
    assert_eq!(super::page(&conn, &scopes(), &q).unwrap().total, 2);
    q.text.clear();
    q.mode = "browse".into();
    q.by_app = true;
    assert_eq!(super::page(&conn, &scopes(), &q).unwrap().projects.len(), 4);
    assert_eq!(
        super::page(&conn, &[Some("wrong".into()), None], &q)
            .unwrap()
            .total,
        0
    );
}

#[test]
fn failed_replacement_retains_last_complete_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let mut conn = database(&temp.path().join("index")).unwrap();
    let mut snap = fixture("codex", "/missing-fixture-drive", "Example");
    replace(&mut conn, "codex", "one", &snap, false).unwrap();
    snap.threads.push(snap.threads[0].clone());
    assert!(replace(&mut conn, "codex", "one", &snap, false).is_err());
    assert_eq!(page(&conn, &scopes(), &query()).unwrap().total, 1);
}

#[test]
fn preferences_survive_rebuild_and_do_not_cross_scopes() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = database(&dir.path().join("meta.sqlite")).unwrap();
    let settings = settings(&dir.path().join("personal.sqlite")).unwrap();
    write_prefs(&settings, "first", r#"{"theme":"dark"}"#).unwrap();
    replace(
        &mut db,
        "codex",
        "one",
        &fixture("codex", "/missing", "Example"),
        true,
    )
    .unwrap();
    assert_eq!(read_prefs(&settings, "second").unwrap(), "{}");
    assert_eq!(
        read_prefs(&settings, "first").unwrap(),
        r#"{"theme":"dark"}"#
    );
}

#[test]
fn thread_flags_persist_by_key_and_profile_independently_of_preferences_and_index() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("personal.sqlite");
    let mut index = database(&dir.path().join("index")).unwrap();
    let mut data = fixture("codex", "/missing", "Example");
    data.threads[1].title = data.threads[0].title.clone();
    replace(&mut index, "codex", "one", &data, false).unwrap();
    let a = key(&["codex", "one", "thread", "a"]);
    let b = key(&["codex", "one", "thread", "b"]);
    assert!(has_thread(&index, &scopes(), &a).unwrap());
    assert!(has_thread(&index, &scopes(), &b).unwrap());
    assert!(!has_thread(&index, &[Some("other".into()), None], &a).unwrap());
    assert!(!has_thread(&index, &scopes(), "missing").unwrap());

    let scope = scope_key(&scopes());
    let db = settings(&path).unwrap();
    write_flag(&db, &scope, &a, Some("first")).unwrap();
    write_flag(&db, &scope, &b, Some("")).unwrap();
    write_flag(&db, &scope, &a, Some("Line 1\n<review>")).unwrap();
    write_prefs(&db, &scope, "{}").unwrap();
    drop(db);
    replace(&mut index, "codex", "one", &data, true).unwrap();
    let db = settings(&path).unwrap();
    assert!(read_flags(&db, "other").unwrap().is_empty());
    let flags = read_flags(&db, &scope).unwrap();
    assert_eq!(flags[&a], "Line 1\n<review>");
    assert_eq!(flags[&b], "");
    write_flag(&db, &scope, &a, None).unwrap();
    let flags = read_flags(&db, &scope).unwrap();
    assert!(!flags.contains_key(&a));
    assert_eq!(flags[&b], "");
}

#[test]
fn organization_archive_and_native_lookup() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = database(&dir.path().join("index")).unwrap();
    let snap = fixture("codex", "/missing", "Searchable");
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    let mut q = query();
    let p = key(&["codex", "one", "project", "p"]);
    let a = key(&["codex", "one", "thread", "a"]);
    let b = key(&["codex", "one", "thread", "b"]);
    assert_eq!(resolve(&c, &scopes(), &a).unwrap().unwrap().2, "a");
    assert!(resolve(&c, &scopes(), &b).unwrap().is_none());
    assert!(resolve(&c, &[None, None], &a).unwrap().is_none());
    q.mode = "pinned".into();
    q.org.pins.insert(a.clone());
    q.org.tags.insert(a.clone(), vec!["urgent".into()]);
    q.tag = "urgent".into();
    let view = page(&c, &scopes(), &q).unwrap();
    assert_eq!(view.total, 1);
    assert!(view.projects[0].threads[0].pinned);
    q.org.recent.push(a.clone());
    q.mode = "recent".into();
    assert_eq!(page(&c, &scopes(), &q).unwrap().results[0].key, a);
    q.org.hidden.insert(p);
    assert_eq!(page(&c, &scopes(), &q).unwrap().total, 0);
    q.mode = "hidden".into();
    assert_eq!(page(&c, &scopes(), &q).unwrap().total, 1);
    q.section = "unrelated".into();
    assert_eq!(page(&c, &scopes(), &q).unwrap().total, 0);
}

#[test]
fn browse_orders_projects_by_latest_visible_activity() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = database(&dir.path().join("index")).unwrap();
    let mut snap = fixture("codex", "/synthetic", "Example");
    snap.projects = ["Empty", "Native", "Local", "Fresh"]
        .into_iter()
        .map(|name| Project {
            id: name.into(),
            name: name.into(),
            roots: vec![],
            section: String::new(),
            pinned: name == "Native",
        })
        .collect();
    let template = snap.threads[0].clone();
    snap.threads = [
        ("Local", 90, true, "Work"),
        ("Native", 50, false, "Other"),
        ("Fresh", 40, false, "Work"),
        ("Local", 20, false, "Work"),
        ("Native", 10, false, "Work"),
    ]
    .into_iter()
    .map(|(project, updated, archived, section)| Thread {
        id: format!("{project}-{updated}"),
        project: Some(project.into()),
        updated,
        archived,
        section: section.into(),
        ..template.clone()
    })
    .collect();
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    let mut q = query();
    q.org
        .pins
        .insert(key(&["codex", "one", "project", "Local"]));
    for sort in ["relevance", "activity"] {
        q.sort = sort.into();
        for expanded in [false, true] {
            q.expanded.clear();
            if expanded {
                q.expanded.push("*".into());
            }
            for (section, expected) in [
                ("", vec!["Native", "Fresh", "Local", "Empty"]),
                ("Work", vec!["Fresh", "Local", "Native"]),
            ] {
                q.section = section.into();
                let view = page(&c, &scopes(), &q).unwrap();
                let names: Vec<_> = view.projects.iter().map(|p| p.name.as_str()).collect();
                assert_eq!(names, expected, "{sort}, expanded={expanded}, {section:?}");
            }
        }
    }
}

#[test]
fn empty_search_lists_active_threads_across_projects_before_applying_the_limit() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = database(&dir.path().join("index")).unwrap();
    let mut first = fixture("codex", "/synthetic/a", "Atlas");
    let mut second = fixture("claude", "/synthetic/b", "Harbor");
    first.threads[1].updated = 99; // A newer archived row must stay out of Browse.
    second.threads[0].updated = 8;
    let original = first.threads[0].clone();
    for updated in [12, 3, 2, 1] {
        first.threads.push(Thread {
            id: format!("extra-{updated}"),
            title: format!("Release {updated}"),
            updated,
            ..original.clone()
        });
    }
    replace(&mut db, "codex", "one", &first, false).unwrap();
    replace(&mut db, "claude", "two", &second, false).unwrap();
    let mut q = query();
    q.mode = "search".into();
    q.expanded.clear();
    q.limit = 3;
    let short = page(&db, &scopes(), &q).unwrap();
    assert_eq!(short.total, 6);
    assert!(short.projects.is_empty());
    assert_eq!(
        short.results.iter().map(|r| r.updated).collect::<Vec<_>>(),
        [12, 8, 4]
    );
    assert_eq!(short.results[1].title, short.results[2].title);
    assert_eq!(short.results[1].project, "Harbor");
    assert_eq!(short.results[2].project, "Atlas");
    q.limit = 80;
    q.sort = "activity".into();
    let full = page(&db, &scopes(), &q).unwrap();
    assert_eq!(full.results.len(), 6);
    assert_eq!(full.results.last().unwrap().updated, 1);
    q.provider = "codex".into();
    q.sort = "name".into();
    let filtered = page(&db, &scopes(), &q).unwrap();
    assert_eq!(filtered.total, 5);
    assert_eq!(filtered.results[0].title, "Launch checklist");
    assert!(filtered.results.iter().all(|r| r.provider == "codex"));
    q.org.hidden.insert(filtered.results[0].project_key.clone());
    assert_eq!(page(&db, &scopes(), &q).unwrap().total, 0);
}

#[test]
fn recent_view_supports_open_order_name_and_activity() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = database(&dir.path().join("index")).unwrap();
    let mut snap = fixture("codex", "/synthetic", "Example");
    let template = snap.threads[0].clone();
    snap.threads = [("beta", 3), ("gamma", 1), ("alpha", 2), ("unopened", 4)]
        .into_iter()
        .map(|(title, updated)| Thread {
            id: title.into(),
            title: title.into(),
            updated,
            ..template.clone()
        })
        .collect();
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    let mut q = query();
    q.mode = "recent".into();
    q.org.recent = ["gamma", "alpha", "beta"]
        .map(|id| key(&["codex", "one", "thread", id]))
        .to_vec();
    let mut orders = Vec::new();
    for sort in ["relevance", "name", "activity"] {
        q.sort = sort.into();
        let view = page(&c, &scopes(), &q).unwrap();
        assert_eq!(view.total, 3);
        orders.push(
            view.results
                .into_iter()
                .map(|r| r.title)
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(
        orders,
        [
            ["gamma", "alpha", "beta"],
            ["alpha", "beta", "gamma"],
            ["beta", "alpha", "gamma"]
        ]
    );
}

#[test]
fn an_unavailable_second_root_prevents_automatic_grouping() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = database(&dir.path().join("index")).unwrap();
    let path = dir.path().to_str().unwrap();
    let mut codex = fixture("codex", path, "Two roots");
    let missing = dir.path().join("disconnected");
    codex.projects[0]
        .roots
        .push(missing.to_str().unwrap().into());
    replace(&mut c, "codex", "one", &codex, false).unwrap();
    let claude = fixture("claude", path, "One root");
    replace(&mut c, "claude", "two", &claude, false).unwrap();
    let view = page(&c, &scopes(), &query()).unwrap();
    assert_eq!(view.total, 2);
    assert!(view.projects.iter().all(|p| p.members.len() == 1));
}

#[test]
fn ambiguous_roots_require_an_explicit_reversible_link() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = database(&dir.path().join("index")).unwrap();
    let path = dir.path().to_str().unwrap();
    let mut codex = fixture("codex", path, "Same name");
    codex.projects[1].roots.push(path.into());
    replace(&mut c, "codex", "one", &codex, false).unwrap();
    replace(
        &mut c,
        "claude",
        "two",
        &fixture("claude", path, "Same name"),
        false,
    )
    .unwrap();
    let mut q = query();
    assert_eq!(page(&c, &scopes(), &q).unwrap().projects.len(), 4);
    let a = key(&["codex", "one", "project", "p"]);
    let b = key(&["claude", "two", "project", "p"]);
    q.org.groups.insert(b.clone(), a.clone());
    assert_eq!(page(&c, &scopes(), &q).unwrap().projects.len(), 3);
    q.org.groups.clear();
    codex.projects[1].roots.clear();
    replace(&mut c, "codex", "one", &codex, false).unwrap();
    assert_eq!(page(&c, &scopes(), &q).unwrap().projects.len(), 3);
    q.org.split.insert(b);
    assert_eq!(page(&c, &scopes(), &q).unwrap().projects.len(), 4);
}

#[test]
fn complete_refresh_reconciles_deletions_and_preserves_stale_status() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = database(&dir.path().join("index")).unwrap();
    let mut snap = fixture("codex", "/missing", "Index");
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    stale(&c, "codex", "one", "Synthetic busy source").unwrap();
    let mut q = query();
    let old = page(&c, &scopes(), &q).unwrap();
    assert_eq!(old.total, 1);
    assert_eq!(old.sources[0].state, "stale");
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    assert_eq!(page(&c, &scopes(), &q).unwrap().sources[0].state, "ready");
    snap.threads.clear();
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    q.text = "Launch".into();
    assert_eq!(page(&c, &scopes(), &q).unwrap().total, 0);
    assert_eq!(
        c.query_row("SELECT count(*) FROM words", [], |r| r.get::<_, usize>(0))
            .unwrap(),
        0
    );
}

#[test]
fn bounded_results_and_literal_search_over_ten_thousand_rows() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = database(&dir.path().join("index")).unwrap();
    let mut snap = fixture("codex", "/synthetic/volume", "Example");
    let template = snap.threads[0].clone();
    snap.threads = (0..10000)
        .map(|i| Thread {
            id: format!("row-{i}"),
            title: format!("Build release {i}"),
            updated: i,
            ..template.clone()
        })
        .collect();
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    let mut q = query();
    q.text = "example rele".into();
    q.limit = 7;
    let result = page(&c, &scopes(), &q).unwrap();
    assert_eq!(result.total, 10000);
    assert_eq!(result.results.len(), 7);
    assert_eq!(result.results[0].title, "Build release 9999");
    for literal in ["NOT", "%", "\"", "release* OR *", "(foo:bar)"] {
        q.text = literal.into();
        assert_eq!(page(&c, &scopes(), &q).unwrap().total, 0);
    }
    if !cfg!(debug_assertions) {
        let mut micros = Vec::new();
        for i in 0..24 {
            q.text = ["example rele", "uild", "9999", "unknown topic"][i % 4].into();
            let start = std::time::Instant::now();
            std::hint::black_box(page(&c, &scopes(), &q).unwrap());
            micros.push(start.elapsed().as_micros());
        }
        micros.sort_unstable();
        println!(
            "Synthetic SQLite search: rows=10000 samples=24 median_us={} p95_us={}",
            micros[11], micros[22]
        );
    }
}

#[test]
fn cache_maintenance_recovers_corrupt_files_and_preserves_preferences() {
    let temp = tempfile::tempdir().unwrap();
    let index = temp.path().join("metadata-v1.sqlite");
    let prefs = settings(&temp.path().join("preferences-v1.sqlite")).unwrap();
    write_prefs(&prefs, "scope", r#"{"compact":true}"#).unwrap();
    std::fs::write(&index, b"synthetic damaged SQLite database").unwrap();
    {
        let access = crate::cache::Access::acquire(&index, false).unwrap();
        assert!(access.open().is_err());
        assert!(access.clear().is_err());
    }
    {
        let access = crate::cache::Access::acquire(&index, true).unwrap();
        let mut db = access.open().unwrap();
        replace(
            &mut db,
            "codex",
            "one",
            &fixture("codex", "/synthetic", "Project"),
            true,
        )
        .unwrap();
    }
    {
        let access = crate::cache::Access::acquire(&index, true).unwrap();
        assert_eq!(
            page(&access.open().unwrap(), &scopes(), &query())
                .unwrap()
                .total,
            1
        );
        access.clear().unwrap();
        assert_eq!(
            page(&access.open().unwrap(), &scopes(), &query())
                .unwrap()
                .total,
            0
        );
    }
    assert_eq!(read_prefs(&prefs, "scope").unwrap(), r#"{"compact":true}"#);
}

#[test]
fn dashboard_reuses_only_unchanged_verified_identities() {
    let revision = std::cell::Cell::new(1);
    let stamp = || Some(vec![("fixture".into(), revision.get(), None)]);
    let mut cached = None;
    assert_eq!(
        crate::checked_identity(&mut cached, stamp, || Some(("one".into(), None))).as_deref(),
        Some("one")
    );
    assert_eq!(
        crate::checked_identity(&mut cached, stamp, || panic!("unnecessary scan")).as_deref(),
        Some("one")
    );
    revision.set(2);
    assert_eq!(crate::checked_identity(&mut cached, stamp, || None), None);
    assert_eq!(
        crate::checked_identity(&mut cached, stamp, || {
            let seen = revision.get();
            revision.set(seen + 1);
            Some((format!("account-{seen}"), None))
        }),
        None
    );
    assert!(cached.is_none());
    assert_eq!(
        crate::checked_identity(&mut cached, stamp, || {
            revision.set(revision.get() + 1);
            Some(("stable account".into(), None))
        })
        .as_deref(),
        Some("stable account")
    );
    assert!(cached.is_none());
    assert_eq!(
        crate::checked_identity(&mut cached, || None, || panic!("stamp unavailable")),
        None
    );
}

#[cfg(unix)]
#[test]
fn sqlite_allows_ancestor_aliases_and_rejects_linked_storage() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::create_dir_all(root.join("volume/app")).unwrap();
    symlink(root.join("volume"), root.join("alias")).unwrap();
    let app = root.join("alias/app");
    let prefs = app.join("prefs.sqlite");
    let index = app.join("meta.sqlite");
    drop(settings(&prefs).unwrap());
    drop(database(&index).unwrap());
    symlink(&app, root.join("linked-app")).unwrap();
    assert!(settings(&root.join("linked-app/prefs.sqlite")).is_err());
    assert!(database(&root.join("linked-app/meta.sqlite")).is_err());
    let external = root.join("sentinel");
    std::fs::write(&external, b"unchanged").unwrap();
    for sidecar in ["prefs.sqlite-wal", "meta.sqlite-journal"] {
        symlink(&external, app.join(sidecar)).unwrap();
    }
    assert!(settings(&prefs).is_err());
    assert!(database(&index).is_err());
    symlink(&external, app.join("other.sqlite")).unwrap();
    assert!(settings(&app.join("other.sqlite")).is_err());
    assert_eq!(std::fs::read(external).unwrap(), b"unchanged");
}

#[cfg(unix)]
#[test]
fn cache_maintenance_refuses_a_linked_sidecar() {
    let temp = tempfile::tempdir().unwrap();
    let target = temp.path().join("other");
    std::fs::write(&target, b"synthetic sentinel").unwrap();
    std::os::unix::fs::symlink(&target, temp.path().join("metadata-v1.sqlite-wal")).unwrap();
    assert!(crate::cache::Access::acquire(&temp.path().join("metadata-v1.sqlite"), true).is_err());
    assert_eq!(std::fs::read(target).unwrap(), b"synthetic sentinel");
}

fn local_ms(c: &Connection, day_time: &str) -> i64 {
    let sql = "SELECT CAST(strftime('%s',?1,'utc') AS INTEGER)*1000";
    c.query_row(sql, [day_time], |r| r.get(0)).unwrap()
}
fn activity(c: &Connection, times: &[&str]) -> Snapshot {
    let mut snap = fixture("codex", "/synthetic", "Example");
    let template = snap.threads[0].clone();
    snap.threads = times
        .iter()
        .map(|time| Thread {
            id: time.to_string(),
            title: time.to_string(),
            updated: local_ms(c, time),
            ..template.clone()
        })
        .collect();
    snap
}
fn link(parent: &str, child: &str, kind: &'static str) -> Link {
    Link {
        parent: parent.into(),
        child: child.into(),
        kind,
    }
}
fn map_page(c: &Connection, range: &str, now: &str) -> Page {
    let mut q = query();
    q.mode = "map".into();
    q.range = range.into();
    super::query::page_at(c, &scopes(), &q, local_ms(c, now)).unwrap()
}
fn titles(page: &Page) -> Vec<&str> {
    page.results.iter().map(|r| r.title.as_str()).collect()
}

#[test]
fn desk_keeps_flat_search_results_and_only_their_scoped_links() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = database(&dir.path().join("index")).unwrap();
    let parent = "2026-12-26 10:00:00";
    let child = "2026-12-26 11:00:00";
    let older = "2026-11-01 12:00:00";
    let mut snap = activity(&db, &[parent, child, older]);
    snap.links = vec![
        link(parent, child, "sidebar"),
        link(older, parent, "started"),
    ];
    replace(&mut db, "codex", "one", &snap, false).unwrap();
    snap.links = vec![link(parent, child, "side")];
    snap.schedules = vec![schedule(older, &[child])];
    replace(&mut db, "claude", "two", &snap, false).unwrap();

    let mut q = query();
    q.mode = "desk".into();
    q.provider = "codex".into();
    q.limit = 2;
    let short = page(&db, &scopes(), &q).unwrap();
    assert_eq!(short.total, 3);
    assert_eq!(titles(&short), [child, parent]);
    let graph = short.map.unwrap();
    assert!(graph.faded.is_empty() && graph.schedules.is_empty());
    assert_eq!(graph.links.len(), 1);
    assert_eq!(graph.links[0].kind, "sidebar");
    assert_eq!(
        graph.links[0].parent,
        key(&["codex", "one", "thread", parent])
    );
    assert_eq!(
        graph.links[0].child,
        key(&["codex", "one", "thread", child])
    );

    q.limit = 80;
    q.provider = "claude".into();
    let all = page(&db, &scopes(), &q).unwrap();
    assert_eq!(titles(&all), [child, parent, older]);
    let graph = all.map.unwrap();
    assert!(graph.schedules.is_empty());
    assert_eq!(graph.links.len(), 1);
    assert_eq!(graph.links[0].child, claude_id(child));
    q.text = "11:00:00".into();
    let filtered = page(&db, &scopes(), &q).unwrap();
    assert_eq!(titles(&filtered), [child]);
    assert!(filtered.map.unwrap().links.is_empty());
    q.text.clear();
    q.org.hidden.insert(filtered.results[0].project_key.clone());
    let hidden = page(&db, &scopes(), &q).unwrap();
    assert_eq!(hidden.total, 0);
    assert!(hidden.map.unwrap().links.is_empty());
    q.org.hidden.clear();
    assert_eq!(page(&db, &[None, None], &q).unwrap().total, 0);
    q.mode = "search".into();
    assert!(page(&db, &scopes(), &q).unwrap().map.is_none());
}

#[test]
fn map_ranges_follow_local_calendar_days() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = database(&dir.path().join("index")).unwrap();
    let times = [
        "2026-12-26 00:00:00",
        "2026-12-25 23:59:59",
        "2026-12-25 00:00:00",
        "2026-12-24 00:00:00",
        "2026-12-23 23:59:59",
        "2026-12-20 00:00:00",
        "2026-12-19 23:59:59",
        "2026-11-27 00:00:00",
        "2026-11-26 23:59:59",
    ];
    let snap = activity(&c, &times);
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    for now in ["2026-12-26 00:00:00", "2026-12-26 23:59:59"] {
        for (range, expected) in [
            ("today", &times[..1]),
            ("yesterday", &times[1..3]),
            ("3days", &times[..4]),
            ("week", &times[..6]),
            ("month", &times[..8]),
        ] {
            let view = map_page(&c, range, now);
            assert_eq!(titles(&view), expected, "{range} at {now}");
            assert_eq!(view.total, expected.len());
        }
    }
    let next_day = map_page(&c, "yesterday", "2026-12-27 00:00:00");
    assert_eq!(titles(&next_day), &times[..1]);
}

#[test]
fn map_fades_connected_conversations_and_respects_browse_visibility() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = database(&dir.path().join("index")).unwrap();
    let now = "2026-12-26 12:00:00";
    let (today, old, older) = (now, "2026-10-02 12:00:00", "2026-10-01 12:00:00");
    let mut snap = activity(&c, &[today, old, older, "2026-09-01 12:00:00"]);
    snap.links = vec![
        link(old, today, "forked"),
        link(old, today, "started"),
        link(older, old, "started"),
        link("missing", today, "started"),
        link(today, today, "started"),
    ];
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    // The same native IDs in another profile must stay unconnected to this one.
    replace(&mut c, "codex", "other", &snap, false).unwrap();
    let view = map_page(&c, "today", now);
    assert_eq!(titles(&view), [today, old]);
    assert_eq!(view.total, 1);
    let map = view.map.unwrap();
    let id = |title: &str| key(&["codex", "one", "thread", title]);
    assert_eq!(map.faded, [id(old)]);
    assert_eq!(map.links.len(), 1);
    assert_eq!(map.links[0].parent, id(old));
    assert_eq!(map.links[0].child, id(today));
    assert_eq!(map.links[0].kind, "forked");

    let mut q = query();
    q.mode = "map".into();
    q.range = "today".into();
    q.provider = "claude".into();
    let at = local_ms(&c, now);
    let claude = super::query::page_at(&c, &scopes(), &q, at).unwrap();
    assert!(claude.results.is_empty());
    q.provider = "codex".into();
    q.org.hidden.insert(key(&["codex", "one", "project", "p"]));
    let hidden = super::query::page_at(&c, &scopes(), &q, at).unwrap();
    assert!(hidden.results.is_empty());

    snap.threads[1].archived = true;
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    let view = map_page(&c, "today", now);
    assert_eq!(titles(&view), [today]);
    assert!(view.map.unwrap().links.is_empty());
}

#[test]
fn codex_sidebar_links_refresh_without_a_rebuild_and_follow_map_visibility() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = database(&dir.path().join("index")).unwrap();
    let (today, old) = ("2026-12-26 12:00:00", "2026-12-20 12:00:00");
    let mut snap = activity(&c, &[today, old]);
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    assert_eq!(titles(&map_page(&c, "today", today)), [today]);
    snap.links.push(link(old, today, "sidebar"));
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    let page = map_page(&c, "today", today);
    assert_eq!(titles(&page), [today, old]);
    let map = page.map.unwrap();
    assert_eq!(map.links[0].kind, "sidebar");
    assert_eq!(map.faded, [map.links[0].parent.clone()]);
    snap.threads[1].archived = true;
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    assert!(map_page(&c, "today", today).map.unwrap().links.is_empty());
}

#[test]
fn map_limit_keeps_the_most_recent_and_reports_the_full_total() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = database(&dir.path().join("index")).unwrap();
    let times = [
        "2026-12-26 11:00:00",
        "2026-12-26 10:00:00",
        "2026-12-26 09:00:00",
        "2026-10-02 12:00:00",
        "2026-10-01 12:00:00",
        "2026-09-30 12:00:00",
    ];
    let mut snap = activity(&c, &times);
    snap.links = times[2..]
        .iter()
        .map(|other| link(other, times[0], "started"))
        .collect();
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    let mut q = query();
    q.mode = "map".into();
    q.range = "today".into();
    q.limit = 2;
    let at = local_ms(&c, "2026-12-26 12:00:00");
    let view = super::query::page_at(&c, &scopes(), &q, at).unwrap();
    assert_eq!(view.total, 3);
    assert_eq!(titles(&view), &times[..4]);
    let map = view.map.unwrap();
    // The third conversation is in range, so its connection does not fade it.
    assert_eq!(map.faded, [key(&["codex", "one", "thread", times[3]])]);
    assert_eq!(map.links.len(), 2);
    assert_eq!(map.omitted_connected, 2);
}

#[test]
fn activity_days_survive_rescans_and_rebuild_until_the_cache_is_cleared() {
    let dir = tempfile::tempdir().unwrap();
    let index = dir.path().join("metadata-v1.sqlite");
    let access = crate::cache::Access::acquire(&index, true).unwrap();
    let mut c = access.open().unwrap();
    let (yesterday, today) = ("2026-12-25 18:00:00", "2026-12-26 09:00:00");
    let mut snap = activity(&c, &[yesterday]);
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    snap.threads[0].updated = local_ms(&c, today);
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    replace(&mut c, "codex", "one", &snap, true).unwrap();
    for range in ["yesterday", "today"] {
        assert_eq!(map_page(&c, range, today).total, 1, "{range}");
    }
    let other = [Some("other".into()), Some("two".into())];
    let mut q = query();
    q.mode = "map".into();
    let at = local_ms(&c, today);
    let isolated = super::query::page_at(&c, &other, &q, at).unwrap();
    assert_eq!(isolated.total, 0);

    drop(c);
    access.clear().unwrap();
    let mut c = access.open().unwrap();
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    assert_eq!(map_page(&c, "yesterday", today).total, 0);
    assert_eq!(map_page(&c, "today", today).total, 1);
}

#[test]
fn an_existing_index_gains_days_at_once_and_links_on_the_next_unchanged_scan() {
    let dir = tempfile::tempdir().unwrap();
    let index = dir.path().join("index");
    let mut c = database(&index).unwrap();
    let (first, second) = ("2026-12-26 09:00:00", "2026-12-26 08:00:00");
    let mut snap = activity(&c, &[first, second]);
    snap.links = vec![link(second, first, "started")];
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    c.execute_batch("DROP TABLE links; DROP TABLE activity; PRAGMA user_version=2;")
        .unwrap();
    drop(c);
    let mut c = database(&index).unwrap();
    let before = map_page(&c, "today", first);
    assert_eq!(before.total, 2);
    assert!(before.map.unwrap().links.is_empty());
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    assert_eq!(map_page(&c, "today", first).map.unwrap().links.len(), 1);
}

#[test]
fn a_new_relationship_or_impossible_date_does_not_block_an_update() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = database(&dir.path().join("index")).unwrap();
    let (first, second) = ("2026-12-26 09:00:00", "2026-12-26 08:00:00");
    let mut snap = activity(&c, &[first, second]);
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    snap.links = vec![link(second, first, "started")];
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    assert_eq!(map_page(&c, "today", first).map.unwrap().links.len(), 1);
    snap.threads[1].updated = i64::MAX;
    replace(&mut c, "codex", "one", &snap, false).unwrap();
    assert_eq!(page(&c, &scopes(), &query()).unwrap().total, 2);
}

fn claude_id(id: &str) -> String {
    key(&["claude", "two", "thread", id])
}
fn schedule(parent: &str, runs: &[&str]) -> Schedule {
    Schedule {
        id: "nightly".into(),
        name: "Nightly check".into(),
        parent: parent.into(),
        runs: runs.iter().map(|s| s.to_string()).collect(),
    }
}

#[test]
fn map_attaches_scheduled_runs_only_to_a_visible_parent() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = database(&dir.path().join("index")).unwrap();
    let parent = "2026-10-02 12:00:00";
    let runs = [
        "2026-12-26 11:00:00",
        "2026-12-26 10:00:00",
        "2026-12-20 10:00:00",
    ];
    let ordinary = "2026-12-26 09:00:00";
    let mut snap = activity(&c, &[parent, ordinary, runs[0], runs[1], runs[2]]);
    for run in &mut snap.threads[2..] {
        run.project = None;
    }
    snap.schedules = vec![schedule(parent, &runs)];
    replace(&mut c, "claude", "two", &snap, false).unwrap();
    let view = |c: &Connection, range: &str, hidden: &[String]| {
        let mut q = query();
        q.mode = "map".into();
        q.range = range.into();
        // Runs of an attached schedule must not use up the limit.
        q.limit = if hidden.is_empty() { 1 } else { 10 };
        q.org.hidden.extend(hidden.iter().cloned());
        let at = local_ms(c, "2026-12-26 12:00:00");
        super::query::page_at(c, &scopes(), &q, at).unwrap()
    };
    let today = view(&c, "today", &[]);
    assert_eq!(titles(&today), [ordinary, runs[0], runs[1], parent]);
    assert_eq!(today.total, 3);
    let map = today.map.unwrap();
    assert_eq!(map.faded, [claude_id(parent)]);
    assert_eq!((map.links.len(), map.omitted_connected), (0, 0));
    assert_eq!(map.schedules.len(), 1);
    let found = &map.schedules[0];
    assert_eq!(found.name, "Nightly check");
    assert_eq!(found.parent, claude_id(parent));
    assert_eq!(found.count, 2);
    assert_eq!(found.runs, [claude_id(runs[0]), claude_id(runs[1])]);
    // Without runs in the range the schedule does not bring in its parent.
    let yesterday = view(&c, "yesterday", &[]);
    assert!(yesterday.results.is_empty());
    assert!(yesterday.map.unwrap().schedules.is_empty());

    let project = key(&["claude", "two", "project", "p"]);
    let hidden = view(&c, "today", &[project]);
    assert_eq!(titles(&hidden), &runs[..2]);
    assert!(hidden.map.unwrap().schedules.is_empty());
    snap.threads[0].archived = true;
    replace(&mut c, "claude", "two", &snap, false).unwrap();
    let archived = map_page(&c, "today", "2026-12-26 12:00:00");
    assert_eq!(titles(&archived), [runs[0], runs[1], ordinary]);
    assert!(archived.map.unwrap().schedules.is_empty());
}

#[test]
fn map_counts_every_run_and_lists_the_latest() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = database(&dir.path().join("index")).unwrap();
    let now = "2026-12-26 12:00:00";
    let mut snap = activity(&c, &[now, "2026-12-26 11:59:59"]);
    let template = snap.threads[1].clone();
    let ids: Vec<String> = (0..103).map(|i| format!("run {i:03}")).collect();
    for (i, id) in ids.iter().enumerate() {
        snap.threads.push(Thread {
            id: id.clone(),
            title: id.clone(),
            updated: template.updated - i as i64,
            ..template.clone()
        });
    }
    let runs: Vec<&str> = ids.iter().map(String::as_str).collect();
    snap.schedules = vec![schedule(now, &runs)];
    // An unlisted run connected to a shown conversation still joins its schedule.
    snap.links = vec![link(&ids[102], "2026-12-26 11:59:59", "started")];
    replace(&mut c, "claude", "two", &snap, false).unwrap();
    let view = map_page(&c, "today", now);
    assert_eq!(view.total, 105);
    let map = view.map.unwrap();
    assert!(map.faded.is_empty());
    assert_eq!(map.schedules[0].count, 103);
    assert_eq!(map.schedules[0].runs.len(), 101);
    assert_eq!(map.schedules[0].runs[0], claude_id(&ids[0]));
    assert_eq!(map.schedules[0].runs[100], claude_id(&ids[102]));
}

#[test]
fn a_version_3_index_reads_schedules_and_side_chats_once_from_unchanged_sources() {
    let dir = tempfile::tempdir().unwrap();
    let index = dir.path().join("index");
    let mut c = database(&index).unwrap();
    let (parent, run, side) = (
        "2026-12-26 09:00:00",
        "2026-12-26 08:00:00",
        "2026-12-26 07:00:00",
    );
    let mut snap = activity(&c, &[parent, run, side]);
    snap.links = vec![link(parent, side, "side")];
    snap.schedules = vec![schedule(parent, &[run])];
    replace(&mut c, "claude", "two", &snap, false).unwrap();
    c.execute_batch(
        "DROP TABLE runs; DROP TABLE schedules; UPDATE links SET kind='started';
         PRAGMA user_version=3;",
    )
    .unwrap();
    drop(c);
    let revisions = |c: &Connection| -> i64 {
        c.query_row("SELECT count(*) FROM revisions", [], |r| r.get(0))
            .unwrap()
    };
    let mut c = database(&index).unwrap();
    assert_eq!(revisions(&c), 0);
    let before = map_page(&c, "today", parent);
    assert_eq!(before.total, 3);
    let map = before.map.unwrap();
    assert!(map.schedules.is_empty());
    assert_eq!(map.links[0].kind, "started");
    replace(&mut c, "claude", "two", &snap, false).unwrap();
    drop(c);
    let mut c = database(&index).unwrap();
    assert_eq!(revisions(&c), 1);
    let map = map_page(&c, "today", parent).map.unwrap();
    assert_eq!((map.schedules.len(), map.links.len()), (1, 1));
    assert_eq!(map.links[0].kind, "side");
    // A renamed schedule is a change even though no conversation changed.
    snap.schedules[0].name = "Morning check".into();
    replace(&mut c, "claude", "two", &snap, false).unwrap();
    let map = map_page(&c, "today", parent).map.unwrap();
    assert_eq!(map.schedules[0].name, "Morning check");
}

#[test]
fn map_runs_and_side_chats_follow_the_filters_of_their_parent() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = database(&dir.path().join("index")).unwrap();
    let times = [
        "2026-12-26 11:00:00",
        "2026-12-26 10:00:00",
        "2026-12-26 09:00:00",
        "2026-12-26 08:00:00",
        "2026-12-26 07:00:00",
    ];
    let [parent, run, side, nested, unrelated] = times;
    let mut snap = activity(&c, &times);
    for thread in &mut snap.threads[1..] {
        thread.project = None;
    }
    snap.schedules = vec![schedule(parent, &[run])];
    // The last one is a side chat of a run, which follows the same conversation.
    snap.links = vec![link(parent, side, "side"), link(run, nested, "side")];
    replace(&mut c, "claude", "two", &snap, false).unwrap();
    let project = key(&["claude", "two", "project", "p"]);
    let unfiled = key(&["claude", "two", "unfiled"]);
    let at = local_ms(&c, "2026-12-26 12:00:00");
    let map_query = || {
        let mut q = query();
        q.mode = "map".into();
        q.range = "today".into();
        q
    };
    let mut filtered = map_query();
    filtered.project = project.clone();
    let mut without_unfiled = map_query();
    without_unfiled.org.hidden.insert(unfiled.clone());
    let mut tagged = map_query();
    tagged.tag = "focus".into();
    tagged.org.tags.insert(project, vec!["focus".into()]);
    for q in [&filtered, &without_unfiled, &tagged] {
        let view = super::query::page_at(&c, &scopes(), q, at).unwrap();
        assert_eq!(titles(&view), [parent, side, nested, run]);
        assert_eq!(view.total, 4);
        let map = view.map.unwrap();
        assert_eq!(map.schedules[0].runs, [claude_id(run)]);
        assert_eq!(map.links.len(), 2);
        assert!(map.faded.is_empty());
    }
    // The app filter still applies, and other views keep their own filters.
    filtered.provider = "codex".into();
    let codex = super::query::page_at(&c, &scopes(), &filtered, at).unwrap();
    assert!(codex.results.is_empty());
    filtered.provider = "all".into();
    filtered.mode = "search".into();
    let search = super::query::page_at(&c, &scopes(), &filtered, at).unwrap();
    assert_eq!(titles(&search), [parent]);
    // A parent that is filtered out leaves its runs and side chats on their own.
    let mut own = map_query();
    own.project = unfiled;
    let own = super::query::page_at(&c, &scopes(), &own, at).unwrap();
    assert_eq!(titles(&own), [run, side, nested, unrelated]);
    assert!(own.map.unwrap().schedules.is_empty());

    snap.threads[1].archived = true;
    snap.threads[2].archived = true;
    replace(&mut c, "claude", "two", &snap, false).unwrap();
    let archived = super::query::page_at(&c, &scopes(), &without_unfiled, at).unwrap();
    assert_eq!(titles(&archived), [parent]);
    let map = archived.map.unwrap();
    assert!(map.schedules.is_empty() && map.links.is_empty());
}
