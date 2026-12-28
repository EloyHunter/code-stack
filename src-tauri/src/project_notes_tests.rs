use super::*;
use crate::store::tests::{fixture, query};
use serde_json::json;

fn identities() -> Scopes {
    [Some("one".into()), Some("two".into())]
}

fn target(index: &Connection, prefs: &Connection, member: &str) -> Target {
    let scope = scope_key(&identities());
    let items = inventory(index, &identities()).unwrap();
    let org = organization(prefs, &scope).unwrap();
    Target {
        scope,
        key: member.into(),
        membership: targets(&items, &org, false)[member].clone(),
    }
}

fn change(
    index: &Connection,
    prefs: &Connection,
    target: &Target,
    edit: Option<Edit>,
) -> Result<StateOfNote, String> {
    let tx = prefs.unchecked_transaction().unwrap();
    let result = resolve(index, &tx, &identities(), target, edit)?;
    tx.commit().unwrap();
    Ok(result)
}

fn save(note: &Note, text: &str) -> Option<Edit> {
    Some(Edit::Save {
        id: note.id.clone(),
        revision: note.revision,
        text: text.into(),
    })
}

fn choose(state: &StateOfNote, id: &str) -> Option<Edit> {
    Some(Edit::Choose {
        version: state.version.clone(),
        id: id.into(),
    })
}

#[test]
fn duplicate_names_offline_aliases_profile_restart_and_rebuilt_index() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prefs");
    let mut index = database(&dir.path().join("index")).unwrap();
    let mut snap = fixture("codex", "/missing", "Orbit");
    snap.projects[1].name = "Orbit".into();
    snap.threads[1].project = None;
    replace(&mut index, "codex", "one", &snap, false).unwrap();
    let prefs = settings(&path).unwrap();
    let a = target(&index, &prefs, &key(&["codex", "one", "project", "p"]));
    let b = target(&index, &prefs, &key(&["codex", "one", "project", "empty"]));
    let unfiled = key(&["codex", "one", "unfiled"]);
    let dashboard = page(&index, &identities(), &query()).unwrap();
    assert!(!dashboard.notes.contains_key(&unfiled));
    let unresolved = Target {
        scope: a.scope.clone(),
        membership: a.membership.clone(),
        key: unfiled,
    };
    assert!(change(&index, &prefs, &unresolved, None).is_err());
    assert_ne!(a.membership, b.membership);
    stale(&index, "codex", "one", "offline").unwrap();
    let write = save(&Note::default(), "Line 1\n<local>");
    let first = change(&index, &prefs, &a, write).unwrap().note.unwrap();
    assert!(first.updated > 0 && first.revision == 1);
    let alias = json!({"org":{"aliases":{(a.key.clone()):"New name"}}});
    write_prefs(&prefs, &a.scope, &alias.to_string()).unwrap();
    drop(prefs);
    drop(index);
    let mut index = database(&dir.path().join("replacement")).unwrap();
    replace(&mut index, "codex", "one", &snap, true).unwrap();
    let prefs = settings(&path).unwrap();
    let read = change(&index, &prefs, &a, None).unwrap().note.unwrap();
    assert_eq!(read.text, first.text);
    assert_eq!(read.id, first.id);
    assert!(saved(&prefs, &a.scope).unwrap().contains(&a.membership));
    let duplicate = change(&index, &prefs, &b, None).unwrap().note.unwrap();
    assert!(duplicate.text.is_empty());
    let switched = [Some("one".into()), Some("different".into())];
    assert!(resolve(&index, &prefs, &switched, &a, None).is_err());
    let other = Target {
        scope: scope_key(&switched),
        ..a
    };
    let note = resolve(&index, &prefs, &switched, &other, None)
        .unwrap()
        .note
        .unwrap();
    assert!(note.text.is_empty());
    assert!(saved(&prefs, &other.scope).unwrap().is_empty());
}

#[test]
fn both_manual_link_directions_bind_only_real_members() {
    let dir = tempfile::tempdir().unwrap();
    let mut index = database(&dir.path().join("index")).unwrap();
    let prefs = settings(&dir.path().join("prefs")).unwrap();
    let mut snap = fixture("codex", "/missing", "Orbit");
    snap.threads[1].project = None;
    snap.threads[1].archived = false;
    replace(&mut index, "codex", "one", &snap, false).unwrap();
    let real = key(&["codex", "one", "project", "p"]);
    let unfiled = key(&["codex", "one", "unfiled"]);
    let original = target(&index, &prefs, &real);
    for (source, head) in [(&real, &unfiled), (&unfiled, &real)] {
        let data = json!({"org":{"groups":{(source.clone()):head}}});
        write_prefs(&prefs, &original.scope, &data.to_string()).unwrap();
        let mut q = query();
        q.org = organization(&prefs, &original.scope).unwrap();
        let linked = page(&index, &identities(), &q).unwrap();
        assert_eq!(linked.notes[head], original.membership);
        q.by_app = true;
        let separate = page(&index, &identities(), &q).unwrap();
        assert_eq!(separate.notes[&real], original.membership);
        assert!(!separate.notes.contains_key(&unfiled));
        let t = target(&index, &prefs, head);
        if head == &unfiled {
            change(&index, &prefs, &t, save(&Note::default(), "real")).unwrap();
        }
        let read = change(&index, &prefs, &t, None).unwrap().note.unwrap();
        assert_eq!(read.text, "real");
    }
    let member: String = prefs
        .query_row("SELECT member FROM project_note_members", [], |r| r.get(0))
        .unwrap();
    assert_eq!(member, real);
}

#[test]
fn grouping_changes_require_a_choice_and_never_overwrite_the_originals() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_str().unwrap();
    let mut index = database(&dir.path().join("index")).unwrap();
    let prefs = settings(&dir.path().join("prefs")).unwrap();
    for (provider, id) in [("codex", "one"), ("claude", "two")] {
        let snap = fixture(provider, root, "Orbit");
        replace(&mut index, provider, id, &snap, true).unwrap();
    }
    let a = key(&["codex", "one", "project", "p"]);
    let b = key(&["claude", "two", "project", "p"]);
    let scope = scope_key(&identities());
    let split = json!({"org":{"split":[a,b]}}).to_string();
    write_prefs(&prefs, &scope, &split).unwrap();
    let left = target(&index, &prefs, &a);
    let right = target(&index, &prefs, &b);
    let run = |t: &Target, edit| change(&index, &prefs, t, edit);
    let first = run(&left, save(&Note::default(), "A"))
        .unwrap()
        .note
        .unwrap();
    run(&right, save(&Note::default(), "B")).unwrap();
    write_prefs(&prefs, &scope, "{}").unwrap();
    assert!(run(&left, save(&first, "wrong group")).is_err());
    let merged = target(&index, &prefs, &a);
    let options = run(&merged, None).unwrap();
    assert!(options.note.is_none());
    assert_eq!(options.choices.len(), 2);
    assert!(run(&merged, save(&Note::default(), "implicit")).is_err());
    assert!(run(&merged, choose(&options, "unknown")).is_err());
    let copy = run(&merged, choose(&options, &first.id))
        .unwrap()
        .note
        .unwrap();
    assert_ne!(copy.id, first.id);
    assert_eq!(copy.text, "A");
    assert!(run(&merged, choose(&options, "")).is_err());
    let mut q = query();
    q.by_app = true;
    q.provider = "claude".into();
    let by_app = page(&index, &identities(), &q).unwrap();
    assert_eq!(by_app.notes[&b], merged.membership);
    let other_app = target(&index, &prefs, &b);
    let edit = run(&other_app, save(&copy, "AB")).unwrap().note.unwrap();
    assert_eq!(edit.id, copy.id);
    assert_eq!(edit.revision, 2);
    assert!(run(&merged, save(&copy, "stale")).is_err());
    write_prefs(&prefs, &scope, &split).unwrap();
    assert!(run(&merged, None).is_err());
    let options = run(&left, None).unwrap();
    assert!(options.choices.iter().any(|n| n.text == "A"));
    assert!(options.choices.iter().any(|n| n.text == "AB"));
    run(&left, choose(&options, "")).unwrap();
    let options = run(&right, None).unwrap();
    assert!(options.note.is_none());
    assert!(options.choices.iter().any(|n| n.text == "B"));
    assert!(options.choices.iter().any(|n| n.text == "AB"));
    assert!(!options.choices.iter().any(|n| n.text == "A"));
}

#[test]
fn failed_write_rolls_back_the_note_and_ownership() {
    let dir = tempfile::tempdir().unwrap();
    let mut index = database(&dir.path().join("index")).unwrap();
    let prefs = settings(&dir.path().join("prefs")).unwrap();
    let snap = fixture("codex", "/missing", "Orbit");
    replace(&mut index, "codex", "one", &snap, true).unwrap();
    let t = target(&index, &prefs, &key(&["codex", "one", "project", "p"]));
    prefs
        .execute_batch(
            "CREATE TRIGGER fail BEFORE INSERT ON project_note_members
             BEGIN SELECT RAISE(ABORT,'synthetic'); END;",
        )
        .unwrap();
    let write = || change(&index, &prefs, &t, save(&Note::default(), "private draft"));
    let error = write().err().unwrap();
    assert!(!error.contains("private draft"));
    assert!(saved(&prefs, &t.scope).unwrap().is_empty());
    prefs.execute_batch("DROP TRIGGER fail").unwrap();
    assert_eq!(write().unwrap().note.unwrap().text, "private draft");
}
