//! Download over them (#374): a torrent whose files don't match moves each file at its paths that
//! isn't its own to the Trash (the same trashing a Move to Trash does, closing the file as it goes:
//! nothing reaches it there, and nothing is erased), makes it again, empty, noted Chosen, then is
//! checked: it downloads them from nothing. Not a step on Undo's stack: Finder's Put Back brings a
//! file back, and the torrent's files don't match again.
//!
//! Each file made again is the torrent's to write, as its note says: a crash between the trashing
//! and the check leaves nothing of the person's at its path.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, anyhow};
use proto::{Action, TorrentId};

use super::super::notes::{Identity, Note, Why};
use super::super::{Failure, trash};
use super::{Actor, Event, Kept, Refusal, ToTrash, decide, mismatched, to_trash};

impl Actor {
    /// Download over the files of torrent `id` that aren't its own: refused as the command is, before
    /// anything moves; one that couldn't go to the Trash refuses it, and those that went are made again.
    pub(super) async fn download_over(&mut self, id: TorrentId) -> Result<(), Failure> {
        let torrent = self.torrents.get(&id).ok_or(Failure::torrent(id, Refusal::NotInList))?;
        decide(&torrent.lifecycle, &Event::Command(Action::DownloadOver)).map_err(|why| Failure::torrent(id, why))?;
        let theirs = mismatched(&torrent.lifecycle.phase);
        let record = self.with_info(id)?;
        let (hash, name) = (record.info_hash.clone(), torrent.name().unwrap_or_else(|| format!("torrent {id}")));
        let ToTrash { location, files: paths, single } = to_trash(record).context("a torrent with info has its files")?;
        let files: Vec<(usize, PathBuf)> = theirs.iter().filter_map(|&i| Some((i, paths.get(i)?.clone()))).collect();
        let (trash, trashed) = (self.trash.clone(), self.guard.trashed().clone());
        let chosen = files.clone();
        let carried = tokio::task::spawn_blocking(move || {
            let plan = trash::plan_files(&location, &chosen.iter().map(|(_, p)| p.clone()).collect::<Vec<_>>(), single);
            trashed.take(&hash, &plan, &chosen, &trash, |_| (), &AtomicBool::new(false))
        })
        .await
        .map_err(|e| anyhow!("moving its files to the Trash: {e}"))?;
        let went: BTreeSet<PathBuf> = carried.moved.iter().map(|t| t.from.clone()).collect();
        // Made again where the person's went, empty: the torrent's, noted Chosen, before anything
        // else can be put there.
        let torrent = self.torrents.get_mut(&id).expect("just found");
        let destination = torrent.record.destination.to_path_buf();
        for (i, path) in files.iter().filter(|(_, path)| went.contains(path)) {
            if let Some(file) = made_empty(&destination, path) {
                torrent.record.notes.insert(*i, Note { file, why: Why::Chosen });
            }
            torrent.record.theirs.remove(i);
        }
        self.save();
        if !carried.kept.is_empty() {
            let kept = carried
                .kept
                .into_iter()
                .map(|(path, why)| Kept { path: proto::AbsolutePath::new(path).expect("librqbit's paths are absolute"), why })
                .collect();
            // What went is the torrent's again: the next size check, or a press, finds the rest.
            self.size_check(id).await;
            return Err(Failure::torrent(id, Refusal::FilesNotTrashed { name, kept }));
        }
        self.event(id, Event::Command(Action::DownloadOver)).await
    }
}

/// An empty file made at `path`, with its folders from `destination` down (the trashing tidies a folder
/// it left empty), never over anything put there since nor through a link: which file it is.
fn made_empty(destination: &std::path::Path, path: &std::path::Path) -> Option<Identity> {
    use std::os::unix::fs::OpenOptionsExt;
    super::super::trashed::make_folders(destination, path.parent()?).ok()?;
    let file = std::fs::OpenOptions::new().write(true).create_new(true).custom_flags(libc::O_NOFOLLOW).open(path).ok()?;
    Identity::of_file(&file)
}
