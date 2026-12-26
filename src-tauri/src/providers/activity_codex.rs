use super::{db, HISTORY};
use crate::activity::{Observation, TurnSignal};
use crate::providers::activity::{FileCache, Results, Rows};
use crate::providers::*;
use chrono::DateTime;
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::value::RawValue;
use std::io::{BufRead, Read, Seek, SeekFrom};

const HEAD: u64 = 512 << 10;
const TAIL: u64 = 192 << 10;
const MAX_RUNNING_MS: i64 = 6 * 3600_000;

#[derive(Deserialize)]
struct Envelope<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    timestamp: Option<&'a str>,
    #[serde(borrow)]
    payload: &'a RawValue,
}

#[derive(Deserialize)]
struct SessionId<'a> {
    id: &'a str,
}

#[derive(Deserialize)]
struct Event<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    turn_id: Option<&'a str>,
}

#[derive(Clone)]
pub(in crate::providers) struct Lifecycle {
    state: TurnSignal,
    at: i64,
    turn: String,
    finished: Option<i64>,
    offset: u64,
    boundary: [u8; 32],
    event_offset: u64,
    event_len: usize,
    event_hash: [u8; 32],
}

fn session_matches(envelope: &Envelope<'_>, id: &str) -> bool {
    envelope.kind == "session_meta"
        && serde_json::from_str::<SessionId>(envelope.payload.get()).is_ok_and(|s| s.id == id)
}

// A changed Unix file can reuse the last complete line boundary after an
// append. Recheck its session header and a short digest across that boundary.
fn lifecycle(
    mut file: File,
    size: u64,
    id: &str,
    prior: Option<&Lifecycle>,
    budget: &mut u64,
    now: i64,
) -> Result<Option<Lifecycle>, ()> {
    let mut head = Vec::new();
    let limit = HEAD.min(*budget);
    BufReader::new((&mut file).take(limit))
        .read_until(b'\n', &mut head)
        .map_err(|_| ())?;
    *budget -= head.len() as u64;
    if head.last() != Some(&b'\n') {
        return if limit < HEAD && size >= limit {
            Err(())
        } else {
            Ok(None)
        };
    }
    if !serde_json::from_slice(&head).is_ok_and(|h| session_matches(&h, id)) {
        return Ok(None);
    }
    let recent = file
        .metadata()
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age.as_secs() <= 24 * 3600);
    let max = if recent { 3 << 20 } else { TAIL };
    let mut start = size.saturating_sub(TAIL);
    let mut latest = None;
    if let Some(previous) = prior.filter(|p| {
        p.offset >= 128 && p.offset < size && size - p.offset <= max && p.event_len <= 16 << 10
    }) {
        let mut anchor = [0u8; 128];
        *budget = budget.checked_sub(128).ok_or(())?;
        file.seek(SeekFrom::Start(previous.offset - 128))
            .map_err(|_| ())?;
        file.read_exact(&mut anchor).map_err(|_| ())?;
        *budget = budget.checked_sub(previous.event_len as u64).ok_or(())?;
        file.seek(SeekFrom::Start(previous.event_offset))
            .map_err(|_| ())?;
        let mut event_bytes = vec![0; previous.event_len];
        file.read_exact(&mut event_bytes).map_err(|_| ())?;
        let boundary_hash: [u8; 32] = Sha256::digest(anchor).into();
        let event_hash: [u8; 32] = Sha256::digest(&event_bytes).into();
        if boundary_hash == previous.boundary && event_hash == previous.event_hash {
            start = previous.offset;
            latest = Some(previous.clone());
        }
    }
    loop {
        let resumed = latest.is_some();
        let offset = start.saturating_sub(128);
        let len = size - offset;
        *budget = budget.checked_sub(len).ok_or(())?;
        file.seek(SeekFrom::Start(offset)).map_err(|_| ())?;
        let mut bytes = Vec::new();
        (&mut file)
            .take(len)
            .read_to_end(&mut bytes)
            .map_err(|_| ())?;
        let skip = (start - offset) as usize;
        let Some(tail) = bytes.get(skip..) else {
            return Err(());
        };
        let mut lines = tail.split_inclusive(|b| *b == b'\n');
        let skipped = if !resumed && start > 0 && bytes.get(skip - 1) != Some(&b'\n') {
            lines.next().map_or(0, |line| line.len())
        } else {
            0
        };
        if !read_lines(lines, id, now, start + skipped as u64, &mut latest) {
            return Ok(None);
        }
        if let Some(event) = latest.as_mut() {
            if let Some(end) = bytes
                .iter()
                .rposition(|b| *b == b'\n')
                .map(|p| p + 1)
                .filter(|&p| p >= 128)
            {
                event.offset = offset + end as u64;
                event.boundary = Sha256::digest(&bytes[end - 128..end]).into();
            }
            return Ok(latest);
        }
        let extended = size.saturating_sub(max);
        if start <= extended {
            return Ok(None);
        }
        start = extended;
    }
}

fn read_lines<'a>(
    lines: impl Iterator<Item = &'a [u8]>,
    id: &str,
    now: i64,
    mut offset: u64,
    latest: &mut Option<Lifecycle>,
) -> bool {
    for line in lines.filter(|l| l.ends_with(b"\n")) {
        let event_offset = offset;
        offset += line.len() as u64;
        let Ok(envelope) = serde_json::from_slice::<Envelope>(line) else {
            *latest = None;
            continue;
        };
        if envelope.kind == "session_meta" {
            if !session_matches(&envelope, id) {
                return false;
            }
            *latest = None;
            continue;
        }
        if envelope.kind != "event_msg" {
            continue;
        }
        // Unknown payload fields, including a task_complete's embedded reply,
        // are skipped even when they precede the turn identity.
        let Ok(event) = serde_json::from_str::<Event>(envelope.payload.get()) else {
            *latest = None;
            continue;
        };
        let state = match event.kind {
            "task_started" => TurnSignal::Working,
            "task_complete" => TurnSignal::Finished,
            "turn_aborted" => TurnSignal::Cancelled,
            _ => continue,
        };
        let turn = event.turn_id.filter(|s| canonical_uuid(s));
        let time = envelope
            .timestamp
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok());
        let (Some(turn), Some(time)) = (turn, time) else {
            *latest = None;
            continue;
        };
        let at = time.timestamp_millis();
        if at <= 0 || at > now {
            *latest = None;
            continue;
        }
        if latest.as_ref().is_some_and(|prev| {
            prev.at > at
                || (prev.state == TurnSignal::Working
                    && state != TurnSignal::Working
                    && prev.turn != turn)
                || (prev.state == TurnSignal::Cancelled
                    && state == TurnSignal::Finished
                    && prev.turn == turn)
        }) {
            *latest = None;
            continue;
        }
        let finished = if state == TurnSignal::Finished {
            Some(at)
        } else {
            latest.as_ref().and_then(|previous| previous.finished)
        };
        *latest = Some(Lifecycle {
            finished,
            offset: 0,
            boundary: [0; 32],
            event_offset,
            event_len: line.len(),
            event_hash: Sha256::digest(line).into(),
            state,
            turn: turn.into(),
            at,
        });
    }
    true
}

// Only a tracked plain rollout under this selected local home is eligible.
// Checking the lexical date path before any I/O excludes external rollouts.
fn rollout_path(home: &Path, raw: &str, id: &str) -> Option<PathBuf> {
    let path = crate::providers::activity::local_spelling(Path::new(raw))?;
    let prefix = crate::providers::activity::local_spelling(home)?.join("sessions");
    let relative = path.strip_prefix(&prefix).ok()?;
    let parts: Vec<_> = relative.components().collect();
    let [year, month, day, name] = parts.as_slice() else {
        return None;
    };
    for (part, length) in [(year, 4), (month, 2), (day, 2)] {
        let value = part.as_os_str().to_str()?;
        if value.len() != length || !value.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    let name = name.as_os_str().to_str()?;
    if !name.starts_with("rollout-") || !name.ends_with(&format!("-{id}.jsonl")) {
        return None;
    }
    let parent = path.parent()?;
    if crate::providers::activity::local_spelling(&real_dir(parent).ok()?)? != parent {
        return None;
    }
    Some(path)
}

fn receipt(db: &Connection, thread: &str, last: Option<&Lifecycle>) -> Option<bool> {
    let mut stmt = db.prepare_cached(
        "SELECT first_unread_turn,last_published_turn FROM thread_read_receipts WHERE thread_id=?1 LIMIT 2"
    ).ok()?;
    let mut rows = stmt.query([thread]).ok()?;
    let row = rows.next().ok()??;
    let first: Option<String> = row.get(0).ok()?;
    let published: String = row.get(1).ok()?;
    if !canonical_uuid(&published)
        || first.as_deref().is_some_and(|s| !canonical_uuid(s))
        || rows.next().ok()?.is_some()
    {
        return None;
    }
    // A receipt can lag behind the rollout. Do not mark a newly finished turn
    // read or unread until the receipt actually covers it.
    if last.is_some_and(|event| event.state == TurnSignal::Finished && published != event.turn) {
        return None;
    }
    Some(first.is_some())
}

pub(in crate::providers) fn sample(
    home: &Path,
    scope: &str,
    rows: &Rows,
    result: &mut Results,
    cache: &mut FileCache<Lifecycle>,
    budget: &mut u64,
    now: i64,
) -> ReadResult<()> {
    let global = db(&home.join(".codex-global-state.sqlite"))?;
    let mut host_query = global
        .prepare(
            "SELECT CASE WHEN length(CAST(value AS BLOB)) <= 4194304 THEN value END
         FROM settings WHERE key='thread-project-membership-host-ids' LIMIT 2",
        )
        .map_err(|_| INVALID)?;
    let mut host_rows = host_query.query([]).map_err(|_| INVALID)?;
    let raw: String = host_rows
        .next()
        .map_err(|_| INVALID)?
        .ok_or(INVALID)?
        .get(0)
        .map_err(|_| INVALID)?;
    if host_rows.next().map_err(|_| INVALID)?.is_some() {
        return Err(SCOPE.into());
    }
    let hosts: BTreeMap<String, String> = serde_json::from_str(&raw).map_err(|_| INVALID)?;
    let state = db(&home.join("state_5.sqlite"))?;
    let sql = format!(
        "SELECT creator_account_id,creator_user_id,rollout_path FROM threads
        WHERE id=?1 AND {HISTORY} AND archived=0"
    );
    let mut ownership = state.prepare(&sql).map_err(|_| INVALID)?;
    for (key, id) in rows {
        if !canonical_uuid(id) || hosts.get(id).is_some_and(|host| host != "local") {
            continue;
        }
        let owned: rusqlite::Result<(String, String, Option<String>)> =
            ownership.query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)));
        let Ok((account, member, raw)) = owned else {
            continue;
        };
        if identity("codex", home, &account, &member) != scope {
            continue;
        }
        let event = raw
            .as_deref()
            .and_then(|p| rollout_path(home, p, id))
            .and_then(|path| {
                cache.read_update(&path, budget, |f, size, prior, budget| {
                    lifecycle(f, size, id, prior, budget, now)
                })
            })
            .filter(|event| event.at > 0 && event.at <= now);
        let mut observation = event
            .as_ref()
            .filter(|event| event.state != TurnSignal::Working || now - event.at <= MAX_RUNNING_MS)
            .map(|event| Observation::new(event.state, event.at))
            .unwrap_or_default();
        observation.unread = receipt(&state, id, event.as_ref());
        observation.finished_at = event
            .and_then(|e| e.finished)
            .filter(|&at| at > 0 && at <= now);
        result.insert(key.clone(), observation);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;
    use std::io::Write;
    use tempfile::tempfile;

    const ID: &str = "3fc89e22-dcec-4854-a640-b6b051292ce9";
    const TURN: &str = "b5dcbe08-873a-4897-9a16-f96f17589018";
    fn sample_file(kind: &str, rest: &str, id: &str) -> Option<Lifecycle> {
        let mut f = tempfile().unwrap();
        writeln!(f, r#"{{"type":"session_meta","payload":{{"id":"{ID}"}}}}"#).unwrap();
        writeln!(f, r#"{{"ordinal":1,"timestamp":"2026-01-01T00:00:10Z","type":"event_msg","payload":{{"type":"{kind}","last_agent_message":"synthetic ignored field","turn_id":"{TURN}"}}}}"#).unwrap();
        write!(f, "{rest}").unwrap();
        let size = f.stream_position().unwrap();
        f.rewind().unwrap();
        lifecycle(f, size, id, None, &mut (8 << 20), 1_800_000_000_000).unwrap()
    }

    #[test]
    fn bounded_rollout_uses_typed_events_for_this_session_only() {
        assert_eq!(
            sample_file("task_complete", "{", ID).unwrap().state,
            TurnSignal::Finished
        );
        assert_eq!(
            sample_file("turn_aborted", "", ID).unwrap().state,
            TurnSignal::Cancelled
        );
        assert!(sample_file("task_complete", "broken\n", ID).is_none());
        assert!(sample_file("task_complete", "", TURN).is_none());
        assert!(sample_file("agent_message", "", ID).is_none());
    }

    #[test]
    fn receipt_requires_the_published_turn_and_handles_an_absent_table_or_row() {
        let db = Connection::open_in_memory().unwrap();
        let last = sample_file("task_complete", "", ID).unwrap();
        assert_eq!(receipt(&db, ID, Some(&last)), None);
        db.execute_batch(
            "CREATE TABLE thread_read_receipts(thread_id,first_unread_turn,last_published_turn)",
        )
        .unwrap();
        assert_eq!(receipt(&db, ID, Some(&last)), None);
        db.execute(
            "INSERT INTO thread_read_receipts VALUES(?1,NULL,?2)",
            params![ID, TURN],
        )
        .unwrap();
        assert_eq!(receipt(&db, ID, Some(&last)), Some(false));
        db.execute(
            "UPDATE thread_read_receipts SET first_unread_turn=?1",
            [TURN],
        )
        .unwrap();
        assert_eq!(receipt(&db, ID, Some(&last)), Some(true));
        assert_eq!(receipt(&db, ID, None), Some(true));
        db.execute(
            "UPDATE thread_read_receipts SET last_published_turn=?1",
            [ID],
        )
        .unwrap();
        assert_eq!(receipt(&db, ID, Some(&last)), None);
    }

    #[cfg(unix)]
    #[test]
    fn small_appends_reuse_the_verified_start_after_a_deep_initial_read() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("sample.jsonl");
        let mut file = File::create(&path).unwrap();
        writeln!(
            file,
            r#"{{"type":"session_meta","payload":{{"id":"{ID}"}}}}"#
        )
        .unwrap();
        writeln!(file, r#"{{"type":"event_msg","timestamp":"2026-01-01T00:00:10Z","payload":{{"type":"task_started","turn_id":"{TURN}"}}}}"#).unwrap();
        writeln!(
            file,
            r#"{{"type":"response_item","payload":{{"output":"{}"}}}}"#,
            "x".repeat(1_300_000)
        )
        .unwrap();
        let mut cache = FileCache::default();
        let mut read = |budget: &mut u64| {
            cache
                .read_update(&path, budget, |f, size, prior, budget| {
                    lifecycle(f, size, ID, prior, budget, 1_800_000_000_000)
                })
                .unwrap()
                .state
        };
        assert_eq!(read(&mut (3 << 20)), TurnSignal::Working);
        writeln!(file, r#"{{"type":"event_msg","timestamp":"2026-01-01T00:00:20Z","payload":{{"type":"task_complete","turn_id":"{TURN}"}}}}"#).unwrap();
        assert_eq!(read(&mut 8192), TurnSignal::Finished);
    }

    #[test]
    fn a_large_tool_record_does_not_hide_a_recent_start_or_an_intervening_finish() {
        let large = format!(
            "{{\"type\":\"response_item\",\"payload\":{{\"output\":\"{}\"}}}}\n",
            "x".repeat(1_300_000)
        );
        assert_eq!(
            sample_file("task_started", &large, ID).unwrap().state,
            TurnSignal::Working
        );
        let start = format!(
            r#"{{"type":"event_msg","timestamp":"2026-01-01T00:00:11Z","payload":{{"type":"task_started","turn_id":"{ID}"}}}}"#
        );
        let finish_then_start = sample_file("task_complete", &(start + "\n"), ID).unwrap();
        assert_eq!(finish_then_start.state, TurnSignal::Working);
        assert_eq!(
            finish_then_start.finished,
            Some(finish_then_start.at - 1000)
        );
        assert!(sample_file("turn_aborted", "", ID)
            .unwrap()
            .finished
            .is_none());
        let future = format!(
            r#"{{"type":"event_msg","timestamp":"2099-01-01T00:00:11Z","payload":{{"type":"task_complete","turn_id":"{TURN}"}}}}"#
        );
        assert!(sample_file("task_started", &(future + "\n"), ID).is_none());
    }

    #[test]
    fn a_cached_rollout_cannot_cross_profile_archive_or_host_boundaries() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let parent = home.join("sessions/2026/01/01");
        fs::create_dir_all(&parent).unwrap();
        let path = parent.join(format!("rollout-example-{ID}.jsonl"));
        let mut f = File::create(&path).unwrap();
        writeln!(f, r#"{{"type":"session_meta","payload":{{"id":"{ID}"}}}}"#).unwrap();
        writeln!(f, r#"{{"timestamp":"2026-01-01T00:00:10Z","type":"event_msg","payload":{{"type":"task_complete","turn_id":"{TURN}"}}}}"#).unwrap();
        drop(f);
        let global = Connection::open(home.join(".codex-global-state.sqlite")).unwrap();
        global
            .execute_batch(
                "CREATE TABLE settings(key,value);
            INSERT INTO settings VALUES('thread-project-membership-host-ids','{}')",
            )
            .unwrap();
        let state = Connection::open(home.join("state_5.sqlite")).unwrap();
        state.execute_batch("CREATE TABLE threads(id PRIMARY KEY,creator_account_id,creator_user_id,rollout_path,source,attached_thread_parent_id,archived,preview)").unwrap();
        state
            .execute(
                "INSERT INTO threads VALUES(?1,?2,'member',?3,'cli',NULL,0,'fixture')",
                params![ID, TURN, path.to_str().unwrap()],
            )
            .unwrap();
        let mut cache = FileCache::default();
        let observed = |scope: &str, cache: &mut FileCache<Lifecycle>| {
            let mut results = Results::new();
            let mut budget = 1 << 20;
            sample(
                &home,
                scope,
                &[("key".into(), ID.into())],
                &mut results,
                cache,
                &mut budget,
                1_800_000_000_000,
            )
            .unwrap();
            results.remove("key").unwrap_or_default().state
        };
        let scope = identity("codex", &home, TURN, "member");
        assert_eq!(observed(&scope, &mut cache), TurnSignal::Finished);
        state.execute_batch("CREATE TABLE thread_read_receipts(thread_id,first_unread_turn,last_published_turn)").unwrap();
        state
            .execute(
                "INSERT INTO thread_read_receipts VALUES(?1,?2,?2)",
                params![ID, TURN],
            )
            .unwrap();
        let original = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        for compressed in [false, true] {
            if compressed {
                fs::write(path.with_extension("jsonl.zst"), b"fixture").unwrap();
            }
            let mut result = Results::new();
            sample(
                &home,
                &scope,
                &[("key".into(), ID.into())],
                &mut result,
                &mut cache,
                &mut (1 << 20),
                1_800_000_000_000,
            )
            .unwrap();
            assert_eq!(result["key"].state, TurnSignal::Unknown);
            assert_eq!(result["key"].unread, Some(true));
        }
        fs::write(&path, original).unwrap();
        assert_eq!(observed("other", &mut cache), TurnSignal::Unknown);
        state.execute("UPDATE threads SET archived=1", []).unwrap();
        assert_eq!(observed(&scope, &mut cache), TurnSignal::Unknown);
        state.execute("UPDATE threads SET archived=0", []).unwrap();
        global
            .execute(
                "UPDATE settings SET value=?1",
                [serde_json::json!({(ID):"remote"}).to_string()],
            )
            .unwrap();
        assert_eq!(observed(&scope, &mut cache), TurnSignal::Unknown);
    }
}
