use super::*;
use crate::activity::Observation;
use std::fs::{Metadata, OpenOptions};
use std::time::SystemTime;

pub(super) type Rows = [(String, String)];
pub(super) type Results = BTreeMap<String, Observation>;

// SQLite can store a DOS drive path while canonicalize returns its verbatim
// equivalent. Only normalize absolute local drive prefixes; keep the path
// checks for reparse points and drive type at the eventual file access.
pub(super) fn local_spelling(path: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let mut parts = path.components();
        let Component::Prefix(prefix) = parts.next()? else {
            return None;
        };
        let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
            return None;
        };
        if parts.next() != Some(Component::RootDir) {
            return None;
        }
        let mut out = PathBuf::from(format!("{}:\\", char::from(letter.to_ascii_uppercase())));
        for part in parts {
            let Component::Normal(name) = part else {
                return None;
            };
            out.push(name);
        }
        Some(out)
    }
    #[cfg(not(windows))]
    {
        Some(path.into())
    }
}

#[cfg(all(windows, test))]
#[test]
fn local_drive_spelling_preserves_the_drive_and_excludes_network_paths() {
    assert_eq!(
        local_spelling(Path::new(r"c:\example")),
        local_spelling(Path::new(r"\\?\C:\example"))
    );
    assert!(local_spelling(Path::new(r"\\server\share\example")).is_none());
    assert!(local_spelling(Path::new(r"\\?\UNC\server\share\example")).is_none());
}

#[derive(Clone, PartialEq, Eq)]
struct Stamp {
    size: u64,
    time: SystemTime,
    #[cfg(unix)]
    inode: u64,
    #[cfg(unix)]
    device: u64,
}
fn stamp(meta: &Metadata) -> Option<Stamp> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    if !meta.is_file() {
        return None;
    }
    Some(Stamp {
        size: meta.len(),
        time: meta.modified().ok()?,
        #[cfg(unix)]
        inode: meta.ino(),
        #[cfg(unix)]
        device: meta.dev(),
    })
}

// Only retain parsed fields. Recheck the pathname and opened descriptor before
// caching a sample, including its inode on Unix. An append during a sample
// leaves the record unknown until the next poll.
pub(super) struct FileCache<T>(BTreeMap<PathBuf, (Stamp, Option<T>)>);
impl<T> Default for FileCache<T> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}
impl<T: Clone> FileCache<T> {
    pub fn read(
        &mut self,
        path: &Path,
        budget: &mut u64,
        max_cost: u64,
        parse: impl FnOnce(File, u64) -> Option<T>,
    ) -> Option<T> {
        self.read_update(path, budget, |file, size, _, budget| {
            if *budget < size.min(max_cost) {
                *budget = 0;
                return Err(());
            }
            *budget -= size.min(max_cost);
            Ok(parse(file, size))
        })
    }

    pub fn read_update(
        &mut self,
        path: &Path,
        budget: &mut u64,
        parse: impl FnOnce(File, u64, Option<&T>, &mut u64) -> Result<Option<T>, ()>,
    ) -> Option<T> {
        let before = stamp(&local_metadata(path).ok()?)?;
        if let Some((saved, value)) = self.0.get(path) {
            if *saved == before {
                return value.clone();
            }
        }
        #[cfg(unix)]
        let prior = self.0.get(path).and_then(|(stamp, value)| {
            (stamp.inode == before.inode
                && stamp.device == before.device
                && stamp.size < before.size
                && stamp.time <= before.time)
                .then_some(value.as_ref())
                .flatten()
        });
        #[cfg(not(unix))]
        let prior = None;
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let file = options.open(path).ok()?;
        if stamp(&file.metadata().ok()?)? != before {
            return None;
        }
        let value = parse(file, before.size, prior, budget).ok()?;
        if stamp(&local_metadata(path).ok()?)? != before {
            return None;
        }
        if self.0.len() >= 2048 && !self.0.contains_key(path) {
            self.0.clear();
        }
        self.0.insert(path.to_owned(), (before, value.clone()));
        value
    }
}

#[derive(Default)]
pub(crate) struct Reader {
    scope: String,
    rollouts: FileCache<codex::activity::Lifecycle>,
    desktop: FileCache<claude::activity::DesktopTurn>,
    markers: FileCache<claude::activity::Marker>,
    claude_turns: BTreeMap<String, claude::activity::Progress>,
    budget: u64,
}

impl Reader {
    pub fn select(&mut self, scope: &str) {
        if self.scope != scope {
            *self = Self {
                scope: scope.to_owned(),
                ..Self::default()
            };
        }
        self.budget = 32 << 20;
    }

    pub fn sample(&mut self, provider: &str, profile: &str, rows: &Rows, result: &mut Results) {
        let now = crate::store::now();
        match provider {
            "codex" => {
                if let Ok(home) = codex_home() {
                    let _ = codex::activity::sample(
                        &home,
                        profile,
                        rows,
                        result,
                        &mut self.rollouts,
                        &mut self.budget,
                        now,
                    );
                }
            }
            "claude" => {
                if let Ok(home) = claude_home() {
                    let markers = dirs::home_dir().map(|p| p.join(".claude").join("sessions"));
                    let _ = claude::activity::sample(
                        &home,
                        profile,
                        markers.as_deref(),
                        rows,
                        result,
                        &mut self.desktop,
                        &mut self.markers,
                        &mut self.claude_turns,
                        &mut self.budget,
                        now,
                    );
                }
            }
            _ => {}
        }
    }
}
