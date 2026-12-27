use super::*;
use serde_json::json;
use tempfile::tempdir;

#[cfg(target_os = "macos")]
pub(super) mod volume;

const A: &str = "9c5097b0-3999-426b-9164-8c5e2166d641";
const B: &str = "dcfd5157-9f99-4f8a-abad-4397df5b902e";

#[test]
fn watch_announces_a_new_completion_once_and_stays_silent_on_cancel() {
    use crate::activity::{TurnSignal, WatchCursor};

    let mut watch = WatchCursor::default();
    assert!(!watch.observe(TurnSignal::Finished, 100)); // Baseline at watch time.
    assert!(!watch.observe(TurnSignal::Working, 110));
    assert!(!watch.observe(TurnSignal::Cancelled, 120));
    assert!(!watch.observe(TurnSignal::Working, 130));
    assert!(watch.observe(TurnSignal::Finished, 140));
    assert!(!watch.observe(TurnSignal::Finished, 140));
}

#[test]
fn native_metadata_requires_identifier_and_scheme_and_notes_untested_versions() {
    for (provider, id, version) in [
        ("codex", "com.openai.codex", "26.1218.51550"),
        ("claude", "com.anthropic.claudefordesktop", "19.39161.7"),
    ] {
        let descriptor = json!([{"CFBundleURLSchemes": [provider]}]).to_string();
        let schemes = descriptor.as_bytes();
        assert_eq!(verify_mac_app(provider, id, version, schemes), Ok(None));
        let note = verify_mac_app(provider, id, "999.0", schemes)
            .unwrap()
            .unwrap();
        assert!(note.contains("999.0") && note.contains(version));
        assert!(verify_mac_app(provider, "other.desktop.app", "999.0", schemes).is_err());
        assert!(verify_mac_app(provider, id, "999.0", b"[]").is_err());
        assert!(verify_mac_app(provider, "other.desktop.app", version, schemes).is_err());
        assert!(verify_mac_app(provider, id, version, b"[]").is_err());
        assert!(verify_mac_app(provider, id, version, b"{}").is_err());
    }
}

#[test]
fn profile_stamp_observes_db_and_wal_changes_and_refuses_missing_required_files() {
    let temp = tempdir().unwrap();
    let home = temp.path();
    let stamp = || file_stamp(home, &CODEX_SCOPE_FILES);
    assert!(stamp().is_none());
    fs::write(home.join("state_5.sqlite"), []).unwrap();
    fs::write(home.join(".codex-global-state.sqlite"), []).unwrap();
    let initial = stamp().unwrap();
    let wal = home.join(".codex-global-state.sqlite-wal");
    fs::write(&wal, []).unwrap();
    let present = stamp().unwrap();
    assert_ne!(initial, present);
    fs::write(&wal, b"synthetic").unwrap();
    assert_ne!(present, stamp().unwrap());
    fs::remove_file(wal).unwrap();
    assert_eq!(initial, stamp().unwrap());
    fs::remove_file(home.join("state_5.sqlite")).unwrap();
    assert!(stamp().is_none());
}

#[cfg(unix)]
#[test]
fn codex_stamp_refuses_linked_sidecars_and_ignores_shared_memory_writes() {
    let temp = tempdir().unwrap();
    let home = temp.path();
    let databases = ["state_5.sqlite", ".codex-global-state.sqlite"];
    for name in databases {
        fs::write(home.join(name), []).unwrap();
    }
    let stamp = || file_stamp(home, &CODEX_SCOPE_FILES);
    let valid = stamp().unwrap();
    for name in databases {
        for suffix in ["-shm", "-journal"] {
            let sidecar = home.join(format!("{name}{suffix}"));
            fs::write(&sidecar, b"fixture").unwrap();
            assert_eq!(stamp().as_ref(), Some(&valid));
            fs::remove_file(&sidecar).unwrap();
            std::os::unix::fs::symlink(home.join(name), &sidecar).unwrap();
            assert!(stamp().is_none());
            fs::remove_file(&sidecar).unwrap();
            assert_eq!(stamp().as_ref(), Some(&valid));
        }
    }
}

#[cfg(unix)]
#[test]
fn stamp_changes_after_access_revocation_without_content_changes() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempdir().unwrap();
    for name in ["config.json", "state_5.sqlite"] {
        let file = temp.path().join(name);
        fs::write(&file, b"fixture").unwrap();
        let before = file_stamp(temp.path(), &[name]).unwrap();
        let modified = fs::metadata(&file).unwrap().modified().unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
        assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), modified);
        assert_ne!(file_stamp(temp.path(), &[name]), Some(before));
    }
}

#[test]
fn destination_accepts_only_complete_canonical_provider_ids() {
    assert!(destination("codex", A).is_ok());
    assert!(destination("claude", &format!("local_{B}")).is_ok());
    for bad in ["", "last", "local_../outside", "local_%2f", A] {
        assert!(destination("claude", bad).is_err());
    }
    for bad in ["local_1", "abc/def", "00000000-0000-0000-0000-000000000000"] {
        assert!(destination("codex", bad).is_err());
    }
    assert!(destination("other", A).is_err());
}

#[test]
fn compressed_companion_retains_rollout_availability() {
    let temp = tempdir().unwrap();
    let file = temp.path().join("rollout.jsonl");
    assert!(!codex::rollout_present(&file));
    fs::write(file.with_extension("jsonl.zst"), []).unwrap();
    assert!(codex::rollout_present(&file));
    assert!(!codex::rollout_present(Path::new("relative.jsonl")));
}

#[test]
fn identity_keys_separate_host_account_and_user() {
    let make = |host, account, user| identity("codex", Path::new(host), account, user);
    let base = make("/one", A, B);
    assert_ne!(base, make("/two", A, B));
    assert_ne!(base, make("/one", B, B));
    assert_ne!(base, make("/one", A, A));
    assert!(!base.contains(A));
}

#[test]
fn claude_refuses_filename_mismatch_and_partial_records() {
    let temp = tempdir().unwrap();
    let record = temp.path().join(format!("local_{A}.json"));
    fs::write(&record, session(B, false).to_string()).unwrap();
    assert!(claude::read_session(&record).is_err());
    fs::write(&record, "{").unwrap();
    assert!(claude::read_session(&record).is_err());
}

fn session(id: &str, archived: bool) -> serde_json::Value {
    json!({"sessionId": format!("local_{id}"), "createdAt": 1700000000000i64,
        "lastActivityAt":1700000000100i64, "isArchived":archived, "cwd":"/example",
        "title":"Synthetic title", "gitBranch":"example", "messages":[{"body":"Excluded"}]})
}

#[test]
fn shared_claude_origin_survives_an_unresolved_member_in_one_group() {
    let temp = tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    let dir = home.join("claude-code-sessions").join(A).join(B);
    fs::create_dir_all(&dir).unwrap();
    let shared = home.join("shared-checkout");
    fs::create_dir(&shared).unwrap();
    let missing = home.join("offline-checkout");
    let third = "331bc591-1f15-4160-b165-c380a6fdaf82";
    fs::write(
        home.join("config.json"),
        json!({"lastKnownAccountUuid":A, "lastActiveOrgUuid":B}).to_string(),
    )
    .unwrap();
    let pair = format!("{A}/{B}");
    let prefs = json!({"preferences":{"epitaxyPrefs":{
        "dframe-group-scopes":{(&pair):{
            "groups":[{"id":"first","name":"First","mode":"code"},{"id":"mixed","name":"Mixed","mode":"code"}],
            "assignments":{
                (format!("code:local_{A}")):"first",
                (format!("code:local_{B}")):"mixed",
                (format!("code:local_{third}")):"mixed"
            }
        }},
        "dframe-code-sections":{(&pair):{"sections":[]}}
    }}});
    fs::write(home.join("claude_desktop_config.json"), prefs.to_string()).unwrap();
    for (id, path) in [(A, &shared), (B, &shared), (third, &missing)] {
        let mut record = session(id, false);
        record["cwd"] = json!(path);
        record["originCwd"] = json!(path);
        fs::write(dir.join(format!("local_{id}.json")), record.to_string()).unwrap();
    }
    let key = claude::Profile::load(&home).unwrap().key;
    let snap = claude::scan(&home, &key).unwrap();
    let roots: BTreeMap<_, _> = snap.projects.into_iter().map(|p| (p.id, p.roots)).collect();
    let root = shared.to_str().unwrap().to_owned();
    assert_eq!(roots["first"], vec![root.clone()]);
    assert_eq!(roots["mixed"], vec![root, String::new()]);

    #[cfg(target_os = "macos")]
    {
        let checkout = home.join("checkout");
        let mount = home.join("synthetic-mount");
        fs::create_dir(&checkout).unwrap();
        fs::create_dir(&mount).unwrap();
        let admin = shared.join(".git/worktrees/topic");
        fs::create_dir_all(&admin).unwrap();
        fs::write(admin.join("commondir"), "../..").unwrap();
        let mut record = session(A, false);
        record["cwd"] = json!(checkout);
        record["originCwd"] = json!(shared);
        fs::write(dir.join(format!("local_{A}.json")), record.to_string()).unwrap();
        let marker = checkout.join(".git");
        let first_roots = || {
            claude::scan(&home, &key)
                .unwrap()
                .projects
                .into_iter()
                .find(|p| p.id == "first")
                .unwrap()
                .roots
        };
        volume::with_mount(&mount, || {
            fs::write(&marker, "gitdir: ../shared-checkout/.git/worktrees/topic").unwrap();
            assert_eq!(first_roots(), vec![shared.to_str().unwrap()]);
            fs::write(
                &marker,
                "gitdir: ../synthetic-mount/../shared-checkout/.git/worktrees/topic",
            )
            .unwrap();
            assert_eq!(first_roots(), vec![""]);
        });
    }
}

#[test]
fn claude_keeps_unfiled_empty_archived_and_other_profile_isolation() {
    let temp = tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    let profile_dir = home.join("claude-code-sessions").join(A).join(B);
    fs::create_dir_all(&profile_dir).unwrap();
    let swapped_dir = home.join("claude-code-sessions").join(B).join(A);
    fs::create_dir_all(&swapped_dir).unwrap();
    fs::write(swapped_dir.join("local_corrupt.json"), "{").unwrap();
    let select = |a, b| {
        fs::write(
            home.join("config.json"),
            json!({"lastKnownAccountUuid":a,"lastActiveOrgUuid":b}).to_string(),
        )
        .unwrap()
    };
    select(A, B);
    let prefs = json!({"preferences":{"epitaxyPrefs":{
        "dframe-group-scopes":{(format!("{A}/{B}")):{
            "groups":[{"id":"g","name":"Saved group","mode":"code"}],
            "assignments":{(format!("code:local_{A}")):"g"}, "order":{}
        }},
        "dframe-code-sections":{(format!("{A}/{B}")):{"sections":[
            {"id":"g","kind":"manual","name":"Saved group"},
            {"id":"m","kind":"manual","name":"Empty manual section","members":[]}
        ]}}
    }}});
    fs::write(home.join("claude_desktop_config.json"), prefs.to_string()).unwrap();
    for (id, archive) in [(A, false), (B, true)] {
        fs::write(
            profile_dir.join(format!("local_{id}.json")),
            session(id, archive).to_string(),
        )
        .unwrap();
    }
    let scope = claude::Profile::load(&home).unwrap().key;
    let snap = claude::scan(&home, &scope).unwrap();
    assert_eq!(snap.projects.len(), 2);
    assert_eq!(snap.threads.len(), 2);
    assert!(snap
        .threads
        .iter()
        .any(|r| r.project.as_deref() == Some("g") && r.section == "Saved group"));
    assert!(snap
        .threads
        .iter()
        .any(|r| r.project.is_none() && r.archived));
    assert!(claude::check_open(&home, &scope, &format!("local_{A}")).is_ok());
    let target = format!("local_{A}");
    let lookup = || claude::checked_cli_id(&home, &scope, &target);
    assert_eq!(lookup().unwrap(), None);
    for (cli, expected) in [(B, Some(B)), ("--continue", None), ("last", None)] {
        let mut record = session(A, false);
        record["cliSessionId"] = json!(cli);
        fs::write(
            profile_dir.join(format!("{target}.json")),
            record.to_string(),
        )
        .unwrap();
        assert_eq!(lookup().unwrap().as_deref(), expected);
    }
    assert_eq!(
        claude::check_open(&home, &scope, &format!("local_{B}")),
        Err(ARCHIVED.into())
    );
    fs::remove_file(profile_dir.join(format!("local_{A}.json"))).unwrap();
    assert_eq!(
        claude::check_open(&home, &scope, &format!("local_{A}")),
        Err(MISSING.into())
    );
    select(B, A);
    assert!(claude::scan(&home, &scope).is_err());
    assert_eq!(
        claude::check_open(&home, &scope, &format!("local_{A}")),
        Err(CHANGED.into())
    );
}

#[test]
fn claude_relationships_resolve_within_one_profile_and_tolerate_malformed_fields() {
    let temp = tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    let sessions = home.join("claude-code-sessions");
    let (dir, other) = (sessions.join(A).join(B), sessions.join(B).join(A));
    fs::create_dir_all(&dir).unwrap();
    fs::create_dir_all(&other).unwrap();
    fs::write(
        home.join("config.json"),
        json!({"lastKnownAccountUuid":A, "lastActiveOrgUuid":B}).to_string(),
    )
    .unwrap();
    let pair = format!("{A}/{B}");
    let prefs = json!({"preferences":{"epitaxyPrefs":{
        "dframe-group-scopes":{(&pair):{"groups":[],"assignments":{}}},
        "dframe-code-sections":{(&pair):{"sections":[]}}
    }}});
    fs::write(home.join("claude_desktop_config.json"), prefs.to_string()).unwrap();
    let ids: Vec<String> = (1..=6)
        .map(|i| format!("331bc591-1f15-4160-b165-{i:012}"))
        .collect();
    let local = |i: usize| format!("local_{}", ids[i]);
    let write = |dir: &Path, i: usize, extra: serde_json::Value| {
        let mut record = session(&ids[i], false);
        for (name, value) in extra.as_object().unwrap() {
            record[name.as_str()] = value.clone();
        }
        fs::write(dir.join(format!("{}.json", local(i))), record.to_string()).unwrap();
    };
    write(&dir, 0, json!({"cliSessionId": A}));
    write(
        &dir,
        1,
        json!({"spawnedFrom": {"sessionId": local(0), "title": "Excluded", "name": 4}}),
    );
    write(&dir, 2, json!({"forkedFromSessionId": A}));
    // A session that exists only in another profile, and a CLI session with two owners.
    write(&other, 5, json!({"cliSessionId": ids[5]}));
    write(
        &dir,
        3,
        json!({"cliSessionId": B, "spawnedFrom": {"sessionId": local(5)}}),
    );
    write(
        &dir,
        4,
        json!({"cliSessionId": B, "forkedFromSessionId": B}),
    );
    let key = claude::Profile::load(&home).unwrap().key;
    let scan = || claude::scan(&home, &key).unwrap();
    let mut links: Vec<_> = scan()
        .links
        .into_iter()
        .map(|l| (l.parent, l.child, l.kind))
        .collect();
    links.sort();
    let expected = [
        (local(0), local(1), "started"),
        (local(0), local(2), "forked"),
    ];
    assert_eq!(links, expected);
    for malformed in [
        json!({"spawnedFrom": "text", "forkedFromSessionId": 7, "cliSessionId": []}),
        json!({"spawnedFrom": {}, "forkedFromSessionId": {}, "cliSessionId": null}),
        json!({"spawnedFrom": {"sessionId": 5}, "forkedFromSessionId": ""}),
        json!({"spawnedFrom": [1], "forkedFromSessionId": local(4)}),
    ] {
        write(&dir, 4, malformed);
        let snap = scan();
        assert_eq!((snap.threads.len(), snap.links.len()), (5, 2));
    }
}

#[test]
fn claude_schedules_and_side_chats_stay_in_the_profile_and_tolerate_malformed_data() {
    let temp = tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    let sessions = home.join("claude-code-sessions");
    let (dir, other) = (sessions.join(A).join(B), sessions.join(B).join(A));
    fs::create_dir_all(&dir).unwrap();
    fs::create_dir_all(&other).unwrap();
    fs::write(
        home.join("config.json"),
        json!({"lastKnownAccountUuid":A, "lastActiveOrgUuid":B}).to_string(),
    )
    .unwrap();
    let pair = format!("{A}/{B}");
    let prefs = json!({"preferences":{"epitaxyPrefs":{
        "dframe-group-scopes":{(&pair):{"groups":[],"assignments":{}}},
        "dframe-code-sections":{(&pair):{"sections":[]}}
    }}});
    fs::write(home.join("claude_desktop_config.json"), prefs.to_string()).unwrap();
    let id = |i: usize| format!("331bc591-1f15-4160-b165-{i:012}");
    let local = |i: usize| format!("local_{}", id(i));
    let write = |dir: &Path, i: usize, extra: serde_json::Value| {
        let mut record = session(&id(i), false);
        for (name, value) in extra.as_object().unwrap() {
            record[name.as_str()] = value.clone();
        }
        fs::write(dir.join(format!("{}.json", local(i))), record.to_string()).unwrap();
    };
    let parent = json!({"sessionId": local(1)});
    let side = json!({"sessionId": local(1), "sideSession": true});
    let unclear = json!({"sessionId": local(1), "sideSession": "yes"});
    write(&dir, 1, json!({"cliSessionId": A}));
    write(
        &dir,
        2,
        json!({"scheduledTaskId": "nightly", "spawnedFrom": parent}),
    );
    write(&dir, 3, json!({"scheduledTaskId": "nightly"}));
    write(
        &dir,
        4,
        json!({"spawnedFrom": side, "forkedFromSessionId": A}),
    );
    write(
        &dir,
        5,
        json!({"scheduledTaskId": 7, "spawnedFrom": unclear}),
    );
    write(&dir, 6, json!({"scheduledTaskId": "elsewhere"}));
    // The profile that is not selected has its own conversations and schedules.
    write(&other, 7, json!({"scheduledTaskId": "nightly"}));
    let foreign = json!({"scheduledTasks": [
        {"id": "elsewhere", "displayName": "Other profile", "notifySessionId": local(1)}
    ]});
    fs::write(other.join("scheduled-tasks.json"), foreign.to_string()).unwrap();
    let file = dir.join("scheduled-tasks.json");
    assert!(WatchPath::direct(dir.clone()).matches(&file));

    let key = claude::Profile::load(&home).unwrap().key;
    let scan = || {
        let snap = claude::scan(&home, &key).unwrap();
        assert_eq!(snap.threads.len(), 6);
        snap
    };
    let valid = json!({"scheduledTasks": [
        "text",
        {"displayName": "No identifier", "notifySessionId": local(1)},
        {"id": "nightly", "displayName": "Nightly check", "notifySessionId": A, "prompt": "Excluded"},
        {"id": "elsewhere", "displayName": "Unresolved", "notifySessionId": local(7)}
    ]});
    fs::write(&file, valid.to_string()).unwrap();
    let mut snap = scan();
    assert_eq!(snap.schedules.len(), 1);
    let schedule = &mut snap.schedules[0];
    schedule.runs.sort();
    assert_eq!(schedule.name, "Nightly check");
    assert_eq!(schedule.parent, local(1));
    assert_eq!(schedule.runs, [local(2), local(3)]);
    let kinds = |snap: &Snapshot, i: usize| -> Vec<&'static str> {
        let links = snap.links.iter().filter(|l| l.child == local(i));
        links.map(|l| l.kind).collect()
    };
    // The schedule replaces a direct link between a run and the same parent.
    assert!(kinds(&snap, 2).is_empty());
    assert_eq!(kinds(&snap, 4), ["side", "forked"]);
    assert_eq!(kinds(&snap, 5), ["started"]);

    let unnamed = json!({"scheduledTasks": [
        {"id": "nightly", "displayName": 5, "notifySessionId": local(1)}
    ]});
    fs::write(&file, unnamed.to_string()).unwrap();
    assert_eq!(scan().schedules[0].name, "Scheduled task");
    for malformed in [
        "{",
        "[]",
        r#"{"scheduledTasks":{}}"#,
        r#"{"scheduledTasks":[{"id":"nightly","notifySessionId":5}]}"#,
        r#"{"scheduledTasks":[{"id":"nightly"}]}"#,
    ] {
        fs::write(&file, malformed).unwrap();
        let snap = scan();
        assert!(snap.schedules.is_empty());
        assert_eq!(kinds(&snap, 2), ["started"]);
    }
    fs::write(&file, valid.to_string()).unwrap();
    let oversized = fs::OpenOptions::new().write(true).open(&file).unwrap();
    oversized.set_len((8 << 20) + 1).unwrap();
    assert!(scan().schedules.is_empty());
    fs::remove_file(&file).unwrap();
    assert!(scan().schedules.is_empty());
}

#[test]
fn codex_uses_wal_verified_ownership_native_membership_and_existing_rollouts() {
    use rusqlite::{params, Connection};
    let temp = tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    let state = Connection::open(home.join("state_5.sqlite")).unwrap();
    state.execute_batch("PRAGMA journal_mode=WAL;
        CREATE TABLE threads(id TEXT PRIMARY KEY,name TEXT,cwd TEXT,source TEXT,archived INTEGER,preview TEXT,
        creator_account_id TEXT,creator_user_id TEXT,attached_thread_parent_id TEXT,git_branch TEXT,
        updated_at INTEGER,updated_at_ms INTEGER,created_at INTEGER,created_at_ms INTEGER,
        project_id TEXT,thread_section_id TEXT,rollout_path TEXT);
        CREATE TABLE projects(id TEXT PRIMARY KEY,name TEXT);
        CREATE TABLE project_roots(project_id TEXT,path TEXT,position INTEGER);
        CREATE TABLE thread_sections(id TEXT PRIMARY KEY,name TEXT);
        INSERT INTO projects VALUES('server-a','Example'),('server-b','Empty');
        INSERT INTO project_roots VALUES('server-a','/example',1);").unwrap();
    let global = Connection::open(home.join(".codex-global-state.sqlite")).unwrap();
    global
        .execute_batch("CREATE TABLE settings(scope TEXT,key TEXT,value TEXT)")
        .unwrap();
    let ids: Vec<String> = (1..=8)
        .map(|i| format!("8b4475f5-77c3-4462-b6dd-{i:012}"))
        .collect();
    let settings = [
        ("chatgpt-sidebar-state-v2", json!({(A):{}})),
        ("sidebar-custom-sections-v3", json!({(A):{"sections":[]}})),
        (
            "local-projects",
            json!({"a":{"id":"a","name":"Example","rootPaths":["/example"]},"b":{"id":"b","name":"Empty","rootPaths":[]}}),
        ),
        (
            "app-server-project-id-by-legacy-project-id-by-host",
            json!({(format!("local:{}",home.display())):{"a":"server-a","b":"server-b"},"remote:test":{"a":"remote-a"}}),
        ),
        (
            "thread-project-assignments",
            json!({(&ids[0]):{"projectKind":"local","projectId":"a"}}),
        ),
        (
            "thread-project-membership-host-ids",
            json!({(&ids[7]):"other-host"}),
        ),
        ("projectless-thread-ids", json!([])),
        ("pinned-project-ids", json!([])),
        ("pinned-thread-ids", json!([ids[0]])),
    ];
    for (key, value) in settings {
        global
            .execute(
                "INSERT INTO settings VALUES('fixture',?1,?2)",
                params![key, value.to_string()],
            )
            .unwrap();
    }
    let volume = home.join("fixture-volume");
    fs::create_dir(&volume).unwrap();
    let rollout = volume.join("rollout.jsonl");
    fs::write(rollout.with_extension("jsonl.zst"), []).unwrap();
    for (i, id) in ids.iter().enumerate() {
        let account = (i != 2).then_some(A);
        let parent = (i == 5).then_some(A);
        let preview = if [1, 4].contains(&i) {
            ""
        } else {
            "Excluded body"
        };
        state.execute("INSERT INTO threads (id,name,cwd,source,archived,preview,creator_account_id,creator_user_id,
            attached_thread_parent_id,updated_at,rollout_path) VALUES(?1,NULL,'/example',?2,?3,?4,?5,?6,?7,123,?8)",
            params![id,if i==6 {"exec"}else{"cli"},i==1,preview,account,B,parent,rollout.to_str().unwrap()]).unwrap();
    }
    let key = codex::scope(&home).unwrap();
    let snap = codex::scan(&home, &key).unwrap();
    assert_eq!(snap.projects.len(), 2);
    assert_eq!(snap.threads.len(), 3);
    assert!(snap
        .threads
        .iter()
        .all(|r| r.title == "Untitled conversation" && r.updated == 123000));
    assert!(snap
        .threads
        .iter()
        .any(|r| r.id == ids[0] && r.pinned && r.project.as_deref() == Some("a")));
    assert!(snap
        .threads
        .iter()
        .any(|r| r.id == ids[3] && r.project.is_none()));
    assert!(snap.threads.iter().any(|r| r.id == ids[1] && r.archived));
    assert!(snap.links.is_empty());
    state
        .execute_batch("CREATE TABLE thread_spawn_edges(parent_thread_id,child_thread_id,status)")
        .unwrap();
    for (parent, child) in [(0, 3), (0, 5), (2, 3)] {
        state
            .execute(
                "INSERT INTO thread_spawn_edges VALUES(?1,?2,'open')",
                params![ids[parent], ids[child]],
            )
            .unwrap();
    }
    state
        .execute("INSERT INTO thread_spawn_edges VALUES(NULL,7,'open')", [])
        .unwrap();
    let links = codex::scan(&home, &key).unwrap().links;
    assert_eq!(links.len(), 1);
    assert_eq!((&links[0].parent, &links[0].child), (&ids[0], &ids[3]));
    assert_eq!(links[0].kind, "started");
    state
        .execute_batch("ALTER TABLE thread_spawn_edges RENAME COLUMN child_thread_id TO other")
        .unwrap();
    let changed = codex::scan(&home, &key).unwrap();
    assert_eq!((changed.threads.len(), changed.links.len()), (3, 0));
    // Sidebar history is optional and can arrive after the state database.
    state
        .execute_batch(
            "ALTER TABLE threads ADD COLUMN thread_source TEXT;
        UPDATE threads SET thread_source='agent_created_thread', created_at_ms=200;",
        )
        .unwrap();
    state
        .execute(
            "UPDATE threads SET thread_source='user',created_at_ms=100 WHERE id=?1",
            [&ids[0]],
        )
        .unwrap();
    assert!(codex::scan(&home, &key).unwrap().links.is_empty());
    let history = Connection::open(home.join("thread_history_1.sqlite")).unwrap();
    history.execute_batch("PRAGMA journal_mode=WAL;
        CREATE TABLE thread_turns(thread_id,turn_id,root_turn_id,rollout_ordinal);
        CREATE TABLE thread_items(thread_id,turn_id,item_type,started_at_ms,completed_at_ms,item_json);").unwrap();
    for i in [0, 2, 3, 5, 6, 7] {
        history
            .execute(
                "INSERT INTO thread_turns VALUES(?1,?2,?3,1)",
                params![ids[i], ids[i], ids[0]],
            )
            .unwrap();
    }
    history
        .execute(
            "INSERT INTO thread_items VALUES(?1,?1,'mcpToolCall',199,201,?2)",
            params![
                ids[0],
                json!({"server":"codex_app","tool":"create_thread","status":"completed"})
                    .to_string()
            ],
        )
        .unwrap();
    let sidebar = codex::scan(&home, &key).unwrap();
    assert_eq!(sidebar.links.len(), 1);
    assert_eq!(sidebar.links[0].kind, "sidebar");
    assert_eq!(
        (&sidebar.links[0].parent, &sidebar.links[0].child),
        (&ids[0], &ids[3])
    );
    history.execute_batch("DROP TABLE thread_items").unwrap();
    assert!(codex::scan(&home, &key).unwrap().links.is_empty());
    assert!(codex::check_open(&home, &key, &ids[0]).is_ok());
    assert_eq!(
        codex::check_open(&home, &key, &ids[1]),
        Err(ARCHIVED.into())
    );
    for i in [2, 4, 5, 6, 7] {
        assert_eq!(codex::check_open(&home, &key, &ids[i]), Err(MISSING.into()));
    }
    fs::remove_file(rollout.with_extension("jsonl.zst")).unwrap();
    assert_eq!(codex::check_open(&home, &key, &ids[0]), Err(MISSING.into()));
    let still_indexed = || {
        codex::scan(&home, &key)
            .unwrap()
            .threads
            .into_iter()
            .any(|r| {
                r.id == ids[0]
                    && r.project.as_deref() == Some("a")
                    && r.title == "Untitled conversation"
            })
    };
    assert!(
        still_indexed(),
        "missing rollout must preserve scoped index metadata"
    );

    #[cfg(target_os = "macos")]
    volume::with_mount(&volume, || {
        let snapshot = codex::scan(&home, &key).unwrap();
        assert!(snapshot.threads.iter().any(|row| row.id == ids[0]));
        assert!(snapshot
            .note
            .contains("File checks found 0 unavailable and skipped 3."));
        let present = home.join("present.jsonl");
        fs::write(&present, []).unwrap();
        for (id, path) in [(&ids[1], present), (&ids[3], home.join("missing.jsonl"))] {
            state
                .execute(
                    "UPDATE threads SET rollout_path=?1 WHERE id=?2",
                    params![path.to_str().unwrap(), id],
                )
                .unwrap();
        }
        let mixed = codex::scan(&home, &key).unwrap();
        assert_eq!(mixed.threads.len(), 3);
        assert!(mixed
            .note
            .contains("File checks found 1 unavailable and skipped 1."));
        assert_eq!(codex::check_open(&home, &key, &ids[0]), Err(MISSING.into()));
        fs::write(rollout.with_extension("jsonl.zst"), []).unwrap();
        assert!(codex::check_open(&home, &key, &ids[0]).is_ok());
        fs::remove_file(rollout.with_extension("jsonl.zst")).unwrap();
    });

    fs::write(&rollout, []).unwrap();
    assert!(codex::check_open(&home, &key, &ids[0]).is_ok());
    fs::rename(&volume, home.join("detached-volume")).unwrap();
    assert_eq!(codex::check_open(&home, &key, &ids[0]), Err(MISSING.into()));
    assert!(
        still_indexed(),
        "offline volume must preserve scoped index metadata"
    );

    state
        .execute("DELETE FROM threads WHERE id=?1", [&ids[0]])
        .unwrap();
    assert!(
        !still_indexed(),
        "deleted source metadata must leave the index"
    );
    assert_eq!(codex::check_open(&home, &key, &ids[0]), Err(MISSING.into()));
    global
        .execute(
            "UPDATE settings SET value=?1 WHERE key='chatgpt-sidebar-state-v2'",
            [json!({(A):{},(B):{}}).to_string()],
        )
        .unwrap();
    assert!(codex::scope(&home).is_err());
    assert!(codex::scan(&home, &key).is_err());
}
