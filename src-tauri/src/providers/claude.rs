use super::*;
use serde::{de::IgnoredAny, Deserialize};
use serde_json::Value;
use std::io::Read;

#[path = "activity_claude.rs"]
pub(super) mod activity;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Selector {
    last_known_account_uuid: String,
    last_active_org_uuid: String,
}

pub(super) struct Profile {
    pub(super) key: String,
    pub(super) dir: PathBuf,
    pair: String,
}

impl Profile {
    pub(super) fn load(home: &Path) -> ReadResult<Self> {
        let config: Selector = bounded_json(&home.join("config.json"), 8 << 20)?;
        let account = config.last_known_account_uuid;
        let org = config.last_active_org_uuid;
        if !canonical_uuid(&account) || !canonical_uuid(&org) {
            return Err(SCOPE.into());
        }
        let dir = home.join("claude-code-sessions").join(&account).join(&org);
        if real_dir(&dir)? != dir {
            return Err(SCOPE.into());
        }
        Ok(Self {
            key: identity("claude", home, &account, &org),
            dir,
            pair: format!("{account}/{org}"),
        })
    }
    fn require(&self, expected: &str) -> ReadResult<()> {
        if self.key != expected {
            return Err(CHANGED.into());
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct Desktop {
    preferences: Preferences,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Preferences {
    epitaxy_prefs: GroupScopes,
}
#[derive(Deserialize)]
struct GroupScopes {
    #[serde(rename = "dframe-group-scopes")]
    groups: BTreeMap<String, Value>,
    #[serde(rename = "dframe-code-sections")]
    sections: BTreeMap<String, Value>,
}
#[derive(Deserialize)]
struct Groups {
    groups: Vec<Group>,
    assignments: BTreeMap<String, String>,
}
#[derive(Deserialize)]
struct Group {
    id: String,
    name: String,
    mode: String,
}
#[derive(Deserialize)]
struct Sections {
    sections: Vec<Section>,
}
#[derive(Deserialize)]
struct Section {
    id: String,
    kind: String,
    name: Option<String>,
    #[serde(default)]
    members: Vec<Value>,
}
struct Catalog {
    projects: BTreeMap<String, Project>,
    assignments: BTreeMap<String, String>,
    manual: BTreeMap<String, String>,
    unknown_members: usize,
}

fn catalog(home: &Path, pair: &str) -> ReadResult<Catalog> {
    let prefs: Desktop = bounded_json(&home.join("claude_desktop_config.json"), 64 << 20)?;
    let mut scopes = prefs.preferences.epitaxy_prefs;
    let groups: Groups =
        serde_json::from_value(scopes.groups.remove(pair).ok_or(SCOPE)?).map_err(|_| INVALID)?;
    let sections: Sections =
        serde_json::from_value(scopes.sections.remove(pair).ok_or(SCOPE)?).map_err(|_| INVALID)?;
    let mut projects = BTreeMap::new();
    for g in groups.groups.into_iter().filter(|g| g.mode == "code") {
        if g.id.is_empty() || g.name.trim().is_empty() || projects.contains_key(&g.id) {
            return Err(INVALID.into());
        }
        projects.insert(
            g.id.clone(),
            Project {
                id: g.id,
                name: g.name,
                roots: vec![],
                section: String::new(),
                pinned: false,
            },
        );
    }
    let mut manual = BTreeMap::new();
    let mut unknown_members = 0;
    for section in sections.sections.into_iter().filter(|s| s.kind == "manual") {
        let name = section
            .name
            .filter(|s| !s.trim().is_empty())
            .ok_or(INVALID)?;
        if section.id.is_empty() {
            return Err(INVALID.into());
        }
        let p = projects
            .entry(section.id.clone())
            .or_insert_with(|| Project {
                id: section.id.clone(),
                name: name.clone(),
                roots: vec![],
                section: String::new(),
                pinned: false,
            });
        p.section = name;
        for member in section.members {
            let Some(id) = member
                .as_str()
                .map(|s| s.strip_prefix("code:").unwrap_or(s))
                .filter(|s| s.strip_prefix("local_").is_some_and(canonical_uuid))
            else {
                unknown_members += 1;
                continue;
            };
            if manual.insert(id.to_owned(), section.id.clone()).is_some() {
                return Err(INVALID.into());
            }
        }
    }
    Ok(Catalog {
        projects,
        assignments: groups.assignments,
        manual,
        unknown_members,
    })
}

// Only these fields enter memory from a session record. Serde skips unknown
// values, including any transcript, CLI tool state, or fork payload. Relationship
// fields keep only the referenced session ID, and an unexpected shape is ignored.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Session {
    session_id: String,
    title: Option<String>,
    last_activity_at: Option<i64>,
    created_at: i64,
    is_archived: bool,
    #[serde(default)]
    is_starred: bool,
    cwd: String,
    origin_cwd: Option<String>,
    worktree_path: Option<String>,
    git_branch: Option<String>,
    branch: Option<String>,
    cli_session_id: Option<Loose<String>>,
    spawned_from: Option<Loose<SpawnedFrom>>,
    forked_from_session_id: Option<Loose<String>>,
    scheduled_task_id: Option<Loose<String>>,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Loose<T> {
    Known(T),
    Other(#[allow(dead_code)] IgnoredAny),
}
impl<T> Loose<T> {
    fn known(self) -> Option<T> {
        match self {
            Self::Known(value) => Some(value),
            Self::Other(_) => None,
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpawnedFrom {
    session_id: String,
    side_session: Option<Loose<bool>>,
}
struct Origin {
    cli: Option<String>,
    spawned: Option<String>,
    side: bool,
    forked: Option<String>,
    task: Option<String>,
}

// Prompts, timing and every other field of a scheduled task are skipped.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tasks {
    scheduled_tasks: Vec<Loose<Task>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Task {
    id: String,
    display_name: Option<Loose<String>>,
    notify_session_id: Option<Loose<String>>,
}

// The conversations are complete without this file, so it never fails a scan.
fn tasks(dir: &Path) -> Vec<Task> {
    bounded_json::<Tasks>(&dir.join("scheduled-tasks.json"), 8 << 20)
        .map(|file| file.scheduled_tasks)
        .unwrap_or_default()
        .into_iter()
        .filter_map(Loose::known)
        .collect()
}

#[cfg(test)]
pub(super) fn read_session(file: &Path) -> ReadResult<Thread> {
    Ok(read_record(file)?.0)
}

fn read_record(file: &Path) -> ReadResult<(Thread, Origin)> {
    let row: Session = bounded_json(file, 128 << 20)?;
    if !row
        .session_id
        .strip_prefix("local_")
        .is_some_and(canonical_uuid)
        || Some(row.session_id.as_str()) != file.file_stem().and_then(|s| s.to_str())
    {
        return Err(INVALID.into());
    }
    let title = row
        .title
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Untitled conversation".into());
    let updated = row.last_activity_at.unwrap_or(row.created_at);
    if updated < 0 || row.created_at < 0 {
        return Err(INVALID.into());
    }
    let cwd = if row.cwd.is_empty() {
        row.worktree_path.unwrap_or_default()
    } else {
        row.cwd
    };
    let from = row.spawned_from.and_then(Loose::known);
    let origin = Origin {
        side: from
            .as_ref()
            .is_some_and(|from| matches!(from.side_session, Some(Loose::Known(true)))),
        cli: row
            .cli_session_id
            .and_then(Loose::known)
            .filter(|id| canonical_uuid(id)),
        spawned: from.map(|from| from.session_id),
        forked: row.forked_from_session_id.and_then(Loose::known),
        task: row.scheduled_task_id.and_then(Loose::known),
    };
    let thread = Thread {
        id: row.session_id,
        project: None,
        title,
        cwd,
        origin: row.origin_cwd.unwrap_or_default(),
        branch: row.git_branch.or(row.branch).unwrap_or_default(),
        updated,
        archived: row.is_archived,
        pinned: row.is_starred,
        section: String::new(),
    };
    Ok((thread, origin))
}

// Resolve references among the records of the selected profile only. A reference
// can name a desktop session or the CLI session behind one.
fn relations(origins: &[(String, Origin)], tasks: Vec<Task>) -> (Vec<Link>, Vec<Schedule>) {
    let ids: BTreeSet<&str> = origins.iter().map(|(id, _)| id.as_str()).collect();
    let mut by_cli = BTreeMap::<&str, Option<&str>>::new();
    for (id, origin) in origins {
        if let Some(cli) = origin.cli.as_deref() {
            // A CLI session shared by several records cannot identify one of them.
            let owner = (!by_cli.contains_key(cli)).then_some(id.as_str());
            by_cli.insert(cli, owner);
        }
    }
    let resolve = |value: &str| {
        let known = ids.get(value).copied();
        known.or_else(|| by_cli.get(value).copied().flatten())
    };
    let mut schedules = BTreeMap::<String, Schedule>::new();
    for task in tasks {
        let parent = task.notify_session_id.and_then(Loose::known);
        let Some(parent) = parent.as_deref().and_then(resolve) else {
            continue;
        };
        if schedules.contains_key(&task.id) {
            continue;
        }
        let name = task
            .display_name
            .and_then(Loose::known)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Scheduled task".into());
        let schedule = Schedule {
            id: task.id.clone(),
            name,
            parent: parent.to_owned(),
            runs: vec![],
        };
        schedules.insert(task.id, schedule);
    }
    let mut links = Vec::new();
    for (child, origin) in origins {
        let mut reports_to = None;
        let schedule = origin.task.as_ref().and_then(|id| schedules.get_mut(id));
        // A run can itself be the conversation its schedule reports to.
        if let Some(schedule) = schedule.filter(|s| s.parent != *child) {
            schedule.runs.push(child.clone());
            reports_to = Some(schedule.parent.clone());
        }
        // The index keeps one line per pair, so the most specific kind comes first.
        let kind = if origin.side { "side" } else { "started" };
        let mut order = [(&origin.forked, "forked"), (&origin.spawned, kind)];
        if origin.side {
            order.reverse();
        }
        for (value, kind) in order {
            let Some(parent) = value.as_deref().and_then(resolve) else {
                continue;
            };
            // The schedule already connects its runs to the conversation it reports to.
            if parent == child.as_str() || reports_to.as_deref() == Some(parent) {
                continue;
            }
            links.push(Link {
                parent: parent.to_owned(),
                child: child.clone(),
                kind,
            });
        }
    }
    let used = schedules.into_values().filter(|s| !s.runs.is_empty());
    (links, used.collect())
}

// Read a single bounded Git path marker, never a repo config or remote URL.
fn marker(file: &Path) -> Option<String> {
    let meta = local_metadata(file).ok()?;
    if !meta.is_file() || meta.len() > 4096 {
        return None;
    }
    let mut data = String::new();
    File::open(file)
        .ok()?
        .take(4097)
        .read_to_string(&mut data)
        .ok()?;
    let line = data.trim_end_matches(['\r', '\n']);
    if line.is_empty() || line.len() > 4096 || line.contains(['\r', '\n', '\0']) {
        return None;
    }
    Some(line.to_owned())
}

fn verified_origin(cwd: &str, origin: &str) -> Option<String> {
    let (cwd, origin) = (Path::new(cwd), Path::new(origin));
    if !cwd.is_absolute() || !origin.is_absolute() {
        return None;
    }
    let cwd = real_dir(cwd).ok()?;
    let origin = real_dir(origin).ok()?;
    if origin != cwd {
        let git = real_dir(&origin.join(".git")).ok()?;
        let worktrees = real_dir(&git.join("worktrees")).ok()?;
        let pointer = marker(&cwd.join(".git"))?;
        let admin = real_dir(&cwd.join(pointer.strip_prefix("gitdir: ")?)).ok()?;
        if admin.parent()? != worktrees {
            return None;
        }
        let common = marker(&admin.join("commondir"))?;
        if real_dir(&admin.join(common)).ok()? != git {
            return None;
        }
    }
    origin.to_str().map(str::to_owned)
}

pub(super) fn scan(home: &Path, expected: &str) -> ReadResult<Snapshot> {
    let profile = Profile::load(home)?;
    profile.require(expected)?;
    let prefs = home.join("claude_desktop_config.json");
    let modified = |path: &Path| {
        local_metadata(path)
            .and_then(|m| m.modified())
            .map_err(|_| UNAVAILABLE)
    };
    let stamps = (modified(&profile.dir)?, modified(&prefs)?);
    let mut catalog = catalog(home, &profile.pair)?;
    let mut threads = Vec::new();
    let mut origins = Vec::new();
    let mut roots = BTreeMap::<String, BTreeSet<String>>::new();
    let mut unresolved = BTreeSet::new();
    let mut verified = BTreeMap::new();
    for item in fs::read_dir(&profile.dir).map_err(|_| UNAVAILABLE)? {
        let path = item.map_err(|_| UNAVAILABLE)?.path();
        if !path
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.starts_with("local_") && s.ends_with(".json"))
        {
            continue;
        }
        let (mut thread, origin) = read_record(&path)?;
        origins.push((thread.id.clone(), origin));
        let member = catalog.assignments.get(&format!("code:{}", thread.id));
        let section = catalog.manual.get(&thread.id);
        if let Some(group) = member.or(section) {
            let project = catalog.projects.get(group).ok_or(INVALID)?;
            thread.project = Some(group.clone());
            thread.section = section
                .and_then(|id| catalog.projects.get(id))
                .unwrap_or(project)
                .section
                .clone();
            let key = (thread.cwd.clone(), thread.origin.clone());
            let origin = verified
                .entry(key)
                .or_insert_with(|| verified_origin(&thread.cwd, &thread.origin));
            if let Some(origin) = origin {
                roots
                    .entry(group.clone())
                    .or_default()
                    .insert(origin.clone());
            } else {
                unresolved.insert(group.clone());
            }
        }
        threads.push(thread);
    }
    let tasks = tasks(&profile.dir);
    if stamps != (modified(&profile.dir)?, modified(&prefs)?) {
        return Err(CHANGED.into());
    }
    for (id, project) in &mut catalog.projects {
        if let Some(paths) = roots.remove(id) {
            project.roots = paths.into_iter().collect();
        }
        // The index counts verified roots even for a group it cannot link.
        // Append the unresolved marker after all displayable paths.
        if unresolved.contains(id) {
            project.roots.push(String::new());
        }
    }
    let note = if catalog.unknown_members == 0 {
        "Selected local Code profile.".into()
    } else {
        format!(
            "Selected local Code profile. {} manual section references use an unknown format.",
            catalog.unknown_members
        )
    };
    let (links, schedules) = relations(&origins, tasks);
    Ok(Snapshot {
        projects: catalog.projects.into_values().collect(),
        threads,
        links,
        schedules,
        note,
    })
}

pub(super) fn check_open(home: &Path, expected: &str, id: &str) -> ReadResult<()> {
    checked_cli_id(home, expected, id).map(|_| ())
}

// The desktop identifier is not the session identifier accepted by the CLI.
pub(super) fn checked_cli_id(home: &Path, expected: &str, id: &str) -> ReadResult<Option<String>> {
    destination("claude", id)?;
    let profile = Profile::load(home)?;
    profile.require(expected)?;
    let file = profile.dir.join(format!("{id}.json"));
    if !local_metadata(&file).is_ok_and(|m| m.is_file()) {
        return Err(MISSING.into());
    }
    let (thread, origin) = read_record(&file)?;
    if thread.archived {
        return Err(ARCHIVED.into());
    }
    Ok(origin.cli)
}
