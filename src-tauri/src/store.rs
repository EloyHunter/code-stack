use crate::providers::{Snapshot, PROVIDERS};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub type Scopes = [Option<String>; 2];
pub type DbResult<T> = rusqlite::Result<T>;
#[path = "project_context.rs"]
pub(crate) mod project_context;
#[path = "project_notes.rs"]
pub(crate) mod project_notes;
#[path = "query.rs"]
mod query;
pub use query::page;
#[cfg(test)]
#[path = "core_tests.rs"]
mod tests;
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

pub fn key(parts: &[&str]) -> String {
    let mut h = Sha256::new();
    for s in parts {
        h.update((s.len() as u64).to_be_bytes());
        h.update(s.as_bytes());
    }
    format!("{:x}", h.finalize())
}
pub fn scope_key(scopes: &Scopes) -> String {
    key(&[
        "workspace",
        scopes[0].as_deref().unwrap_or(""),
        scopes[1].as_deref().unwrap_or(""),
    ])
}

pub(crate) fn connect(path: &Path) -> DbResult<Connection> {
    let path = crate::cache::database_path(path)
        .map_err(|_| rusqlite::Error::InvalidPath(path.to_owned()))?;
    let c = Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::default() | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    c.busy_timeout(Duration::from_secs(3))?;
    c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA temp_store=MEMORY;")?;
    Ok(c)
}

// Version 3 adds relationships and activity days. Version 4 adds scheduled tasks
// and side chats.
const SCHEMA: u32 = 4;

/// Adds the local calendar day of each conversation's latest activity. Days from
/// earlier scans stay, so later work does not remove a conversation from them.
fn record_days(c: &Connection) -> DbResult<()> {
    // IGNORE also skips a timestamp that SQLite cannot express as a date.
    c.execute(
        "INSERT OR IGNORE INTO activity
         SELECT k,date(updated/1000,'unixepoch','localtime') FROM threads",
        [],
    )?;
    Ok(())
}

pub fn database(path: &Path) -> DbResult<Connection> {
    // macOS v1 indexes can contain volume identities verified by the old scanner.
    let root_format = if cfg!(target_os = "macos") { 2 } else { 1 };
    let mut c = connect(path)?;
    c.execute_batch("
    CREATE TABLE IF NOT EXISTS projects(k TEXT PRIMARY KEY,provider TEXT NOT NULL,scope TEXT NOT NULL,name TEXT NOT NULL,
        path TEXT NOT NULL, section TEXT NOT NULL, pinned INTEGER NOT NULL, roots TEXT NOT NULL, unfiled INTEGER NOT NULL);
    CREATE INDEX IF NOT EXISTS source_projects ON projects(provider,scope);
    CREATE TABLE IF NOT EXISTS threads(k TEXT UNIQUE NOT NULL, native TEXT NOT NULL, p TEXT NOT NULL REFERENCES projects(k) ON DELETE CASCADE,
        title TEXT NOT NULL,cwd TEXT NOT NULL,branch TEXT NOT NULL,updated INTEGER NOT NULL,archived INTEGER NOT NULL,
        pinned INTEGER NOT NULL,section TEXT NOT NULL,hay TEXT NOT NULL);
    CREATE INDEX IF NOT EXISTS project_history ON threads(p,archived,updated DESC,k);
    CREATE TABLE IF NOT EXISTS revisions(provider TEXT NOT NULL,scope TEXT NOT NULL,fingerprint BLOB NOT NULL,PRIMARY KEY(provider,scope));
    CREATE VIRTUAL TABLE IF NOT EXISTS words USING fts5(title,project,branch,path,tokenize='unicode61',prefix='2 3');
    CREATE TRIGGER IF NOT EXISTS drop_words AFTER DELETE ON threads BEGIN DELETE FROM words WHERE rowid=old.rowid; END;
    CREATE TABLE IF NOT EXISTS sources(provider TEXT NOT NULL,scope TEXT NOT NULL,state TEXT NOT NULL,message TEXT NOT NULL,
        updated INTEGER NOT NULL,projects INTEGER NOT NULL,threads INTEGER NOT NULL,PRIMARY KEY(provider,scope));
    CREATE TABLE IF NOT EXISTS links(parent TEXT NOT NULL REFERENCES threads(k) ON DELETE CASCADE,
        child TEXT NOT NULL REFERENCES threads(k) ON DELETE CASCADE,kind TEXT NOT NULL,PRIMARY KEY(parent,child)) WITHOUT ROWID;
    CREATE INDEX IF NOT EXISTS link_children ON links(child);
    CREATE TABLE IF NOT EXISTS schedules(k TEXT PRIMARY KEY,parent TEXT NOT NULL REFERENCES threads(k) ON DELETE CASCADE,
        name TEXT NOT NULL) WITHOUT ROWID;
    CREATE INDEX IF NOT EXISTS schedule_parents ON schedules(parent);
    CREATE TABLE IF NOT EXISTS runs(k TEXT PRIMARY KEY REFERENCES threads(k) ON DELETE CASCADE,
        schedule TEXT NOT NULL REFERENCES schedules(k) ON DELETE CASCADE) WITHOUT ROWID;
    CREATE INDEX IF NOT EXISTS schedule_runs ON runs(schedule);
    -- No reference to threads: reindexing replaces those rows and must keep the days.
    CREATE TABLE IF NOT EXISTS activity(k TEXT NOT NULL,day TEXT NOT NULL,PRIMARY KEY(k,day)) WITHOUT ROWID;")?;
    if c.pragma_query_value(None, "user_version", |r| r.get::<_, u32>(0))? < SCHEMA {
        let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let version = tx.pragma_query_value(None, "user_version", |r| r.get::<_, u32>(0))?;
        if version < root_format {
            // Keep native rows while waiting for fresh membership evidence.
            tx.execute_batch("UPDATE projects SET roots='[]'")?;
        }
        if version < SCHEMA {
            // The next scan must read relationships from otherwise unchanged sources.
            tx.execute_batch("DELETE FROM revisions")?;
            record_days(&tx)?;
            tx.pragma_update(None, "user_version", SCHEMA)?;
        }
        tx.commit()?;
    }
    Ok(c)
}
pub fn settings(path: &Path) -> DbResult<Connection> {
    let c = connect(path)?;
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS prefs(scope TEXT PRIMARY KEY, data TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS thread_flags(
            scope TEXT NOT NULL, k TEXT NOT NULL, comment TEXT NOT NULL,
            PRIMARY KEY(scope,k)) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS project_notes(
            scope TEXT NOT NULL, id TEXT NOT NULL, membership TEXT NOT NULL,
            text TEXT NOT NULL, revision INTEGER NOT NULL, updated INTEGER NOT NULL,
            PRIMARY KEY(scope,id)) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS project_note_members(
            scope TEXT NOT NULL, member TEXT NOT NULL, note TEXT NOT NULL, active INTEGER NOT NULL,
            PRIMARY KEY(scope,member,note),
            FOREIGN KEY(scope,note) REFERENCES project_notes(scope,id)) WITHOUT ROWID;
         CREATE UNIQUE INDEX IF NOT EXISTS active_note ON project_note_members(scope,member) WHERE active=1;
         CREATE INDEX IF NOT EXISTS note_owners ON project_note_members(scope,note,active);",
    )?;
    Ok(c)
}
pub fn read_prefs(c: &Connection, scope: &str) -> DbResult<String> {
    Ok(
        c.query_row("SELECT data FROM prefs WHERE scope=?1", [scope], |r| {
            r.get(0)
        })
        .optional()?
        .unwrap_or_else(|| "{}".into()),
    )
}
pub fn write_prefs(c: &Connection, scope: &str, data: &str) -> DbResult<()> {
    c.execute(
        "INSERT INTO prefs VALUES (?1,?2) ON CONFLICT(scope) DO UPDATE SET data=excluded.data",
        params![scope, data],
    )?;
    Ok(())
}

// Store each flag separately so ordinary preference writes and index rebuilds
// cannot overwrite comments. An empty string is a flag without a comment.
pub fn read_flags(c: &Connection, scope: &str) -> DbResult<BTreeMap<String, String>> {
    let mut stmt = c.prepare("SELECT k,comment FROM thread_flags WHERE scope=?1")?;
    let rows = stmt.query_map([scope], |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.collect()
}

pub fn write_flag(c: &Connection, scope: &str, key: &str, comment: Option<&str>) -> DbResult<()> {
    if let Some(text) = comment {
        c.execute(
            "INSERT INTO thread_flags(scope,k,comment) VALUES (?1,?2,?3)
             ON CONFLICT(scope,k) DO UPDATE SET comment=excluded.comment",
            params![scope, key, text],
        )?;
    } else {
        c.execute(
            "DELETE FROM thread_flags WHERE scope=?1 AND k=?2",
            params![scope, key],
        )?;
    }
    Ok(())
}

pub fn has_thread(c: &Connection, scopes: &Scopes, key: &str) -> DbResult<bool> {
    // Unlike opening a conversation, local organization also works in Archive.
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM threads t JOIN projects p ON p.k=t.p WHERE t.k=?1
         AND ((p.provider='codex' AND p.scope=?2) OR (p.provider='claude' AND p.scope=?3)))",
        params![key, scopes[0], scopes[1]],
        |r| r.get(0),
    )
}

fn verified_root(s: &str) -> Option<String> {
    let path = Path::new(s);
    if !path.is_absolute() {
        return None;
    }
    #[cfg(any(windows, target_os = "macos"))]
    let path = crate::providers::real_dir(path).ok()?;
    #[cfg(not(any(windows, target_os = "macos")))]
    let path = std::fs::canonicalize(path).ok()?;
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_dir() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(format!("{}:{}", meta.dev(), meta.ino()))
    }
    #[cfg(not(unix))]
    {
        Some(path.to_str()?.to_owned())
    }
}

// Keep the previous transaction intact on any malformed, duplicate or partial input.
pub fn replace(
    c: &mut Connection,
    provider: &str,
    scope: &str,
    s: &Snapshot,
    rebuild: bool,
) -> DbResult<()> {
    let mut canon = HashMap::new();
    let mut digest = Sha256::new();
    // Frame every collection and field separately. Include locally resolved
    // roots because a missing drive can reappear without a provider edit.
    let mut add = |s: &str| {
        digest.update((s.len() as u64).to_be_bytes());
        digest.update(s.as_bytes());
    };
    add("complete-root-inventory-v3");
    add(&s.projects.len().to_string());
    for p in &s.projects {
        for field in [&p.id, &p.name, &p.section] {
            add(field);
        }
        add(if p.pinned { "1" } else { "0" });
        add(&p.roots.len().to_string());
        for path in &p.roots {
            add(path);
            let root = canon
                .entry(path.clone())
                .or_insert_with(|| verified_root(path));
            add(root.as_deref().unwrap_or(""));
        }
    }
    add(&s.threads.len().to_string());
    for t in &s.threads {
        for field in [&t.id, &t.title, &t.cwd, &t.origin, &t.branch, &t.section] {
            add(field);
        }
        add(t.project.as_deref().unwrap_or(""));
        add(&t.updated.to_string());
        add(if t.archived { "1" } else { "0" });
        add(if t.pinned { "1" } else { "0" });
    }
    add(&s.links.len().to_string());
    for l in &s.links {
        for field in [l.parent.as_str(), l.child.as_str(), l.kind] {
            add(field);
        }
    }
    add(&s.schedules.len().to_string());
    for schedule in &s.schedules {
        for field in [&schedule.id, &schedule.name, &schedule.parent] {
            add(field);
        }
        add(&schedule.runs.len().to_string());
        for run in &schedule.runs {
            add(run);
        }
    }
    let fingerprint = digest.finalize().to_vec();
    let tx = c.transaction()?;
    if !rebuild
        && tx
            .query_row(
                "SELECT fingerprint FROM revisions WHERE provider=?1 AND scope=?2",
                params![provider, scope],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .optional()?
            .as_ref()
            == Some(&fingerprint)
    {
        tx.execute(
            "UPDATE sources SET state='ready',message=?3,updated=?4 WHERE provider=?1 AND scope=?2",
            params![provider, scope, s.note, now()],
        )?;
        return tx.commit();
    }
    tx.execute(
        "DELETE FROM projects WHERE provider=?1 AND scope=?2",
        params![provider, scope],
    )?;
    let mut project_data = HashMap::new();
    let unfiled = key(&[provider, scope, "unfiled"]);
    for p in &s.projects {
        let k = key(&[provider, scope, "project", &p.id]);
        let mut known = BTreeSet::new();
        for raw in &p.roots {
            if let Some(Some(root)) = canon.get(raw) {
                known.insert(root.as_str());
            } else {
                // Keep resolved identities as ambiguity evidence for other
                // projects. The sentinel disqualifies this project itself.
                known.insert("");
            }
        }
        let path = p.roots.first().map(String::as_str).unwrap_or("");
        tx.execute(
            "INSERT INTO projects VALUES (?1,?2,?3,?4,?5,?6,?7,?8,0)",
            params![
                k,
                provider,
                scope,
                p.name,
                path,
                p.section,
                p.pinned,
                serde_json::to_string(&known).unwrap_or_default()
            ],
        )?;
        project_data.insert(p.id.as_str(), (k, p.name.as_str(), p.roots.join(" ")));
    }
    for t in &s.threads {
        // None means the provider has not established a project. The adapter owns
        // inference, including explicit no-project and ambiguous assignments.
        let owning = t
            .project
            .as_ref()
            .and_then(|id| project_data.get(id.as_str()));
        let (project, name, paths) = if let Some((k, n, p)) = owning {
            (k.as_str(), *n, p.as_str())
        } else {
            tx.execute(
                "INSERT OR IGNORE INTO projects VALUES (?1,?2,?3,'Unfiled','','',0,'[]',1)",
                params![unfiled, provider, scope],
            )?;
            (unfiled.as_str(), "Unfiled", "")
        };
        let k = key(&[provider, scope, "thread", &t.id]);
        let paths = format!("{} {} {}", paths, t.cwd, t.origin);
        let hay = format!("{} {} {} {}", t.title, name, t.branch, paths).to_lowercase();
        tx.execute(
            "INSERT INTO threads VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![
                k, t.id, project, t.title, t.cwd, t.branch, t.updated, t.archived, t.pinned,
                t.section, hay
            ],
        )?;
        tx.execute(
            "INSERT INTO words(rowid,title,project,branch,path) VALUES (?1,?2,?3,?4,?5)",
            params![tx.last_insert_rowid(), t.title, name, t.branch, paths],
        )?;
    }
    let indexed: HashSet<_> = s.threads.iter().map(|t| t.id.as_str()).collect();
    for l in &s.links {
        let (parent, child) = (l.parent.as_str(), l.child.as_str());
        if parent == child || !indexed.contains(parent) || !indexed.contains(child) {
            continue;
        }
        tx.execute(
            "INSERT OR IGNORE INTO links VALUES (?1,?2,?3)",
            params![
                key(&[provider, scope, "thread", parent]),
                key(&[provider, scope, "thread", child]),
                l.kind
            ],
        )?;
    }
    for schedule in &s.schedules {
        if !indexed.contains(schedule.parent.as_str()) {
            continue;
        }
        let k = key(&[provider, scope, "schedule", &schedule.id]);
        let parent = key(&[provider, scope, "thread", &schedule.parent]);
        tx.execute(
            "INSERT INTO schedules VALUES (?1,?2,?3)",
            params![k, parent, schedule.name],
        )?;
        for run in &schedule.runs {
            if *run != schedule.parent && indexed.contains(run.as_str()) {
                tx.execute(
                    "INSERT OR IGNORE INTO runs VALUES (?1,?2)",
                    params![key(&[provider, scope, "thread", run]), k],
                )?;
            }
        }
    }
    record_days(&tx)?;
    tx.execute(
        "INSERT OR REPLACE INTO sources VALUES (?1,?2,'ready',?3,?4,?5,?6)",
        params![
            provider,
            scope,
            s.note,
            now(),
            s.projects.len(),
            s.threads.len()
        ],
    )?;
    tx.execute(
        "INSERT OR REPLACE INTO revisions VALUES (?1,?2,?3)",
        params![provider, scope, fingerprint],
    )?;
    tx.commit()
}
pub fn stale(c: &Connection, provider: &str, scope: &str, message: &str) -> DbResult<()> {
    c.execute("INSERT INTO sources VALUES (?1,?2,'unavailable',?3,0,0,0)
    ON CONFLICT(provider,scope) DO UPDATE SET state=CASE WHEN sources.updated>0 THEN 'stale' ELSE 'unavailable' END,message=excluded.message",
        params![provider,scope,message])?;
    Ok(())
}
pub fn resolve(
    c: &Connection,
    scopes: &Scopes,
    k: &str,
) -> DbResult<Option<(String, String, String)>> {
    Ok(resolve_activity(c, scopes, k)?.map(|(provider, scope, id, _)| (provider, scope, id)))
}

pub fn resolve_activity(
    c: &Connection,
    scopes: &Scopes,
    k: &str,
) -> DbResult<Option<(String, String, String, i64)>> {
    c.query_row("SELECT p.provider,p.scope,t.native,t.updated FROM threads t JOIN projects p ON p.k=t.p WHERE t.k=?1 AND NOT t.archived
        AND ((p.provider='codex' AND p.scope=?2) OR (p.provider='claude' AND p.scope=?3))",params![k,scopes[0],scopes[1]],
        |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()
}

#[derive(Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Org {
    pins: HashSet<String>,
    hidden: HashSet<String>,
    aliases: HashMap<String, String>,
    tags: HashMap<String, Vec<String>>,
    recent: Vec<String>,
    groups: BTreeMap<String, String>,
    split: HashSet<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Query {
    text: String,
    pub(crate) mode: String,
    provider: String,
    days: i64,
    project: String,
    section: String,
    tag: String,
    sort: String,
    expanded: Vec<String>,
    all: Vec<String>,
    limit: usize,
    by_app: bool,
    /// Calendar range of the map: today, yesterday, 3days, week or month.
    #[serde(default)]
    range: String,
    pub org: Org,
    #[serde(default)]
    pub scope: Option<String>,
}
impl Query {
    pub fn validate(&self) -> Result<(), String> {
        if self.text.len() > 4096
            || self.text.split_whitespace().count() > 64
            || self.text.contains('\0')
        {
            return Err("Use a shorter search of up to 64 words.".into());
        }
        Ok(())
    }
}
#[derive(Serialize)]
pub struct Status {
    provider: String,
    state: String,
    message: String,
    updated: i64,
    projects: usize,
    threads: usize,
}
#[derive(Serialize)]
pub struct Choice {
    key: String,
    name: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    key: String,
    title: String,
    project: String,
    project_key: String,
    provider: String,
    branch: String,
    path: String,
    updated: i64,
    archived: bool,
    pinned: bool,
    reason: String,
    section: String,
}
#[derive(Default, Serialize)]
pub struct ProjectRow {
    key: String,
    name: String,
    path: String,
    apps: BTreeSet<String>,
    members: Vec<String>,
    count: usize,
    updated: i64,
    pinned: bool,
    threads: Vec<Row>,
}
#[derive(Serialize)]
pub struct MapLink {
    parent: String,
    child: String,
    kind: String,
}
/// A scheduled task with runs in the range and a visible parent.
#[derive(Serialize)]
pub struct MapSchedule {
    key: String,
    name: String,
    parent: String,
    count: usize,
    /// The runs present in the results, most recent first.
    runs: Vec<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapData {
    links: Vec<MapLink>,
    schedules: Vec<MapSchedule>,
    /// Connected conversations without activity in the range.
    faded: Vec<String>,
    omitted_connected: usize,
}
#[derive(Serialize)]
pub struct Page {
    projects: Vec<ProjectRow>,
    results: Vec<Row>,
    total: usize,
    choices: Vec<Choice>,
    sections: BTreeSet<String>,
    sources: Vec<Status>,
    map: Option<MapData>,
    pub scope: String,
    notes: HashMap<String, String>,
    pub noted: HashSet<String>,
}
pub fn changed_page(scopes: &Scopes) -> Page {
    Page {
        projects: vec![],
        results: vec![],
        total: 0,
        choices: vec![],
        sections: BTreeSet::new(),
        sources: vec![],
        map: None,
        scope: scope_key(scopes),
        notes: HashMap::new(),
        noted: HashSet::new(),
    }
}
struct ProjectInfo {
    k: String,
    unfiled: bool,
    provider: String,
    name: String,
    path: String,
    section: String,
    pinned: bool,
    roots: Vec<String>,
}
fn inventory(c: &Connection, scopes: &Scopes) -> DbResult<Vec<ProjectInfo>> {
    let mut stmt=c.prepare("SELECT k,provider,name,path,section,pinned,roots,unfiled FROM projects WHERE (provider='codex' AND scope=?1)
        OR (provider='claude' AND scope=?2) ORDER BY provider DESC,name COLLATE NOCASE,k")?;
    let rows = stmt.query_map(params![scopes[0], scopes[1]], |r| {
        Ok(ProjectInfo {
            k: r.get(0)?,
            provider: r.get(1)?,
            name: r.get(2)?,
            path: r.get(3)?,
            section: r.get(4)?,
            pinned: r.get(5)?,
            roots: serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_default(),
            unfiled: r.get(7)?,
        })
    })?;
    rows.collect()
}
fn grouping(items: &[ProjectInfo], org: &Org, by_app: bool) -> HashMap<String, String> {
    let mut group: HashMap<_, _> = items.iter().map(|p| (p.k.clone(), p.k.clone())).collect();
    if by_app {
        return group;
    }
    let mut roots: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut ambiguous = HashSet::new();
    for (i, p) in items.iter().enumerate() {
        for r in &p.roots {
            if r.is_empty() {
                ambiguous.insert(i);
                continue;
            }
            roots.entry(r).or_default().push(i);
        }
    }
    let mut matches = vec![BTreeSet::new(); items.len()];
    for refs in roots.values() {
        if refs.len() == 2 && items[refs[0]].provider != items[refs[1]].provider {
            matches[refs[0]].insert(refs[1]);
            matches[refs[1]].insert(refs[0]);
        } else if refs.len() > 1 {
            ambiguous.extend(refs.iter().copied());
        }
    }
    let manual: HashSet<_> = org.groups.iter().flat_map(|(a, b)| [a, b]).collect();
    for (i, p) in items.iter().enumerate() {
        if p.provider != "claude" || matches[i].len() != 1 {
            continue;
        }
        let j = *matches[i].first().unwrap();
        let peer = &items[j];
        if matches[j].len() == 1
            && ![i, j].iter().any(|x| ambiguous.contains(x))
            && ![&p.k, &peer.k]
                .iter()
                .any(|k| org.split.contains(*k) || manual.contains(*k))
        {
            group.insert(p.k.clone(), peer.k.clone());
        }
    }
    for p in items {
        let mut seen = HashSet::new();
        let mut dest = &p.k;
        while let Some(next) = org.groups.get(dest) {
            if !group.contains_key(next) || !seen.insert(dest) {
                dest = &p.k;
                break;
            }
            dest = next;
        }
        if dest != &p.k {
            group.insert(p.k.clone(), dest.clone());
        }
    }
    group
}
