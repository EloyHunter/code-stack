//! Fresh, tool-free CLI discussion. No provider forks and no chat database.
use super::{agent_cli, background, runs, scopes, token, Backend};
use crate::store::project_context::{self, Input, Preview};
use crate::store::project_notes::Target;
use crate::{cache, db_error, store, Local};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tauri::State;

const CHANGED: &str = "Project context changed. Review the refreshed preview before sending.";

// One ephemeral approval for the main window. Keep only a digest of the
// reviewed context token and exact question. Every review gets a fresh ID.
#[derive(Default)]
pub(crate) struct Reviews(Mutex<Slot>);

#[derive(Default)]
struct Slot {
    sequence: u64,
    approval: Option<(String, String)>,
}

fn question(text: &str) -> Result<(), String> {
    if text.trim().is_empty() || text.len() > 16_000 || text.contains('\0') {
        return Err("Enter a question of up to 16,000 UTF-8 bytes.".into());
    }
    Ok(())
}

impl Reviews {
    pub(crate) fn issue(&self, token: &str, text: &str) -> Result<String, String> {
        let mut slot = self.0.lock().map_err(|_| CHANGED)?;
        slot.approval = None;
        question(text)?;
        if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(CHANGED.into());
        }
        slot.sequence = slot.sequence.wrapping_add(1);
        let binding = store::key(&[token, text]);
        let id = store::key(&[
            &binding,
            &slot.sequence.to_string(),
            &store::now().to_string(),
        ]);
        let request = id[..32].to_owned();
        slot.approval = Some((request.clone(), binding));
        Ok(request)
    }
    pub(crate) fn revoke(&self, request: &str) {
        if let Ok(mut slot) = self.0.lock() {
            if slot.approval.as_ref().is_some_and(|(id, _)| id == request) {
                slot.approval = None;
            }
        }
    }
    pub(crate) fn consume(&self, request: &str, token: &str, text: &str) -> Result<(), String> {
        let mut slot = self.0.lock().map_err(|_| CHANGED)?;
        if slot.approval.as_ref().is_none_or(|(id, _)| id != request) {
            return Err("Review the exact request again before sending.".into());
        }
        let (_, binding) = slot.approval.take().ok_or(CHANGED)?;
        if binding != store::key(&[token, text]) {
            return Err(CHANGED.into());
        }
        Ok(())
    }
}

#[tauri::command]
pub(crate) fn project_review(
    state: State<'_, Backend>,
    token: String,
    text: String,
) -> Result<String, String> {
    state.0.project_reviews.issue(&token, &text)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Reply {
    answer: String,
    proposal: Option<String>,
    local_only: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    answer: String,
    proposal: String,
}

fn parse_reply(raw: String) -> Result<Reply, String> {
    if raw.trim().is_empty() || raw.len() > 64 * 1024 || raw.contains('\0') {
        return Err("The provider did not return a usable reply.".into());
    }
    // Never extract a snippet from prose, a code fence, or a list of edits.
    // Deserialize the full object directly so duplicate fields also fail.
    let update = raw
        .trim()
        .strip_prefix("NOTE_UPDATE ")
        .filter(|body| body.starts_with('{'))
        .and_then(|body| serde_json::from_str::<Update>(body).ok());
    if let Some(Update { answer, proposal }) = update {
        fn plain(s: &str) -> bool {
            !s.chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
        }
        if !answer.trim().is_empty() && plain(&answer) {
            let valid = proposal.len() <= 16_000
                && plain(&proposal)
                && !proposal.contains(['\u{202d}', '\u{202e}'])
                && (proposal.is_empty() || !proposal.trim().is_empty());
            return Ok(Reply {
                answer,
                proposal: valid.then_some(proposal),
                // An answer may rephrase the proposed text. Keep the whole
                // exchange local, even if the proposed change is rejected.
                local_only: true,
            });
        }
    }
    // Keep useful text visible even on malformed output. Unparsed edits
    // must never ride along in the history of another request.
    let compact: String = raw
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    Ok(Reply {
        local_only: compact.contains("noteupdate")
            || (compact.contains("proposal") && raw.contains(['{', ':', '"', '\''])),
        answer: raw,
        proposal: None,
    })
}

fn capture(local: &Local, target: &Target, data: &Input) -> Result<Preview, String> {
    let access = cache::Access::acquire(&local.index, false)?;
    let mut index = access.open()?;
    let mut prefs = store::settings(&local.prefs).map_err(db_error)?;
    let snapshot = index.transaction().map_err(db_error)?;
    let settings = prefs.transaction().map_err(db_error)?;
    let profiles = scopes();
    let result =
        project_context::build(&snapshot, &settings, &profiles, target, data, store::now())?;
    if profiles != scopes() {
        return Err(CHANGED.into());
    }
    Ok(result)
}

#[tauri::command]
pub(crate) async fn project_preview(
    state: State<'_, Backend>,
    target: Target,
    data: Input,
) -> Result<Preview, String> {
    let local = state.0.clone();
    background(move || capture(&local, &target, &data)).await
}

// Both the first check and the final CLI callback must reproduce the exact
// reviewed body. A local edit after dispatch may coexist with the reply;
// a change of scope or membership cannot.
pub(crate) fn send(
    reviewed: &str,
    text: &str,
    capture: impl Fn() -> Result<Preview, String>,
    reply: impl FnOnce(&str, &dyn Fn() -> Result<agent_cli::Target, String>) -> Result<String, String>,
) -> Result<Reply, String> {
    question(text)?;
    let verified = || -> Result<Preview, String> {
        let preview = capture()?;
        if preview.blocked || preview.reset || reviewed != preview.token {
            return Err(CHANGED.into());
        }
        Ok(preview)
    };
    let preview = verified()?;
    let prompt = preview.context + text;
    let answer = reply(&prompt, &|| {
        verified()?;
        Ok(agent_cli::Target::New)
    })?;
    // A brief database failure can hide a paid reply. Repeat only this local
    // read, under the same lease. Cancellation and scope errors are final.
    let after = match capture() {
        Err(error) if error == crate::db_error_string() => capture()?,
        result => result?,
    };
    if after.scope != preview.scope {
        return Err(CHANGED.into());
    }
    parse_reply(answer)
}

#[tauri::command]
pub(crate) async fn project_send(
    state: State<'_, Backend>,
    target: Target,
    data: Input,
    token: String,
    text: String,
    request: String,
) -> Result<Reply, String> {
    self::token(&request)?;
    let local = state.0.clone();
    local.project_reviews.consume(&request, &token, &text)?;
    let lease: runs::Lease = local.chat_runs.start(&target.scope, &request)?;
    background(move || {
        let result = send(
            &token,
            &text,
            || {
                lease.check()?;
                let snapshot = capture(&local, &target, &data)?;
                lease.check()?;
                Ok(snapshot)
            },
            |prompt, verify| lease.run.reply(&data.agent, None, prompt, verify),
        )?;
        lease.commit(|| Ok(result))
    })
    .await
}
