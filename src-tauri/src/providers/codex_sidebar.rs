//! Codex app sidebar chats are independent conversations. Their first turn
//! names a root turn, which can be shared by multiple levels of delegation.
//! Require a matching creation by the root owner before drawing a direct link.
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
    let Ok(rows) = source.query_map([serde_json::json!(ids).to_string()], |r| {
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
    if let Ok(found) = discover(&history, &starts, links) {
        links.extend(found);
    }
}

fn discover(
    history: &Connection,
    starts: &BTreeMap<String, (i64, bool)>,
    existing: &[Link],
) -> rusqlite::Result<Vec<Link>> {
    let mut first = history.prepare(
        "SELECT turn_id,root_turn_id,rollout_ordinal FROM thread_turns
         WHERE thread_id=?1 ORDER BY rollout_ordinal LIMIT 2",
    )?;
    let mut groups: BTreeMap<String, Vec<(&str, i64)>> = BTreeMap::new();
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
        groups.entry(root).or_default().push((child, created));
    }
    if groups.is_empty() {
        return Ok(vec![]);
    }

    // The primary key is (thread_id, turn_id). A fork may copy a turn.
    // Resolve all roots in a single pass and reject duplicate ownership.
    let mut owners = history.prepare(
        "SELECT turn_id,min(thread_id) FROM thread_turns
         WHERE turn_id IN (SELECT value FROM json_each(?1))
         GROUP BY turn_id HAVING count(*)=1",
    )?;
    let roots = serde_json::json!(groups.keys().collect::<Vec<_>>()).to_string();
    let mut rows = owners.query([roots])?;
    // Use the (thread_id,turn_id) index. Only timing leaves SQLite. Don't
    // select arguments, results, instructions or conversation text.
    let mut calls = history.prepare(
        "SELECT started_at_ms,completed_at_ms FROM thread_items
         WHERE thread_id=?1 AND turn_id=?2 AND item_type='mcpToolCall'
           AND EXISTS(SELECT 1 FROM thread_turns
                      WHERE thread_id=?1 AND turn_id=?2 AND root_turn_id=?2)
           AND typeof(started_at_ms)='integer' AND typeof(completed_at_ms)='integer'
           AND started_at_ms>0 AND completed_at_ms>=started_at_ms
           AND started_at_ms<=?3 AND completed_at_ms>=?4
           AND CASE WHEN json_valid(item_json) THEN
             json_extract(item_json,'$.server')='codex_app'
             AND json_extract(item_json,'$.tool')='create_thread'
             AND json_extract(item_json,'$.status')='completed' END",
    )?;
    let explicit: BTreeSet<_> = existing.iter().map(|l| l.child.as_str()).collect();
    let mut found = Vec::new();
    while let Some(row) = rows.next()? {
        let root: String = row.get(0)?;
        let parent: String = row.get(1)?;
        let Some(&(born, _)) = starts.get(&parent) else {
            continue;
        };
        let Some(children) = groups.get(&root) else {
            continue;
        };
        let times = children.iter().map(|&(_, t)| t);
        let windows = calls
            .query_map(
                rusqlite::params![parent, root, times.clone().max(), times.min()],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for &(child, created) in children {
            if created <= born || explicit.contains(child) {
                continue;
            }
            // Require a one-to-one match in BOTH directions. Never guess
            // from proximity, a project, the flag, or the order of results.
            let mut matches = windows
                .iter()
                .filter(|&&(a, b)| a <= created && created <= b);
            let Some(&(a, b)) = matches.next() else {
                continue;
            };
            if matches.next().is_none()
                && children.iter().filter(|&&(_, t)| a <= t && t <= b).count() == 1
            {
                found.push(Link {
                    parent: parent.clone(),
                    child: child.to_owned(),
                    kind: "sidebar",
                });
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
#[path = "codex_sidebar_tests.rs"]
mod tests;
