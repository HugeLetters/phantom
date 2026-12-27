//! The actor's side of the places an add waits for ([`places`]): a first add says where its files
//! go, the disk is probed off the actor, and the add's reply waits, parked, while an undo has the
//! place.

use std::path::PathBuf;
use std::sync::Arc;

use proto::TorrentId;
use tokio::sync::oneshot;

use super::{Actor, Message};
use crate::engine::machine::librqbit as lib;
use crate::engine::places::{Next, Probe};

impl Actor {
    /// The add task `task` of torrent `id` says where its `files` go: said first, so an undo that
    /// comes meanwhile sees them, then asked of the disk. An add that isn't the torrent's now (it was
    /// taken off the list, and perhaps brought back by an undo, whose add is another task's) says
    /// nothing, as nothing waits for it to end, and goes on, as it did. Once a stop has begun its
    /// reply is dropped, and the add fails without making a file.
    pub(super) fn claim(&mut self, id: TorrentId, task: Option<tokio::task::Id>, files: Vec<PathBuf>, reply: oneshot::Sender<()>) {
        if self.ending() {
            return;
        }
        let own = self.torrents.get(&id).is_some_and(|t| matches!(&t.lib, lib::Lib::Adding(add) if Some(add.id()) == task));
        if !own {
            let _ = reply.send(());
            return;
        }
        let next = self.places.claim(id, files);
        self.claims.insert(id, reply);
        self.next_place(next);
    }

    /// What the probe of an add's place found.
    pub(super) fn probed(&mut self, probe: &Probe, taken: bool) {
        let next = self.places.probed(probe, taken);
        self.next_place(next);
    }

    /// The undo bringing torrent `id` back is over: the adds that waited for its place ask again.
    pub(super) fn release_place(&mut self, id: TorrentId) {
        for next in self.places.release(id) {
            self.next_place(next);
        }
    }

    /// Torrent `id`'s first add ended, or was taken off the list: what it said of its files is
    /// forgotten, and its reply, if parked, let go of.
    pub(super) fn add_ended(&mut self, id: TorrentId) {
        self.places.added(id);
        self.claims.remove(&id);
    }

    fn next_place(&mut self, next: Next) {
        match next {
            Next::Grant(id) => {
                if let Some(reply) = self.claims.remove(&id) {
                    let _ = reply.send(());
                }
            }
            Next::Probe(probe) => {
                let (probe, inbox) = (Arc::new(probe), self.inbox.clone());
                #[cfg(test)]
                let job = self.hooks.jobs.clone();
                tokio::spawn(async move {
                    #[cfg(test)]
                    let _job = job;
                    let looking = probe.clone();
                    // A probe that failed is no reason to write there.
                    let taken = !matches!(tokio::task::spawn_blocking(move || looking.taken()).await, Ok(false));
                    if let Some(inbox) = inbox.upgrade() {
                        let _ = inbox.send(Message::Probed { probe, taken }).await;
                    }
                });
            }
            Next::Park | Next::Stale => {}
        }
    }
}
