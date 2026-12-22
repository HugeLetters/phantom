//! The folders on disk inside a torrent's own folder, for Move to Folder…'s list (#1331,
//! `proto::Request::Folders`). Real folders only: one that's a symlink, or on another volume than
//! the torrent's folder (a mount point), isn't listed or gone into, so a file placed in a listed
//! folder stays inside the torrent's folder on its drive. Phantom's own (`.phantom`), names a file
//! can't have, and hidden ones (a leading `.`, which Finder doesn't show) are left out too.

use std::path::Path;

use proto::{FileName, FilePath, FolderOnDisk};

use crate::platform::fs::{self, MetadataExt};

/// What's at a name in a folder, as the walk needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entry {
    /// A folder, not a symlink to one, on volume `dev`.
    Folder { dev: u64 },
    /// Anything else: a file, a symlink, something unreadable.
    Other,
}

/// The folders in `own`, every level down, by path. None when `own` can't be read.
pub fn on_disk(own: &Path) -> Vec<FolderOnDisk> {
    let Ok(top) = fs::metadata(own) else { return Vec::new() };
    walk(top.dev(), &|folder| {
        let Ok(entries) = std::fs::read_dir(own.join(folder)) else { return Vec::new() };
        entries
            .filter_map(Result::ok)
            .map(|e| {
                let entry = match fs::symlink_metadata(e.path()) {
                    Ok(m) if m.file_type().is_dir() => Entry::Folder { dev: m.dev() },
                    _ => Entry::Other,
                };
                (e.file_name().to_string_lossy().into_owned(), entry)
            })
            .collect()
    })
}

/// The folders found from the top on volume `dev`, by path: `read` lists what's in a folder, by its
/// path inside the top one (empty for the top).
fn walk(dev: u64, read: &dyn Fn(&str) -> Vec<(String, Entry)>) -> Vec<FolderOnDisk> {
    let mut found = Vec::new();
    let mut pending = vec![String::new()];
    while let Some(folder) = pending.pop() {
        for (name, entry) in read(&folder) {
            if name.starts_with('.') || FileName::new(name.as_str()).is_err() {
                continue;
            }
            let Entry::Folder { dev: here } = entry else { continue };
            if here != dev {
                continue;
            }
            let path = if folder.is_empty() { name } else { format!("{folder}/{name}") };
            if let Ok(at) = FilePath::new(path.as_str()) {
                found.push(at);
                pending.push(path);
            }
        }
    }
    found.sort();
    found
        .into_iter()
        .map(|path| {
            let items = read(path.as_str()).iter().filter(|(name, _)| !name.starts_with('.')).count();
            FolderOnDisk { path, items }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(found: &[FolderOnDisk]) -> Vec<&str> {
        found.iter().map(|f| f.path.as_str()).collect()
    }

    /// A folder made by hand is listed, every level down, with what's in it; a symlink to a folder,
    /// a file and a hidden folder aren't, nor anything in them.
    #[cfg(unix)]
    #[test]
    fn real_folders_are_listed_and_symlinks_arent() {
        let dir = tempfile::tempdir().unwrap();
        let own = dir.path().join("Lost Extra");
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir_all(own.join("haha/deep")).unwrap();
        std::fs::create_dir_all(own.join(".hidden/inner")).unwrap();
        std::fs::create_dir_all(elsewhere.join("inside")).unwrap();
        std::fs::write(own.join("haha/mine.nfo"), b"x").unwrap();
        std::fs::write(own.join("a.mkv"), b"x").unwrap();
        std::os::unix::fs::symlink(&elsewhere, own.join("link")).unwrap();
        let found = on_disk(&own);
        assert_eq!(paths(&found), ["haha", "haha/deep"]);
        assert_eq!(found[0].items, 2, "deep and mine.nfo");
        assert_eq!(found[1].items, 0);
    }

    /// A folder on another volume (a mount point) isn't listed, nor what's in it: what's read below
    /// it would be another drive's.
    #[test]
    fn a_mount_point_isnt_listed() {
        let read = |folder: &str| -> Vec<(String, Entry)> {
            match folder {
                "" => vec![("S1".into(), Entry::Folder { dev: 1 }), ("disk".into(), Entry::Folder { dev: 2 })],
                "disk" => vec![("inside".into(), Entry::Folder { dev: 2 })],
                _ => Vec::new(),
            }
        };
        assert_eq!(paths(&walk(1, &read)), ["S1"]);
    }

    /// Phantom's own folder and names a file can't have aren't listed.
    #[test]
    fn phantoms_own_isnt_listed() {
        let read = |folder: &str| -> Vec<(String, Entry)> {
            match folder {
                "" => vec![
                    (".phantom".into(), Entry::Folder { dev: 1 }),
                    ("a:b".into(), Entry::Folder { dev: 1 }),
                    ("ok".into(), Entry::Folder { dev: 1 }),
                ],
                _ => Vec::new(),
            }
        };
        assert_eq!(paths(&walk(1, &read)), ["ok"]);
    }
}
