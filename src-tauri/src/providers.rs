//! Read-only native metadata adapters. The webview supplies an opaque index key.
//! The caller resolves it to a scoped native ID before calling `open`.
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};

pub(crate) mod activity;
mod claude;
mod codex;
#[cfg(target_os = "macos")]
mod scan_path;
#[cfg(target_os = "macos")]
pub(crate) use scan_path::automatic_path;
#[cfg(test)]
mod tests;

pub const PROVIDERS: [&str; 2] = ["codex", "claude"];
type ReadResult<T> = Result<T, String>;
const UNAVAILABLE: &str = "Local metadata is unavailable or unreadable.";
const INVALID: &str = "Local metadata is incomplete or uses an unsupported format.";
const SCOPE: &str = "The selected local profile could not be verified.";
const CHANGED: &str = "The local profile changed. Refresh before continuing.";
const MISSING: &str = "This conversation is no longer available in the selected profile.";
const ARCHIVED: &str = "This conversation is archived. Use the archive in its original app.";

#[derive(Clone, Debug)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub roots: Vec<String>,
    pub section: String,
    pub pinned: bool,
}

#[derive(Clone, Debug)]
pub struct Thread {
    pub id: String,
    pub project: Option<String>,
    pub title: String,
    pub cwd: String,
    pub origin: String,
    pub branch: String,
    pub updated: i64,
    pub archived: bool,
    pub pinned: bool,
    pub section: String,
}

/// A relationship the source app recorded between two of its conversations.
#[derive(Clone, Debug)]
pub struct Link {
    pub parent: String,
    pub child: String,
    /// "started", "forked", "side" (Claude) or "sidebar" (Codex).
    pub kind: &'static str,
}

/// A scheduled task, the conversation it reports to and the runs it created.
#[derive(Clone, Debug)]
pub struct Schedule {
    pub id: String,
    pub name: String,
    pub parent: String,
    pub runs: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub projects: Vec<Project>,
    pub threads: Vec<Thread>,
    pub links: Vec<Link>,
    pub schedules: Vec<Schedule>,
    pub note: String,
}

fn canonical_uuid(id: &str) -> bool {
    uuid::Uuid::parse_str(id).is_ok_and(|u| !u.is_nil() && u.hyphenated().to_string() == id)
}

fn identity(provider: &str, home: &Path, account: &str, member: &str) -> String {
    let mut hash = Sha256::new();
    for value in [
        provider.as_bytes(),
        home.as_os_str().as_encoded_bytes(),
        account.as_bytes(),
        member.as_bytes(),
    ] {
        hash.update((value.len() as u64).to_le_bytes());
        hash.update(value);
    }
    format!("{:x}", hash.finalize())
}

fn bounded_json<T: DeserializeOwned>(file: &Path, max_size: u64) -> ReadResult<T> {
    // Refuse symlinked records, sockets, and devices, including broken links.
    let info = local_metadata(file).map_err(|_| UNAVAILABLE)?;
    if !info.is_file() || info.len() > max_size {
        return Err(INVALID.into());
    }
    let reader = File::open(file).map_err(|_| UNAVAILABLE)?;
    serde_json::from_reader(BufReader::new(reader)).map_err(|_| INVALID.into())
}

#[cfg(not(any(windows, target_os = "macos")))]
use std::fs::symlink_metadata as local_metadata;

#[cfg(target_os = "macos")]
fn local_metadata(path: &Path) -> std::io::Result<fs::Metadata> {
    fs::symlink_metadata(scan_path::entry(path)?)
}

#[cfg(windows)]
fn local_metadata(path: &Path) -> std::io::Result<fs::Metadata> {
    use std::io::{Error, ErrorKind};
    use std::os::windows::fs::MetadataExt;
    use std::path::{Component, Prefix};
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }

    let refuse = || Error::new(ErrorKind::PermissionDenied, "Unverified local path");
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return Err(refuse());
    };
    let (Prefix::Disk(drive) | Prefix::VerbatimDisk(drive)) = prefix.kind() else {
        return Err(refuse());
    };
    if parts.next() != Some(Component::RootDir) {
        return Err(refuse());
    }
    let root = [u16::from(drive), u16::from(b':'), u16::from(b'\\'), 0];
    // SAFETY: root is a NUL-terminated drive root for the duration of the call.
    if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6) {
        return Err(refuse());
    }
    let mut current = PathBuf::from(prefix.as_os_str());
    current.push(Path::new("\\"));
    let mut meta = fs::symlink_metadata(&current)?;
    for part in parts {
        let Component::Normal(name) = part else {
            return Err(refuse());
        };
        current.push(name);
        meta = fs::symlink_metadata(&current)?;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(refuse());
        }
    }
    Ok(meta)
}

pub(crate) fn real_dir(path: &Path) -> ReadResult<PathBuf> {
    #[cfg(windows)]
    if !local_metadata(path).is_ok_and(|m| m.is_dir()) {
        return Err(UNAVAILABLE.into());
    }
    #[cfg(target_os = "macos")]
    let path = automatic_path(path).map_err(|_| UNAVAILABLE)?;
    let path = path.canonicalize().map_err(|_| UNAVAILABLE)?;
    if !path.is_dir() {
        return Err(UNAVAILABLE.into());
    }
    Ok(path)
}

fn codex_home() -> ReadResult<PathBuf> {
    let path = dirs::home_dir().ok_or(UNAVAILABLE)?.join(".codex");
    if !path.is_absolute() {
        return Err(SCOPE.into());
    }
    #[cfg(windows)]
    if !matches!(path.components().next(), Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
    {
        return Err(SCOPE.into());
    }
    real_dir(&path)
}

fn claude_home() -> ReadResult<PathBuf> {
    #[cfg(target_os = "macos")]
    if let Some(home) = dirs::home_dir() {
        return real_dir(&home.join("Library/Application Support/Claude"));
    }
    #[cfg(windows)]
    {
        let mut candidates = Vec::new();
        if let Some(roaming) = dirs::config_dir() {
            candidates.push(roaming.join("Claude"));
        }
        if let Some(local) = dirs::data_local_dir() {
            for suffix in [
                "Claude-Data",
                "Claude-3p",
                "Packages/Claude_pzs8sxrjxfjjc/LocalCache/Roaming/Claude",
            ] {
                candidates.push(local.join(suffix));
            }
        }
        let mut found = BTreeSet::new();
        for candidate in candidates {
            match local_metadata(&candidate.join("config.json")) {
                Ok(meta) if meta.is_file() => {
                    found.insert(real_dir(&candidate)?);
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                _ => return Err(SCOPE.into()),
            }
        }
        if found.len() == 1 {
            return Ok(found.into_iter().next().unwrap());
        }
    }
    Err(UNAVAILABLE.into())
}

pub fn scope(provider: &str) -> ReadResult<String> {
    match provider {
        "codex" => codex::scope(&codex_home()?),
        "claude" => Ok(claude::Profile::load(&claude_home()?)?.key),
        _ => Err(SCOPE.into()),
    }
}

const CODEX_SCOPE_FILES: [&str; 4] = [
    "state_5.sqlite",
    "state_5.sqlite-wal",
    ".codex-global-state.sqlite",
    ".codex-global-state.sqlite-wal",
];

type ScopeStamp = Vec<(PathBuf, u64, Option<std::time::SystemTime>)>;

fn file_stamp(home: &Path, files: &[&str]) -> Option<ScopeStamp> {
    let mut stamp = Vec::new();
    for name in files {
        let path = home.join(name);
        if name.ends_with(".sqlite") {
            // SQLite readers may update shared memory. Check the file type
            // without including transient sidecar timestamps in the stamp.
            codex::validate_sidecars(&path, &["-shm", "-journal"]).ok()?;
        }
        match local_metadata(&path) {
            Ok(meta) if meta.is_file() => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::MetadataExt;
                    stamp.push((path.clone(), meta.ino(), None));
                    let elapsed = std::time::Duration::new(
                        meta.ctime().try_into().ok()?,
                        meta.ctime_nsec().try_into().ok()?,
                    );
                    let changed = std::time::UNIX_EPOCH.checked_add(elapsed)?;
                    stamp.push((path.clone(), u64::from(meta.mode()), Some(changed)));
                }
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    stamp.push((
                        path.clone(),
                        u64::from(meta.file_attributes()),
                        Some(meta.created().ok()?),
                    ));
                }
                stamp.push((path, meta.len(), Some(meta.modified().ok()?)));
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound && name.ends_with("-wal") => {
                stamp.push((path, 0, None));
            }
            _ => return None,
        }
    }
    Some(stamp)
}

pub fn scope_stamp(provider: &str) -> Option<ScopeStamp> {
    match provider {
        "codex" => file_stamp(&codex_home().ok()?, &CODEX_SCOPE_FILES),
        "claude" => file_stamp(&claude_home().ok()?, &["config.json"]),
        _ => None,
    }
}

#[derive(Clone)]
pub struct WatchPath {
    pub target: PathBuf,
    pub interest: PathBuf,
}

impl WatchPath {
    fn direct(path: PathBuf) -> Self {
        Self {
            target: path.clone(),
            interest: path,
        }
    }

    pub fn matches(&self, event: &Path) -> bool {
        if self.target == self.interest {
            event.starts_with(&self.interest)
        } else {
            event == self.interest
        }
    }
}

#[cfg(target_os = "macos")]
fn watch_file(path: &Path) -> Option<WatchPath> {
    let interest = scan_path::entry(path).ok()?;
    match fs::symlink_metadata(&interest) {
        Ok(m) if m.is_file() => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        _ => return None,
    }
    // FSEvents needs an existing registration target to report file creation.
    Some(WatchPath {
        target: interest.parent()?.to_owned(),
        interest,
    })
}

pub fn watch_paths(provider: &str, expected: &str) -> Vec<WatchPath> {
    fn files(candidates: impl IntoIterator<Item = PathBuf>) -> Vec<WatchPath> {
        let files = candidates.into_iter();
        #[cfg(target_os = "macos")]
        return files.filter_map(|p| watch_file(&p)).collect();
        #[cfg(not(target_os = "macos"))]
        return files.map(WatchPath::direct).collect();
    }
    fn paths(provider: &str, expected: &str) -> ReadResult<Vec<WatchPath>> {
        match provider {
            "codex" => {
                let home = codex_home()?;
                if codex::scope(&home)? != expected {
                    return Err(CHANGED.into());
                }
                // History can finish projecting a new chat after the state DB changes.
                // It's optional and doesn't participate in identifying the profile.
                Ok(files(
                    CODEX_SCOPE_FILES
                        .into_iter()
                        .chain([codex::HISTORY_DB, "thread_history_1.sqlite-wal"])
                        .map(|name| home.join(name)),
                ))
            }
            "claude" => {
                let home = claude_home()?;
                let p = claude::Profile::load(&home)?;
                if p.key != expected {
                    return Err(CHANGED.into());
                }
                let mut paths = files([
                    home.join("config.json"),
                    home.join("claude_desktop_config.json"),
                ]);
                // The identity cache expects the verified profile directory last.
                paths.push(WatchPath::direct(p.dir));
                Ok(paths)
            }
            _ => Err(SCOPE.into()),
        }
    }
    paths(provider, expected).unwrap_or_default()
}

pub fn scan(provider: &str, expected: &str) -> ReadResult<Snapshot> {
    let data = match provider {
        "codex" => codex::scan(&codex_home()?, expected)?,
        "claude" => claude::scan(&claude_home()?, expected)?,
        _ => return Err(SCOPE.into()),
    };
    if scope(provider)? != expected {
        return Err(CHANGED.into());
    }
    Ok(data)
}

fn destination(provider: &str, id: &str) -> ReadResult<String> {
    match provider {
        "codex" if canonical_uuid(id) => Ok(format!("codex://threads/{id}")),
        "claude" if id.strip_prefix("local_").is_some_and(canonical_uuid) => {
            Ok(format!("claude://code/continue?session={id}"))
        }
        _ => Err(MISSING.into()),
    }
}

/// Resolve only a verified local conversation. Never dispatch a deep link or
/// fall back to a name, a related session or the most recently active thread.
pub(crate) fn fork_source(provider: &str, expected: &str, id: &str) -> ReadResult<uuid::Uuid> {
    destination(provider, id)?;
    let source = match provider {
        "codex" => {
            codex::check_open(&codex_home()?, expected, id)?;
            id.to_owned()
        }
        "claude" => claude::checked_cli_id(&claude_home()?, expected, id)?
            .ok_or("Claude has no saved session for this conversation.")?,
        _ => return Err(SCOPE.into()),
    };
    uuid::Uuid::parse_str(&source).map_err(|_| INVALID.into())
}

/// Returns a note for the user when the installed app version is untested.
pub fn open(provider: &str, expected: &str, id: &str) -> ReadResult<Option<String>> {
    let url = destination(provider, id)?;
    let (bundle, note) = native_target(provider)?;
    if expected.is_empty() {
        return Err(CHANGED.into());
    }
    match provider {
        "codex" => codex::check_open(&codex_home()?, expected, id)?,
        "claude" => claude::check_open(&claude_home()?, expected, id)?,
        _ => return Err(SCOPE.into()),
    }
    if scope(provider)? != expected {
        return Err(CHANGED.into());
    }
    dispatch(bundle, &url)?;
    Ok(note)
}

#[cfg(any(target_os = "macos", test))]
fn mac_app(provider: &str) -> ReadResult<(&'static str, &'static str, &'static str)> {
    match provider {
        "codex" => Ok((
            "/Applications/ChatGPT.app",
            "com.openai.codex",
            "26.1218.51550",
        )),
        "claude" => Ok((
            "/Applications/Claude.app",
            "com.anthropic.claudefordesktop",
            "19.39161.7",
        )),
        _ => Err(SCOPE.into()),
    }
}

#[cfg(any(target_os = "macos", test))]
fn verify_mac_app(
    provider: &str,
    bundle_id: &str,
    version: &str,
    schemes: &[u8],
) -> ReadResult<Option<String>> {
    let (_, expected_id, tested_version) = mac_app(provider)?;
    #[derive(serde::Deserialize)]
    struct Schemes {
        #[serde(rename = "CFBundleURLSchemes", default)]
        schemes: Vec<String>,
    }
    let registered: Vec<Schemes> = serde_json::from_slice(schemes).map_err(|_| INVALID)?;
    if bundle_id != expected_id
        || !registered
            .iter()
            .any(|s| s.schemes.iter().any(|s| s == provider))
    {
        return Err("The verified native app and URL scheme are unavailable.".into());
    }
    // App updates must not disable opening. The identifier and scheme checks above
    // still apply; a version change only tells the user it has not been tested.
    let name = if provider == "claude" {
        "Claude"
    } else {
        "ChatGPT"
    };
    Ok((version != tested_version).then(|| {
        format!("Sent to {name} {version}, which is untested. Last tested: {tested_version}.")
    }))
}

#[cfg(target_os = "macos")]
fn native_target(provider: &str) -> ReadResult<(&'static str, Option<String>)> {
    use std::process::{Command, Stdio};
    let (bundle, _, _) = mac_app(provider)?;
    let plist = Path::new(bundle).join("Contents/Info.plist");
    let extract = |field: &str, format: &str| -> ReadResult<Vec<u8>> {
        let result = Command::new("/usr/bin/plutil")
            .args(["-extract", field, format, "-o", "-"])
            .arg(&plist)
            .stdin(Stdio::null())
            .output()
            .map_err(|_| UNAVAILABLE)?;
        if !result.status.success() {
            return Err(UNAVAILABLE.into());
        }
        Ok(result.stdout)
    };
    let installed =
        String::from_utf8(extract("CFBundleIdentifier", "raw")?).map_err(|_| INVALID)?;
    let version =
        String::from_utf8(extract("CFBundleShortVersionString", "raw")?).map_err(|_| INVALID)?;
    let note = verify_mac_app(
        provider,
        installed.trim_end(),
        version.trim_end(),
        &extract("CFBundleURLTypes", "json")?,
    )?;
    Ok((bundle, note))
}

#[cfg(not(target_os = "macos"))]
fn native_target(_: &str) -> ReadResult<(&'static str, Option<String>)> {
    Err("Native opening has not been verified on this platform.".into())
}

#[cfg(target_os = "macos")]
fn dispatch(bundle: &str, url: &str) -> ReadResult<()> {
    use std::process::{Command, Stdio};
    let status = Command::new("/usr/bin/open")
        .args(["-a", bundle, url])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| UNAVAILABLE)?;
    if !status.success() {
        return Err("The native app could not open this conversation.".into());
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn dispatch(_: &str, _: &str) -> ReadResult<()> {
    Err("Native opening has not been verified on this platform.".into())
}
