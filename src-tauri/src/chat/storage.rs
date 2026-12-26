use super::{Message, Summary, Thread, Turn};
use crate::store;
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::path::Path;

pub(super) fn error(_: rusqlite::Error) -> String {
    "Code Stack could not access its local chat history.".into()
}

pub(super) fn open(path: &Path) -> Result<Connection, String> {
    let db = store::connect(path).map_err(error)?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS chats (
            scope TEXT NOT NULL, id TEXT NOT NULL, title TEXT NOT NULL,
            agent TEXT NOT NULL, archived INTEGER NOT NULL, updated INTEGER NOT NULL,
            PRIMARY KEY(scope,id));
         CREATE INDEX IF NOT EXISTS chats_by_date ON chats(scope,updated DESC,id);
         CREATE TABLE IF NOT EXISTS messages (
            seq INTEGER PRIMARY KEY, scope TEXT NOT NULL, chat TEXT NOT NULL, request TEXT NOT NULL,
            role TEXT NOT NULL, agent TEXT NOT NULL, text TEXT NOT NULL, at INTEGER NOT NULL,
            context INTEGER NOT NULL, FOREIGN KEY(scope,chat) REFERENCES chats(scope,id),
            UNIQUE(scope,request,role));
         CREATE INDEX IF NOT EXISTS chat_messages ON messages(scope,chat,seq);",
    )
    .map_err(error)?;
    Ok(db)
}

fn summary(row: &Row<'_>) -> rusqlite::Result<Summary> {
    Ok(Summary {
        id: row.get(0)?,
        title: row.get(1)?,
        agent: row.get(2)?,
        archived: row.get(3)?,
        updated: row.get(4)?,
    })
}

pub(super) fn list(db: &Connection, scope: &str) -> Result<Vec<Summary>, String> {
    let mut query = db.prepare(
        "SELECT id,title,agent,archived,updated FROM chats WHERE scope=? ORDER BY updated DESC,id",
    ).map_err(error)?;
    let rows = query.query_map([scope], summary).map_err(error)?;
    rows.collect::<rusqlite::Result<_>>().map_err(error)
}

fn header(db: &Connection, scope: &str, id: &str) -> Result<Summary, String> {
    db.query_row(
        "SELECT id,title,agent,archived,updated FROM chats WHERE scope=? AND id=?",
        params![scope, id],
        summary,
    )
    .optional()
    .map_err(error)?
    .ok_or_else(|| "This chat is unavailable.".into())
}

fn message(row: &Row<'_>) -> rusqlite::Result<Message> {
    Ok(Message {
        role: row.get(0)?,
        agent: row.get(1)?,
        text: row.get(2)?,
        at: row.get(3)?,
        context: row.get(4)?,
    })
}

pub(super) fn get(db: &Connection, scope: &str, id: &str) -> Result<Thread, String> {
    let summary = header(db, scope, id)?;
    let mut query = db
        .prepare(
            "SELECT role,agent,text,at,context FROM messages WHERE scope=? AND chat=? ORDER BY seq",
        )
        .map_err(error)?;
    let rows = query
        .query_map(params![scope, id], message)
        .map_err(error)?;
    Ok(Thread {
        summary,
        messages: rows.collect::<rusqlite::Result<_>>().map_err(error)?,
    })
}

pub(super) fn archive(
    db: &Connection,
    scope: &str,
    id: &str,
    archived: bool,
) -> Result<(), String> {
    let changed = db
        .execute(
            "UPDATE chats SET archived=? WHERE scope=? AND id=?",
            params![archived, scope, id],
        )
        .map_err(error)?;
    if changed == 0 {
        Err("This chat is unavailable.".into())
    } else {
        Ok(())
    }
}

fn last_message(db: &Connection, turn: &Turn) -> Result<i64, String> {
    let Some(id) = &turn.id else { return Ok(0) };
    if header(db, &turn.scope, id)?.archived {
        return Err("Restore this chat before sending a message.".into());
    }
    db.query_row(
        "SELECT coalesce(max(seq),0) FROM messages WHERE scope=? AND chat=?",
        params![turn.scope, id],
        |row| row.get(0),
    )
    .map_err(error)
}

pub(super) fn prepare(db: &Connection, turn: &Turn) -> Result<(i64, Vec<Message>), String> {
    let used: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE scope=? AND request=?)",
            params![turn.scope, turn.request],
            |row| row.get(0),
        )
        .map_err(error)?;
    if used {
        return Err("This message was already sent. Reopen the chat.".into());
    }
    let last = last_message(db, turn)?;
    let Some(id) = &turn.id else {
        return Ok((last, Vec::new()));
    };
    let mut query = db
        .prepare(
            "SELECT role,agent,text,at,context FROM messages
         WHERE scope=? AND chat=? ORDER BY seq DESC LIMIT 12",
        )
        .map_err(error)?;
    let rows = query
        .query_map(params![turn.scope, id], message)
        .map_err(error)?;
    let mut recent = Vec::new();
    let mut bytes = 32_000;
    for row in rows {
        let mut item = row.map_err(error)?;
        if item.text.len() > bytes {
            let mut end = bytes;
            while !item.text.is_char_boundary(end) {
                end -= 1;
            }
            item.text.truncate(end);
            if !item.text.is_empty() {
                recent.push(item);
            }
            break;
        }
        bytes -= item.text.len();
        recent.push(item);
    }
    recent.reverse();
    Ok((last, recent))
}

pub(super) fn append(
    db: &Connection,
    turn: &Turn,
    previous: i64,
    reply: &str,
    sent: i64,
    answered: i64,
) -> Result<Thread, String> {
    if previous != last_message(db, turn)? {
        return Err("This chat changed while you were waiting. Reopen it and try again.".into());
    }
    let id = turn.id.as_deref().unwrap_or(&turn.request);
    if turn.id.is_none() {
        let title: String = turn
            .text
            .trim()
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(72)
            .collect();
        db.execute(
            "INSERT INTO chats(scope,id,title,agent,archived,updated) VALUES(?,?,?,?,0,?)",
            params![turn.scope, id, title, turn.agent, answered],
        )
        .map_err(error)?;
    } else {
        db.execute(
            "UPDATE chats SET agent=?,updated=? WHERE scope=? AND id=?",
            params![turn.agent, answered, turn.scope, id],
        )
        .map_err(error)?;
    }
    for (role, text, at, context) in [
        ("user", turn.text.as_str(), sent, !turn.context.is_empty()),
        ("assistant", reply, answered, false),
    ] {
        db.execute(
            "INSERT INTO messages(scope,chat,request,role,agent,text,at,context) VALUES(?,?,?,?,?,?,?,?)",
            params![turn.scope, id, turn.request, role, turn.agent, text, at, context],
        ).map_err(error)?;
    }
    get(db, &turn.scope, id)
}
