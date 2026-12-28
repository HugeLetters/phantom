//! Replace (#374): a torrent whose files don't match moves each file at its paths that
//! isn't its own to the Trash (the same trashing a Move to Trash does, closing the file as it goes:
//! nothing reaches it there, and nothing is erased), makes it again, noted Chosen, then is
//! checked. The file made again holds the pieces of the person's that still hash as the torrent
//! says, copied from it before it's let go of (`reuse`, #903), and holes elsewhere: the check marks
//! those pieces, and only the rest is downloaded. Not a step on Undo's stack: Finder's Put Back
//! brings a file back, and the torrent's files don't match again.
//!
//! It's a step of its torrent's lane (`steps.rs`): the trashing and the making run on a blocking
//! task, never the actor's, and the client's answer waits for it ([`Actor::over_ended`]), as for a
//! Move to Trash. Meanwhile what comes for the torrent waits behind it, and a size check of it sees
//! nothing, as while librqbit checks it: a file gone to the Trash and not made again yet is neither
//! missing nor got from nothing.
//!
//! Each file made again is the torrent's to write, as its note says: a crash between the trashing
//! and the check leaves nothing of the person's at its path.
//!
//! The person was asked about the files in `asked`: one that doesn't match now and isn't among them
//! refuses the Replace whole, so nothing they didn't answer for goes to the Trash.
//!
//! The files the person keeps (`keep`, #1332) are set Off first, as Set priority does, and aren't
//! trashed: one Off that isn't the torrent's stops nothing, and gets a stub, never a file at its path
//! (rule 6, ADR 0015 #912). The Off stays whatever the Replace does next.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use anyhow::Context;
use proto::{Action, KeptWhy, TorrentId};

use super::super::notes::{Identity, Note, Why};
use super::super::{Failure, reuse, trash};
use super::steps::Over;
use super::undoing::name_of;
use super::work::TaskEnd;
use super::{Actor, Event, Kept, Refusal, ToTrash, to_trash};

/// How a Replace's trashing ended: what couldn't go to the Trash, and each file made again
/// where the person's went (by index; none if it couldn't be made).
pub(super) struct Ended {
    pub id: TorrentId,
    kept: Vec<(PathBuf, KeptWhy)>,
    made: Vec<(usize, Option<Identity>)>,
}

impl Actor {
    /// Replace the files of torrent `id` that aren't its own, step `seq`: refused as the command
    /// is, before anything moves; else its trashing starts, and [`Actor::over_ended`] answers.
    pub(super) async fn replace(&mut self, id: TorrentId, seq: u64, keep: BTreeSet<usize>, asked: Option<Vec<PathBuf>>) {
        if let Err(e) = self.start_replace(id, keep, asked).await {
            self.step_ended(seq, id, Over::Command, Err(e));
            return;
        }
        self.work.replace(id, seq);
    }

    async fn start_replace(&mut self, id: TorrentId, keep: BTreeSet<usize>, asked: Option<Vec<PathBuf>>) -> Result<(), Failure> {
        // As any command: decided on librqbit and the disk as they are now.
        self.poll_torrent(id).await;
        let torrent = self.torrents.get(&id).ok_or(Failure::torrent(id, Refusal::NotInList))?;
        lifecycle::decide(&torrent.lifecycle, &Event::Command(Action::Replace)).map_err(|why| Failure::torrent(id, why))?;
        let record = self.with_info(id)?;
        // One kept goes nowhere, so another torrent's use of it refuses nothing.
        let mut used = self.used_by_others(id, &record.paths());
        used.retain(|i, _| !keep.contains(i));
        let mut theirs = lifecycle::gate::over(&torrent.lifecycle.phase, &used).map_err(|why| Failure::torrent(id, why))?;
        // Nothing goes to the Trash that the person wasn't asked about: they're asked again.
        let yours = self.yours(id);
        if asked.is_some_and(|asked| yours.iter().any(|path| !asked.contains(path))) {
            return Err(Failure::torrent(id, Refusal::AsksFirst { yours }));
        }
        let kept: Vec<usize> = theirs.intersection(&keep).copied().collect();
        if !kept.is_empty() {
            self.set_priority(id, &kept, proto::Priority::Off).await?;
            theirs.retain(|i| !keep.contains(i));
        }
        let record = self.with_info(id)?;
        let hash = record.info_hash.clone();
        let destination = record.destination.to_path_buf();
        let layout = record.info.as_ref().and_then(reuse::Layout::of);
        let lens: Vec<u64> = record.info.iter().flat_map(|info| info.files.iter().map(|f| f.len)).collect();
        let ToTrash { location, files: paths, single, .. } = to_trash(record).context("a torrent with info has its files")?;
        let files: Vec<(usize, PathBuf)> = theirs.iter().filter_map(|&i| Some((i, paths.get(i)?.clone()))).collect();
        let (trash, storage) = (self.trash.clone(), self.factory.storage().clone());
        self.work.tasks.spawn_blocking(move || {
            // The person's copies, open before they go: what still hashes of them is kept (#903).
            let theirs: BTreeMap<usize, std::fs::File> = files.iter().filter_map(|(i, path)| Some((*i, reuse::open(path)?))).collect();
            let matching = layout.as_ref().map(|l| l.matching(&theirs, &paths)).unwrap_or_default();
            let plan = trash::plan_files(&location, &files.iter().map(|(_, p)| p.clone()).collect::<Vec<_>>(), single);
            let carried = storage.take(&hash, &plan, &files, &trash, |_| (), &AtomicBool::new(false));
            let went: BTreeSet<PathBuf> = carried.moved.iter().map(|t| t.from.clone()).collect();
            // Made again where the person's went, before anything else can be put there, with the
            // pieces of theirs that still hash.
            let made: Vec<(usize, Option<std::fs::File>)> = files
                .iter()
                .filter(|(_, path)| went.contains(path))
                .map(|(i, path)| {
                    let made = made_empty(&destination, path);
                    if let (Some(into), Some(from), Some(layout)) = (&made, theirs.get(i), &layout) {
                        match layout.copy(*i, &matching, from, into) {
                            Ok(kept) => {
                                tracing::info!(path = %path.display(), kept, "Replace kept the bytes of the person's file that still match")
                            }
                            Err(e) => {
                                tracing::warn!(path = %path.display(), "Replace couldn't copy what matches of the person's file: {e}")
                            }
                        }
                    }
                    (*i, made)
                })
                .collect();
            // Only now: a crash until then leaves one nothing was copied into empty, safe to download into.
            let identity = |i: usize, file: std::fs::File| {
                let _ = super::super::storage::lasting(&file, lens.get(i).copied().unwrap_or(0));
                Identity::of_file(&file)
            };
            let made = made.into_iter().map(|(i, file)| (i, file.and_then(|file| identity(i, file)))).collect();
            TaskEnd::Replaced(Ended { id, kept: carried.kept, made })
        });
        Ok(())
    }

    /// A Replace's trashing ended: each file made again is the torrent's, noted Chosen; one
    /// that couldn't be made is still not its own. One that couldn't go to the Trash refuses it, and
    /// the next size check, or a press, finds the rest; else it's checked. Then its lane goes on.
    pub(super) async fn over_ended(&mut self, ended: Ended) {
        let Ended { id, kept, made } = ended;
        let Some(seq) = self.work.replaced(id) else { return };
        let answer = self.noted_over(id, kept, made).await;
        self.poll_torrent(id).await;
        self.step_ended(seq, id, Over::Command, answer);
    }

    async fn noted_over(
        &mut self,
        id: TorrentId,
        kept: Vec<(PathBuf, KeptWhy)>,
        made: Vec<(usize, Option<Identity>)>,
    ) -> Result<(), Failure> {
        let torrent = self.torrents.get_mut(&id).ok_or(Failure::torrent(id, Refusal::NotInList))?;
        for (i, file) in made {
            if let Some(file) = file {
                torrent.record.notes.insert(i, Note { file, why: Why::Chosen, kept: None });
                // What was had was the person's file's, or one's before it: the check says what's in this one.
                if let Some(had) = torrent.polled.file_progress.get_mut(i) {
                    *had = 0;
                }
            }
        }
        let name = torrent.name().unwrap_or_else(|| format!("torrent {id}"));
        self.save();
        if !kept.is_empty() {
            let kept = kept
                .into_iter()
                .map(|(path, why)| Kept { path: proto::AbsolutePath::new(path).expect("librqbit's paths are absolute"), why })
                .collect();
            self.size_check(id).await;
            return Err(Failure::torrent(id, Refusal::FilesNotTrashed { name, kept }));
        }
        self.event(id, Event::Command(Action::Replace)).await
    }

    /// Each of torrent `id`'s files, by index, at whose path, `paths`, is a file another torrent in the
    /// list has its note of (#374): that torrent, and the path.
    fn used_by_others(&self, id: TorrentId, paths: &[PathBuf]) -> BTreeMap<usize, (proto::Named, proto::AbsolutePath)> {
        let mut used = BTreeMap::new();
        for (i, path) in paths.iter().enumerate() {
            let (Some(at), Ok(absolute)) = (Identity::at(path), proto::AbsolutePath::new(path.clone())) else { continue };
            let other = self.torrents.values().find(|t| t.record.id != id && t.record.notes.values().any(|n| n.file.is(&at)));
            if let Some(other) = other {
                used.insert(i, (proto::Named { id: other.record.id, name: name_of(other) }, absolute));
            }
        }
        used
    }

    /// Whether a Replace of torrent `id` is under way.
    pub(super) fn downloading_over(&self, id: TorrentId) -> bool {
        self.work.replacing(id)
    }
}

/// An empty file made at `path`, with its folders from `destination` down (a folder the trashing left
/// empty stays), never over anything put there since nor through a link: open to write.
fn made_empty(destination: &std::path::Path, path: &std::path::Path) -> Option<std::fs::File> {
    use crate::platform::fs::OpenOptionsExt;
    super::super::storage::make_folders(destination, path.parent()?).ok()?;
    std::fs::OpenOptions::new().write(true).create_new(true).open_no_follow(path).ok()
}
