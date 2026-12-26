use super::*;
use std::cell::Cell;

fn turn(number: usize, id: Option<&str>, agent: &str) -> Turn {
    Turn {
        scope: "fixture workspace".into(),
        id: id.map(str::to_owned),
        agent: agent.into(),
        request: format!("{number:032x}"),
        text: "What changed this week?".into(),
        context: String::new(),
    }
}

fn exchange(
    path: &Path,
    turn: &Turn,
    reply: impl FnOnce(&str, &str) -> Result<String, String>,
) -> Result<Thread, String> {
    turn.validate()?;
    let lease = Runs::default().start(&turn.scope, &turn.request)?;
    send(path, turn, &lease, |_| Ok(()), reply)
}

#[test]
fn history_reopens_switches_provider_and_forgets_attached_summary() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chats-v1.sqlite");
    let mut first = turn(1, None, "codex");
    first.context = "Fixture project inventory as of 2026-05-03".into();
    let opened = exchange(&path, &first, |agent, prompt| {
        assert_eq!(agent, "codex");
        assert!(prompt.contains(&first.context));
        Ok(format!("Earlier answer\n{}", first.context))
    })
    .unwrap();
    assert_eq!(opened.messages.len(), 2);
    assert!(opened.messages[0].context);
    assert_eq!(opened.summary.title, first.text);
    let mut next = turn(2, Some(&opened.summary.id), "opus");
    next.text = "Explain the earlier answer".into();
    let continued = exchange(&path, &next, |agent, prompt| {
        assert_eq!(agent, "opus");
        let (_, json) = prompt.split_once('\n').unwrap();
        let payload: serde_json::Value = serde_json::from_str(json).unwrap();
        assert_eq!(payload["recent_messages"][0]["text"], first.text);
        assert_eq!(payload["recent_messages"][1]["agent"], "codex");
        assert_eq!(payload["recent_messages"][1]["text"], "Earlier answer\n");
        assert!(!prompt.contains(&first.context));
        Ok("Follow-up answer".into())
    })
    .unwrap();
    assert_eq!(continued.summary.id, opened.summary.id);
    assert_eq!(continued.summary.agent, "opus");
    assert_eq!(continued.messages.len(), 4);
    let db = storage::open(&path).unwrap();
    let stored = storage::get(&db, &first.scope, &opened.summary.id).unwrap();
    assert_eq!(stored.messages[2].agent, "opus");
    assert!(!stored.messages[2].context);
    assert!(!serde_json::to_string(&stored)
        .unwrap()
        .contains(&first.context));
    assert_eq!(storage::list(&db, &first.scope).unwrap().len(), 1);

    let fresh = turn(3, None, "opus");
    let other = exchange(&path, &fresh, |_, prompt| {
        assert!(!prompt.contains("Earlier answer"));
        Ok("Another topic".into())
    })
    .unwrap();
    assert_ne!(other.summary.id, opened.summary.id);
    assert_eq!(other.messages.len(), 2);
    assert_eq!(storage::list(&db, &first.scope).unwrap().len(), 2);
}

#[test]
fn chat_requires_a_verified_desktop_identity_even_when_the_preferences_scope_matches() {
    for identities in [[None, None], [None, Some(String::new())]] {
        let scope = store::scope_key(&identities);
        assert!(!available(&identities));
        assert!(verify_scope(&scope, &identities)
            .unwrap_err()
            .contains("signed-in"));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chats.sqlite");
        let mut turn = turn(1, None, "codex");
        turn.scope = scope;
        let lease = Runs::default().start(&turn.scope, &turn.request).unwrap();
        assert!(send(
            &path,
            &turn,
            &lease,
            |requested| verify_scope(requested, &identities),
            |_, _| panic!("unverified scope must never send"),
        )
        .is_err());
        assert!(!path.exists());
    }
    for identities in [
        [Some("fixture".into()), None],
        [None, Some("fixture".into())],
    ] {
        assert!(available(&identities));
        assert!(verify_scope(&store::scope_key(&identities), &identities).is_ok());
        assert!(verify_scope(&store::scope_key(&[None, None]), &identities).is_err());
    }
}

#[test]
fn archive_restore_and_scope_isolation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chats.sqlite");
    let first = turn(1, None, "codex");
    exchange(&path, &first, |_, _| Ok("Acknowledged".into())).unwrap();
    let db = storage::open(&path).unwrap();
    let id = &first.request;
    assert!(storage::list(&db, "other").unwrap().is_empty());
    assert!(storage::get(&db, "other", id).is_err());
    assert!(storage::archive(&db, "other", id, true).is_err());
    let mut next = turn(2, Some(id), "opus");
    next.scope = "other".into();
    assert!(exchange(&path, &next, |_, _| panic!("foreign thread")).is_err());
    next.scope = first.scope.clone();
    storage::archive(&db, &first.scope, id, true).unwrap();
    assert!(storage::list(&db, &first.scope).unwrap()[0].archived);
    assert!(exchange(&path, &next, |_, _| panic!("archived thread")).is_err());
    storage::archive(&db, &first.scope, id, false).unwrap();
    assert_eq!(
        exchange(&path, &next, |_, _| Ok("Restored".into()))
            .unwrap()
            .messages
            .len(),
        4
    );
    assert!(exchange(&path, &next, |_, _| panic!("duplicate send")).is_err());
}

#[test]
fn failures_stop_and_profile_change_leave_no_partial_turns() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chats.sqlite");
    let first = turn(1, None, "codex");
    assert!(exchange(&path, &first, |_, _| Err("fixture failure".into())).is_err());
    let runs = Runs::default();
    {
        let lease = runs.start(&first.scope, &first.request).unwrap();
        assert!(runs
            .start(&first.scope, &turn(2, None, "codex").request)
            .is_err());
        assert!(send(
            &path,
            &first,
            &lease,
            |_| Ok(()),
            |_, _| {
                runs.cancel(&first.request);
                Ok("Late answer".into())
            }
        )
        .is_err());
    }
    let db = storage::open(&path).unwrap();
    assert!(storage::list(&db, &first.scope).unwrap().is_empty());
    let lease = runs
        .start(&first.scope, &turn(2, None, "opus").request)
        .unwrap();
    let changed = Cell::new(false);
    assert!(send(
        &path,
        &first,
        &lease,
        |_| if changed.get() {
            Err("Profile changed".into())
        } else {
            Ok(())
        },
        |_, _| {
            changed.set(true);
            Ok("Late answer".into())
        },
    )
    .is_err());
    assert!(storage::list(&db, &first.scope).unwrap().is_empty());
    drop(lease);
    exchange(&path, &first, |_, _| Ok("Saved".into())).unwrap();
    db.execute_batch(
        "CREATE TRIGGER reject_reply BEFORE INSERT ON messages WHEN new.role='assistant'
         BEGIN SELECT raise(ABORT,'fixture'); END;",
    )
    .unwrap();
    let next = turn(3, Some(&first.request), "opus");
    assert!(exchange(&path, &next, |_, _| Ok("Database failure".into())).is_err());
    let stored = storage::get(&db, &first.scope, &first.request).unwrap();
    assert_eq!(stored.summary.agent, "codex");
    assert_eq!(stored.messages.len(), 2);
}

#[test]
fn delayed_stop_and_shutdown_only_affect_the_intended_run() {
    let runs = Runs::default();
    runs.cancel("a");
    assert!(runs.start("profile", "a").is_err());
    let lease = runs.start("profile", "b").unwrap();
    runs.cancel("a");
    runs.observe_scope("profile");
    assert!(!lease.run.cancelled());
    runs.observe_scope("other profile");
    assert!(lease.run.cancelled());
    drop(lease);
    let later = runs.start("other profile", "c").unwrap();
    runs.shutdown();
    assert!(later.run.cancelled());
    drop(later);
    assert!(runs.start("other profile", "d").is_err());
}

#[test]
fn history_has_byte_and_message_limits_and_input_limits_use_utf8_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chats.sqlite");
    let mut next = turn(1, None, "opus");
    let id = next.request.clone();
    for number in 1..=8 {
        next.request = format!("{number:032x}");
        next.text = format!("question {number}");
        exchange(&path, &next, |_, _| Ok(format!("answer {number}"))).unwrap();
        next.id = Some(id.clone());
    }
    let db = storage::open(&path).unwrap();
    next.request = format!("{:032x}", 9);
    let (_, recent) = storage::prepare(&db, &next).unwrap();
    assert_eq!(recent.len(), 12);
    assert_eq!(recent[0].text, "question 3");
    exchange(&path, &next, |_, _| Ok("界".repeat(12_000))).unwrap();
    next.request = format!("{:032x}", 10);
    let (_, recent) = storage::prepare(&db, &next).unwrap();
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].text.len(), 31_998);
    next.context = "é".repeat(12_001);
    assert!(next.validate().is_err());
    next.context.clear();
    next.text = "é".repeat(8_000);
    assert!(next.validate().is_ok());
    next.text.push('a');
    assert!(next.validate().is_err());
    next.text = "hello".into();
    next.agent = "external".into();
    assert!(next.validate().is_err());
    next.agent = "opus".into();
    next.request = "A".repeat(32);
    assert!(next.validate().is_err());
}
