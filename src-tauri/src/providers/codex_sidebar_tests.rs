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
    let links = discover(&h, &starts, &BTreeSet::new()).unwrap();
    assert_eq!(links.len(), 17);
    assert!(links.iter().all(|l| l.kind == "sidebar"));
    assert!(links.iter().any(|l| l.parent == id(1) && l.child == id(2)));
    for n in 3..19 {
        assert!(links.iter().any(|l| l.parent == id(2) && l.child == id(n)));
    }
}

fn shared_root(h: &Connection) -> BTreeMap<String, (i64, bool)> {
    let mut starts = fixture(h);
    // The first turns of 2 and 4 both create chats before either starts a
    // new root. Thread IDs deliberately don't sort in creation order.
    for (child, created) in [(4, 300), (3, 400), (5, 500)] {
        starts.insert(id(child), (created, true));
        turn(h, child, 1, 200 + child, 101);
    }
    creation(h, 2, 102, 290, 310);
    creation(h, 4, 204, 390, 410);
    creation(h, 2, 102, 490, 510);
    starts
}

#[test]
fn shared_root_preserves_each_direct_creator_across_generations() {
    let h = Connection::open_in_memory().unwrap();
    let starts = shared_root(&h);
    let links = discover(&h, &starts, &BTreeSet::new()).unwrap();
    assert_eq!(links.len(), 4);
    assert!(links.iter().all(|l| l.kind == "sidebar"));
    for (p, c) in [(1, 2), (2, 4), (4, 3), (2, 5)] {
        assert!(links.iter().any(|l| l.parent == id(p) && l.child == id(c)));
    }
}

#[test]
fn competing_creators_do_not_fall_back_to_the_root_or_support_descendants() {
    let h = Connection::open_in_memory().unwrap();
    let mut starts = shared_root(&h);
    // Both 1 and 2 could have created 4.
    creation(&h, 1, 101, 295, 305);
    // Even though 4 is unproven, its call makes the root's call ambiguous.
    starts.insert(id(6), (600, true));
    turn(&h, 6, 1, 206, 101);
    creation(&h, 4, 204, 599, 601);
    creation(&h, 1, 101, 599, 601);
    let links = discover(&h, &starts, &BTreeSet::new()).unwrap();
    assert_eq!(links.len(), 2);
    assert!(links.iter().any(|l| l.parent == id(1) && l.child == id(2)));
    assert!(links.iter().any(|l| l.parent == id(2) && l.child == id(5)));
}

#[test]
fn a_later_turn_under_the_same_root_can_veto_a_match() {
    let h = Connection::open_in_memory().unwrap();
    let starts = shared_root(&h);
    turn(&h, 4, 2, 207, 101);
    creation(&h, 4, 207, 495, 505);
    let links = discover(&h, &starts, &BTreeSet::new()).unwrap();
    assert_eq!(links.len(), 3);
    assert!(links.iter().all(|l| l.child != id(5)));
}

#[test]
fn an_excluded_spawn_parent_blocks_inference_without_becoming_visible() {
    let home = tempfile::tempdir().unwrap();
    let history = Connection::open(home.path().join(HISTORY_DB)).unwrap();
    fixture(&history);
    let state = Connection::open_in_memory().unwrap();
    state
        .execute_batch("CREATE TABLE threads(id,created_at_ms,thread_source)")
        .unwrap();
    state
        .execute(
            "INSERT INTO threads VALUES(?1,100,'user'),(?2,200,'agent_created_thread')",
            params![id(1), id(2)],
        )
        .unwrap();
    let threads = [1, 2].map(|n| Thread {
        id: id(n),
        project: None,
        title: String::new(),
        cwd: String::new(),
        origin: String::new(),
        branch: String::new(),
        updated: 0,
        archived: false,
        pinned: false,
        section: String::new(),
    });
    let scan = || {
        let mut links = super::super::spawn_links(&state, &threads);
        extend(home.path(), &state, &threads, &mut links);
        links
    };
    assert_eq!(scan().len(), 1);
    state
        .execute_batch("CREATE TABLE thread_spawn_edges(parent_thread_id,child_thread_id)")
        .unwrap();
    state
        .execute(
            "INSERT INTO thread_spawn_edges VALUES(?1,?2)",
            params![id(99), id(2)],
        )
        .unwrap();
    assert!(scan().is_empty());
}

#[test]
fn nested_matches_require_unique_windows_and_respect_explicit_edges() {
    let h = Connection::open_in_memory().unwrap();
    let mut starts = shared_root(&h);
    creation(&h, 4, 204, 495, 505); // Competes with 2 for 5.
    for n in 6..=8 {
        starts.insert(id(n), (n as i64 * 100, true));
        turn(&h, n, 1, 200 + n, 101);
    }
    creation(&h, 2, 102, 599, 701);
    creation(&h, 2, 102, 799, 801);
    let existing = BTreeSet::from([id(8)]);
    let links = discover(&h, &starts, &existing).unwrap();
    assert_eq!(links.len(), 3);
    for child in [2, 3, 4] {
        assert!(links.iter().any(|l| l.child == id(child)));
    }
}

#[test]
fn nested_calls_require_a_unique_initial_turn_and_an_earlier_in_scope_creator() {
    let h = Connection::open_in_memory().unwrap();
    let mut starts = shared_root(&h);
    for (child, created) in [(6, 250), (7, 600), (8, 700)] {
        starts.insert(id(child), (created, true));
        turn(&h, child, 1, 200 + child, 101);
    }
    creation(&h, 4, 204, 249, 251); // 4 doesn't exist yet.
    creation(&h, 1, 101, 99, 201); // Started before the root owner existed.
    turn(&h, 2, 2, 107, 101);
    creation(&h, 2, 107, 599, 601); // A later turn under the shared root.
    creation(&h, 2, 103, 699, 701); // Another root.
    assert_eq!(discover(&h, &starts, &BTreeSet::new()).unwrap().len(), 4);
    let mut missing = starts.clone();
    missing.remove(&id(2));
    assert!(discover(&h, &missing, &BTreeSet::new()).unwrap().is_empty());
    turn(&h, 99, 1, 102, 101); // Unindexed fork copied 2's first turn.
    let links = discover(&h, &starts, &BTreeSet::new()).unwrap();
    assert!(links.iter().all(|l| l.child == id(2)));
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
    let existing = BTreeSet::from([id(6)]);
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
    let existing = BTreeSet::new();
    for other in [
        BTreeMap::from([(id(2), (200, true))]),
        BTreeMap::from([(id(1), (100, false)), (id(2), (200, false))]),
        BTreeMap::from([(id(1), (210, false)), (id(2), (200, true))]),
    ] {
        assert!(discover(&h, &other, &existing).unwrap().is_empty());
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
        assert!(
            discover(&h, &starts, &existing).unwrap().is_empty(),
            "{change}"
        );
        h.execute_batch("ROLLBACK TO scenario; RELEASE scenario")
            .unwrap();
    }
}
