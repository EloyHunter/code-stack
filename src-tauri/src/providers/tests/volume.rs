use super::*;
use std::cell::RefCell;
use std::os::unix::fs::symlink;

thread_local! {
    static MOUNT: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

pub(in crate::providers) fn on_fixture_mount(path: &Path) -> bool {
    MOUNT.with_borrow(|mount| mount.as_ref().is_some_and(|root| path.starts_with(root)))
}

pub(super) fn with_mount(root: &Path, test: impl FnOnce()) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            MOUNT.set(None);
        }
    }
    MOUNT.set(Some(root.to_owned()));
    let _reset = Reset;
    test();
}

#[test]
fn absent_wal_is_observed_through_its_local_parent_across_creation_and_replacement() {
    let temp = tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    let wal = home.join("state_5.sqlite-wal");
    let mount = home.join("synthetic-mount");
    fs::create_dir(&mount).unwrap();
    with_mount(&mount, || {
        for exists in [false, true] {
            if exists {
                fs::write(&wal, []).unwrap();
            }
            let watch = watch_file(&wal).expect("register for changes including creation");
            assert_eq!(watch.target, home);
            assert_eq!(watch.interest, wal);
            assert!(watch.matches(&wal));
            assert!(!watch.matches(&home.join("unrelated")));
            assert!(!watch.matches(&wal.join("nested")));
        }
        fs::remove_file(&wal).unwrap();
        symlink(mount.join("external-wal"), &wal).unwrap();
        assert!(watch_file(&wal).is_none());
        symlink(&mount, home.join("linked-profile")).unwrap();
        assert!(watch_file(&home.join("linked-profile/state_5.sqlite-wal")).is_none());
    });
}

#[test]
fn external_paths_are_stopped_before_looking_up_the_mount_or_its_children() {
    use crate::providers::scan_path::resolve_with;
    for spelling in [
        "/Volumes/Fixture/Project",
        "/vOlUmEs/Fixture/Project",
        "/System/Volumes/Data/Volumes/Fixture/Project",
        "/system/volumes/data/voLumes/Fixture/Project",
        "/home/../Volumes/Fixture/../Project",
        "/Volumes/../home/Project",
        "/home/absolute-link/Project",
        "/home/relative-link/Project",
    ] {
        let result = resolve_with(Path::new(spelling), |path| {
            let lower = path.to_str().unwrap().to_ascii_lowercase();
            assert!(
                !Path::new(&lower).starts_with("/volumes")
                    && !Path::new(&lower).starts_with("/system/volumes/data/volumes"),
                "looked up protected component in {spelling}"
            );
            Ok(match path.to_str().unwrap() {
                "/home/absolute-link" => Some(PathBuf::from("/Volumes/Fixture")),
                "/home/relative-link" => Some(PathBuf::from("../Volumes/Fixture")),
                _ => None,
            })
        });
        assert!(result.is_err(), "accepted {spelling}");
    }
}

#[test]
fn mounted_project_paths_remain_visible_without_becoming_verified_roots() {
    let temp = tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    let mount = home.join("synthetic-mount");
    let project = mount.join("project");
    fs::create_dir_all(&project).unwrap();
    symlink("synthetic-mount", home.join("alias")).unwrap();
    let alias = home.join("alias/project");
    let snapshot = Snapshot {
        projects: vec![Project {
            id: "p".into(),
            name: "Fixture".into(),
            roots: vec![alias.to_str().unwrap().into()],
            section: String::new(),
            pinned: false,
        }],
        threads: vec![],
        links: vec![],
        schedules: vec![],
        note: String::new(),
    };
    let index = home.join("index");
    let mut db = crate::store::database(&index).unwrap();
    let stored = |db: &rusqlite::Connection| -> (String, String) {
        db.query_row("SELECT path,roots FROM projects", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap()
    };
    crate::store::replace(&mut db, "codex", "scope", &snapshot, false).unwrap();
    assert_ne!(stored(&db).1, r#"[""]"#);
    // A ready v1 snapshot may already hold an identity for the external project.
    db.pragma_update(None, "user_version", 1).unwrap();
    drop(db);
    let mut db = crate::store::database(&index).unwrap();
    assert_eq!(stored(&db), (alias.to_str().unwrap().into(), "[]".into()));
    with_mount(&mount, || {
        assert!(real_dir(&alias).is_err());
        crate::store::replace(&mut db, "codex", "scope", &snapshot, false).unwrap();
        assert_eq!(
            stored(&db),
            (alias.to_str().unwrap().into(), r#"[""]"#.into())
        );
    });
}
