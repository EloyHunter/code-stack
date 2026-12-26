//! Every metadata connection holds a shared OS file lock for its lifetime.
//! Destructive maintenance holds an exclusive lock across the SQLite file family.
use crate::store;
use rusqlite::{Connection, ErrorCode};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

fn regular_or_missing(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if meta.nlink() != 1 {
                    return Err(io::Error::other("Unexpected linked cache file"));
                }
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    return Err(io::Error::other("Unexpected cache reparse point"));
                }
            }
            Ok(true)
        }
        Ok(_) => Err(io::Error::other("Unexpected cache file type")),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}
fn database_files(path: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    ["-shm", "-wal", "-journal", ""]
        .into_iter()
        .map(move |suffix| {
            let mut name = path.as_os_str().to_owned();
            name.push(suffix);
            PathBuf::from(name)
        })
}

pub fn database_path(path: &Path) -> io::Result<PathBuf> {
    let invalid = || io::Error::other("Unexpected local database path");
    let parent = path.parent().ok_or_else(invalid)?;
    let name = path.file_name().ok_or_else(invalid)?;
    let meta = fs::symlink_metadata(parent)?;
    if !meta.is_dir() {
        return Err(invalid());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(invalid());
        }
    }
    // Resolve ancestor aliases such as macOS /var before NOFOLLOW reaches
    // SQLite. Never canonicalize the database file or its sidecars.
    let path = fs::canonicalize(parent)?.join(name);
    for item in database_files(&path) {
        regular_or_missing(&item)?;
    }
    Ok(path)
}
pub struct Access {
    _lock: File,
    path: PathBuf,
    exclusive: bool,
}
impl Access {
    pub fn acquire(path: &Path, exclusive: bool) -> Result<Self, String> {
        let blocked = || "Code Stack could not safely access its local metadata cache.".to_string();
        let path = database_path(path).map_err(|_| blocked())?;
        let parent = path.parent().ok_or_else(blocked)?;
        let lock = parent.join("metadata.lock");
        regular_or_missing(&lock).map_err(|_| blocked())?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(lock)
            .map_err(|_| blocked())?;
        if exclusive {
            file.lock()
        } else {
            file.lock_shared()
        }
        .map_err(|_| blocked())?;
        let access = Self {
            _lock: file,
            path,
            exclusive,
        };
        for item in database_files(&access.path) {
            regular_or_missing(&item).map_err(|_| blocked())?;
        }
        Ok(access)
    }
    pub fn clear(&self) -> Result<(), String> {
        if !self.exclusive {
            return Err("Cache maintenance requires exclusive access.".into());
        }
        for file in database_files(&self.path) {
            if regular_or_missing(&file).map_err(|_| "Unexpected cache file.")? {
                fs::remove_file(file).map_err(|_| "The local cache could not be cleared.")?;
            }
        }
        Ok(())
    }
    pub fn open(&self) -> Result<Connection, String> {
        let checked: rusqlite::Result<Option<Connection>> = (|| {
            let c = store::database(&self.path)?;
            if self.exclusive {
                let result: String = c.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
                if result != "ok" {
                    return Ok(None);
                }
            }
            Ok(Some(c))
        })();
        match checked {
            Ok(Some(c)) => Ok(c),
            Err(ref err)
                if !matches!(
                    err.sqlite_error_code(),
                    Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt)
                ) =>
            {
                Err(super::db_error_string())
            }
            _ if self.exclusive => {
                self.clear()?;
                store::database(&self.path).map_err(super::db_error)
            }
            _ => Err(super::db_error_string()),
        }
    }
}
