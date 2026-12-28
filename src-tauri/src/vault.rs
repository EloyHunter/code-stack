//! Narrow read-only access to an explicitly chosen Knowledge Factory.
use crate::store::{scope_key, Scopes};
use std::{io, path::Path};

#[derive(serde::Serialize)]
pub struct Brief {
    r#where: String,
    current: String,
    waiting: String,
    updated: String,
}

pub fn guarded<T>(
    scope: &str,
    mut identities: impl FnMut() -> Scopes,
    read: impl FnOnce() -> io::Result<T>,
) -> Result<T, String> {
    let before = identities();
    let changed = "Verify the active profile and reload Code Stack.";
    if before.iter().all(Option::is_none) || scope_key(&before) != scope {
        return Err(changed.into());
    }
    let value = read();
    if identities() != before {
        return Err(changed.into());
    }
    value.map_err(|_| {
        if cfg!(target_os = "macos") {
            "Cannot read the selected vault. Check the local folder and project hub."
        } else {
            "Vault access is available only on macOS in this trial."
        }
        .into()
    })
}

#[cfg(not(target_os = "macos"))]
pub fn hubs(_: &Path) -> io::Result<Vec<String>> {
    Err(io::ErrorKind::Unsupported.into())
}
#[cfg(not(target_os = "macos"))]
pub fn brief(_: &Path, _: &str) -> io::Result<Brief> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(target_os = "macos")]
pub use local::{brief, hubs};

#[cfg(target_os = "macos")]
mod local {
    use super::*;
    use std::ffi::{CStr, CString};
    use std::fs::{File, OpenOptions};
    use std::io::{Error, ErrorKind, Read};
    use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd};
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    use std::path::Component;

    const MAX_BYTES: u64 = 1024 * 1024;
    const MAX_ENTRIES: usize = 4096;
    const INVALID: ErrorKind = ErrorKind::InvalidData;
    const WAITING: &str = "Waiting on you.md";

    struct Vault {
        projects: File,
        factory: File,
    }

    impl Vault {
        fn open(root: &Path) -> io::Result<Self> {
            if !root.is_absolute()
                || root.as_os_str().len() > 4096
                || root.components().any(|c| c == Component::ParentDir)
                || root.starts_with("/net")
                || root.starts_with("/Network")
            {
                return Err(INVALID.into());
            }
            // O_NOFOLLOW_ANY covers every ancestor. Keep subsequent lookups
            // relative to pinned directories even if a path is replaced.
            let base = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW_ANY)
                .open(root)?;
            local_volume(&base)?;
            let projects = open_at(&base, c"Projects", libc::O_DIRECTORY)?;
            let factory = open_at(&base, c"Factory", libc::O_DIRECTORY)?;
            regular(&factory, c"Playbook.md")?;
            Ok(Self { projects, factory })
        }
    }

    fn local_volume(file: &File) -> io::Result<()> {
        // SAFETY: fstatfs fills the provided struct on success.
        let mut info = std::mem::MaybeUninit::uninit();
        if unsafe { libc::fstatfs(file.as_raw_fd(), info.as_mut_ptr()) } != 0 {
            return Err(Error::last_os_error());
        }
        if unsafe { info.assume_init() }.f_flags & libc::MNT_LOCAL as u32 == 0 {
            return Err(INVALID.into());
        }
        Ok(())
    }

    fn open_at(dir: &File, name: &CStr, flags: i32) -> io::Result<File> {
        let flags = flags | libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK;
        // SAFETY: a live directory and single NUL-terminated entry, no O_CREAT.
        let fd = unsafe { libc::openat(dir.as_raw_fd(), name.as_ptr(), flags) };
        if fd < 0 {
            return Err(Error::last_os_error());
        }
        // SAFETY: openat returned a new owned descriptor.
        let file = unsafe { File::from_raw_fd(fd) };
        local_volume(&file)?;
        Ok(file)
    }

    fn regular(dir: &File, name: &CStr) -> io::Result<libc::stat> {
        let mut info = std::mem::MaybeUninit::uninit();
        // SAFETY: fstatat initializes info on success. Inspect without opening
        // devices, pipes or symlinks, then verify the opened descriptor again.
        let rc = unsafe {
            libc::fstatat(
                dir.as_raw_fd(),
                name.as_ptr(),
                info.as_mut_ptr(),
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if rc != 0 {
            return Err(Error::last_os_error());
        }
        let info = unsafe { info.assume_init() };
        if info.st_mode & libc::S_IFMT != libc::S_IFREG
            || info.st_nlink != 1
            || info.st_size as u64 > MAX_BYTES
        {
            return Err(INVALID.into());
        }
        Ok(info)
    }

    fn read(dir: &File, name: &str) -> io::Result<String> {
        let name = CString::new(name)?;
        let expected = regular(dir, &name)?;
        let file = open_at(dir, &name, 0)?;
        let meta = file.metadata()?;
        if !meta.is_file()
            || meta.nlink() != 1
            || meta.dev() != expected.st_dev as u64
            || meta.ino() != expected.st_ino
            || meta.len() > MAX_BYTES
        {
            return Err(INVALID.into());
        }
        let mut text = String::new();
        file.take(MAX_BYTES + 1).read_to_string(&mut text)?;
        if text.len() as u64 > MAX_BYTES || text.contains('\0') {
            return Err(INVALID.into());
        }
        Ok(text.replace("\r\n", "\n"))
    }

    // Use directory entries for exact spelling even on case-insensitive APFS.
    fn names(dir: &File) -> io::Result<Vec<String>> {
        let fd = dir.try_clone()?.into_raw_fd();
        // SAFETY: fdopendir consumes the descriptor on success only.
        let stream = unsafe { libc::fdopendir(fd) };
        if stream.is_null() {
            let err = Error::last_os_error();
            unsafe { libc::close(fd) };
            return Err(err);
        }
        let mut names = Vec::new();
        let result = loop {
            // SAFETY: this thread alone uses stream. Copy d_name before the
            // next readdir and distinguish end of directory from an error.
            let entry = unsafe {
                *libc::__error() = 0;
                libc::readdir(stream)
            };
            if entry.is_null() {
                let err = Error::last_os_error();
                break if err.raw_os_error() == Some(0) {
                    Ok(names)
                } else {
                    Err(err)
                };
            }
            if names.len() >= MAX_ENTRIES {
                break Err(INVALID.into());
            }
            let name = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) };
            names.push(name.to_str().unwrap_or_default().to_owned());
        };
        unsafe { libc::closedir(stream) };
        result
    }

    fn valid(hub: &str) -> bool {
        !matches!(hub, "" | "." | "..")
            && hub.trim() == hub
            && hub.len() <= 251
            && !hub.contains(['/', '\\', ':'])
            && !hub.chars().any(char::is_control)
    }

    pub fn hubs(root: &Path) -> io::Result<Vec<String>> {
        let vault = Vault::open(root)?;
        let mut hubs = Vec::new();
        for name in names(&vault.projects)? {
            if let Some(hub) = name.strip_prefix('_').and_then(|s| s.strip_suffix(".md")) {
                if valid(hub) && regular(&vault.projects, &CString::new(name.as_str())?).is_ok() {
                    hubs.push(hub.to_owned());
                }
            }
        }
        hubs.sort();
        Ok(hubs)
    }

    pub fn brief(root: &Path, hub: &str) -> io::Result<Brief> {
        if !valid(hub) {
            return Err(INVALID.into());
        }
        let vault = Vault::open(root)?;
        let name = format!("_{hub}.md");
        if !names(&vault.projects)?.contains(&name) {
            return Err(INVALID.into());
        }
        let project = read(&vault.projects, &name)?;
        let waiting = if names(&vault.factory)?.iter().any(|name| name == WAITING) {
            section(&read(&vault.factory, WAITING)?, hub)
        } else {
            String::new()
        };
        let (header, body) = project
            .strip_prefix("---\n")
            .and_then(|s| s.split_once("\n---\n"))
            .unwrap_or(("", &project));
        let updated = header
            .lines()
            .find_map(|line| line.strip_prefix("updated:"))
            .and_then(source_date)
            .unwrap_or_default();
        Ok(Brief {
            r#where: section(body, "Where it stands"),
            current: section(body, "Current state"),
            waiting,
            updated: updated.to_owned(),
        })
    }

    fn source_date(raw: &str) -> Option<&str> {
        let value = raw.trim();
        let date = match value.chars().next()? {
            quote @ ('\'' | '"') => value.strip_prefix(quote)?.strip_suffix(quote)?,
            _ => value,
        };
        if date.len() == 10 {
            let parsed = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
            return (parsed.to_string() == date).then_some(date);
        }
        if chrono::DateTime::parse_from_rfc3339(date).is_ok() {
            return Some(date);
        }
        // Validate the local timestamp with the same strict calendar and
        // time grammar. The temporary zone is never attached to the result.
        let (day, time) = date.split_once(' ')?;
        chrono::DateTime::parse_from_rfc3339(&format!("{day}T{time}Z")).ok()?;
        Some(date)
    }

    fn section(text: &str, heading: &str) -> String {
        let mut selected = false;
        let mut lines: Vec<&str> = Vec::new();
        let mut fence: Option<&str> = None;
        let mut comment = false;
        for line in text.lines() {
            let title = line.trim();
            // Ignore entire comment-bearing lines when seeking a heading.
            // Inside an excerpt stop there: dropping an inline comment
            // could otherwise hide a boundary such as "## Other <!-- ...".
            if fence.is_none() && (comment || line.contains("<!--")) {
                if selected {
                    break;
                }
                let mut rest = line;
                loop {
                    if !comment {
                        let Some((_, after)) = rest.split_once("<!--") else {
                            break;
                        };
                        comment = true;
                        rest = after;
                    }
                    let Some((body, after)) = rest.split_once("-->") else {
                        break;
                    };
                    if body.contains("<!--") {
                        return String::new();
                    }
                    comment = false;
                    rest = after;
                }
                continue;
            }
            // Never start from an example. Once selected, err on the side
            // of stopping early, even for an unterminated code block.
            if !selected {
                if let Some(marker) = fence {
                    if title.starts_with(marker)
                        && title
                            .trim_start_matches(marker.as_bytes()[0] as char)
                            .is_empty()
                    {
                        fence = None;
                    }
                    continue;
                }
                if title.starts_with("~~~") || title.starts_with("```") {
                    let marker = title.as_bytes()[0] as char;
                    fence = Some(&title[..title.len() - title.trim_start_matches(marker).len()]);
                    continue;
                }
            }
            // Treat even a malformed level-one or level-two heading as a
            // boundary. Only an exact level-two heading can start a section.
            if title.starts_with('#') && !title.starts_with("###") {
                if selected {
                    break;
                }
                selected = line.trim_end().strip_prefix("## ") == Some(heading);
            } else if selected {
                // A Setext title may span the entire preceding paragraph.
                // Treat ambiguous horizontal rules the same way.
                if !title.is_empty()
                    && (title.bytes().all(|b| b == b'=') || title.bytes().all(|b| b == b'-'))
                {
                    while lines.last().is_some_and(|s| !s.trim().is_empty()) {
                        lines.pop();
                    }
                    break;
                }
                lines.push(line);
            }
        }
        lines.join("\n").trim().to_owned()
    }
}

#[cfg(all(test, target_os = "macos"))]
#[path = "vault_tests.rs"]
mod tests;
