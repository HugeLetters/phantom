//! The fake's Rename (#331), as the engine's: an action on the undo stack, carried out as it starts
//! (the fake's disk renames at once), whose undo renames it back. Refused as the engine refuses
//! it, by the same ladder (`lifecycle::moving::ladder`): by its lifecycle (as a Move), while a file
//! it gets is gone from the pretend disk (ADR 0014), where something is at the new name on the pretend disk
//! ([`taken_on_disk`](MemoryService::taken_on_disk)), or where another torrent in the list keeps its
//! files; its own name does nothing. The row shows the new name, and its info's as the original.
//! ⌘Z on a Rename whose torrent is moving is refused rather than wait.

use std::path::{Path, PathBuf};

use ::undo::{Part, What};
use lifecycle::moving::ladder::{AtName, Go};
use lifecycle::moving::{self as stages, ladder};
use lifecycle::{Event, Phase};
use proto::{AbsolutePath, Action, CantUndo, TorrentCommand, TorrentId, TorrentRefusal};

use super::MemoryService;

impl MemoryService {
    /// Something is at `path` on the pretend disk: a Rename to it, or back to it, is refused.
    #[cfg(test)]
    pub fn taken_on_disk(mut self, path: impl Into<PathBuf>) -> Self {
        self.taken_on_disk.insert(path.into());
        self
    }

    /// The name torrent `id` has on disk: its one file's, or its own folder's.
    fn disk_name(&self, id: TorrentId) -> Option<String> {
        match self.files.get(&id).map(Vec::as_slice) {
            Some([only]) => Some(only.path.to_string_lossy().into_owned()),
            _ => self.torrents.iter().find(|t| t.id == id)?.name.clone(),
        }
    }

    /// Renames torrent `id` to `name` now: the name it had, if it had another; none to its own
    /// name; or why not, as the engine refuses it.
    pub(super) fn rename(&mut self, id: TorrentId, name: &str) -> Result<Option<String>, TorrentRefusal> {
        let m = self.machines.get(&id).ok_or(TorrentRefusal::NotInList)?;
        lifecycle::decide(&m.state, &Event::Command(Action::Rename))?;
        let was = self.disk_name(id).ok_or(TorrentRefusal::NoInfoYet)?;
        let destination = self.destinations.get(&id).cloned().unwrap_or_else(super::downloads);
        let anothers = AbsolutePath::new(destination.clone())
            .ok()
            .and_then(|folder| self.anothers(id, &folder, Some(name)).map(|_| AbsolutePath::new(folder.join(name)).expect("absolute")));
        let asked = ladder::Asked {
            files: self.files_of(id),
            to: ladder::To::Own,
            name: Some(if was == name { AtName::Own } else { self.at_name(id, &destination, name) }),
            at_destination: ladder::AtDestination { anothers, found: Ok(Vec::new()), answer: None },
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
        self.take_name(id, name);
        Ok(Some(was))
    }

    /// Whether a file torrent `id` gets is gone from the pretend disk, whatever its phase says
    /// (ADR 0014): a Move or a Rename is refused then, as the engine's.
    pub(super) fn files_of(&self, id: TorrentId) -> ladder::Files {
        let Some(m) = self.machines.get(&id) else { return ladder::Files::Present };
        let gets = self.files.get(&id).into_iter().flatten().filter(|f| f.priority == proto::Priority::Normal);
        match gets.into_iter().any(|f| m.on_disk.get(&f.index) == Some(&None)) {
            true => ladder::Files::Missing { checking: m.state.phase.being_checked() },
            false => ladder::Files::Present,
        }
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

    /// Whether the top of the stack is a committed Rename whose torrent is moving now, or has a Move
    /// waiting its turn: its undo would wait for the move, so it's refused instead.
    pub(super) fn busy_rename(&self) -> bool {
        let Some(done) = self.undo.top().and_then(|p| p.done.as_ref()) else { return false };
        done.values().filter(|left| left.renamed.is_some()).any(|left| {
            let id = left.info.id;
            let moving = self.machines.get(&id).is_some_and(|m| matches!(m.state.phase, Phase::Moving { .. }));
            let lane = self.undo.lanes.get(&id).into_iter().flatten().filter_map(|s| self.undo.steps.get(s));
            moving || lane.into_iter().any(|s| matches!(s.what, What::Command(TorrentCommand::Move { .. })))
        })
    }

    /// What a Rename's undo, refused as a Rename is, says: the name it goes back to is taken, say.
    pub(super) fn undo_refused(id: TorrentId, why: TorrentRefusal) -> CantUndo {
        match why {
            TorrentRefusal::NameTaken { path } | TorrentRefusal::NameOfAnother { path, .. } => CantUndo::PathTaken { path },
            TorrentRefusal::NotInList => CantUndo::NotInList,
            TorrentRefusal::Moving => CantUndo::Busy,
            TorrentRefusal::DestinationUnavailable { reason, .. } => CantUndo::Destination { reason },
            TorrentRefusal::Deleting | TorrentRefusal::PartlyDeleted => CantUndo::Deleting,
            why => CantUndo::Refused { refusal: Box::new(proto::Refusal::Torrent { id, why }) },
        }
    }

    /// Whether a Remove or a Delete of torrent `id` waits behind step `seq`: a Rename waiting for it
    /// is cancelled, as a Move is.
    pub(super) fn removed_behind(&self, seq: u64, id: TorrentId) -> bool {
        let behind = self.undo.lanes.get(&id).into_iter().flatten().filter(|s| **s > seq).filter_map(|s| self.undo.steps.get(s));
        behind.into_iter().any(|s| {
            matches!(&s.what, What::Action(parts)
                if matches!(parts.get(&id), Some(Part::Doing(r)) if matches!(r.action, proto::UndoAction::Remove | proto::UndoAction::Delete)))
        })
    }
}

#[cfg(test)]
mod tests {
    use proto::{Content, File, Priority, Status, TorrentInfo};

    use super::*;

    /// As the engine's (ADR 0014): a Rename while a file it gets is gone from disk is refused,
    /// whatever its phase, so during a check too ("wait for the check to finish"), and it keeps its
    /// name. A Rename's undo renames it back through the same `rename`, so it's refused so too.
    #[test]
    fn a_rename_while_a_file_is_missing_is_refused() {
        let checking = TorrentInfo {
            id: 0,
            info_hash: format!("{:040x}", 0),
            name: Some("Album".into()),
            status: Status::Checking,
            content: Some(Content { size_bytes: 1 << 20, full_size_bytes: 1 << 20, progress_bytes: 1 << 20 }),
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
            index,
            path: path.into(),
            size_bytes: 1 << 19,
            progress_bytes: 1 << 19,
            priority: Priority::Normal,
            missing: false,
            mismatched: false,
            on_disk: true,
        };
        let mut fake = MemoryService::new()
            .with_torrents(vec![checking])
            .with_files(0, vec![file(0, "a.flac"), file(1, "b.flac")])
            .with_missing(0, &[1]);
        assert_eq!(fake.rename(0, "Disc"), Err(TorrentRefusal::BeingChecked));
        assert_eq!(fake.disk_name(0).as_deref(), Some("Album"), "it keeps its name");
    }
}
