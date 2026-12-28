//! Codex app sidebar chats are independent conversations. Their first turn
//! names a root turn, which can be shared by multiple levels of delegation.
//! A direct link needs a unique creation and a chain back to the root owner.
use super::{canonical_uuid, db, Connection, Link, Path, Thread, HISTORY_DB};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn extend(home: &Path, state: &Connection, threads: &[Thread], links: &mut Vec<Link>) {
    // Use only the IDs that passed the provider's account, user and host checks.
    // Older versions may have neither thread_source nor a history database.
    let ids: Vec<_> = threads.iter().map(|t| t.id.as_str()).collect();
    let Ok(mut source) = state.prepare(
        "SELECT id,created_at_ms,thread_source='agent_created_thread' FROM threads
         WHERE id IN (SELECT value FROM json_each(?1))
           AND typeof(created_at_ms)='integer' AND created_at_ms>0",
    ) else {
        return;
    };
    let ids = serde_json::json!(ids).to_string();
    let Ok(rows) = source.query_map([&ids], |r| {
        Ok((
            r.get::<_, String>(0)?,
            (
                r.get::<_, i64>(1)?,
                r.get::<_, Option<bool>>(2)?.unwrap_or(false),
            ),
        ))
    }) else {
        return;
    };
    let Ok(starts) = rows.collect::<rusqlite::Result<BTreeMap<_, _>>>() else {
        return;
    };
    if !starts.values().any(|&(_, agent)| agent) {
        return;
    }
    let Ok(history) = db(&home.join(HISTORY_DB)) else {
        return;
    };
    let Ok(mut explicit) = spawn_children(state, &ids) else {
        return;
    };
    explicit.extend(links.iter().map(|link| link.child.clone()));
    if let Ok(found) = discover(&history, &starts, &explicit) {
        links.extend(found);
    }
}

// An excluded parent leaves no visible link, but still rules out inference.
// Read only scoped child IDs. Missing legacy schema is distinct from a read error.
fn spawn_children(state: &Connection, ids: &str) -> rusqlite::Result<BTreeSet<String>> {
    let supported: bool = state.query_row(
        "SELECT count(*)=2 FROM pragma_table_info('thread_spawn_edges')
         WHERE lower(name) IN ('parent_thread_id','child_thread_id')",
        [],
        |r| r.get(0),
    )?;
    if !supported {
        return Ok(BTreeSet::new());
    }
    let mut spawn = state.prepare(
        "SELECT child_thread_id FROM thread_spawn_edges
         WHERE child_thread_id IN (SELECT value FROM json_each(?1))",
    )?;
    let children = spawn.query_map([ids], |r| r.get(0))?;
    children.collect()
}

struct Chat<'a> {
    id: &'a str,
    turn: String,
    created: i64,
}

fn discover(
    history: &Connection,
    starts: &BTreeMap<String, (i64, bool)>,
    explicit: &BTreeSet<String>,
) -> rusqlite::Result<Vec<Link>> {
    let mut first = history.prepare(
        "SELECT turn_id,root_turn_id,rollout_ordinal FROM thread_turns
         WHERE thread_id=?1 ORDER BY rollout_ordinal LIMIT 2",
    )?;
    let mut groups: BTreeMap<String, Vec<Chat<'_>>> = BTreeMap::new();
    for (child, &(created, agent)) in starts {
        if !agent {
            continue;
        }
        let mut turns = first.query([child])?;
        let Some(row) = turns.next()? else { continue };
        let (Ok(turn), Ok(root), Ok(ordinal)) = (
            row.get::<_, String>(0),
            row.get::<_, String>(1),
            row.get::<_, i64>(2),
        ) else {
            continue;
        };
        if ordinal < 0
            || turn == root
            || !canonical_uuid(&turn)
            || !canonical_uuid(&root)
            || turns
                .next()?
                .is_some_and(|r| r.get::<_, i64>(2).ok() == Some(ordinal))
        {
            continue;
        }
        groups.entry(root).or_default().push(Chat {
            id: child,
            turn,
            created,
        });
    }
    if groups.is_empty() {
        return Ok(vec![]);
    }

    // Count copies of candidate turns across forks before restricting to
    // scoped threads. Any other turn sharing a root may veto a match.
    let roots = groups.keys().collect::<Vec<_>>();
    let mut ids = roots.clone();
    for children in groups.values() {
        ids.extend(children.iter().map(|c| &c.turn));
    }
    let mut turns = history.prepare(
        "SELECT root_turn_id,thread_id,turn_id,copies FROM (
             SELECT root_turn_id,thread_id,turn_id,count(*) OVER (PARTITION BY turn_id) AS copies
             FROM thread_turns WHERE turn_id IN (SELECT value FROM json_each(?1))
                OR root_turn_id IN (SELECT value FROM json_each(?2))
         ) WHERE root_turn_id IN (SELECT value FROM json_each(?2))
             AND thread_id IN (SELECT value FROM json_each(?3)) AND typeof(turn_id)='text'",
    )?;
    let mut rows = turns.query(rusqlite::params![
        serde_json::json!(ids).to_string(),
        serde_json::json!(roots).to_string(),
        serde_json::json!(starts.keys().collect::<Vec<_>>()).to_string()
    ])?;
    let mut unique = BTreeSet::new();
    let mut creators: BTreeMap<String, Vec<Chat<'_>>> = BTreeMap::new();
    while let Some(row) = rows.next()? {
        let thread: String = row.get(1)?;
        let Some((thread_id, &(created, _))) = starts.get_key_value(&thread) else {
            continue;
        };
        let turn: String = row.get(2)?;
        if row.get::<_, i64>(3)? == 1 {
            unique.insert(turn.clone());
        }
        creators.entry(row.get(0)?).or_default().push(Chat {
            id: thread_id,
            turn,
            created,
        });
    }
    // Use the (thread_id,turn_id) index. Only timing leaves SQLite. Don't
    // select arguments, results, instructions or conversation text.
    let mut calls = history.prepare(
        "SELECT started_at_ms,completed_at_ms FROM thread_items
         WHERE thread_id=?1 AND turn_id=?2 AND item_type='mcpToolCall'
           AND typeof(started_at_ms)='integer' AND typeof(completed_at_ms)='integer'
           AND started_at_ms>=?3 AND started_at_ms<=?4 AND completed_at_ms>=started_at_ms
           AND CASE WHEN json_valid(item_json) THEN
             json_extract(item_json,'$.server')='codex_app'
             AND json_extract(item_json,'$.tool')='create_thread'
             AND json_extract(item_json,'$.status')='completed' END",
    )?;
    let mut found = Vec::new();
    for (root, mut children) in groups {
        let Some(candidates) = creators.get(&root) else {
            continue;
        };
        if !unique.contains(&root) || !candidates.iter().any(|c| c.turn == root) {
            continue;
        }
        children.sort_by_key(|c| c.created);
        let Some(latest) = children.last().map(|c| c.created) else {
            continue;
        };
        let mut windows = Vec::new();
        // Even an unproven creator's call can make another match ambiguous.
        for creator in candidates {
            if creator.created >= latest {
                continue;
            }
            let mut rows = calls.query(rusqlite::params![
                creator.id,
                creator.turn,
                creator.created,
                latest
            ])?;
            while let Some(row) = rows.next()? {
                windows.push((creator, row.get::<_, i64>(0)?, row.get::<_, i64>(1)?));
            }
        }
        // Only a proven child with an uncopied first turn can become a creator.
        let mut proven = BTreeSet::from([&root]);
        for child in &children {
            if explicit.contains(child.id) {
                continue;
            }
            let mut matches = windows.iter().filter(|&&(creator, a, b)| {
                creator.created < child.created && a <= child.created && child.created <= b
            });
            let Some(&(creator, a, b)) = matches.next() else {
                continue;
            };
            if matches.next().is_some() || !proven.contains(&creator.turn) {
                continue;
            }
            let in_window = children.iter().filter(|c| a <= c.created && c.created <= b);
            if in_window.count() != 1 {
                continue;
            }
            found.push(Link {
                parent: creator.id.to_owned(),
                child: child.id.to_owned(),
                kind: "sidebar",
            });
            if unique.contains(&child.turn) {
                proven.insert(&child.turn);
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
#[path = "codex_sidebar_tests.rs"]
mod tests;
