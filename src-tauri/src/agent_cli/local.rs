use super::process::{NeutralDirectory, Output, FAILED, STOPPED};
use super::{Agent, Run, Target};
use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

#[cfg(target_os = "macos")]
pub(super) use crate::providers::automatic_path;

#[cfg(not(target_os = "macos"))]
pub(super) fn automatic_path(path: &Path) -> std::io::Result<PathBuf> {
    Ok(path.to_path_buf())
}

const NO_LOGIN: &str = "Sign in to the local CLI with your subscription account.";
const MISSING: &str = "Install the local CLI to use this agent.";
const UNKNOWN: &str = "Could not verify the local sign-in. Recheck before sending.";
const BLOCKED: &str =
    "The CLI sign-in or configuration files are inaccessible or on an external volume.";
const BAD_REPLY: &str = "The local CLI did not return a complete assistant reply.";
const FORK_FAILED: &str = "Couldn’t start a separate session for this thread. Check that the thread is saved locally and the CLI supports forks.";
const INVALID_FORK: &str = "The CLI did not confirm a separate session. No reply was loaded.";
const STATUS_LIMIT: usize = 32 * 1024;
const OUTPUT_LIMIT: usize = 1024 * 1024;
const REPLY_LIMIT: usize = 64 * 1024;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Provider {
    Codex,
    Opus,
}

const CODEX_ARGS: &[&str] = &[
    "exec",
    "--json",
    "--ephemeral",
    "--skip-git-repo-check",
    "--sandbox",
    "read-only",
    "--ignore-user-config",
    "--ignore-rules",
    "--disable",
    "multi_agent",
    "--disable",
    "multi_agent_v2",
    "--disable",
    "shell_tool",
    "--disable",
    "unified_exec",
    "--disable",
    "hooks",
    "--disable",
    "apps",
    "--disable",
    "plugins",
    "-c",
    "web_search=\"disabled\"",
    "-c",
    "mcp_servers={}",
    "-c",
    "approval_policy=\"never\"",
    "-c",
    "project_doc_max_bytes=0",
    "-c",
    "model_provider=\"openai\"",
    "-c",
    "forced_login_method=\"chatgpt\"",
];
const OPUS_ARGS: &[&str] = &[
    "-p",
    "--model",
    "opus",
    "--output-format",
    "json",
    "--no-session-persistence",
    "--safe-mode",
    "--restricted",
    "--strict-mcp-config",
    "--tools",
    "",
    "--permission-mode",
    "dontAsk",
    "--permission-prompts",
    "none",
    "--disable-slash-commands",
    "--no-chrome",
    "--settings",
    "{\"forceLoginMethod\":\"claudeai\"}",
];

impl Provider {
    fn id(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Opus => "opus",
        }
    }

    fn binary(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Opus => "claude",
        }
    }
}

fn executable(path: &Path) -> bool {
    automatic_path(path)
        .and_then(fs::metadata)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

fn version(name: &str) -> Option<[u32; 3]> {
    let mut parts = name.split('.');
    let numbers = [
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ];
    parts.next().is_none().then_some(numbers)
}

pub(super) fn bundled_claude(home: &Path) -> Option<PathBuf> {
    let base = home.join("Library/Application Support/Claude");
    let fixed = base.join("claude-code-fixed/a/claude.app/Contents/MacOS/claude");
    if executable(&fixed) {
        return Some(fixed);
    }
    let versions = base.join("claude-code");
    let mut releases: Vec<_> = fs::read_dir(automatic_path(&versions).ok()?)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            Some((version(name.to_str()?)?, versions.join(name)))
        })
        .collect();
    releases.sort_unstable_by(|a, b| b.cmp(a));
    for (_, dir) in releases {
        let Ok(builds) = automatic_path(&dir).and_then(fs::read_dir) else {
            continue;
        };
        for build in builds.flatten() {
            // Only these package components may appear in a copyable shell command.
            if build.file_name().to_str().is_some_and(|s| {
                !s.is_empty()
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            }) {
                let path = dir
                    .join(build.file_name())
                    .join("claude.app/Contents/MacOS/claude");
                if executable(&path) {
                    return Some(path);
                }
            }
        }
    }
    None
}

fn locate(home: &Path, provider: Provider) -> Option<PathBuf> {
    let name = provider.binary();
    for dir in [
        home.join(".local/bin"),
        "/opt/homebrew/bin".into(),
        "/usr/local/bin".into(),
        "/usr/bin".into(),
    ] {
        let path = dir.join(name);
        if executable(&path) {
            return Some(path);
        }
    }
    match provider {
        Provider::Codex => {
            let path = PathBuf::from("/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex");
            executable(&path).then_some(path)
        }
        Provider::Opus => bundled_claude(home),
    }
}

fn login_command(home: &Path, path: &Path, provider: Provider) -> String {
    let cmd = if let Ok(relative) = path.strip_prefix(home) {
        format!("\"$HOME\"/'{}'", relative.display())
    } else {
        format!("'{}'", path.display())
    };
    match provider {
        Provider::Codex => format!("{cmd} login"),
        Provider::Opus => format!("{cmd} auth login"),
    }
}

pub(super) fn command(home: &Path, cwd: &Path, path: &Path) -> Command {
    let mut cmd = Command::new(path);
    cmd.current_dir(cwd)
        .env_clear()
        .env("HOME", home)
        .env(
            "PATH",
            "/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin:/usr/local/bin",
        )
        .env("LANG", "en_US.UTF-8")
        .env("DISABLE_AUTOUPDATER", "1");
    cmd
}

fn guarded_command(
    provider: Provider,
    home: &Path,
    cwd: &Path,
    path: &Path,
) -> Result<Command, &'static str> {
    automatic_path(path).map_err(|_| MISSING)?;
    let profile_files: &[&str] = match provider {
        Provider::Codex => &[
            ".codex/auth.json",
            ".codex/config.toml",
            ".codex/models_cache.json",
        ],
        Provider::Opus => &[
            ".claude/.credentials.json",
            ".claude/settings.json",
            ".claude.json",
        ],
    };
    for file in profile_files {
        if let Err(error) = automatic_path(&home.join(file)) {
            if error.kind() != std::io::ErrorKind::NotFound {
                return Err(BLOCKED);
            }
        }
    }
    // CLI shims use the installed alias name to select their behavior.
    Ok(command(home, cwd, path))
}

fn status(run: &Run, home: &Path, cwd: &Path, path: &Path, provider: Provider) -> &'static str {
    let mut cmd = match guarded_command(provider, home, cwd, path) {
        Ok(cmd) => cmd,
        Err(BLOCKED) => return "blocked",
        Err(_) => return "unknown",
    };
    cmd.args(match provider {
        Provider::Codex => &["login", "status"][..],
        Provider::Opus => &["--safe-mode", "--restricted", "auth", "status", "--json"][..],
    });
    match run.execute(cmd, &[], Duration::from_secs(4), STATUS_LIMIT, true) {
        Ok(output) => classify(provider, &output),
        Err(_) => "unknown",
    }
}

pub(super) fn classify(provider: Provider, output: &Output) -> &'static str {
    match provider {
        Provider::Codex => {
            // Codex writes its login status to stderr in some releases.
            for bytes in [&output.stdout, &output.stderr] {
                for line in String::from_utf8_lossy(bytes).lines() {
                    let line = line.trim().to_ascii_lowercase();
                    if output.status.success() && line == "logged in using chatgpt" {
                        return "ready";
                    }
                    if line == "not logged in" || line.starts_with("logged in using an api key") {
                        return "signed_out";
                    }
                }
            }
        }
        Provider::Opus => {
            if let Ok(value) = serde_json::from_slice::<Value>(&output.stdout) {
                match value["loggedIn"].as_bool() {
                    Some(false) => return "signed_out",
                    Some(true) if output.status.success() => {
                        if let Some(method) = value["authMethod"].as_str() {
                            return if method == "claude.ai"
                                && (value["apiProvider"].is_null()
                                    || value["apiProvider"] == "firstParty")
                            {
                                "ready"
                            } else {
                                "signed_out"
                            };
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    "unknown"
}

pub(super) fn agents() -> Vec<Agent> {
    let home = dirs::home_dir().and_then(|home| automatic_path(&home).ok());
    let cwd = NeutralDirectory::create().ok();
    [Provider::Codex, Provider::Opus]
        .into_iter()
        .map(|provider| {
            let installation = home
                .as_deref()
                .and_then(|h| Some((h, locate(h, provider)?)));
            let (state, login, models) = match installation {
                Some((home, path)) => {
                    let state = cwd.as_ref().map_or("unknown", |dir| {
                        status(&Run::default(), home, dir.path(), &path, provider)
                    });
                    let login = if matches!(state, "ready" | "blocked") {
                        String::new()
                    } else {
                        login_command(home, &path, provider)
                    };
                    let models = if state == "ready" {
                        provider.models(home)
                    } else {
                        Vec::new()
                    };
                    (state, login, models)
                }
                None => ("missing", String::new(), Vec::new()),
            };
            Agent {
                id: provider.id().into(),
                state: state.into(),
                hint: match state {
                    "missing" => MISSING,
                    "blocked" => BLOCKED,
                    "signed_out" => NO_LOGIN,
                    "ready" => "Signed in locally.",
                    _ => UNKNOWN,
                }
                .into(),
                login,
                models,
            }
        })
        .collect()
}

pub(super) fn reply(
    run: &Run,
    id: &str,
    model: Option<&str>,
    prompt: &str,
    verify: impl FnOnce() -> Result<Target, String>,
) -> Result<String, String> {
    let provider = match id {
        "codex" => Provider::Codex,
        "opus" => Provider::Opus,
        _ => return Err("Choose a supported agent.".into()),
    };
    if run.cancelled() {
        return Err(STOPPED.into());
    }
    if prompt.is_empty() || prompt.len() > 512 * 1024 {
        return Err("The request exceeds the local prompt limits.".into());
    }
    let home = dirs::home_dir()
        .and_then(|home| automatic_path(&home).ok())
        .ok_or(MISSING)?;
    let path = locate(&home, provider).ok_or(MISSING)?;
    let cwd = NeutralDirectory::create()?;
    dispatch(
        run,
        provider,
        &home,
        cwd.path(),
        &path,
        model,
        prompt,
        verify,
    )
}

pub(super) fn dispatch(
    run: &Run,
    provider: Provider,
    home: &Path,
    cwd: &Path,
    path: &Path,
    model: Option<&str>,
    prompt: &str,
    verify: impl FnOnce() -> Result<Target, String>,
) -> Result<String, String> {
    let state = status(run, home, cwd, path, provider);
    if run.cancelled() {
        return Err(STOPPED.into());
    }
    match state {
        "ready" => {}
        "signed_out" => return Err(NO_LOGIN.into()),
        "blocked" => return Err(BLOCKED.into()),
        _ => return Err(UNKNOWN.into()),
    }
    if let Some(id) = model {
        if !provider.models(home).iter().any(|offered| offered == id) {
            return Err("This model is unavailable. Use Refresh models and choose again.".into());
        }
    }
    let mut cmd = guarded_command(provider, home, cwd, path)?;
    let target = verify()?;
    match provider {
        Provider::Codex => {
            cmd.args(CODEX_ARGS);
            if let Some(id) = model {
                cmd.args(["--model", id]);
            }
            match target {
                Target::New => {
                    // Codex rejects this preference on forks. Both targets
                    // disable the multi-agent features through CODEX_ARGS.
                    cmd.arg("--no-subagents");
                }
                Target::Fork(id) => {
                    // A progress question must never continue an inherited goal.
                    cmd.args(["--disable", "goals", "--disable", "memories"]);
                    cmd.arg("fork").arg(id.to_string());
                }
            }
            cmd.arg("-");
        }
        Provider::Opus => {
            cmd.args(OPUS_ARGS);
            if let Target::Fork(id) = target {
                cmd.args(["--fork-session", "--resume"]).arg(id.to_string());
            }
        }
    }
    let output = run.execute(
        cmd,
        prompt.as_bytes(),
        Duration::from_secs(120),
        OUTPUT_LIMIT,
        false,
    )?;
    if !output.status.success() {
        return Err(match target {
            Target::New => FAILED,
            Target::Fork(_) => FORK_FAILED,
        }
        .into());
    }
    extract_target(provider, &output.stdout, target).map_err(str::to_owned)
}

fn confirm_session(target: Target, value: &Value) -> Result<(), &'static str> {
    if let Target::Fork(parent) = target {
        let id = value
            .as_str()
            .and_then(|s| uuid::Uuid::parse_str(s).ok())
            .ok_or(INVALID_FORK)?;
        if id.is_nil() || id == parent {
            return Err(INVALID_FORK);
        }
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn extract(provider: Provider, data: &[u8]) -> Result<String, &'static str> {
    extract_target(provider, data, Target::New)
}

pub(super) fn extract_target(
    provider: Provider,
    data: &[u8],
    target: Target,
) -> Result<String, &'static str> {
    let body = match provider {
        Provider::Opus => {
            let v: Value = serde_json::from_slice(data).map_err(|_| BAD_REPLY)?;
            if v["type"] != "result" || v["subtype"] != "success" || v["is_error"] != false {
                return Err(BAD_REPLY);
            }
            confirm_session(target, &v["session_id"])?;
            v["result"].as_str().ok_or(BAD_REPLY)?.to_owned()
        }
        Provider::Codex => {
            let mut last = None;
            let mut complete = false;
            let mut started = false;
            for line in std::str::from_utf8(data).map_err(|_| BAD_REPLY)?.lines() {
                if line.trim().is_empty() {
                    continue;
                }
                let event: Value = serde_json::from_str(line).map_err(|_| BAD_REPLY)?;
                match event["type"].as_str() {
                    Some("thread.started") if matches!(target, Target::Fork(_)) => {
                        if started || last.is_some() || complete {
                            return Err(INVALID_FORK);
                        }
                        confirm_session(target, &event["thread_id"])?;
                        started = true;
                    }
                    Some("turn.failed" | "error") => return Err(BAD_REPLY),
                    Some("item.completed") if !complete => {
                        let item = &event["item"];
                        if item["type"] == "agent_message"
                            && (item["phase"].is_null() || item["phase"] == "final_answer")
                        {
                            last = Some(item["text"].as_str().ok_or(BAD_REPLY)?.to_owned());
                        }
                    }
                    Some("turn.completed") => complete = true,
                    _ => {}
                }
            }
            if matches!(target, Target::Fork(_)) && !started {
                return Err(INVALID_FORK);
            }
            last.filter(|_| complete).ok_or(BAD_REPLY)?
        }
    };
    if body.trim().is_empty() || body.len() > REPLY_LIMIT {
        return Err(BAD_REPLY);
    }
    Ok(body)
}
