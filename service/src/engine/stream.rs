//! A file's bytes as a torrent gets them (#126): what the stream server ([`crate::streaming`]) reads a
//! player's range from. librqbit's `FileStream` does the work: it has the pieces ahead of where it reads
//! downloaded first, and waits for each. Files are only read, and only pieces the torrent has.
//!
//! The actor hands out each [`Source`] and ends it (`actor/streams.rs`): a stream holds librqbit's torrent
//! and its open files, so none outlives the torrent's time in librqbit. A read that waits for a piece is
//! woken only by that piece, so [`Reading`] runs in a task of its own, which ends, and lets go of the
//! torrent, the moment the actor says so or the reader goes.

use std::io::SeekFrom;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::task::{Context, Poll};

use librqbit::ManagedTorrent;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::sync::{mpsc, watch};

/// How much is read at once, and how many of those wait for the player.
const CHUNK: usize = 64 << 10;
const CHUNKS: usize = 2;

/// A file that can be streamed now.
pub struct Source {
    torrent: Arc<ManagedTorrent>,
    /// Its index in librqbit.
    index: usize,
    /// Its path in the torrent.
    pub path: PathBuf,
    pub len: u64,
    /// Open streams it ([`lifecycle::streaming::opens`]): not one that's whole.
    pub opens: bool,
    /// Last, so it's dropped once the torrent is let go of: what the actor waits for.
    ended: watch::Receiver<bool>,
}

impl Source {
    pub(super) fn new(
        torrent: Arc<ManagedTorrent>,
        index: usize,
        path: PathBuf,
        len: u64,
        opens: bool,
        ended: watch::Receiver<bool>,
    ) -> Self {
        Self { torrent, index, path, len, opens, ended }
    }

    /// The bytes `range` of it, as the torrent gets them.
    pub fn read(self, range: Range<u64>) -> Reading {
        let Self { torrent, index, mut ended, .. } = self;
        let (chunks, read) = mpsc::channel(CHUNKS);
        tokio::spawn(async move {
            let copied = copy(torrent, index, range, &chunks);
            tokio::select! {
                biased;
                // The actor ends it, or is gone.
                _ = ended.wait_for(|ended| *ended) => {}
                () = chunks.closed() => {}
                read = copied => if let Err(e) = read {
                    tracing::debug!(error = %e, "a stream's read failed");
                }
            }
            // The torrent is let go of by now: only then may the actor go on.
            drop(ended);
        });
        Reading { chunks: read }
    }
}

/// Sends the bytes `range` of file `index` of `torrent` to `chunks`.
async fn copy(torrent: Arc<ManagedTorrent>, index: usize, range: Range<u64>, chunks: &mpsc::Sender<Vec<u8>>) -> std::io::Result<()> {
    let mut stream = torrent.stream(index).await.map_err(std::io::Error::other)?;
    stream.seek(SeekFrom::Start(range.start)).await?;
    let mut left = range.end - range.start;
    while left > 0 {
        // Room first, so nothing is read for a player that's paused.
        let Ok(room) = chunks.reserve().await else { return Ok(()) };
        let mut chunk = vec![0; CHUNK.min(usize::try_from(left).unwrap_or(CHUNK))];
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        chunk.truncate(read);
        left -= read as u64;
        room.send(chunk);
    }
    Ok(())
}

/// A range being read: its bytes in order, fewer than asked for if the stream ends first.
pub struct Reading {
    chunks: mpsc::Receiver<Vec<u8>>,
}

impl Reading {
    pub fn poll(&mut self, cx: &mut Context<'_>) -> Poll<Option<Vec<u8>>> {
        self.chunks.poll_recv(cx)
    }
}
