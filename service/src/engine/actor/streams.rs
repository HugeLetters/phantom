//! The streams the actor has handed out (#126, [`Source`]), and their end: each lives while its torrent
//! is the one librqbit has and its file is one to stream ([`lifecycle::streaming::serves`]), looked at after every
//! event. A check, a Move, a file set Off, an error, the destination going and the torrent leaving the
//! list all end it so, and the player's next request opens another if it may.
//!
//! A stream holds librqbit's torrent and the files it has open. So before the actor takes a torrent out of
//! librqbit, and before a stop, it ends its streams and waits until they're gone ([`Actor::end_streams`]).

use std::sync::{Arc, Weak};
use std::time::Duration;

use librqbit::ManagedTorrent;
use lifecycle::{Refusal, streaming};
use proto::TorrentId;
use tokio::sync::watch;
use tracing::warn;

use super::super::Failure;
use super::super::stream::Source;
use super::Actor;

/// How long streams that were ended are waited for: each ends at once, but for one in the middle of a read of
/// a disk that doesn't answer.
const ENDS_WITHIN: Duration = Duration::from_secs(2);

/// A stream handed out.
pub(super) struct Open {
    id: TorrentId,
    /// Its file, by librqbit's index.
    index: usize,
    torrent: Weak<ManagedTorrent>,
    /// Told to end; closed once it's gone, its torrent let go of.
    end: watch::Sender<bool>,
}

impl Actor {
    /// Torrent `id`'s file `file` (as clients number them), to stream; none if it isn't one to stream now.
    pub(super) fn stream(&mut self, id: TorrentId, file: usize) -> Result<Option<Source>, Failure> {
        // As clients see it: not one whose Remove came, or that an undo is putting back.
        let torrent = self.torrents.get(&id).filter(|_| self.shown(id).is_some());
        let torrent = torrent.ok_or(Failure::torrent(id, Refusal::NotInList))?;
        let info = torrent.record.info.as_ref().ok_or(Failure::torrent(id, Refusal::NoInfoYet))?;
        let index = info.lib_index(file).ok_or(Failure::torrent(id, Refusal::NoFile { index: file }))?;
        let (Some(handle), true) = (torrent.lib.torrent(), self.streams_file(id, index)) else { return Ok(None) };
        let handle = Arc::clone(handle);
        let (path, len) = (torrent.record.file_path(index, &info.files[index]), info.files[index].len);
        let had = torrent.polled.file_progress.get(index).copied().unwrap_or(0);
        let file = streaming::File { path: &path, priority: torrent.record.priority(index), whole: had >= len };
        let opens = streaming::opens(&torrent.lifecycle, &file);
        let (end, ended) = watch::channel(false);
        self.streams.push(Open { id, index, torrent: Arc::downgrade(&handle), end });
        Ok(Some(Source::new(handle, index, path, len, opens, ended)))
    }

    /// Whether file `index` (librqbit's) of torrent `id` is streamed now ([`streaming::serves`]).
    fn streams_file(&self, id: TorrentId, index: usize) -> bool {
        let Some(torrent) = self.torrents.get(&id) else { return false };
        let Some(file) = torrent.record.info.as_ref().and_then(|info| info.files.get(index)) else { return false };
        let path = torrent.record.file_path(index, file);
        let file = streaming::File { path: &path, priority: torrent.record.priority(index), whole: false };
        self.shown(id).is_some_and(|shown| shown.was.is_none()) && streaming::serves(&torrent.lifecycle, &file)
    }

    /// Ends the streams that may not go on, as the torrents are now; forgets those that ended by themselves.
    pub(super) fn end_streams_over(&mut self) {
        let mut streams = std::mem::take(&mut self.streams);
        streams.retain(|open| {
            let held = self.torrents.get(&open.id).and_then(|t| t.lib.torrent());
            let same = held.is_some_and(|held| std::ptr::eq(Arc::as_ptr(held), open.torrent.as_ptr()));
            if !(same && self.streams_file(open.id, open.index)) {
                open.end.send_replace(true);
            }
            !open.end.is_closed()
        });
        self.streams = streams;
    }

    /// Ends torrent `id`'s streams (none given: every one), and waits until they're gone.
    pub(super) async fn end_streams(&mut self, id: Option<TorrentId>) {
        let (ending, rest) = std::mem::take(&mut self.streams).into_iter().partition(|open| id.is_none_or(|id| open.id == id));
        self.streams = rest;
        let ending: Vec<Open> = ending;
        if ending.is_empty() {
            return;
        }
        for open in &ending {
            open.end.send_replace(true);
        }
        let gone = async {
            for open in &ending {
                open.end.closed().await;
            }
        };
        if tokio::time::timeout(ENDS_WITHIN, gone).await.is_err() {
            warn!("a stream is still reading: going on without it");
        }
    }

    /// How many streams there are, for tests.
    #[cfg(test)]
    pub(in crate::engine) fn streams_open(&self) -> usize {
        self.streams.iter().filter(|open| !open.end.is_closed()).count()
    }
}
