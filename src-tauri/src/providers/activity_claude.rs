use super::Profile;
use crate::activity::{Observation, TurnSignal};
use crate::providers::activity::{FileCache, Results, Rows};
use crate::providers::*;
use serde::Deserialize;
use std::io::Read;

const MAX_RECORD: u64 = 4 << 20;
const MAX_MARKER_ENTRIES: usize = 8192;
const FRESH_MS: i64 = 2 * 3600_000;

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::providers) struct DesktopTurn {
    session_id: String,
    cli_session_id: Option<String>,
    is_archived: bool,
    completed_turns: Option<u64>,
    last_turn_edge_at: Option<i64>,
    turn_open_at: Option<i64>,
    latest_user_frame_at: Option<i64>,
    last_focused_at: Option<i64>,
    last_turn_cut_short: Option<bool>,
    interrupted_awaiting_person: Option<bool>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(in crate::providers) struct Marker {
    host_session_id: String,
    session_id: String,
    status: String,
    status_updated_at: i64,
    updated_at: i64,
    pid: i32,
}

impl Marker {
    fn matches(&self, row: &DesktopTurn) -> bool {
        self.host_session_id == row.session_id
            && row.cli_session_id.as_deref() == Some(&self.session_id)
    }
}

#[cfg(unix)]
fn alive(pid: i32) -> bool {
    // Signal zero only checks for the process; it sends no signal.
    pid > 0 && unsafe { libc::kill(pid, 0) } == 0
}
#[cfg(windows)]
fn alive(pid: i32) -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn WaitForSingleObject(handle: isize, millis: u32) -> u32;
        fn CloseHandle(handle: isize) -> i32;
    }
    if pid <= 0 {
        return false;
    }
    // SYNCHRONIZE access and zero wait distinguish a live process from one
    // that has exited; no provider process is started or modified.
    unsafe {
        let handle = OpenProcess(0x00100000, 0, pid as u32);
        if handle == 0 {
            return false;
        }
        let running = WaitForSingleObject(handle, 0) == 258;
        CloseHandle(handle);
        running
    }
}

fn valid(at: i64, now: i64) -> bool {
    at > 0 && at <= now
}
fn recent(at: i64, now: i64) -> bool {
    valid(at, now) && now - at <= FRESH_MS
}

fn markers(dir: Option<&Path>, now: i64, cache: &mut FileCache<Marker>) -> Vec<Marker> {
    let Some(dir) = dir else { return Vec::new() };
    let Ok(resolved) = real_dir(dir) else {
        return vec![];
    };
    if crate::providers::activity::local_spelling(&resolved)
        != crate::providers::activity::local_spelling(dir)
    {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut result = vec![];
    let mut budget = 4 << 20;
    for (n, entry) in entries.enumerate() {
        if n >= MAX_MARKER_ENTRIES {
            return vec![];
        }
        let Ok(entry) = entry else { return vec![] };
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        if !local_metadata(&path)
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age.as_secs() <= 24 * 3600)
        {
            continue;
        }
        let Some(marker) = cache.read(&path, &mut budget, 16 << 10, |f, size| {
            if size > 16 << 10 {
                return None;
            }
            serde_json::from_reader(BufReader::new(f.take((16 << 10) + 1))).ok()
        }) else {
            continue;
        };
        if canonical_uuid(&marker.session_id)
            && marker
                .host_session_id
                .strip_prefix("local_")
                .is_some_and(canonical_uuid)
            && matches!(marker.status.as_str(), "busy" | "idle")
            && valid(marker.status_updated_at, now)
            && recent(marker.updated_at, now)
            && marker.status_updated_at <= marker.updated_at
        {
            result.push(marker);
        }
    }
    result
}

#[derive(Default)]
pub(in crate::providers) struct Progress {
    turns: Option<u64>,
    edge: Option<i64>,
    confirmed: Option<i64>,
    pending: Option<i64>,
    pending_busy: bool,
    count_seen: Option<i64>,
    count_busy: Option<i64>,
    last_busy: Option<i64>,
    edge_seen: Option<(i64, i64)>,
    active_without_count: Option<i64>,
    sampled: bool,
    cli: Option<String>,
}

impl Progress {
    fn observe(&mut self, row: &DesktopTurn, marker: Option<&Marker>, now: i64) -> Observation {
        if self.cli != row.cli_session_id {
            *self = Self {
                cli: row.cli_session_id.clone(),
                ..Self::default()
            };
        }
        let edge = row.last_turn_edge_at.filter(|&t| valid(t, now));
        let advanced = (self.active_without_count.is_some_and(|t| recent(t, now))
            && self.turns.is_none()
            && row.completed_turns == Some(1))
            || self
                .turns
                .zip(row.completed_turns)
                .is_some_and(|(before, after)| after > before);
        let later_edge = self.sampled && edge.is_some_and(|t| self.edge.is_none_or(|old| t > old));
        self.sampled = true;
        let reset = self
            .turns
            .zip(row.completed_turns)
            .is_some_and(|(before, after)| after < before);
        let lost_count = self.turns.is_some() && row.completed_turns.is_none();
        self.turns = row.completed_turns;
        self.edge = edge;
        // Read status and focus have independent lifetimes. Keep the last
        // confirmed edge for unread estimation, even after a new turn starts.
        if reset || lost_count {
            self.confirmed = None;
            self.pending = None;
            self.count_seen = None;
            self.edge_seen = None;
        }
        let marker = marker.filter(|m| m.matches(row));
        let open = row.turn_open_at.filter(|&t| valid(t, now));
        let new_open = open.filter(|&t| edge.is_none_or(|end| t >= end));
        let pending_frame = row
            .latest_user_frame_at
            .is_some_and(|t| valid(t, now) && edge.is_some_and(|e| t > e));
        if self.pending != edge {
            self.pending = None;
        }
        if row.completed_turns.is_some()
            || row.last_turn_cut_short == Some(true)
            || row.interrupted_awaiting_person == Some(true)
        {
            self.active_without_count = None;
        } else if marker.is_some_and(|m| m.status == "busy") || new_open.is_some() {
            self.active_without_count = Some(now);
        }
        let busy = marker
            .filter(|m| m.status == "busy")
            .map(|m| m.status_updated_at);
        let same_busy = busy.is_some() && busy == self.last_busy;
        self.last_busy = busy;
        if advanced {
            self.count_seen = Some(now);
            self.count_busy = busy;
        }
        if later_edge {
            self.edge_seen = edge.map(|t| (t, now));
        }
        if busy.is_some() && self.count_busy.is_some() && busy != self.count_busy {
            self.count_seen = None;
        }
        if self.count_busy.is_some_and(|started| {
            row.turn_open_at.is_some_and(|t| t > started)
                || row.latest_user_frame_at.is_some_and(|t| t > started)
        }) {
            self.count_seen = None;
            if self.pending_busy {
                self.pending = None;
            }
        }
        // The old edge can still precede the running turn while Desktop writes
        // the count. Keep its unpaired count only for the same observed run.
        if busy.is_some_and(|started| edge.is_some_and(|end| started >= end)) {
            self.edge_seen = None;
            self.pending = None;
            if !same_busy || busy != self.count_busy {
                self.count_seen = None;
            }
        }
        // Desktop may write the count and terminal timestamp separately.
        // Pair only adjacent observations of the same undisturbed turn.
        if let (Some(count_time), Some((t, edge_time))) = (self.count_seen, self.edge_seen) {
            if Some(t) == edge && now.saturating_sub(count_time.min(edge_time)) <= 30_000 {
                self.pending = Some(t);
                self.pending_busy = self.count_busy.is_some();
                self.count_seen = None;
                self.edge_seen = None;
            }
        }
        if new_open.is_some() || pending_frame {
            // A lingering open or input timestamp from this busy turn rules
            // out its old edge, but the updated count can precede the end edge.
            self.pending = None;
            self.edge_seen = None;
            if !same_busy || busy != self.count_busy {
                self.count_seen = None;
            }
        }
        if row.interrupted_awaiting_person == Some(true)
            || row.last_turn_cut_short == Some(true)
            || row.last_turn_edge_at.is_some_and(|t| !valid(t, now))
        {
            self.pending = None;
            self.count_seen = None;
            self.edge_seen = None;
        }
        let mut obs = if row.interrupted_awaiting_person == Some(true) {
            Observation::new(TurnSignal::Waiting, edge.unwrap_or(0))
        } else if let Some(m) = marker.filter(|m| m.status == "busy") {
            self.pending_busy |= self.pending.is_some();
            Observation::new(TurnSignal::Working, m.status_updated_at)
        } else if row.last_turn_cut_short == Some(true) {
            Observation::new(TurnSignal::Cancelled, edge.unwrap_or(0))
        } else if let Some(t) = new_open.filter(|&t| recent(t, now)) {
            Observation {
                inferred: true,
                ..Observation::new(TurnSignal::Working, t)
            }
        } else if let Some(t) = edge.filter(|_| new_open.is_none() && !pending_frame) {
            if self.pending == Some(t)
                && (!self.pending_busy || marker.is_some_and(|m| m.status == "idle"))
            {
                self.confirmed = self.pending.take();
            }
            if self.confirmed == Some(t) {
                Observation::new(TurnSignal::Finished, t)
            } else {
                Observation::default()
            }
        } else {
            Observation::default()
        };
        obs.finished_at = self.confirmed;
        if let (Some(finish), Some(focus)) = (
            self.confirmed,
            row.last_focused_at.filter(|&t| valid(t, now)),
        ) {
            obs.unread = Some(finish > focus);
            obs.unread_inferred = true;
        }
        obs
    }
}

pub(in crate::providers) fn sample(
    home: &Path,
    expected: &str,
    marker_dir: Option<&Path>,
    rows: &Rows,
    result: &mut Results,
    cache: &mut FileCache<DesktopTurn>,
    marker_cache: &mut FileCache<Marker>,
    progress: &mut BTreeMap<String, Progress>,
    budget: &mut u64,
    now: i64,
) -> ReadResult<()> {
    let profile = Profile::load(home)?;
    profile.require(expected)?;
    let markers = markers(marker_dir, now, marker_cache);
    for (key, id) in rows {
        if !id.strip_prefix("local_").is_some_and(canonical_uuid) {
            continue;
        }
        let file = profile.dir.join(format!("{id}.json"));
        let row = cache.read(&file, budget, MAX_RECORD, |file, size| {
            if size > MAX_RECORD {
                return None;
            }
            serde_json::from_reader(BufReader::new(file.take(MAX_RECORD + 1))).ok()
        });
        if row.is_none() && *budget == 0 {
            continue;
        }
        let Some(row) = row.filter(|r| r.session_id == *id && !r.is_archived) else {
            progress.remove(key);
            continue;
        };
        let mut matched = markers.iter().filter(|m| m.matches(&row) && alive(m.pid));
        let marker = matched.next();
        if marker.is_some() && matched.next().is_some() {
            progress.remove(key);
            continue;
        }
        if progress.len() >= 2048 && !progress.contains_key(key) {
            progress.clear();
        }
        let obs = progress
            .entry(key.clone())
            .or_default()
            .observe(&row, marker, now);
        result.insert(key.clone(), obs);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn row() -> DesktopTurn {
        serde_json::from_value(
            json!({"sessionId":"local_a","cliSessionId":"b","isArchived":false,
            "completedTurns":4,"lastTurnEdgeAt":100,"lastFocusedAt":90}),
        )
        .unwrap()
    }
    fn busy(host: &str, cli: &str) -> Marker {
        Marker {
            host_session_id: host.into(),
            session_id: cli.into(),
            status: "busy".into(),
            status_updated_at: 99,
            updated_at: 100,
            pid: 1,
        }
    }
    #[test]
    fn double_match_required_and_a_focus_or_edge_change_cannot_finish_a_turn() {
        let mut p = Progress::default();
        let mut row = row();
        for m in [busy("local_wrong", "b"), busy("local_a", "wrong")] {
            assert_eq!(p.observe(&row, Some(&m), 200).state, TurnSignal::Unknown);
        }
        assert_eq!(
            p.observe(&row, Some(&busy("local_a", "b")), 200).state,
            TurnSignal::Working
        );
        row.last_focused_at = Some(105);
        row.last_turn_edge_at = Some(110);
        assert_eq!(p.observe(&row, None, 200).state, TurnSignal::Unknown);
        row.completed_turns = Some(5);
        row.last_turn_edge_at = Some(120);
        let finish = p.observe(&row, None, 200);
        assert_eq!(finish.finished_at, Some(120));
        assert_eq!(finish.unread, Some(true));
        assert!(finish.unread_inferred);
        row.last_focused_at = Some(130);
        assert_eq!(p.observe(&row, None, 200).unread, Some(false));
        row.completed_turns = Some(6);
        row.last_turn_edge_at = Some(150);
        row.last_turn_cut_short = Some(true);
        assert_eq!(p.observe(&row, None, 200).state, TurnSignal::Cancelled);
        row.interrupted_awaiting_person = Some(true);
        assert_eq!(p.observe(&row, None, 200).state, TurnSignal::Waiting);
        row.interrupted_awaiting_person = Some(false);
        row.last_turn_cut_short = Some(false);
        assert_eq!(p.observe(&row, None, 200).state, TurnSignal::Unknown);
    }

    #[test]
    fn finishing_before_the_marker_updates_waits_for_the_matching_idle_marker() {
        let mut p = Progress::default();
        let mut row = row();
        let mut marker = busy("local_a", "b");
        p.observe(&row, Some(&marker), 200);
        row.completed_turns = Some(5);
        row.last_turn_edge_at = Some(120);
        assert_eq!(
            p.observe(&row, Some(&marker), 200).state,
            TurnSignal::Working
        );
        assert_eq!(p.observe(&row, None, 200).state, TurnSignal::Unknown);
        marker.status = "idle".into();
        marker.status_updated_at = 121;
        assert_eq!(p.observe(&row, Some(&marker), 200).finished_at, Some(120));
    }

    #[test]
    fn count_written_while_the_old_edge_precedes_the_same_busy_turn_can_finish() {
        for (cut_short, newer_input) in [(false, false), (true, false), (false, true)] {
            let mut progress = Progress::default();
            let mut row = row();
            let mut marker = busy("local_a", "b");
            marker.status_updated_at = 110;
            row.turn_open_at = Some(110);
            row.latest_user_frame_at = Some(110);
            progress.observe(&row, Some(&marker), 111);
            row.completed_turns = Some(5);
            assert_eq!(progress.observe(&row, Some(&marker), 115).finished_at, None);
            if cut_short {
                row.last_turn_cut_short = Some(true);
                progress.observe(&row, Some(&marker), 117);
                row.last_turn_cut_short = Some(false);
            }
            if newer_input {
                row.latest_user_frame_at = Some(116);
                progress.observe(&row, Some(&marker), 117);
            }
            row.last_turn_edge_at = Some(120);
            assert_eq!(progress.observe(&row, Some(&marker), 120).finished_at, None);
            marker.status = "idle".into();
            marker.status_updated_at = 121;
            assert_eq!(
                progress.observe(&row, Some(&marker), 122).finished_at,
                (!cut_short && !newer_input).then_some(120)
            );
        }
    }

    #[test]
    fn split_counter_and_edge_confirm_in_either_order_including_the_first_turn() {
        for counter_first in [false, true] {
            let mut p = Progress::default();
            let mut row = row();
            row.completed_turns = None;
            p.observe(&row, Some(&busy("local_a", "b")), 110);
            if counter_first {
                row.completed_turns = Some(1);
            } else {
                row.last_turn_edge_at = Some(120);
            }
            assert_eq!(p.observe(&row, None, 125).finished_at, None);
            row.completed_turns = Some(1);
            row.last_turn_edge_at = Some(120);
            assert_eq!(p.observe(&row, None, 135).finished_at, Some(120));
        }
    }
}
