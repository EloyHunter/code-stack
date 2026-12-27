use super::*;
use rusqlite::params;

fn id(n: u128) -> String {
    uuid::Uuid::from_u128(n).to_string()
}

fn turn(h: &Connection, thread: u128, ordinal: i64, number: u128, root: u128) {
    h.execute(
        "INSERT INTO thread_turns VALUES(?1,?2,?3,?4)",
        params![id(thread), ordinal, id(number), id(root)],
    )
    .unwrap();
}

fn creation(h: &Connection, owner: u128, number: u128, start: i64, end: i64) {
    h.execute(
        "INSERT INTO thread_items VALUES(?1,?2,'mcpToolCall',?3,?4,
        '{\"server\":\"codex_app\",\"tool\":\"create_thread\",\"status\":\"completed\"}')",
        params![id(owner), id(number), start, end],
    )
    .unwrap();
}

fn fixture(h: &Connection) -> BTreeMap<String, (i64, bool)> {
    h.execute_batch("CREATE TABLE thread_turns(thread_id,rollout_ordinal,turn_id,root_turn_id, PRIMARY KEY(thread_id,turn_id));
                     CREATE TABLE thread_items(thread_id,turn_id,item_type,started_at_ms,completed_at_ms,item_json);").unwrap();
    turn(h, 1, 1, 101, 101);
    creation(h, 1, 101, 190, 210);
    // The orchestrator begins in a different conversation's turn. A later
    // turn of its own is where it creates the sidebar chats.
    turn(h, 2, 8, 103, 103);
    turn(h, 2, 1, 102, 101);
    BTreeMap::from([(id(1), (100, false)), (id(2), (200, true))])
}

#[test]
fn nested_orchestrator_keeps_its_parent_and_sixteen_direct_chats() {
    let h = Connection::open_in_memory().unwrap();
    let mut starts = fixture(&h);
    for n in 3..19 {
        let t = n as i64 * 100;
        starts.insert(id(n), (t, true));
        turn(&h, n, 1, 200 + n, 103);
        creation(&h, 2, 103, t - 2, t + 3);
    }
    let links = discover(&h, &starts, &[]).unwrap();
    assert_eq!(links.len(), 17);
    assert!(links.iter().all(|l| l.kind == "sidebar"));
    assert!(links.iter().any(|l| l.parent == id(1) && l.child == id(2)));
    for n in 3..19 {
        assert!(links.iter().any(|l| l.parent == id(2) && l.child == id(n)));
    }
}

#[test]
fn ambiguous_windows_and_conflicting_spawn_links_are_skipped() {
    let h = Connection::open_in_memory().unwrap();
    let mut starts = fixture(&h);
    // Two children share one creation window. A third has two possible calls.
    for n in 3..=6 {
        starts.insert(id(n), (n as i64 * 100, true));
        turn(&h, n, 1, 200 + n, 103);
    }
    creation(&h, 2, 103, 299, 401);
    creation(&h, 2, 103, 490, 510);
    creation(&h, 2, 103, 500, 501);
    creation(&h, 2, 103, 550, 610);
    let existing = [Link {
        parent: id(1),
        child: id(6),
        kind: "started",
    }];
    let links = discover(&h, &starts, &existing).unwrap();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].child, id(2));
    // A duplicated turn on an unindexed fork must never supply a parent.
    turn(&h, 99, 1, 101, 101);
    assert!(discover(&h, &starts, &existing).unwrap().is_empty());
}

#[test]
fn missing_scope_wrong_source_later_turn_and_incomplete_history_do_not_link() {
    let h = Connection::open_in_memory().unwrap();
    let starts = fixture(&h);
    for other in [
        BTreeMap::from([(id(2), (200, true))]),
        BTreeMap::from([(id(1), (100, false)), (id(2), (200, false))]),
        BTreeMap::from([(id(1), (210, false)), (id(2), (200, true))]),
    ] {
        assert!(discover(&h, &other, &[]).unwrap().is_empty());
    }
    for change in [
        "UPDATE thread_items SET item_json='broken'",
        "UPDATE thread_items SET item_json=replace(item_json,'completed','failed')",
        "UPDATE thread_items SET item_json=replace(item_json,'codex_app','other')",
        "UPDATE thread_items SET item_json=replace(item_json,'create_thread','read_thread')",
        "UPDATE thread_items SET completed_at_ms=NULL",
        "UPDATE thread_items SET started_at_ms=201",
        "UPDATE thread_turns SET root_turn_id=NULL WHERE rollout_ordinal=1",
        "UPDATE thread_turns SET rollout_ordinal=1 WHERE rollout_ordinal=8",
        "UPDATE thread_turns SET rollout_ordinal=0 WHERE rollout_ordinal=8",
    ] {
        h.execute_batch("SAVEPOINT scenario").unwrap();
        h.execute_batch(change).unwrap();
        assert!(discover(&h, &starts, &[]).unwrap().is_empty(), "{change}");
        h.execute_batch("ROLLBACK TO scenario; RELEASE scenario")
            .unwrap();
    }
}
