use crate::{background, cache, dashboard_scopes, db_error, providers, store, Backend, Local};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{atomic::Ordering, mpsc, Weak};
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};

const CHANGED: &str = "The active profile changed. Reload the Map.";
const UNAVAILABLE: &str = "Map activity is temporarily unavailable.";

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(crate) enum TurnSignal {
    #[serde(rename = "working")]
    Working,
    #[serde(rename = "finished")]
    Finished,
    #[serde(rename = "stopped")]
    Cancelled,
    #[serde(rename = "waiting")]
    Waiting,
    #[default]
    #[serde(rename = "unknown")]
    Unknown,
}

#[derive(Default, Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Observation {
    pub state: TurnSignal,
    pub finished_at: Option<i64>,
    pub unread: Option<bool>,
    pub inferred: bool,
    pub unread_inferred: bool,
}

impl Observation {
    pub fn new(state: TurnSignal, at: i64) -> Self {
        Self {
            state,
            finished_at: (state == TurnSignal::Finished).then_some(at),
            ..Self::default()
        }
    }
}

#[derive(Default)]
pub(crate) struct WatchCursor {
    seen_through: Option<i64>,
}

impl WatchCursor {
    pub fn observe(&mut self, signal: TurnSignal, at: i64) -> bool {
        let previous = self.seen_through;
        self.seen_through = Some(previous.unwrap_or(at).max(at));
        signal == TurnSignal::Finished && previous.is_some_and(|t| at > t)
    }
}

#[derive(Default)]
pub(crate) struct Watches {
    scope: String,
    revision: u64,
    cursors: BTreeMap<String, WatchCursor>,
    identities: store::Scopes,
    paused: bool,
}

impl Watches {
    fn set_scope(&mut self, current: &str) {
        if self.scope != current {
            self.revision = self.revision.wrapping_add(1);
            self.scope = current.into();
            self.cursors.clear();
            self.identities = Default::default();
            self.paused = false;
        }
    }

    fn replace(&mut self, keys: BTreeSet<String>, now: i64) {
        self.revision = self.revision.wrapping_add(1);
        self.cursors.retain(|key, _| keys.contains(key));
        for key in keys {
            self.cursors.entry(key).or_insert(WatchCursor {
                seen_through: Some(now),
            });
        }
    }
}

pub(super) fn clear_watches(local: &Local) {
    if let Ok(mut watches) = local.map_watches.lock() {
        watches.replace(BTreeSet::new(), store::now());
    }
    let _ = local.wake_map.try_send(());
}

pub(super) fn observe_scope(local: &Local, identities: &store::Scopes) -> bool {
    local
        .map_watches
        .lock()
        .is_ok_and(|mut watches| watches.observe_loaded(identities))
}

impl Watches {
    fn missing_subset(&self, identities: &store::Scopes) -> bool {
        self.identities != *identities
            && identities
                .iter()
                .zip(&self.identities)
                .all(|(new, old)| new.is_none() || new == old)
    }

    fn observe_loaded(&mut self, identities: &store::Scopes) -> bool {
        let interrupted = !self.cursors.is_empty() && self.missing_subset(identities);
        self.set_scope(&store::scope_key(identities));
        self.identities = identities.clone();
        interrupted
    }

    fn verify(
        &mut self,
        identities: &store::Scopes,
        expected: &str,
        now: i64,
    ) -> Result<(), String> {
        let current = store::scope_key(identities);
        if current != expected {
            let partial = self.missing_subset(identities);
            if self.scope == expected && partial {
                if !self.paused {
                    self.revision = self.revision.wrapping_add(1);
                }
                self.paused = true;
            } else {
                self.set_scope(&current);
            }
            return Err(CHANGED.into());
        }
        self.set_scope(&current);
        self.identities = identities.clone();
        if self.paused {
            for cursor in self.cursors.values_mut() {
                cursor.seen_through = Some(now);
            }
            self.paused = false;
        }
        Ok(())
    }
}

fn check_scope(local: &Local, expected: &str) -> Result<store::Scopes, String> {
    let mut watches = local.map_watches.lock().map_err(|_| UNAVAILABLE)?;
    let identities = dashboard_scopes(local);
    watches.verify(&identities, expected, store::now())?;
    Ok(identities)
}

fn validated(keys: Vec<String>, limit: usize) -> Result<BTreeSet<String>, String> {
    if keys.len() > limit
        || keys.iter().any(|k| {
            k.len() != 64
                || !k
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
    {
        return Err("Invalid Map conversation selection.".into());
    }
    Ok(keys.into_iter().collect())
}

type ActivityMap = BTreeMap<String, Observation>;

pub(super) fn read(
    local: &Local,
    scope: &str,
    keys: &BTreeSet<String>,
) -> Result<ActivityMap, String> {
    let mut reader = local.map_reader.lock().map_err(|_| UNAVAILABLE)?;
    let current = check_scope(local, scope)?;
    reader.select(scope);
    let mut result = ActivityMap::new();
    let mut rows = [Vec::new(), Vec::new()];
    let mut updated = BTreeMap::new();
    {
        let access = cache::Access::acquire(&local.index, false)?;
        let db = access.open()?;
        for key in keys {
            result.insert(key.clone(), Observation::default());
            if let Some((provider, _, id, time)) =
                store::resolve_activity(&db, &current, key).map_err(db_error)?
            {
                if let Some(i) = providers::PROVIDERS.iter().position(|&p| p == provider) {
                    rows[i].push((key.clone(), id));
                    updated.insert(key.clone(), time);
                }
            }
        }
    }
    if let Ok(watches) = local.map_watches.lock() {
        for records in &mut rows {
            records.sort_by_key(|(key, _)| {
                (
                    !watches.cursors.contains_key(key),
                    std::cmp::Reverse(updated[key]),
                )
            });
        }
    }
    for (i, records) in rows.iter().enumerate() {
        if let Some(profile) = current[i].as_deref().filter(|_| !records.is_empty()) {
            reader.sample(providers::PROVIDERS[i], profile, records, &mut result);
        }
    }
    check_scope(local, scope)?;
    Ok(result)
}

#[tauri::command]
pub(super) async fn map_activity(
    state: State<'_, Backend>,
    scope: String,
    keys: Vec<String>,
) -> Result<ActivityMap, String> {
    let keys = validated(keys, 1024)?;
    let local = state.0.clone();
    background(move || read(&local, &scope, &keys)).await
}

#[tauri::command]
pub(super) async fn watch_map(
    state: State<'_, Backend>,
    scope: String,
    keys: Vec<String>,
) -> Result<(), String> {
    let keys = validated(keys, 24)?;
    let local = state.0.clone();
    background(move || {
        check_scope(&local, &scope)?;
        let mut watches = local.map_watches.lock().map_err(|_| UNAVAILABLE)?;
        if watches.scope != scope {
            return Err(CHANGED.into());
        }
        watches.replace(keys, store::now());
        let _ = local.wake_map.try_send(());
        Ok(())
    })
    .await
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Completion<'a> {
    scope: &'a str,
    key: &'a str,
    finished_at: i64,
}

fn system_notice(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        use std::process::{Command, Stdio};
        let _ = app;
        let child = Command::new("/usr/bin/osascript")
            .args(["-e", r#"display notification "A watched conversation finished." with title "Code Stack""#])
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        if let Ok(mut child) = child {
            std::thread::spawn(move || {
                for _ in 0..20 {
                    if !matches!(child.try_wait(), Ok(None)) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                let _ = child.kill();
                let _ = child.wait();
            });
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        use tauri::Manager;
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.request_user_attention(Some(tauri::UserAttentionType::Informational));
        }
    }
}

pub(super) fn start_monitor(
    weak: Weak<Local>,
    app: AppHandle,
    rx: mpsc::Receiver<()>,
) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("map-watches".into())
        .spawn(move || {
            while let Some(local) = weak.upgrade() {
                let Ok(watches) = local.map_watches.lock() else {
                    break;
                };
                let scope = watches.scope.clone();
                let revision = watches.revision;
                let keys: BTreeSet<_> = watches.cursors.keys().cloned().collect();
                drop(watches);
                if keys.is_empty() {
                    drop(local);
                    if rx.recv().is_err() {
                        break;
                    }
                    continue;
                }
                if let Ok(results) = read(&local, &scope, &keys) {
                    if check_scope(&local, &scope).is_ok() {
                        let Ok(mut watches) = local.map_watches.lock() else {
                            break;
                        };
                        if watches.scope == scope && watches.revision == revision {
                            let mut notify = false;
                            for (key, row) in results {
                                let Some(at) =
                                    row.finished_at.filter(|&at| at > 0 && at <= store::now())
                                else {
                                    continue;
                                };
                                if watches
                                    .cursors
                                    .get_mut(&key)
                                    .is_some_and(|c| c.observe(TurnSignal::Finished, at))
                                {
                                    let _ = app.emit(
                                        "map-finished",
                                        Completion {
                                            scope: &scope,
                                            key: &key,
                                            finished_at: at,
                                        },
                                    );
                                    notify = true;
                                }
                            }
                            drop(watches);
                            if notify && !local.focused.load(Ordering::Acquire) {
                                system_notice(&app);
                            }
                        }
                    }
                }
                drop(local);
                if matches!(
                    rx.recv_timeout(Duration::from_secs(5)),
                    Err(mpsc::RecvTimeoutError::Disconnected)
                ) {
                    break;
                }
            }
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_profile_drops_watches_and_old_observations() {
        let mut watches = Watches::default();
        watches.set_scope("one");
        watches.replace(BTreeSet::from(["row".into()]), 100);
        assert!(!watches
            .cursors
            .get_mut("row")
            .unwrap()
            .observe(TurnSignal::Finished, 80));
        watches.replace(BTreeSet::from(["row".into()]), 130);
        // Replacing the same watch leaves its original start time intact.
        assert!(watches
            .cursors
            .get_mut("row")
            .unwrap()
            .observe(TurnSignal::Finished, 120));
        let revision = watches.revision;
        watches.set_scope("two");
        assert!(watches.cursors.is_empty());
        assert_ne!(watches.revision, revision);
        assert!(validated(vec!["../bad".into()], 24).is_err());
    }

    #[test]
    fn partial_scope_pauses_watches_and_recovery_silences_finishes_during_the_gap() {
        let ids = [Some("one".into()), Some("two".into())];
        let key = store::scope_key(&ids);
        let mut watches = Watches::default();
        watches.verify(&ids, &key, 10).unwrap();
        watches.replace(BTreeSet::from(["row".into()]), 10);
        assert!(watches.verify(&[None, ids[1].clone()], &key, 20).is_err());
        assert!(watches.paused);
        watches.verify(&ids, &key, 30).unwrap();
        assert!(!watches
            .cursors
            .get_mut("row")
            .unwrap()
            .observe(TurnSignal::Finished, 25));
        assert!(watches
            .verify(&[Some("other".into()), ids[1].clone()], &key, 40)
            .is_err());
        assert!(watches.cursors.is_empty());
    }

    #[test]
    fn loading_a_missing_subset_reports_the_interrupted_registration_once() {
        let original = [Some("one".into()), Some("two".into())];
        let key = store::scope_key(&original);
        for (next, interrupted) in [
            ([None, original[1].clone()], true),
            ([Some("other".into()), None], false),
        ] {
            let mut watches = Watches::default();
            watches.verify(&original, &key, 10).unwrap();
            watches.replace(BTreeSet::from(["row".into()]), 10);
            assert!(!watches.observe_loaded(&original));
            assert_eq!(watches.observe_loaded(&next), interrupted);
            assert!(watches.cursors.is_empty());
            assert!(!watches.observe_loaded(&next));
        }
    }
}
