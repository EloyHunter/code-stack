//! Resolve macOS background-read paths one component at a time. Calling
//! canonicalize first would already look up the target on a removable disk.
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};

fn allow_component(path: &Path) -> io::Result<()> {
    let name = path.as_os_str().as_encoded_bytes();
    let mounted = name.eq_ignore_ascii_case(b"/Volumes")
        || name.eq_ignore_ascii_case(b"/System/Volumes/Data/Volumes");
    #[cfg(test)]
    let mounted = mounted || super::tests::volume::on_fixture_mount(path);
    if mounted {
        return Err(io::Error::new(
            ErrorKind::PermissionDenied,
            "Volume access requires an explicit action",
        ));
    }
    Ok(())
}

pub(super) fn resolve_with(
    path: &Path,
    mut read_link: impl FnMut(&Path) -> io::Result<Option<PathBuf>>,
) -> io::Result<PathBuf> {
    fn walk(
        path: &Path,
        current: &mut PathBuf,
        links: &mut usize,
        read_link: &mut impl FnMut(&Path) -> io::Result<Option<PathBuf>>,
    ) -> io::Result<()> {
        for part in path.components() {
            match part {
                Component::RootDir => *current = PathBuf::from("/"),
                Component::CurDir => {}
                Component::ParentDir => {
                    // A file/.. traversal is invalid even if its lexical parent exists.
                    read_link(&current.join("."))?;
                    current.pop();
                }
                Component::Normal(name) => {
                    current.push(name);
                    allow_component(current)?;
                    if let Some(target) = read_link(current)? {
                        if *links == 0 {
                            return Err(io::Error::new(ErrorKind::InvalidData, "Too many links"));
                        }
                        *links -= 1;
                        current.pop();
                        walk(&target, current, links, read_link)?;
                    }
                }
                Component::Prefix(_) => return Err(ErrorKind::InvalidInput.into()),
            }
        }
        Ok(())
    }

    if !path.is_absolute() {
        return Err(ErrorKind::InvalidInput.into());
    }
    let mut current = PathBuf::from("/");
    let mut remaining_links = 40;
    walk(path, &mut current, &mut remaining_links, &mut read_link)?;
    Ok(current)
}

pub(crate) fn automatic_path(path: &Path) -> io::Result<PathBuf> {
    resolve_with(path, |part| {
        if fs::symlink_metadata(part)?.is_symlink() {
            return fs::read_link(part).map(Some);
        }
        Ok(None)
    })
}

// Provider records, SQLite sidecars and rollout files must themselves be
// regular files. Resolve their ancestors while leaving the leaf for lstat.
pub(super) fn entry(path: &Path) -> io::Result<PathBuf> {
    let name = path.file_name().ok_or(ErrorKind::InvalidInput)?;
    let parent = automatic_path(path.parent().ok_or(ErrorKind::InvalidInput)?)?;
    let entry = parent.join(name);
    allow_component(&entry)?;
    Ok(entry)
}
