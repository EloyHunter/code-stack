use super::*;
use rusqlite::{params, Connection, OpenFlags};
use serde::{de::IgnoredAny, Deserialize};
use std::time::Duration;

#[path = "activity_codex.rs"]
pub(super) mod activity;
#[path = "codex_sidebar.rs"]
mod sidebar;
pub(super) const HISTORY_DB: &str = "thread_history_1.sqlite";

pub(super) fn validate_sidecars(path: &Path, suffixes: &[&str]) -> ReadResult<()> {
    for &suffix in suffixes {
        let mut sidecar = path.as_os_str().to_os_string();
        sidecar.push(suffix);
        match local_metadata(Path::new(&sidecar)) {
            Ok(meta) if meta.is_file() => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Err(UNAVAILABLE.into()),
        }
    }
    Ok(())
}

fn db(path: &Path) -> ReadResult<Connection> {
    if !local_metadata(path).is_ok_and(|m| m.is_file()) {
        return Err(UNAVAILABLE.into());
    }
    validate_sidecars(path, &["-wal", "-shm", "-journal"])?;
    // Normal SQLite locking includes committed WAL frames. Immutable mode would
    // miss concurrent writes. Never open a live provider connection for writing.
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| UNAVAILABLE)?;
    conn.busy_timeout(Duration::from_millis(500))
        .map_err(|_| UNAVAILABLE)?;
    conn.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF; BEGIN DEFERRED")
        .map_err(|_| UNAVAILABLE)?;
    Ok(conn)
}

fn setting<T: DeserializeOwned>(db: &Connection, key: &str) -> ReadResult<T> {
    let mut statement = db
        .prepare("SELECT value FROM settings WHERE key=?1 LIMIT 2")
        .map_err(|_| INVALID)?;
    let mut rows = statement.query([key]).map_err(|_| INVALID)?;
    let raw: String = rows
        .next()
        .map_err(|_| INVALID)?
        .ok_or(INVALID)?
        .get(0)
        .map_err(|_| INVALID)?;
    if rows.next().map_err(|_| INVALID)?.is_some() {
        return Err(SCOPE.into());
    }
    serde_json::from_str(&raw).map_err(|_| INVALID.into())
}

struct Profile {
    key: String,
    account: String,
    member: String,
    state: Connection,
    global: Connection,
}

impl Profile {
    fn load(home: &Path) -> ReadResult<Self> {
        let state = db(&home.join("state_5.sqlite"))?;
        let global = db(&home.join(".codex-global-state.sqlite"))?;
        let sidebar: BTreeMap<String, IgnoredAny> = setting(&global, "chatgpt-sidebar-state-v2")?;
        let sections: BTreeMap<String, IgnoredAny> =
            setting(&global, "sidebar-custom-sections-v3")?;
        let account = sidebar.keys().next().ok_or(SCOPE)?.clone();
        if sidebar.len() != 1
            || sections.len() != 1
            || !sections.contains_key(&account)
            || !canonical_uuid(&account)
        {
            return Err(SCOPE.into());
        }
        let (account_count, other_account, member_count, member): (i64, i64, i64, Option<String>) =
            state
                .query_row(
                    "SELECT COUNT(DISTINCT creator_account_id),
                      COUNT(CASE WHEN creator_account_id != ?1 THEN 1 END),
                      COUNT(DISTINCT CASE WHEN creator_account_id = ?1 THEN creator_user_id END),
                      MIN(CASE WHEN creator_account_id = ?1 THEN creator_user_id END)
                   FROM threads WHERE source IN ('cli','vscode')",
                    [&account],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .map_err(|_| INVALID)?;
        let member = member.filter(|s| !s.is_empty()).ok_or(SCOPE)?;
        if account_count != 1 || other_account != 0 || member_count != 1 {
            return Err(SCOPE.into());
        }
        Ok(Self {
            key: identity("codex", home, &account, &member),
            account,
            member,
            state,
            global,
        })
    }
    fn require(&self, expected: &str) -> ReadResult<()> {
        if self.key != expected {
            return Err(CHANGED.into());
        }
        Ok(())
    }
}

pub(super) fn scope(home: &Path) -> ReadResult<String> {
    Ok(Profile::load(home)?.key)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LocalProject {
    id: String,
    name: String,
    root_paths: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Assignment {
    project_kind: String,
    project_id: String,
}

struct Catalog {
    projects: Vec<Project>,
    server_to_desktop: BTreeMap<String, String>,
    assignments: BTreeMap<String, Assignment>,
    hosts: BTreeMap<String, String>,
    projectless: BTreeSet<String>,
    pinned: BTreeSet<String>,
}

fn catalog(profile: &Profile, home: &Path) -> ReadResult<Catalog> {
    let local: BTreeMap<String, LocalProject> = setting(&profile.global, "local-projects")?;
    let mappings: BTreeMap<String, BTreeMap<String, String>> = setting(
        &profile.global,
        "app-server-project-id-by-legacy-project-id-by-host",
    )?;
    let host = format!("local:{}", home.to_str().ok_or(SCOPE)?);
    let mapping = mappings.get(&host).ok_or(SCOPE)?;
    let pins: BTreeSet<String> = setting(&profile.global, "pinned-project-ids")?;
    let mut projects = Vec::new();
    let mut server_to_desktop = BTreeMap::new();
    let mut name_query = profile
        .state
        .prepare("SELECT name FROM projects WHERE id=?1")
        .map_err(|_| INVALID)?;
    let mut root_query = profile
        .state
        .prepare("SELECT path FROM project_roots WHERE project_id=?1 ORDER BY position")
        .map_err(|_| INVALID)?;
    for (id, project) in local {
        // Other/remnant host entries cannot establish membership on this host.
        let Some(server) = mapping.get(&id) else {
            if mappings
                .iter()
                .any(|(other, ids)| other != &host && ids.contains_key(&id))
            {
                continue;
            }
            return Err(INVALID.into());
        };
        let name: String = name_query
            .query_row([server], |r| r.get(0))
            .map_err(|_| INVALID)?;
        let roots = root_query
            .query_map([server], |r| r.get::<_, String>(0))
            .map_err(|_| INVALID)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|_| INVALID)?;
        if project.id != id
            || name != project.name
            || roots != project.root_paths
            || server_to_desktop
                .insert(server.clone(), id.clone())
                .is_some()
        {
            return Err(INVALID.into());
        }
        projects.push(Project {
            pinned: pins.contains(&id),
            id,
            name,
            roots,
            section: String::new(),
        });
    }
    Ok(Catalog {
        projects,
        server_to_desktop,
        assignments: setting(&profile.global, "thread-project-assignments")?,
        hosts: setting(&profile.global, "thread-project-membership-host-ids")?,
        projectless: setting(&profile.global, "projectless-thread-ids")?,
        pinned: setting(&profile.global, "pinned-thread-ids")?,
    })
}

impl Catalog {
    fn membership(&self, id: &str, server: Option<&str>) -> Option<String> {
        if self.projectless.contains(id) {
            return None;
        }
        if let Some(assignment) = self.assignments.get(id) {
            return (assignment.project_kind == "local"
                && self.projects.iter().any(|p| p.id == assignment.project_id))
            .then(|| assignment.project_id.clone());
        }
        server.and_then(|s| self.server_to_desktop.get(s)).cloned()
    }
}

pub(super) fn rollout_present(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    // The explicit Open action checks the selected file, including an external
    // rollout. Automatic callers must resolve the parent through the scan guard.
    #[cfg(target_os = "macos")]
    let metadata = fs::symlink_metadata::<&Path>;
    #[cfg(not(target_os = "macos"))]
    let metadata = local_metadata;
    if metadata(path).is_ok_and(|m| m.is_file()) {
        return true;
    }
    let mut compressed = path.as_os_str().to_os_string();
    compressed.push(".zst");
    metadata(Path::new(&compressed)).is_ok_and(|m| m.is_file())
}

// None means the scan could not safely examine the rollout's directory.
fn rollout_present_on_scan(path: Option<&str>) -> Option<bool> {
    let Some(path) = path.map(Path::new).filter(|p| p.is_absolute()) else {
        return Some(false);
    };
    #[cfg(target_os = "macos")]
    let path = match scan_path::entry(path) {
        Ok(local) => local,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(false),
        Err(_) => return None,
    };
    Some(rollout_present(path.as_ref()))
}

// A missing or changed relationship table leaves the map without lines. It never
// fails the scan, because the conversations themselves are complete.
fn spawn_links(state: &Connection, threads: &[Thread]) -> Vec<Link> {
    let ids: BTreeSet<&str> = threads.iter().map(|t| t.id.as_str()).collect();
    let mut links = Vec::new();
    let sql = "SELECT parent_thread_id,child_thread_id FROM thread_spawn_edges ORDER BY 1,2";
    let Ok(mut statement) = state.prepare(sql) else {
        return links;
    };
    let Ok(mut rows) = statement.query([]) else {
        return links;
    };
    while let Ok(Some(row)) = rows.next() {
        let (Ok(parent), Ok(child)) = (row.get::<_, String>(0), row.get::<_, String>(1)) else {
            continue;
        };
        if ids.contains(parent.as_str()) && ids.contains(child.as_str()) {
            links.push(Link {
                parent,
                child,
                kind: "started",
            });
        }
    }
    links
}

const HISTORY: &str = "source IN ('cli','vscode') AND attached_thread_parent_id IS NULL
    AND (archived=1 OR (archived=0 AND length(preview)>0))";
const OWNED: &str = "creator_account_id=?1 AND creator_user_id=?2";

pub(super) fn scan(home: &Path, expected: &str) -> ReadResult<Snapshot> {
    let profile = Profile::load(home)?;
    profile.require(expected)?;
    let catalog = catalog(&profile, home)?;
    let unowned: i64 = profile.state.query_row(
        &format!("SELECT count(*) FROM threads WHERE {HISTORY} AND (creator_account_id IS NOT ?1 OR creator_user_id IS NOT ?2)"),
        params![profile.account, profile.member], |r| r.get(0)).map_err(|_| INVALID)?;
    let sql = format!(
        "SELECT t.id, t.name, t.cwd, t.git_branch,
        COALESCE(t.updated_at_ms,t.updated_at*1000,t.created_at_ms,t.created_at*1000),
        t.archived, t.project_id, s.name, t.rollout_path
        FROM threads t LEFT JOIN thread_sections s ON s.id=t.thread_section_id
        WHERE {HISTORY} AND {OWNED}"
    );
    let mut statement = profile.state.prepare(&sql).map_err(|_| INVALID)?;
    let mut rows = statement
        .query(params![profile.account, profile.member])
        .map_err(|_| INVALID)?;
    let mut threads = Vec::new();
    let mut unavailable = 0;
    let mut skipped = 0;
    while let Some(row) = rows.next().map_err(|_| INVALID)? {
        let id: String = row.get(0).map_err(|_| INVALID)?;
        if !canonical_uuid(&id) {
            return Err(INVALID.into());
        }
        if catalog.hosts.get(&id).is_some_and(|h| h != "local") {
            continue;
        }
        let rollout: Option<String> = row.get(8).map_err(|_| INVALID)?;
        match rollout_present_on_scan(rollout.as_deref()) {
            Some(true) => {}
            Some(false) => unavailable += 1,
            None => skipped += 1,
        }
        let optional = |index| {
            row.get::<_, Option<String>>(index)
                .map(|s| s.unwrap_or_default())
                .map_err(|_| INVALID)
        };
        let title = optional(1)?;
        let cwd = optional(2)?;
        threads.push(Thread {
            project: catalog.membership(&id, Some(&optional(6)?)),
            pinned: catalog.pinned.contains(&id),
            id,
            title: if title.trim().is_empty() {
                "Untitled conversation".into()
            } else {
                title
            },
            origin: cwd.clone(),
            cwd,
            branch: optional(3)?,
            updated: row.get(4).map_err(|_| INVALID)?,
            archived: row.get(5).map_err(|_| INVALID)?,
            section: optional(7)?,
        });
    }
    let availability = if cfg!(target_os = "macos") {
        format!("File checks found {unavailable} unavailable and skipped {skipped}.")
    } else {
        format!("{unavailable} conversation files are unavailable.")
    };
    let mut links = spawn_links(&profile.state, &threads);
    sidebar::extend(home, &profile.state, &threads, &mut links);
    Ok(Snapshot { projects: catalog.projects, threads, links, schedules: vec![], note: format!(
        "Profile identified from local sidebar and ownership metadata. {unowned} records lack verified ownership. {availability}") })
}

pub(super) fn check_open(home: &Path, expected: &str, id: &str) -> ReadResult<()> {
    use rusqlite::OptionalExtension;
    let profile = Profile::load(home)?;
    profile.require(expected)?;
    let hosts: BTreeMap<String, String> =
        setting(&profile.global, "thread-project-membership-host-ids")?;
    if hosts.get(id).is_some_and(|h| h != "local") {
        return Err(MISSING.into());
    }
    let row: Option<(bool, Option<String>)> = profile
        .state
        .query_row(
            &format!(
                "SELECT archived, rollout_path FROM threads WHERE {HISTORY} AND {OWNED} AND id=?3"
            ),
            params![profile.account, profile.member, id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|_| INVALID)?;
    let (archived, path) = row.ok_or(MISSING)?;
    if archived {
        return Err(ARCHIVED.into());
    }
    if !path
        .as_deref()
        .is_some_and(|p| rollout_present(Path::new(p)))
    {
        return Err(MISSING.into());
    }
    Ok(())
}
