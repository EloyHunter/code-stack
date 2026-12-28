#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod activity;
mod agent_cli;
mod cache;
mod chat;
mod providers;
mod store;
mod vault;

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use providers::PROVIDERS;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Mutex,
};
use std::time::Duration;
use store::{Page, Query, Scopes};
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Clone)]
struct Backend(Arc<Local>);
struct Local {
    index: PathBuf,
    prefs: PathBuf,
    chats: PathBuf,
    chat_runs: chat::Runs,
    project_reviews: chat::project::Reviews,
    note_close: Mutex<NoteClose>,
    map_reader: Mutex<providers::activity::Reader>,
    map_watches: Mutex<activity::Watches>,
    wake_map: mpsc::SyncSender<()>,
    quick: bool,
    refreshing: Mutex<()>,
    identities: Mutex<[Option<CachedIdentity>; 2]>,
    focused: AtomicBool,
    watchers: Mutex<Option<RecommendedWatcher>>,
    changed: mpsc::SyncSender<()>,
    dirty: Arc<std::sync::atomic::AtomicU8>,
}
#[derive(Serialize)]
struct Saved {
    prefs: String,
    flags: std::collections::BTreeMap<String, String>,
    quick: bool,
    scope: String,
    #[serde(rename = "chatAvailable")]
    chat_available: bool,
    #[serde(rename = "watchScopeInterrupted")]
    watch_scope_interrupted: bool,
}

fn scopes() -> Scopes {
    PROVIDERS.map(|provider| providers::scope(provider).ok().filter(|s| !s.is_empty()))
}
fn db_error(_: rusqlite::Error) -> String {
    db_error_string()
}
fn db_error_string() -> String {
    "Code Stack could not access its local database. Try rebuilding the local index.".into()
}
type Stamp = Vec<(PathBuf, u64, Option<std::time::SystemTime>)>;
struct CachedIdentity {
    stamp: Stamp,
    id: String,
    profile_dir: Option<PathBuf>,
}
fn checked_identity(
    cached: &mut Option<CachedIdentity>,
    stamp: impl Fn() -> Option<Stamp>,
    verify: impl Fn() -> Option<(String, Option<PathBuf>)>,
) -> Option<String> {
    let before = stamp();
    if let (Some(entry), Some(current)) = (cached.as_ref(), &before) {
        if &entry.stamp == current
            && entry
                .profile_dir
                .as_ref()
                .is_none_or(|p| providers::real_dir(p).as_ref() == Ok(p))
        {
            return Some(entry.id.clone());
        }
    }
    *cached = None;
    let before = before?;
    let (id, profile_dir) = verify()?;
    let after = stamp()?;
    if before == after {
        *cached = Some(CachedIdentity {
            stamp: before,
            id: id.clone(),
            profile_dir,
        });
    } else {
        // A WAL append can change the stamp without changing accounts.
        // Reverify the identity for this response; cache only stable reads.
        if verify()? != (id.clone(), profile_dir) || stamp().is_none() {
            return None;
        }
    }
    Some(id)
}
#[cfg(windows)]
fn dashboard_scopes(_: &Local) -> Scopes {
    scopes()
}
#[cfg(not(windows))]
fn dashboard_scopes(local: &Local) -> Scopes {
    let Ok(mut cached) = local.identities.lock() else {
        return [None, None];
    };
    std::array::from_fn(|i| {
        let provider = PROVIDERS[i];
        checked_identity(
            &mut cached[i],
            || providers::scope_stamp(provider),
            || {
                let id = providers::scope(provider)
                    .ok()
                    .filter(|id| !id.is_empty())?;
                let profile_dir = if provider == "claude" {
                    Some(providers::watch_paths(provider, &id).pop()?.interest)
                } else {
                    None
                };
                Some((id, profile_dir))
            },
        )
    })
}
async fn background<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| "The local operation was interrupted.".to_owned())?
}
fn make_backend(folder: &Path, app: AppHandle) -> std::io::Result<Backend> {
    std::fs::create_dir_all(folder)?;
    if !std::fs::symlink_metadata(folder)?.is_dir() {
        return Err(std::io::Error::other(
            "Unexpected local app data directory.",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
    }
    let (tx, rx) = mpsc::sync_channel(1);
    let (wake_map, map_rx) = mpsc::sync_channel(1);
    let local = Arc::new(Local {
        index: folder.join("metadata-v1.sqlite"),
        prefs: folder.join("preferences-v1.sqlite"),
        chats: folder.join("chats-v1.sqlite"),
        chat_runs: chat::Runs::default(),
        project_reviews: chat::project::Reviews::default(),
        note_close: Mutex::default(),
        map_reader: Mutex::default(),
        map_watches: Mutex::default(),
        wake_map,
        quick: std::env::args_os().any(|arg| arg == "--quick-launch"),
        refreshing: Mutex::new(()),
        identities: Mutex::new([None, None]),
        dirty: Arc::new(std::sync::atomic::AtomicU8::new(0)),
        focused: AtomicBool::new(true),
        watchers: Mutex::new(None),
        changed: tx,
    });
    let state = Arc::downgrade(&local);
    activity::start_monitor(state.clone(), app.clone(), map_rx)?;
    std::thread::Builder::new()
        .name("metadata-notifications".into())
        .spawn(move || {
            while rx.recv().is_ok() {
                let since = std::time::Instant::now();
                while since.elapsed() < Duration::from_secs(3)
                    && rx.recv_timeout(Duration::from_millis(450)).is_ok()
                {}
                let Some(local) = state.upgrade() else { break };
                let dirty = local.dirty.swap(0, Ordering::AcqRel);
                if local.focused.load(Ordering::Acquire) {
                    let changed: Vec<_> = PROVIDERS
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| dirty & (1 << i) != 0)
                        .map(|(_, p)| *p)
                        .collect();
                    if !changed.is_empty() {
                        let _ = app.emit("sources-changed", changed);
                    }
                }
            }
        })?;
    Ok(Backend(local))
}
fn observe(local: &Local, current: &Scopes) {
    let Ok(mut slot) = local.watchers.lock() else {
        return;
    };
    *slot = None;
    if !local.focused.load(Ordering::Acquire) {
        return;
    }
    let sender = local.changed.clone();
    let dirty = local.dirty.clone();
    let paths: Vec<_> = current
        .iter()
        .enumerate()
        .flat_map(|(i, id)| {
            id.iter().flat_map(move |id| {
                providers::watch_paths(PROVIDERS[i], id)
                    .into_iter()
                    .map(move |p| (i, p))
            })
        })
        .collect();
    let observed = paths.clone();
    let Ok(mut watcher) =
        notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            if let Ok(event) = event {
                if matches!(
                    event.kind,
                    EventKind::Modify(_) | EventKind::Create(_) | EventKind::Remove(_)
                ) {
                    let mut mask = 0u8;
                    for (i, path) in &observed {
                        if (!cfg!(target_os = "macos") && event.paths.is_empty())
                            || event.paths.iter().any(|p| path.matches(p))
                        {
                            mask |= 1 << i;
                        }
                    }
                    if mask != 0 {
                        dirty.fetch_or(mask, Ordering::Release);
                        let _ = sender.try_send(());
                    }
                }
            }
        })
    else {
        return;
    };
    let targets: std::collections::BTreeSet<_> =
        paths.into_iter().map(|(_, path)| path.target).collect();
    for target in targets {
        #[cfg(target_os = "macos")]
        if providers::real_dir(&target).as_ref() != Ok(&target) {
            continue;
        }
        let _ = watcher.watch(&target, RecursiveMode::NonRecursive);
    }
    *slot = Some(watcher);
}
#[tauri::command]
async fn load_state(state: State<'_, Backend>) -> Result<Saved, String> {
    let local = state.0.clone();
    background(move || {
        let conn = store::settings(&local.prefs).map_err(db_error)?;
        for _ in 0..2 {
            let identities = scopes();
            let scope = store::scope_key(&identities);
            let prefs = store::read_prefs(&conn, &scope).map_err(db_error)?;
            let flags = store::read_flags(&conn, &scope).map_err(db_error)?;
            if identities == scopes() {
                local.chat_runs.observe_scope(&scope);
                let watch_scope_interrupted = activity::observe_scope(&local, &identities);
                return Ok(Saved {
                    prefs,
                    flags,
                    quick: local.quick,
                    scope,
                    chat_available: chat::available(&identities),
                    watch_scope_interrupted,
                });
            }
        }
        Err("The active profile changed. Reload settings.".into())
    })
    .await
}
#[tauri::command]
async fn save_state(state: State<'_, Backend>, scope: String, prefs: String) -> Result<(), String> {
    let local = state.0.clone();
    background(move || {
        if prefs.len() > 512 * 1024
            || !serde_json::from_str::<serde_json::Value>(&prefs).is_ok_and(|v| v.is_object())
        {
            return Err("Settings must be a JSON object smaller than 512 KiB.".into());
        }
        if scope != store::scope_key(&scopes()) {
            return Err("The active profile changed. Reload settings.".into());
        }
        let conn = store::settings(&local.prefs).map_err(db_error)?;
        store::write_prefs(&conn, &scope, &prefs).map_err(db_error)
    })
    .await
}
#[tauri::command]
async fn set_thread_flag(
    state: State<'_, Backend>,
    scope: String,
    key: String,
    comment: Option<String>,
) -> Result<(), String> {
    let local = state.0.clone();
    background(move || {
        if comment
            .as_ref()
            .is_some_and(|s| s.encode_utf16().count() > 1000)
        {
            return Err("Keep the comment within 1,000 characters.".into());
        }
        let current = scopes();
        if scope != store::scope_key(&current) {
            return Err("The active profile changed. Reload settings.".into());
        }
        let access = cache::Access::acquire(&local.index, false)?;
        let index = access.open()?;
        if !store::has_thread(&index, &current, &key).map_err(db_error)? {
            return Err("This conversation is unavailable in the active profile.".into());
        }
        let conn = store::settings(&local.prefs).map_err(db_error)?;
        store::write_flag(&conn, &scope, &key, comment.as_deref()).map_err(db_error)
    })
    .await
}
#[tauri::command]
async fn vault_hubs(scope: String, root: String) -> Result<Vec<String>, String> {
    background(move || vault::guarded(&scope, scopes, || vault::hubs(Path::new(&root)))).await
}

#[tauri::command]
async fn vault_brief(scope: String, root: String, hub: String) -> Result<vault::Brief, String> {
    background(move || vault::guarded(&scope, scopes, || vault::brief(Path::new(&root), &hub)))
        .await
}

#[tauri::command]
async fn dashboard(state: State<'_, Backend>, query: Query) -> Result<Page, String> {
    query.validate()?;
    let local = state.0.clone();
    background(move || {
        let current = dashboard_scopes(&local);
        let access = cache::Access::acquire(&local.index, false)?;
        let c = access.open()?;
        if query
            .scope
            .as_ref()
            .is_some_and(|s| s != &store::scope_key(&current))
        {
            return Ok(store::changed_page(&current));
        }
        let mut p = store::page(&c, &current, &query).map_err(db_error)?;
        if matches!(query.mode.as_str(), "map" | "search" | "desk") {
            let prefs = store::settings(&local.prefs).map_err(db_error)?;
            p.noted = store::project_notes::saved(&prefs, &p.scope).map_err(db_error)?;
        }
        let after = dashboard_scopes(&local);
        if current != after {
            return Ok(store::changed_page(&after));
        }
        Ok(p)
    })
    .await
}
#[tauri::command]
async fn refresh(
    state: State<'_, Backend>,
    rebuild: bool,
    changed: Option<Vec<String>>,
) -> Result<(), String> {
    let local = state.0.clone();
    background(move || {
        // Coalesce visibility and watcher events. Explicit rebuild waits for
        // an in-flight refresh so it actually completes before returning.
        let _guard = if rebuild {
            local
                .refreshing
                .lock()
                .map_err(|_| "Refresh was interrupted.")?
        } else {
            match local.refreshing.try_lock() {
                Ok(g) => g,
                Err(std::sync::TryLockError::WouldBlock) => return Ok(()),
                Err(_) => return Err("Refresh was interrupted.".into()),
            }
        };
        let ids = scopes();
        let access = cache::Access::acquire(&local.index, rebuild)?;
        let mut c = access.open()?;
        for (&provider, id) in PROVIDERS.iter().zip(&ids) {
            if !rebuild
                && changed
                    .as_ref()
                    .is_some_and(|names| !names.iter().any(|s| s == provider))
            {
                continue;
            }
            let Some(scope) = id else { continue };
            let scanned = providers::scan(provider, scope);
            if providers::scope(provider).as_ref() != Ok(scope) {
                continue;
            }
            match scanned {
                Ok(snapshot) => {
                    if store::replace(&mut c, provider, scope, &snapshot, rebuild).is_err() {
                        store::stale(
                            &c,
                            provider,
                            scope,
                            "Metadata could not be indexed. Try refreshing.",
                        )
                        .map_err(db_error)?;
                    }
                }
                Err(message) => store::stale(&c, provider, scope, &message).map_err(db_error)?,
            }
        }
        observe(&local, &scopes());
        Ok(())
    })
    .await
}
#[tauri::command]
async fn open_thread(state: State<'_, Backend>, key: String) -> Result<Option<String>, String> {
    let local = state.0.clone();
    background(move || {
        if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Unknown conversation.".into());
        }
        let access = cache::Access::acquire(&local.index, false)?;
        let c = access.open()?;
        let (provider, scope, id) = store::resolve(&c, &scopes(), &key)
            .map_err(db_error)?
            .ok_or("This conversation is unavailable in the active profile.")?;
        providers::open(&provider, &scope, &id)
    })
    .await
}
#[tauri::command]
async fn clear_cache(state: State<'_, Backend>) -> Result<(), String> {
    let local = state.0.clone();
    background(move || {
        let _guard = local
            .refreshing
            .lock()
            .map_err(|_| "Cache maintenance was interrupted.")?;
        let mut reader = local
            .map_reader
            .lock()
            .map_err(|_| "Map activity is unavailable.")?;
        cache::Access::acquire(&local.index, true)?.clear()?;
        *reader = Default::default();
        activity::clear_watches(&local);
        Ok(())
    })
    .await
}
// Only the main editor can defer an actual native close. The webview can
// acknowledge that request once, never initiate a close with this command.
#[derive(Default)]
struct NoteClose {
    armed: bool,
    ticket: u32,
    pending_quit: Option<bool>,
}
impl NoteClose {
    fn request(&mut self, quit: bool) -> Option<u32> {
        if !self.armed {
            return None;
        }
        if let Some(pending) = &mut self.pending_quit {
            *pending |= quit;
        } else {
            self.ticket = self.ticket.wrapping_add(1);
            self.pending_quit = Some(quit);
        }
        Some(self.ticket)
    }
    fn finish(&mut self, ticket: u32, saved: bool) -> Option<bool> {
        if self.ticket != ticket {
            return None;
        }
        let quit = self.pending_quit.take()?;
        if !saved {
            return None;
        }
        self.armed = false;
        Some(quit)
    }
}
fn defer_note_close(app: &AppHandle, quit: bool) -> bool {
    let Some(state) = app.try_state::<Backend>() else {
        return false;
    };
    let Ok(mut guard) = state.0.note_close.lock() else {
        return false;
    };
    let Some(ticket) = guard.request(quit) else {
        return false;
    };
    drop(guard);
    if app.emit_to("main", "project-note-close", ticket).is_err() {
        if let Ok(mut guard) = state.0.note_close.lock() {
            guard.finish(ticket, false);
        }
    }
    true
}
#[tauri::command]
fn guard_project_note(
    window: tauri::WebviewWindow,
    state: State<'_, Backend>,
    active: bool,
) -> Result<(), ()> {
    if window.label() != "main" || state.0.quick {
        return Err(());
    }
    let mut guard = state.0.note_close.lock().map_err(|_| ())?;
    guard.armed = active;
    if !active {
        guard.pending_quit = None;
    }
    Ok(())
}
#[tauri::command]
async fn finish_note_close(
    window: tauri::WebviewWindow,
    state: State<'_, Backend>,
    ticket: u32,
    saved: bool,
) -> Result<bool, ()> {
    if window.label() != "main" {
        return Err(());
    }
    let action = state
        .0
        .note_close
        .lock()
        .map_err(|_| ())?
        .finish(ticket, saved);
    match action {
        None => return Ok(false),
        Some(true) => window.app_handle().exit(0),
        Some(false) => {
            if window.destroy().is_err() {
                state.0.note_close.lock().map_err(|_| ())?.armed = true;
                return Err(());
            }
        }
    }
    Ok(true)
}

#[cfg(test)]
#[test]
fn note_close_requires_a_current_request_and_successful_flush() {
    let mut guard = NoteClose::default();
    assert_eq!(guard.request(true), None);
    guard.armed = true;
    assert_eq!(guard.finish(0, true), None);
    let ticket = guard.request(false).unwrap();
    assert_eq!(guard.finish(ticket, false), None);
    assert!(guard.armed);
    let retry = guard.request(false).unwrap();
    assert_ne!(ticket, retry);
    assert_eq!(guard.request(true), Some(retry));
    assert_eq!(guard.finish(ticket, true), None);
    assert_eq!(guard.finish(retry, true), Some(true));
    assert_eq!(guard.finish(retry, true), None);
    assert_eq!(guard.request(true), None);
    guard.armed = true;
    let close = guard.request(false).unwrap();
    assert_eq!(guard.finish(close, true), Some(false));
}

#[tauri::command]
fn close_launcher(app: AppHandle, state: State<'_, Backend>) {
    if state.0.quick {
        app.exit(0);
    }
}
fn main() {
    let result = tauri::Builder::default()
        .setup(|app| {
            let dir = app.path().app_local_data_dir()?;
            let state = make_backend(&dir, app.handle().clone())?;
            app.manage(state);
            let window = app
                .get_webview_window("main")
                .ok_or("The dashboard window is unavailable.")?;
            window.show()?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" && defer_note_close(window.app_handle(), false) {
                    api.prevent_close();
                }
            }
            if matches!(event, tauri::WindowEvent::Destroyed) && window.label() == "main" {
                if let Some(state) = window.try_state::<Backend>() {
                    state.0.chat_runs.shutdown();
                    activity::clear_watches(&state.0);
                }
            }
            if let tauri::WindowEvent::Focused(focused) = event {
                if let Some(state) = window.try_state::<Backend>() {
                    state.0.focused.store(*focused, Ordering::Release);
                    if !focused {
                        if let Ok(mut slot) = state.0.watchers.lock() {
                            *slot = None;
                        }
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            load_state,
            save_state,
            set_thread_flag,
            store::project_notes::project_note,
            chat::project::project_preview,
            chat::project::project_review,
            chat::project::project_send,
            guard_project_note,
            finish_note_close,
            dashboard,
            vault_hubs,
            vault_brief,
            refresh,
            clear_cache,
            open_thread,
            activity::map_activity,
            activity::watch_map,
            close_launcher,
            chat::chat_agents,
            chat::chat_list,
            chat::chat_get,
            chat::chat_archive,
            chat::chat_send,
            chat::side::chat_side,
            chat::chat_cancel
        ])
        .build(tauri::generate_context!())
        .map(|app| {
            app.run(|handle, event| {
                if let tauri::RunEvent::ExitRequested { api, .. } = &event {
                    if defer_note_close(handle, true) {
                        api.prevent_exit();
                        return;
                    }
                }
                if matches!(
                    event,
                    tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit
                ) {
                    if let Some(state) = handle.try_state::<Backend>() {
                        state.0.chat_runs.shutdown();
                    }
                }
            })
        });
    if result.is_err() {
        eprintln!("Code Stack could not start its local dashboard.");
        std::process::exit(1);
    }
}
