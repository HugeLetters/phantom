//! Restoring (#468, ADR 0008): while an undo puts a torrent back, its Status column says so, once the
//! put-back has lasted [`AFTER`], so a quick one doesn't flash. Measured here, from the frame the app
//! first sees the torrent being put back (its actions refused so, [`commands::put_back`]): the
//! service lists no status of its own for it, and an undo waiting behind a Move of its torrent
//! isn't one (its actions are refused as the Move's), so it never shows then.

use std::collections::BTreeMap;

use proto::{TorrentId, TorrentInfo};

use crate::commands;

/// How long a put-back lasts before its row says Restoring.
const AFTER: f64 = 0.5;

/// The torrents being put back, each by when the app first saw it, as of the last frame.
#[derive(Debug, Default)]
pub struct Restoring {
    since: BTreeMap<TorrentId, f64>,
    now: f64,
}

impl Restoring {
    /// Follows `torrents` at `now` (the app's clock): a torrent no longer put back, or gone, leaves;
    /// one newly so starts its clock. Whether a row's status changes.
    pub fn follow(&mut self, torrents: &[TorrentInfo], now: f64) -> bool {
        let before: Vec<TorrentId> = self.shown().collect();
        self.now = now;
        self.since.retain(|id, _| torrents.iter().any(|t| t.id == *id && commands::put_back(t)));
        for t in torrents.iter().filter(|t| commands::put_back(t)) {
            self.since.entry(t.id).or_insert(now);
        }
        self.shown().collect::<Vec<_>>() != before
    }

    /// Whether torrent `id`'s row says Restoring.
    pub fn shows(&self, id: TorrentId) -> bool {
        self.since.get(&id).is_some_and(|since| self.now - since >= AFTER)
    }

    /// When the next row starts saying Restoring, if one will.
    pub fn next_due(&self) -> Option<f64> {
        self.since.values().map(|since| since + AFTER).filter(|due| *due > self.now).reduce(f64::min)
    }

    /// For tests: when the app first saw torrent `id` being put back, and the last frame's time.
    #[cfg(test)]
    pub fn since(&self, id: TorrentId) -> Option<(f64, f64)> {
        self.since.get(&id).map(|since| (*since, self.now))
    }

    fn shown(&self) -> impl Iterator<Item = TorrentId> + '_ {
        self.since.keys().copied().filter(|id| self.shows(*id))
    }
}

#[cfg(test)]
mod tests {
    use proto::{Answer, TorrentRefusal};

    use super::*;

    /// A torrent that does everything, put back with `why`, if some.
    fn torrent(why: Option<TorrentRefusal>) -> TorrentInfo {
        let t = TorrentInfo { actions: proto::Actions::new(|_| Answer::Does), ..crate::tests::torrent(0, "Zero") };
        match why {
            Some(why) => TorrentInfo { actions: proto::Actions::new(|_| Answer::Refused { why: why.clone() }), ..t },
            None => t,
        }
    }

    /// From the first frame it's seen put back, not before [`AFTER`], then until it's back.
    #[test]
    fn a_put_back_says_restoring_after_half_a_second_until_its_back() {
        let mut r = Restoring::default();
        let coming = [torrent(Some(TorrentRefusal::BeingPutBack))];
        assert!(!r.follow(&coming, 10.0) && !r.shows(0), "not at once");
        assert_eq!(r.next_due(), Some(10.0 + AFTER));
        assert!(!r.follow(&coming, 10.0 + AFTER - 0.01) && !r.shows(0), "nor just before");
        assert!(r.follow(&coming, 10.0 + AFTER) && r.shows(0), "then it does");
        assert_eq!(r.next_due(), None);
        assert!(r.follow(&[torrent(None)], 11.0) && !r.shows(0), "back: it's gone");
        assert!(!r.follow(&coming, 11.1) && !r.shows(0), "a new put-back starts a new clock");
        r.follow(&[], 12.0);
        assert!(!r.shows(0) && r.next_due().is_none(), "gone from the list (refused): gone");
    }

    /// An undo waiting behind a Move of its torrent lists its actions refused as the Move's: no
    /// Restoring, however long it waits.
    #[test]
    fn an_undo_behind_a_move_never_says_restoring() {
        let mut r = Restoring::default();
        let behind = [torrent(Some(TorrentRefusal::Moving))];
        assert!(matches!(behind[0].actions.get(proto::Action::Pause), Answer::Refused { why: TorrentRefusal::Moving }));
        r.follow(&behind, 0.0);
        r.follow(&behind, 5.0);
        assert!(!r.shows(0) && r.next_due().is_none());
    }
}
