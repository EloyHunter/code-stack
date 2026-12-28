use super::*;
use crate::chat::project::send;
use crate::providers::{Link, Schedule, Thread};
use crate::store::tests::{fixture, query as default_query};
use serde_json::Value;

struct Case {
    index: Connection,
    prefs: Connection,
    profiles: Scopes,
    target: Target,
    input: Input,
    now: i64,
    _dir: tempfile::TempDir,
}

fn local(db: &Connection, time: &str) -> i64 {
    db.query_row(
        "SELECT CAST(strftime('%s',?1,'utc') AS INTEGER)*1000",
        [time],
        |r| r.get(0),
    )
    .unwrap()
}

impl Case {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let index = database(&dir.path().join("index")).unwrap();
        let prefs = settings(&dir.path().join("prefs")).unwrap();
        let profiles = [Some("one".into()), None];
        let scope = scope_key(&profiles);
        let member = key(&["codex", "one", "project", "p"]);
        let mut q = default_query();
        q.mode = "map".into();
        q.range = "today".into();
        q.limit = 1;
        q.scope = Some(scope.clone());
        Self {
            now: local(&index, "2026-12-26 12:00:00"),
            index,
            prefs,
            profiles,
            target: Target {
                scope,
                key: member.clone(),
                membership: key(&[&member]),
            },
            input: Input {
                agent: "codex".into(),
                query: q,
                scope: String::new(),
                evidence: BTreeMap::new(),
                history: vec![],
            },
            _dir: dir,
        }
    }
    fn snapshot(&self, n: usize) -> Snapshot {
        let mut snap = fixture("codex", "/missing-private-path", "Orbit");
        let template = snap.threads[0].clone();
        snap.threads = (0..n)
            .map(|i| Thread {
                id: format!("native-private-{i}"),
                title: format!("Task {i}"),
                updated: self.now - i as i64,
                ..template.clone()
            })
            .collect();
        snap
    }
    fn index(&mut self, snap: &Snapshot) {
        replace(&mut self.index, "codex", "one", snap, true).unwrap();
    }
    fn read(&self) -> Result<Preview, String> {
        let tx = self.index.unchecked_transaction().unwrap();
        let settings = self.prefs.unchecked_transaction().unwrap();
        build(
            &tx,
            &settings,
            &self.profiles,
            &self.target,
            &self.input,
            self.now,
        )
    }
    fn save(&self, text: &str) {
        let tx = self.prefs.unchecked_transaction().unwrap();
        let note = project_notes::resolve(&self.index, &tx, &self.profiles, &self.target, None)
            .unwrap()
            .note
            .unwrap();
        let edit = project_notes::Edit::Save {
            id: note.id,
            revision: note.revision,
            text: text.into(),
        };
        project_notes::resolve(&self.index, &tx, &self.profiles, &self.target, Some(edit)).unwrap();
        tx.commit().unwrap();
    }
    fn sent(&self) -> Value {
        let preview = self.read().unwrap();
        let mut input = String::new();
        send(
            &preview.token,
            "Review?",
            || self.read(),
            |prompt, verify| {
                assert!(matches!(verify()?, crate::agent_cli::Target::New));
                input = prompt.into();
                Ok("Synthetic answer".into())
            },
        )
        .unwrap();
        assert_eq!(input, format!("{}Review?", preview.context));
        serde_json::from_str(input.lines().nth(1).unwrap()).unwrap()
    }
}

#[test]
fn a_review_authorizes_one_unchanged_question_and_cannot_be_replayed() {
    let mut c = Case::new();
    c.index(&c.snapshot(1));
    let token = c.read().unwrap().token;
    let approvals = crate::chat::project::Reviews::default();
    let calls = std::cell::Cell::new(0);
    let attempt = |request: &str, reviewed: &str, text: &str| {
        approvals.consume(request, reviewed, text)?;
        send(
            reviewed,
            text,
            || c.read(),
            |_, verify| {
                verify()?;
                calls.set(calls.get() + 1);
                Ok("Reply".into())
            },
        )
    };
    let question = "Check status?";
    let a = approvals.issue(&token, question).unwrap();
    assert!(attempt(&a, &token, "Different question").is_err());
    assert!(attempt(&a, &token, question).is_err());
    let b = approvals.issue(&token, question).unwrap();
    assert!(attempt(&b, &"0".repeat(64), question).is_err());
    let c1 = approvals.issue(&token, question).unwrap();
    let c2 = approvals.issue(&token, question).unwrap();
    assert_ne!(c1, c2);
    assert!(attempt(&c1, &token, question).is_err());
    assert_eq!(calls.get(), 0);
    attempt(&c2, &token, question).unwrap();
    assert!(attempt(&c2, &token, question).is_err());
    let cancelled = approvals.issue(&token, question).unwrap();
    approvals.revoke(&cancelled);
    assert!(attempt(&cancelled, &token, question).is_err());
    assert_eq!(calls.get(), 1);
}

#[test]
fn provider_suggestions_require_one_complete_bounded_object_and_cannot_write() {
    let mut c = Case::new();
    c.index(&c.snapshot(1));
    c.save("Original");
    let before = c.read().unwrap();
    let ask = |raw: &str| {
        send(
            &before.token,
            "Any suggestions?",
            || c.read(),
            |prompt, verify| {
                verify()?;
                assert!(prompt.contains("NOTE_UPDATE"));
                Ok(raw.into())
            },
        )
        .map(|reply| serde_json::to_value(reply).unwrap())
    };
    let ordinary = ask("Keep the original.").unwrap();
    assert_eq!(ordinary["answer"], "Keep the original.");
    assert!(ordinary["proposal"].is_null());
    assert_eq!(ordinary["localOnly"], false);
    for proposal in ["<tag>\nA second line\n", ""] {
        let update = json!({"answer":"Check again.", "proposal":proposal});
        let result = ask(&format!("NOTE_UPDATE {update}")).unwrap();
        assert_eq!(result["proposal"], proposal);
        assert_eq!(result["answer"], "Check again.");
        assert_eq!(result["localOnly"], true);
    }
    let quoted = ask(r#"NOTE_UPDATE {"answer":"Use new text","proposal":"new text"}"#).unwrap();
    assert_eq!(quoted["localOnly"], true);
    let multiline = ask(r#"NOTE_UPDATE {"answer":"One two","proposal":"One\ntwo"}"#).unwrap();
    assert_eq!(multiline["localOnly"], true);
    assert_eq!(multiline["proposal"], "One\ntwo");
    for raw in [
        r#"{"answer":"Check","proposal":"missing marker"}"#,
        "NOTE UPDATE {proposal:unreviewed}",
        "Note\n- update\n {unreviewed}",
        "{proposal: unreviewed}",
        r#"Example NOTE_UPDATE {"answer":"Q","proposal":"quoted"}"#,
        r#"NOTE_UPDATE {"answer":"A","proposal":"one","proposal":"two"}"#,
        r#"NOTE_UPDATE {"answer":"A","proposal":"one","target":"other"}"#,
        r#"NOTE_UPDATE {"answer":"A","proposal":"one"} extra"#,
        r#"NOTE_UPDATE {"answer":"A","proposal":"one"} {"answer":"B","proposal":"two"}"#,
        r#"NOTE_UPDATE {"answer":"A","proposal":"\u0000"}"#,
        r#"NOTE_UPDATE {"answer":"A","proposal":"new\u202etext"}"#,
        r#"NOTE_UPDATE {"answer":"A","proposal":"  "}"#,
        r#"NOTE_UPDATE {"answer":"","proposal":"one"}"#,
        r#"NOTE_UPDATE {"answer":"A","proposal":null}"#,
        r#"NOTE_UPDATE ["answer","proposal"]"#,
        r#"NOTE_UPDATE {"answer":"A""#,
    ] {
        let result = ask(raw).unwrap();
        assert!(result["proposal"].is_null());
        assert_eq!(result["localOnly"], true);
    }
    let large = json!({"answer":"Useful answer", "proposal":"é".repeat(8001)});
    let reply = ask(&format!("NOTE_UPDATE {large}")).unwrap();
    assert!(reply["proposal"].is_null());
    assert_eq!(reply["answer"], "Useful answer");
    assert_eq!(reply["localOnly"], true);
    for invalid in ["".to_owned(), "\0".to_owned(), "a".repeat(65537)] {
        assert!(ask(&invalid).is_err());
    }
    assert_eq!(c.read().unwrap().token, before.token);
}

#[test]
fn post_reply_check_retries_only_one_local_read_and_requires_the_same_scope() {
    use std::cell::Cell;
    let mut c = Case::new();
    c.index(&c.snapshot(1));
    let token = c.read().unwrap().token;
    for (checks, success, expected_reads) in [
        (["busy", "same"], true, 4),
        (["busy", "busy"], false, 4),
        (["busy", "changed"], false, 4),
        (["changed", "same"], false, 3),
        (["stopped", "same"], false, 3),
    ] {
        let reads = Cell::new(0usize);
        let calls = Cell::new(0);
        let result = send(
            &token,
            "Check status?",
            || {
                let n = reads.get();
                reads.set(n + 1);
                if n < 2 {
                    return c.read();
                }
                match checks[n - 2] {
                    "busy" => Err(crate::db_error_string()),
                    "stopped" => Err("Stopped".into()),
                    "changed" => {
                        let mut preview = c.read()?;
                        preview.scope = "different".into();
                        Ok(preview)
                    }
                    _ => c.read(),
                }
            },
            |_, verify| {
                verify()?;
                calls.set(calls.get() + 1);
                Ok("Synthetic reply".into())
            },
        );
        assert_eq!(calls.get(), 1, "{checks:?}");
        assert_eq!(reads.get(), expected_reads, "{checks:?}");
        assert_eq!(result.is_ok(), success, "{checks:?}");
    }
}

#[test]
fn folded_run_pairs_take_the_first_link_kind_before_side_adoption() {
    let mut c = Case::new();
    let mut snap = c.snapshot(4);
    snap.threads[3].project = Some("empty".into());
    let mut runs = vec![snap.threads[1].id.clone(), snap.threads[2].id.clone()];
    runs.sort_by_key(|id| key(&["codex", "one", "thread", id]));
    snap.schedules.push(Schedule {
        id: "nightly".into(),
        name: "Checks".into(),
        parent: snap.threads[0].id.clone(),
        runs: runs.clone(),
    });
    let link = |parent: &str, kind| Link {
        parent: parent.into(),
        child: "native-private-3".into(),
        kind,
    };
    snap.links = vec![link(&runs[0], "forked"), link(&runs[1], "side")];
    c.index(&snap);
    assert_eq!(c.read().unwrap().total, 3);
    assert!(!c.sent().to_string().contains("Task 3"));
    snap.links = vec![link(&runs[0], "side"), link(&runs[1], "forked")];
    c.index(&snap);
    assert_eq!(c.read().unwrap().total, 4);
}

#[test]
fn titles_and_project_labels_withhold_embedded_ids_even_outside_the_match_set() {
    let mut c = Case::new();
    let mut snap = c.snapshot(5);
    let uuid = "12345678-9abc-4def-9234-56789abcdef0";
    snap.threads[0].title = format!("Look up local_{uuid}");
    snap.threads[1].title = format!("Review thread-{uuid} here");
    snap.threads[2].title = "prefix-native-private-3-suffix".into();
    snap.threads[3].project = Some("empty".into());
    c.index(&snap);
    let preview = c.read().unwrap();
    assert_eq!(preview.withheld, 3);
    let exact = c.sent();
    assert_eq!(exact["project"], "Orbit");
    assert!(!exact.to_string().contains(uuid));
    assert!(!exact.to_string().contains("native-private"));
    for name in [format!("thread-{uuid}"), "/private/path".into()] {
        snap.projects[0].name = name;
        c.index(&snap);
        assert_eq!(c.sent()["project"], "[Project name withheld]");
    }
}

#[test]
fn project_preview_uses_calendar_or_rolling_time_and_the_actual_filters() {
    let mut c = Case::new();
    let mut snap = c.snapshot(4);
    snap.threads[0].updated = local(&c.index, "2026-12-26 00:00:00");
    snap.threads[1].updated = snap.threads[0].updated - 1;
    snap.threads[2].archived = true;
    snap.threads[3].project = Some("empty".into());
    c.index(&snap);
    let first = c.read().unwrap();
    assert_eq!(first.total, 1);
    assert!(first.bounds.contains("2026-12-26 local midnight"));
    assert_eq!(c.sent()["threads"][0][1], "Task 0");
    c.now += 5000;
    assert_eq!(first.token, c.read().unwrap().token);
    c.input.query.range = "yesterday".into();
    assert_eq!(c.sent()["threads"][0][1], "Task 1");
    c.input.query.mode = "search".into();
    c.input.query.days = 1;
    let rolling = c.read().unwrap();
    assert_eq!(rolling.total, 2);
    assert_eq!(rolling.bounds, "Rolling 24 hours to now");
    c.input.query.text = "Task 1".into();
    assert_eq!(c.sent()["threads"].as_array().unwrap().len(), 1);
    c.input.query.provider = "claude".into();
    assert_eq!(c.sent()["threads"], json!([]));
    c.input.query.provider = "all".into();
    c.input.query.text.clear();
    c.input.query.mode = "archive".into();
    assert_eq!(c.sent()["threads"][0][1], "Task 2");
    c.input.query.section = "Unrelated".into();
    assert_eq!(c.sent()["threads"], json!([]));
    c.input.query.section.clear();
    let hidden = json!({"org":{"hidden":[c.target.key]}});
    write_prefs(&c.prefs, &c.target.scope, &hidden.to_string()).unwrap();
    assert!(c.read().is_err());
    c.input.query.org.hidden.insert(c.target.key.clone());
    assert_eq!(c.sent()["threads"], json!([]));
    c.input.query.mode = "hidden".into();
    assert_eq!(c.read().unwrap().total, 2);
    c.now += 86_400_000;
    assert_eq!(c.read().unwrap().total, 0);
}

#[test]
fn complete_set_includes_every_grouped_run_once_beyond_both_display_caps() {
    let mut c = Case::new();
    let mut snap = c.snapshot(411);
    let runs = &mut snap.threads[306..];
    for run in runs.iter_mut() {
        run.project = None;
    }
    snap.schedules.push(Schedule {
        id: "private-schedule".into(),
        name: "private-group-title".into(),
        parent: "native-private-0".into(),
        runs: runs.iter().map(|r| r.id.clone()).collect(),
    });
    c.index(&snap);
    c.input.query.limit = 300;
    let visible = query::page_at(&c.index, &c.profiles, &c.input.query, c.now).unwrap();
    assert_eq!(visible.results.len(), 400);
    assert_eq!(c.read().unwrap().total, 411);
    let exact = c.sent();
    let threads = exact["threads"].as_array().unwrap();
    assert_eq!(threads.len(), 411);
    let names: HashSet<_> = threads.iter().map(|r| r[1].as_str().unwrap()).collect();
    assert_eq!(names.len(), 411);
    assert!(names.contains("Task 305") && names.contains("Task 410"));
    let schedule = &exact["schedules_parent_and_runs"][0];
    assert_eq!(schedule[0], 1);
    assert_eq!(schedule[1].as_array().unwrap().len(), 105);
    c.input.query.mode = "search".into();
    assert_eq!(c.sent()["threads"].as_array().unwrap().len(), 306);
}

#[test]
fn only_in_scope_relationships_survive_and_side_nodes_follow_faded_roots() {
    let mut c = Case::new();
    let mut snap = c.snapshot(5);
    snap.threads[0].updated -= 3 * 86_400_000;
    snap.threads[1].project = None;
    snap.threads[2].project = Some("empty".into());
    snap.threads[4].project = None;
    let link = |a, b, kind| Link {
        parent: format!("native-private-{a}"),
        child: format!("native-private-{b}"),
        kind,
    };
    snap.links = vec![
        link(0, 1, "side"),
        link(3, 2, "sidebar"),
        link(1, 4, "side"),
        link(3, 1, "forked"),
    ];
    c.index(&snap);
    let exact = c.sent();
    let threads = exact["threads"].as_array().unwrap();
    assert_eq!(
        threads
            .iter()
            .map(|r| r[1].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["Task 1", "Task 3", "Task 4"]
    );
    assert_eq!(
        exact["links_from_kind_to"],
        json!([[1, "side", 3], [2, "forked", 1]])
    );
    c.input.query.mode = "search".into();
    assert_eq!(c.read().unwrap().total, 2);
}

#[test]
fn preview_and_request_exclude_private_metadata_and_bind_evidence_to_a_match() {
    let mut c = Case::new();
    let mut snap = c.snapshot(3);
    snap.threads[0].title = "Review /private/directory/file".into();
    snap.threads[1].title = "Discuss native-private-2".into();
    c.index(&snap);
    c.save("Keep this note");
    write_flag(
        &c.prefs,
        &c.target.scope,
        "fake-thread",
        Some("secret flag"),
    )
    .unwrap();
    let first = c.read().unwrap();
    assert_eq!(first.withheld, 2);
    c.input.scope = first.scope;
    c.input
        .evidence
        .insert(first.threads[2].handle.clone(), "The pilot passed.".into());
    c.input.history.push(Exchange {
        question: "Earlier?".into(),
        answer: "Previous answer".into(),
    });
    let exact = c.sent();
    assert_eq!(exact["project_note"], "Keep this note");
    assert_eq!(
        exact["partial_user_supplied_reports_by_thread"],
        json!([[3, "The pilot passed."]])
    );
    assert_eq!(exact["threads_without_excerpts"], 2);
    let preview = c.read().unwrap();
    assert!(preview.context.contains("Previous answer"));
    for excluded in [
        "private",
        "release/v2",
        "secret flag",
        &c.target.key,
        &first.threads[2].handle,
    ] {
        assert!(!preview.context.contains(excluded));
    }
    c.input
        .evidence
        .insert("unmatched".into(), "unknown".into());
    assert!(c.read().is_err());
    c.input.agent = "opus".into();
    let switched = c.read().unwrap();
    assert!(switched.reset);
    assert!(
        !switched.context.contains("Previous answer")
            && !switched.context.contains("The pilot passed")
    );
    assert!(send(
        &preview.token,
        "Q",
        || c.read(),
        |_, _| panic!("stale provider")
    )
    .is_err());
}

#[test]
fn changes_before_dispatch_and_oversized_content_never_reach_a_provider() {
    let mut c = Case::new();
    c.index(&c.snapshot(1));
    let initial = c.read().unwrap();
    let changed = send(
        &initial.token,
        "Q",
        || c.read(),
        |_, verify| {
            c.save("Changed during sign-in");
            verify()?;
            panic!("unreviewed change")
        },
    );
    assert!(changed.is_err());
    assert_eq!(c.read().unwrap().scope, initial.scope);
    assert!(send(
        &initial.token,
        "Q",
        || c.read(),
        |_, _| panic!("stale note")
    )
    .is_err());
    let before = c.read().unwrap();
    c.input.query.provider = "codex".into();
    assert!(send(
        &before.token,
        "Q",
        || c.read(),
        |_, _| panic!("stale filter")
    )
    .is_err());
    let changed = c.read().unwrap();
    c.now += 86_400_000;
    assert_ne!(changed.scope, c.read().unwrap().scope);
    c.save(&"x".repeat(24_001));
    let over = c.read().unwrap();
    assert!(over.blocked && over.context.is_empty());
    assert!(send(
        &over.token,
        "Q",
        || c.read(),
        |_, _| panic!("silent truncation")
    )
    .is_err());
    c.save("Short");
    c.input.scope = c.read().unwrap().scope;
    c.input.history.push(Exchange {
        question: "Q".into(),
        answer: "x".repeat(32_001),
    });
    assert!(c.read().unwrap().blocked);
    c.input.history.clear();
    let valid = c.read().unwrap();
    assert!(send(
        &valid.token,
        &"é".repeat(8001),
        || c.read(),
        |_, _| panic!("long question")
    )
    .is_err());
    c.target.membership = "stale".into();
    assert!(c.read().is_err());
}
