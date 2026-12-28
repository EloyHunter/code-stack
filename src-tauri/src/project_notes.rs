//! Local notes outlive the index. A membership change never moves a note
//! implicitly, even when the old and new groups share a display key.
use super::*;
use crate::{background, cache, db_error, scopes, Backend};
use rusqlite::TransactionBehavior;
use tauri::State;

#[cfg(test)]
#[path = "project_notes_tests.rs"]
mod tests;

const CHANGED: &str = "Project membership changed. Refresh and reopen the project note.";
const STALE: &str = "The saved note changed. Reopen it to compare your draft.";

#[derive(Deserialize)]
pub(crate) struct Target {
    pub scope: String,
    pub key: String,
    pub membership: String,
}

#[derive(Serialize, Default)]
pub(crate) struct Note {
    pub id: String,
    pub text: String,
    pub revision: i64,
    pub updated: i64,
}

#[derive(Serialize)]
pub(crate) struct StateOfNote {
    pub note: Option<Note>,
    choices: Vec<Note>,
    version: String,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum Edit {
    Save {
        id: String,
        revision: i64,
        text: String,
    },
    Choose {
        version: String,
        id: String,
    },
}

#[derive(Deserialize)]
struct Preferences {
    #[serde(default)]
    org: Org,
}

pub(crate) fn organization(prefs: &Connection, scope: &str) -> Result<Org, String> {
    let data = read_prefs(prefs, scope).map_err(db_error)?;
    serde_json::from_str::<Preferences>(&data)
        .map(|p| p.org)
        .map_err(|_| "Could not verify the saved project groups.".into())
}

// Always use the complete inventory and actual grouping. By app, aliases,
// visibility, provider filters and pagination only change the presentation.
pub(super) fn targets(items: &[ProjectInfo], org: &Org, by_app: bool) -> HashMap<String, String> {
    let groups = grouping(items, org, false);
    let mut members = BTreeMap::<&str, Vec<&str>>::new();
    for p in items.iter().filter(|p| !p.unfiled) {
        members.entry(&groups[&p.k]).or_default().push(&p.k);
    }
    let mut result = HashMap::new();
    for (head, mut group) in members {
        group.sort_unstable();
        let token = key(&group);
        // A manually chosen Unfiled head can represent a resolved group.
        // It never owns the note and has no such meaning in By app.
        if !by_app {
            result.insert(head.to_owned(), token.clone());
        }
        for member in group {
            result.insert(member.to_owned(), token.clone());
        }
    }
    result
}

// No body or preview is needed to fill the icons in the dashboard.
pub(crate) fn saved(prefs: &Connection, scope: &str) -> DbResult<HashSet<String>> {
    let mut stmt = prefs.prepare(
        "SELECT membership FROM project_notes n WHERE scope=?1 AND text<>''
         AND NOT EXISTS(SELECT 1 FROM project_note_members m
         WHERE m.scope=n.scope AND m.note=n.id AND m.active=0)",
    )?;
    let rows = stmt.query_map([scope], |r| r.get(0))?;
    rows.collect()
}

fn read(prefs: &Connection, scope: &str, members: &[String]) -> DbResult<StateOfNote> {
    let mut ids = BTreeSet::<String>::new();
    let mut owners =
        prefs.prepare("SELECT note FROM project_note_members WHERE scope=?1 AND member=?2")?;
    for member in members {
        for id in owners.query_map(params![scope, member], |r| r.get::<_, String>(0))? {
            ids.insert(id?);
        }
    }
    let mut choices = Vec::new();
    let mut versions = Vec::new();
    let mut load = prefs.prepare(
        "SELECT id,text,revision,updated,membership,
         NOT EXISTS(SELECT 1 FROM project_note_members m
           WHERE m.scope=n.scope AND m.note=n.id AND m.active=0)
         FROM project_notes n WHERE scope=?1 AND id=?2",
    )?;
    let membership = key(&members.iter().map(String::as_str).collect::<Vec<_>>());
    for id in ids {
        let (note, original, active) = load.query_row(params![scope, id], |r| {
            Ok((
                Note {
                    id: r.get(0)?,
                    text: r.get(1)?,
                    revision: r.get(2)?,
                    updated: r.get(3)?,
                },
                r.get::<_, String>(4)?,
                r.get::<_, bool>(5)?,
            ))
        })?;
        if active && membership == original {
            return Ok(ready(note));
        }
        versions.push(format!("{}:{}:{active}", note.id, note.revision));
        choices.push(note);
    }
    if choices.is_empty() {
        return Ok(ready(Note::default()));
    }
    choices.sort_by_key(|n| std::cmp::Reverse(n.updated));
    Ok(StateOfNote {
        note: None,
        choices,
        version: key(&versions.iter().map(String::as_str).collect::<Vec<_>>()),
    })
}

fn ready(note: Note) -> StateOfNote {
    StateOfNote {
        note: Some(note),
        choices: vec![],
        version: String::new(),
    }
}

fn attach(prefs: &Connection, target: &Target, members: &[String], text: String) -> DbResult<Note> {
    let scope = &target.scope;
    let note = Note {
        id: prefs.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?,
        text,
        revision: 1,
        updated: now(),
    };
    prefs.execute(
        "INSERT INTO project_notes VALUES (?1,?2,?3,?4,1,?5)",
        params![scope, note.id, target.membership, note.text, note.updated],
    )?;
    for member in members {
        prefs.execute(
            "UPDATE project_note_members SET active=0 WHERE scope=?1 AND member=?2 AND active=1",
            params![scope, member],
        )?;
        prefs.execute(
            "INSERT INTO project_note_members VALUES (?1,?2,?3,1)",
            params![scope, member, note.id],
        )?;
    }
    Ok(note)
}

// The caller holds an index snapshot and a preferences transaction. Writes
// reserve both databases before checking grouping and the optimistic revision.
pub(crate) fn resolve(
    index: &Connection,
    prefs: &Connection,
    current: &Scopes,
    target: &Target,
    edit: Option<Edit>,
) -> Result<StateOfNote, String> {
    if scope_key(current) != target.scope || current.iter().flatten().all(String::is_empty) {
        return Err("The active profile changed. Reopen the project note.".into());
    }
    let org = organization(prefs, &target.scope)?;
    let items = inventory(index, current).map_err(db_error)?;
    let groups = targets(&items, &org, false);
    if groups.get(&target.key) != Some(&target.membership) {
        return Err(CHANGED.into());
    }
    let mut members: Vec<_> = items
        .into_iter()
        .filter(|p| !p.unfiled && groups.get(&p.k) == Some(&target.membership))
        .map(|p| p.k)
        .collect();
    members.sort_unstable();
    let state = read(prefs, &target.scope, &members).map_err(db_error)?;
    let text = match edit {
        None => return Ok(state),
        Some(Edit::Save { id, revision, text }) => {
            let note = state.note.ok_or(STALE)?;
            if note.id != id || note.revision != revision {
                return Err(STALE.into());
            }
            if text.len() > 256 * 1024 || text.contains('\0') {
                return Err("Use plain text up to 256 KiB.".into());
            }
            if !id.is_empty() {
                let updated = now();
                let changed = prefs
                    .execute(
                        "UPDATE project_notes SET text=?1,revision=revision+1,updated=?2
                     WHERE scope=?3 AND id=?4 AND revision=?5",
                        params![text, updated, target.scope, id, revision],
                    )
                    .map_err(db_error)?;
                if changed != 1 {
                    return Err(STALE.into());
                }
                return Ok(ready(Note {
                    id,
                    text,
                    revision: revision + 1,
                    updated,
                }));
            }
            text
        }
        Some(Edit::Choose { version, id }) => {
            if state.note.is_some() || version != state.version {
                return Err(STALE.into());
            }
            // Copy the selected text into a new independent identity. Neither
            // later edits nor choices for the other split can alter the original.
            if id.is_empty() {
                String::new()
            } else {
                state
                    .choices
                    .into_iter()
                    .find(|n| n.id == id)
                    .ok_or(STALE)?
                    .text
            }
        }
    };
    attach(prefs, target, &members, text)
        .map(ready)
        .map_err(db_error)
}

#[tauri::command]
pub(crate) async fn project_note(
    state: State<'_, Backend>,
    target: Target,
    edit: Option<Edit>,
) -> Result<StateOfNote, String> {
    let local = state.0.clone();
    background(move || {
        let access = cache::Access::acquire(&local.index, false)?;
        let mut index = access.open()?;
        let mut prefs = settings(&local.prefs).map_err(db_error)?;
        let behavior = if edit.is_some() {
            TransactionBehavior::Immediate
        } else {
            TransactionBehavior::Deferred
        };
        let snapshot = index
            .transaction_with_behavior(behavior)
            .map_err(db_error)?;
        let tx = prefs
            .transaction_with_behavior(behavior)
            .map_err(db_error)?;
        let current = scopes();
        let result = resolve(&snapshot, &tx, &current, &target, edit)?;
        if current != scopes() {
            return Err("The active profile changed. Reopen the project note.".into());
        }
        tx.commit().map_err(db_error)?;
        Ok(result)
    })
    .await
}
