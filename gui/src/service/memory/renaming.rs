//! The fake's Rename (#331), as the engine's: an action on the undo stack, carried out as it starts
//! (the fake's disk renames at once), whose undo renames it back. Refused as the engine refuses
//! it, by the same ladder (`lifecycle::moving::ladder`): by its lifecycle (as a Move), while a file
//! it gets is gone from the pretend disk (ADR 0014), where something is at the new name on the pretend disk
//! ([`taken_on_disk`](MemoryService::taken_on_disk)), or where another torrent in the list keeps its
//! files; its own name does nothing. The row shows the new name, and its info's as the original.
//! ⌘Z on a Rename whose torrent is moving is refused rather than wait.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use lifecycle::Event;
use lifecycle::moving::ladder::{AtName, Go};
use lifecycle::moving::{self as stages, ladder};
use proto::{AbsolutePath, Action, FilePath, TorrentId, TorrentRefusal};

use super::MemoryService;

/// A Rename's name before, and where each file its answer renamed on the way was (#1332).
type Was = (String, BTreeMap<usize, FilePath>);

impl MemoryService {
    /// Something is at `path` on the pretend disk: a Rename to it, or back to it, is refused.
    #[cfg(any(test, feature = "headless"))]
    pub fn taken_on_disk(mut self, path: impl Into<PathBuf>) -> Self {
        self.taken_on_disk.insert(path.into());
        self
    }

    /// A folder is at `path` on the pretend disk (#1331), made by the person: Move to Folder… lists it
    /// when it's inside a torrent's own folder.
    #[cfg(any(test, feature = "headless"))]
    pub fn folder_on_disk(mut self, path: impl Into<PathBuf>) -> Self {
        self.folders_on_disk.insert(path.into());
        self
    }

    /// The name torrent `id` has on disk: its one file's, or its own folder's.
    fn disk_name(&self, id: TorrentId) -> Option<String> {
        match self.files.get(&id).map(Vec::as_slice) {
            Some([only]) => Some(only.path.to_string_lossy().into_owned()),
            _ => self.torrents.iter().find(|t| t.id == id)?.name.clone(),
        }
    }

    /// Renames torrent `id` to `name` now, `clash` answering what's at it: the name it had, if it
    /// had another, with where each file its answer renamed on the way was (#1332); none to its own
    /// name; or why not, as the engine refuses it. Answered, what was there is the torrent's from then
    /// on: Replace sent it to the Trash, and Use existing took it, which a Check follows, as after the
    /// engine's; Rename left it, and the file went beside it, numbered or as named.
    pub(super) fn rename(&mut self, id: TorrentId, name: &str, clash: Option<&proto::Answered>) -> Result<Option<Was>, TorrentRefusal> {
        let m = self.machines.get(&id).ok_or(TorrentRefusal::NotInList)?;
        lifecycle::decide(&m.state, &Event::Command(Action::Rename))?;
        let was = self.disk_name(id).ok_or(TorrentRefusal::NoInfoYet)?;
        let destination = self.destinations.get(&id).cloned().unwrap_or_else(super::downloads);
        let anothers = AbsolutePath::new(destination.clone())
            .ok()
            .and_then(|folder| self.anothers(id, &folder, Some(name)).map(|_| AbsolutePath::new(folder.join(name)).expect("absolute")));
        let at_name = if was == name { AtName::Own } else { self.at_name(id, &destination, name) };
        let first = self.files.get(&id).and_then(|fs| fs.first()).map_or(0, |f| f.index);
        // Something at the new name: as the engine finds it at its first file's path there, a clash
        // (Q2 of ADR 0015's step 5). The fake has no inodes: never its own (#517).
        let found = match &at_name {
            AtName::Taken(path) => vec![proto::Found { index: first, path: path.clone(), dev: 1, ino: id, len: 0, secs: 0, nanos: 0 }],
            AtName::Own | AtName::Free | AtName::Itself { .. } | AtName::Anothers { .. } => Vec::new(),
        };
        let mut files = self.files_at(id, &[]);
        if let (Some(first), Some(at)) = (files.first_mut(), found.into_iter().next()) {
            first.at_target = Some(at);
        }
        let asked = ladder::Asked {
            to: ladder::To::Own,
            name: Some(at_name),
            at_destination: ladder::AtDestination { anothers, found: Ok(files), answer: clash },
        };
        match stages::ladder(&asked) {
            Ok(Go::Moves) => {}
            Ok(Go::Nothing) => return Ok(None),
            Err(why) => {
                let shown = || self.torrents.iter().find(|t| t.id == id).map(|t| t.display_name().to_owned()).unwrap_or_default();
                return Err(why
                    .named(&asked.to, shown)
                    .unwrap_or_else(|reason| TorrentRefusal::DestinationUnavailable { action: Action::Rename, reason }));
            }
        }
        let (mut name, mut placed) = (name.to_owned(), BTreeMap::new());
        if let (Some(AtName::Taken(path)), Some(answer), Ok(at)) = (&asked.name, clash, &asked.at_destination.found) {
            // The file its answer renames goes beside what's there (#1332), which stays.
            let listed: Vec<(usize, PathBuf)> = self.files.get(&id).into_iter().flatten().map(|f| (f.index, f.path.clone())).collect();
            let indices: Vec<usize> = listed.iter().map(|(i, _)| *i).collect();
            let (base, news): (PathBuf, Vec<FilePath>) = match &listed[..] {
                [_] => (destination.clone(), vec![FilePath::new(name.clone()).expect("a name")]),
                _ => (destination.join(&name), listed.iter().map(|(_, p)| super::moving::written_path(p)).collect()),
            };
            let renamed = self.renames(id, at, &indices, &news, answer, &base)?;
            if renamed.is_empty() {
                self.taken_on_disk.retain(|p| p != &**path);
            }
            let uses = |(f, &i): (&ladder::File, &usize)| f.clashing().is_some() && answer.choice(i) == Some(proto::Choice::UseExisting);
            if at.iter().zip(&indices).any(uses) {
                self.event(id, Event::Command(Action::Check));
            }
            match &listed[..] {
                [_] => name = renamed.into_values().next().map_or(name, |p| p.to_string()),
                _ => {
                    placed =
                        listed.iter().filter(|(i, _)| renamed.contains_key(i)).map(|(i, p)| (*i, super::moving::written_path(p))).collect();
                    self.set_paths(id, &renamed);
                }
            }
        }
        self.take_name(id, &name);
        Ok(Some((was, placed)))
    }

    /// What's at the name `name` in `folder` for torrent `id`, as the engine finds it for a Rename
    /// and a Move under a new name (#270): something on the pretend disk, or another listed
    /// torrent's place. The fake has no inodes: it never finds the torrent itself in another spelling.
    pub(super) fn at_name(&self, id: TorrentId, folder: &Path, name: &str) -> AtName {
        let at = folder.join(name);
        let path = || AbsolutePath::new(at.clone()).expect("absolute");
        let folded = |p: &Path| p.to_string_lossy().to_lowercase();
        if self.taken_on_disk.iter().any(|p| folded(p) == folded(&at)) {
            return AtName::Taken(path());
        }
        let theirs = self.torrents.iter().filter(|t| t.id != id).find(|t| t.location.as_deref().is_some_and(|l| folded(l) == folded(&at)));
        match theirs {
            Some(other) => AtName::Anothers { path: path(), other: other.display_name().to_owned() },
            None => AtName::Free,
        }
    }
    /// Torrent `id` is called `name` on disk from now: its row shows it, its info's as the original.
    pub(super) fn take_name(&mut self, id: TorrentId, name: &str) {
        if let Some([only]) = self.files.get_mut(&id).map(Vec::as_mut_slice) {
            only.path = PathBuf::from(name);
        }
        if let Some(t) = self.torrent_mut(id) {
            let original = t.original_name.take().or_else(|| t.name.clone());
            t.name = Some(name.to_owned());
            t.original_name = original.filter(|o| o != name);
        }
        self.refresh(id);
        self.changed = true;
    }

    /// Whether a Remove or a Delete of torrent `id` waits behind step `seq`: a Rename waiting for it
    /// is cancelled, as a Move is.
    pub(super) fn removed_behind(&self, seq: u64, id: TorrentId) -> bool {
        self.undo.removed_behind(seq, id, |r| matches!(r.doing, super::steps::Doing::Remove | super::steps::Doing::Delete))
    }
}

#[cfg(test)]
mod tests {
    use proto::{Content, File, Priority, Status, TorrentInfo};

    use super::*;

    /// As the engine's (rule 7): a Rename while a file it gets is gone from disk goes, file by file: the
    /// missing one stays missing under the new name.
    #[test]
    fn a_rename_while_a_file_is_missing_goes() {
        let checking = TorrentInfo {
            id: 0,
            info_hash: format!("{:040x}", 0),
            name: Some("Album".into()),
            status: Status::Paused,
            content: Some(Content { size_bytes: 1 << 20, full_size_bytes: 1 << 20, progress_bytes: Some(1 << 20) }),
            uploaded_bytes: 0,
            download_bytes_per_sec: 0,
            upload_bytes_per_sec: 0,
            live_peers: 0,
            original_name: None,
            trackers: Vec::new(),
            location: None,
            actions: proto::Actions::default(),
        };
        let file = |index, path: &str| File {
            original: None,
            index,
            path: path.into(),
            size_bytes: 1 << 19,
            progress_bytes: Some(1 << 19),
            priority: Priority::Normal,
            missing: false,
            mismatched: false,
            on_disk: true,
            too_big: None,
        };
        let mut fake = MemoryService::new()
            .with_torrents(vec![checking])
            .with_files(0, vec![file(0, "a.flac"), file(1, "b.flac")])
            .with_missing(0, &[1]);
        assert_eq!(fake.rename(0, "Disc", None), Ok(Some(("Album".into(), Default::default()))));
        assert_eq!(fake.disk_name(0).as_deref(), Some("Disc"), "renamed");
    }
}
