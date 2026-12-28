//! The gate's decisions (#374, ADR 0015), over plain facts: which files a check's end finds the torrent's own
//! and which not, which files Replace takes, which a Delete or a Move takes, and which
//! file at its path the grant lets librqbit write ([`grant`]). The engine reads the facts from its
//! disk and its notes; the GUI's fake makes them up. Both decide the check's end, Replace
//! and what a Delete or a Move takes here, so the fake's tests prove those rules of the engine. The
//! fake writes nothing, so only the engine asks [`grant`].
//!
//! Every decision on a file read without its bytes is a row in one of three tables, each with the rule
//! (1–10) it implements: [`judge`] (a check's verdict on a file), [`may`] (what may be done to one file)
//! and [`may_all`] (to a torrent as a whole). The engine reads the facts, and acts on the answer.

use std::collections::{BTreeMap, BTreeSet};

use crate::Phase;
use crate::disk::{Kept, Noted, Stamp, changed_since_noted, differs_at_start};

/// Pieces of a torrent, by their index in it.
pub type Pieces = BTreeSet<u32>;

/// What a check read of one file, from its own bytes only (ADR 0015, rule 2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Found {
    /// A piece of it hashes, and isn't made of zeros alone: any file of zeros holds those.
    pub matches: bool,
    /// A piece of it that doesn't hash holds other bytes (or the file couldn't be read): someone's data.
    pub other: bool,
    /// A piece of it that doesn't hash holds other bytes read strictly (ADR 0015, Q1, #858): every block of
    /// it holds a byte other than zero, whichever file's bytes in the block, but a neighbour's part of it is
    /// absent, empty or cut short, so [`other`](Found::other) doesn't say it.
    pub shared: bool,
}

impl Found {
    /// `self` with one more piece of the file, as the check read it.
    pub fn add(&mut self, piece: Piece) {
        match piece {
            Piece::Hashes { nonzero } => self.matches |= nonzero,
            Piece::Fails { filled, held } => {
                self.other |= filled;
                self.shared |= held;
            }
        }
    }

    /// What it all comes to, for a file that's `empty` (0 bytes) or not: other bytes outweigh a piece
    /// that matches.
    pub fn reading(self, empty: bool) -> Reading {
        match self {
            Found { other: true, .. } => Reading::Other,
            Found { shared: true, .. } => Reading::Shared,
            Found { matches: true, .. } => Reading::Matches,
            Found { .. } if empty => Reading::Empty,
            Found { .. } => Reading::Zeros,
        }
    }
}

/// One piece of a file, as a check read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece {
    /// It hashes; `nonzero`: the file's bytes of it hold a byte other than zero (all zeros prove
    /// nothing of whose a file is: any file of zeros holds them).
    Hashes { nonzero: bool },
    /// It doesn't hash; `filled`: every block of it holds a byte other than zero, in every file
    /// that has bytes in it (a block of zeros, or one past a file's end, isn't downloaded yet). `held`:
    /// the strict reading, every block holds a byte other than zero in any file's bytes of it, and this
    /// file isn't cut short in it (a neighbour absent, empty or cut short doesn't count, #858).
    Fails { filled: bool, held: bool },
}

/// What a check read of one file, summed up ([`Found::reading`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    /// A piece matches, and nothing else is in it.
    Matches,
    /// Zeros only: not downloaded yet.
    Zeros,
    /// Other bytes, or it couldn't be read.
    Other,
    /// Other bytes only by the strict reading, in a piece it shares with a neighbour that's absent or not
    /// downloaded yet ([`Found::shared`]): a v1 piece can't say whose its bytes are.
    Shared,
    /// 0 bytes.
    Empty,
}

/// Whose a file is once a check read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    Own,
    Theirs,
}

/// The Check's verdict on a file whose note says `noted` of it, from what it `read` now (rule 2).
/// A note naming another file counts as none.
#[rustfmt::skip]
pub(crate) fn judge(noted: Noted, read: Reading) -> Verdict {
    match (noted, read) {
        (_, Reading::Other) => Verdict::Theirs,                          // rule 2: any other bytes are someone's data
        (Noted::None | Noted::Differs, Reading::Shared) => Verdict::Theirs, // rule 2, Q1 strict (#858): no note, its bytes fill a piece beside a neighbour not downloaded
        (Noted::Same, Reading::Shared) => Verdict::Own,                  // rule 2, Q1: its own; a neighbour not downloaded yet leaves the piece not downloaded yet
        (_, Reading::Matches) => Verdict::Own,                           // rule 2: a piece matches
        (_, Reading::Empty) => Verdict::Own,                             // rule 2: empty is safe to download into
        (Noted::Same, Reading::Zeros) => Verdict::Own,                   // rule 2: its own, not downloaded yet
        (Noted::None | Noted::Differs, Reading::Zeros) => Verdict::Theirs, // rule 2's exception: a blank image of yours
    }
}

/// Whether a piece that doesn't hash counts against a file in it (rule 2, #912): a file in it that changed
/// since Phantom noted it ([`changed_since_noted`]) takes it alone, and the others in it read it as not
/// downloaded yet. With none changed in it, each file in it reads it as rule 2 says (strictly for one
/// with no note, #858). `own`: this file changed; `any`: a file in the piece did.
pub fn charged(own: bool, any: bool) -> bool {
    own || !any
}

/// What becomes of a file set Off, by what's at its own path (rule 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Off {
    /// The file noted there, as noted: the torrent's, where it is.
    Kept,
    /// Its torrent's file is a stub in Phantom's folder: nothing is at its path (gone, or never there),
    /// or a check of the file found it not the torrent's.
    Stub,
    /// Another file, one written since it was noted, or one never noted: its pieces are read first.
    Read,
}

/// Rule 6, for a file set Off whose own path holds `now` (`None`: nothing), by what its note says of
/// it (`noted`) and keeps (`kept`). A time not settled isn't a change.
#[rustfmt::skip]
pub fn off(noted: Noted, kept: Option<Kept>, now: Option<&Stamp>) -> Off {
    match (noted, now) {
        (_, None) => Off::Stub,                                                    // rule 6: gone, or never there: never made at its path
        (Noted::Same, Some(now)) if !changed_since_noted(noted, kept, Some(now)) => Off::Kept, // rule 1: the torrent's, as noted
        (Noted::Same | Noted::Differs | Noted::None, Some(_)) => Off::Read,        // rule 6: changed since noted, or never noted: read
    }
}

/// Rule 6, once the file set Off at its own path was `read`: the torrent's (rule 2's verdict, by its
/// note) stays where it is, else its torrent's file is a stub. Either way only the pieces that hash are
/// had.
pub fn off_read(noted: Noted, read: Reading) -> Off {
    match judge(noted, read) {
        Verdict::Own => Off::Kept,
        Verdict::Theirs => Off::Stub,
    }
}

/// What a check's end knows of one of a torrent's files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read {
    /// The torrent gets it (Normal), rather than it being set Off.
    pub gets: bool,
    /// The torrent says it's missing. Only one it gets is: set Off, it isn't (its next size check).
    pub missing: bool,
    /// What's at its path, as the check read it.
    pub at: At,
    /// What the check found of it.
    pub found: Found,
}

/// What's at a file's path as a check ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    /// No file.
    Nothing,
    /// A file librqbit holds busy just now: which one isn't known, so it's judged by none of this
    /// check.
    Busy,
    /// The file the check read: what the note says of it, and whether it's empty.
    File { noted: Noted, empty: bool },
}

/// What a check's end found of a torrent's files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Judged {
    /// The torrent's own: noted (Matched, unless noted as it is).
    pub own: BTreeSet<usize>,
    /// Those it gets that aren't its own: it stops, Files don't match, and nothing writes into them.
    pub dont_match: BTreeSet<usize>,
}

/// What a check's end makes of each of a torrent's `files`, by index, from what it reads now and
/// nothing it remembers (ADR 0015). Of each file at its path, not busy, and not missing (one it gets
/// that's missing is Missing files, never its own, and never stops it):
///
/// ```text
/// own        = !found.other && !(found.shared && noted != Same) && (noted == Same || found.matches || empty)
/// dont_match = gets && !own
/// ```
///
/// Any other bytes make it the person's, and with no note, bytes that fill a piece it shares with a
/// neighbour not downloaded yet do too (#858); zeros alone don't make it the torrent's, but an empty file is
/// no one's yet, and one noted as the torrent's is. A note naming another file counts as none.
pub fn judged(files: &BTreeMap<usize, Read>) -> Judged {
    let mut judged = Judged::default();
    for (&i, read) in files {
        if read.missing && read.gets {
            continue;
        }
        let At::File { noted, empty } = read.at else { continue };
        match judge(noted, read.found.reading(empty)) {
            Verdict::Own => {
                judged.own.insert(i);
            }
            Verdict::Theirs if read.gets => {
                judged.dont_match.insert(i);
            }
            Verdict::Theirs => {}
        }
    }
    judged
}

/// The files of a torrent in `phase` that aren't its own, by index: one Deleting or Moving, as it was.
pub fn mismatched(phase: &Phase) -> BTreeSet<usize> {
    match phase {
        Phase::FilesDontMatch { files, .. } => files.clone(),
        Phase::Deleting { was } | Phase::Moving { was, .. } => mismatched(was),
        Phase::FetchingInfo
        | Phase::FetchFailed { .. }
        | Phase::CheckDue { .. }
        | Phase::Checking { .. }
        | Phase::Ready
        | Phase::Unchecked
        | Phase::DestinationUnavailable { .. }
        | Phase::Error { .. }
        | Phase::DeleteFailed { .. }
        | Phase::Deleted => BTreeSet::new(),
    }
}

/// What Replace takes of a torrent in `phase`: its files that don't match, by index.
/// Refused, naming the first, if another torrent's note names the file at one's path (`others`, by
/// index: that torrent, and the path): the file is that one's own, and trashing it would take it
/// from it. Then nothing moves, not even the person's own files beside it.
pub fn over(phase: &Phase, others: &BTreeMap<usize, (proto::Named, proto::AbsolutePath)>) -> Result<BTreeSet<usize>, crate::Refusal> {
    let theirs = mismatched(phase);
    match theirs.iter().find_map(|i| others.get(i)) {
        Some((other, path)) => Err(crate::Refusal::UsedBy { other: other.clone(), path: path.clone() }),
        None => Ok(theirs),
    }
}

/// Which of a torrent's files a Delete or a Move takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Takes {
    /// Every one, its folder whole: every file at its path is noted, and none doesn't match.
    All,
    /// Only these, its own: some file at its path isn't noted (the person's, or never checked), or its
    /// files don't match. The rest stay where they are.
    Only(BTreeSet<usize>),
}

/// What a Delete or a Move takes of a torrent in `phase`, whose files at their paths now are `present`
/// (by index), and whose notes name the files `noted` at their paths now. All: every file at its path
/// is noted, and none doesn't match. Else only the noted ones.
pub fn takes(phase: &Phase, present: &BTreeSet<usize>, noted: &BTreeSet<usize>) -> Takes {
    if present.is_subset(noted) && mismatched(phase).is_empty() { Takes::All } else { Takes::Only(noted.clone()) }
}

/// What the grant finds of one of a torrent's files at its path, as it opens it for librqbit to write
/// into (gate PR 6): plain facts, which the engine reads off the file it opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opened {
    /// Its length on disk.
    pub len: u64,
    /// The file's length in the torrent.
    pub size: u64,
    /// It has another name too (a hard link): written, the other would change.
    pub linked: bool,
    /// librqbit has all of it.
    pub complete: bool,
    /// Phantom made it just now: nothing was at its path.
    pub made_now: bool,
    /// What the torrent's note says of it.
    pub noted: Noted,
    /// A file the torrent gets that a note names is gone from its path ([`File::gone`]).
    pub gone: bool,
    /// It's shorter than what was had of it: someone cut it ([`There::File`]).
    pub cut: bool,
}

/// What the grant does with a file at its path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grant {
    /// It's the torrent's own (made just now, or its note names it): opened for writing.
    Write,
    /// Empty, no note naming it: no one's yet, so the torrent's once it writes it, noted
    /// Made, and opened for writing.
    Adopt,
    /// Whole, and another file's too: nothing is to be written, so it stays read only.
    Read,
    /// A size check finds it Missing files: a file the torrent gets that a note names is gone (#864).
    Missing,
    /// The person's: no note names it and it isn't empty, it's longer than the torrent's file or shorter than what
    /// was had of it (#903), or it's a hard link while incomplete. Its files don't match.
    Theirs,
}

/// What the grant does with the file `opened` at its path: closed by default, it writes only the
/// torrent's own (#374). [`may`]'s Write rows, then its Adopt rows.
pub fn grant(opened: &Opened) -> Grant {
    let file = File::opened(opened);
    match (may(Act::Write, &file, false), may(Act::Adopt, &file, false)) {
        (May::Allow, _) => Grant::Write,
        (May::Deny(_), May::Allow) => Grant::Adopt,
        (May::Deny(Status::AsIs), May::Deny(_)) => Grant::Read,
        (May::Deny(Status::MissingFiles), May::Deny(_)) | (May::Deny(_), May::Deny(Status::MissingFiles)) => Grant::Missing,
        (May::Deny(_), May::Deny(_)) => Grant::Theirs,
    }
}

/// What's to be done to one file of a torrent, at its path ([`may`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// Make it, nothing being at its path (the grant).
    Make,
    /// Let librqbit write into the file at its path (the grant).
    Write,
    /// Take an empty file there for the torrent's, noted Made, and write into it (the grant).
    Adopt,
    /// Carry it from the old place to the new one (a Move, rule 7).
    Carry,
    /// Put a Move's copy at its new path, over what's there (rule 7). `asked`: the person chose
    /// Replace for the file there, as it is. `staged_here`: the copy's staged name is still there: a name
    /// at the path that is the same file is then the person's (#863), not Phantom's rename landed.
    PlaceOver { staged_here: bool },
    /// Send it to the Trash with its torrent (a Delete, rule 8).
    TrashOrRemove,
    /// Keep anew what its note keeps of it (rule 10). `written`: librqbit wrote into it since its note
    /// was last kept ([`wrote`], #859), or the note is new (a check's, a file made), or its time unsettled.
    Vouch { written: bool },
}

/// What [`may`] reads of one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct File {
    /// What the torrent's note says of what's at its path (Same also for one Phantom just made).
    pub note: Noted,
    pub at: There,
    /// A file of its torrent that a note names, one the torrent gets, is gone from its path: read by
    /// the grant's rows only (#864). The person's Check drops the note of one it finds gone (#795).
    pub gone: bool,
}

/// What's at a file's path, read without its bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum There {
    Nothing,
    /// A folder, a symbolic link.
    NotFile,
    /// A file: 0 bytes or not, longer than the torrent's or not, shorter than what was had of it or not, and its
    /// other names.
    File {
        empty: bool,
        too_long: bool,
        cut: bool,
        linked: Linked,
    },
}

/// A file's other names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Linked {
    /// None: it's its own.
    No,
    /// A hard link, and librqbit has all of it: nothing is to be written.
    Whole,
    /// A hard link, and librqbit hasn't all of it: written, the other would change.
    Incomplete,
}

/// The gate's answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum May {
    Allow,
    /// Not done, and what it comes to.
    Deny(Status),
}

impl Default for May {
    /// Closed by default.
    fn default() -> Self {
        May::Deny(Status::CheckDue)
    }
}

/// What a denial comes to for the torrent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// A size check finds it Missing files (rule 3).
    MissingFiles,
    /// The person's: its files don't match (rules 1, 2).
    FilesDontMatch,
    /// It's checked (rule 10).
    CheckDue,
    /// Put off till the next event.
    Waits,
    /// Put off till its let-go is done (rule 6).
    LettingGo,
    /// Its destination can't be reached: a size check finds it Destination unavailable (rule 3).
    DestinationUnavailable,
    /// Nothing to do: it stays as it is.
    AsIs,
    /// Something else is at the path: left alone.
    Taken,
}

impl There {
    /// A file, for rows that read only that one is there (Carry, PlaceOver, TrashOrRemove, Vouch), not
    /// its size nor its names.
    pub const FILE: There = There::File { empty: false, too_long: false, cut: false, linked: Linked::No };
}

impl File {
    /// What the grant opened (`opened`): one Phantom just made counts as noted.
    pub(crate) fn opened(opened: &Opened) -> Self {
        let Opened { len, size, linked, complete, made_now, noted, gone, cut } = *opened;
        let linked = match (linked, complete) {
            (false, _) => Linked::No,
            (true, true) => Linked::Whole,
            (true, false) => Linked::Incomplete,
        };
        let note = if made_now { Noted::Same } else { noted };
        File { note, at: There::File { empty: len == 0, too_long: len > size, cut, linked }, gone }
    }
}

/// Whether `act` may be done to `file` (`asked`: the person chose it, see [`Act`]). The rows go
/// top to bottom; the first that fits answers. Closed by default: only the torrent's own is written,
/// carried, trashed or vouched for (rule 1).
#[rustfmt::skip]
pub fn may(act: Act, file: &File, asked: bool) -> May {
    use {Act::*, Linked as L, May::*, Noted as N, Status as S, There as T};
    match (act, file.note, file.at) {
        (Write | Adopt, _, T::File { too_long: true, .. }) => Deny(S::FilesDontMatch),  // rule 2: longer than the torrent's, it can't be its (#374, #903)
        (Write | Adopt, _, T::File { cut: true, .. }) => Deny(S::FilesDontMatch),       // rule 2: shorter than what was had of it: lengthened, what someone cut would be lost (#903, #1407)
        (Write | Adopt, _, T::File { linked: L::Whole, .. }) => Deny(S::AsIs),          // rule 1: another file's too, whole: it seeds, read only
        (Write | Adopt, _, T::File { linked: L::Incomplete, .. }) => Deny(S::FilesDontMatch), // rule 1: another file's too: written, it would change
        (Make, N::None, T::Nothing) | (Write, N::Same, T::File { .. }) | (Adopt, N::None | N::Differs, T::File { empty: true, .. })
            if file.gone => Deny(S::MissingFiles),                                      // rule 3: a noted file gone: none made or written till the person's Check (#864)
        (Make, N::None, T::Nothing) => Allow,                                           // rule 1: made, noted Made
        (Make, N::Same | N::Differs, T::Nothing) => Deny(S::MissingFiles),              // rule 3: noted and gone, only a Check gets it from nothing (#757)
        (Make, _, T::File { .. } | T::NotFile) => Deny(S::Taken),                       // rule 1: never made over anything
        (Write, N::Same, T::File { .. }) => Allow,                                      // rule 1: its own
        (Adopt, N::None | N::Differs, T::File { empty: true, .. }) => Allow,            // rule 2: empty is no one's yet
        (Write | Adopt, _, T::File { .. }) => Deny(S::FilesDontMatch),                  // rule 1: the person's
        (Write | Adopt, _, T::Nothing | T::NotFile) => Deny(S::MissingFiles),           // rule 3: nothing of it there to write
        (Carry, N::Same, T::File { .. }) => Allow,                                      // rule 7: its own is carried
        (Carry, N::Differs, T::Nothing) => Deny(S::MissingFiles),                       // rule 7: missing, nothing to carry
        (Carry, _, _) => Deny(S::AsIs),                                                 // rule 7: the person's stays where it is
        (PlaceOver { staged_here: false }, N::Same, _) => Deny(S::AsIs),               // rule 7: its own copy is there already (its rename landed, a crash cut the rest short)
        (PlaceOver { .. }, _, T::Nothing) => Allow,                                     // rule 7: the path is free
        (PlaceOver { .. }, _, T::File { .. } | T::NotFile) if asked => Allow,           // rule 7: Replace chose it: to the Trash first
        (PlaceOver { .. }, _, T::File { .. } | T::NotFile) => Deny(S::Taken),           // rule 1, 7: put there since, it's the person's (also a hard link of the staged copy, its name still here, #863)
        (TrashOrRemove, N::Same, T::File { .. }) => Allow,                              // rule 8: only the torrent's own goes
        (TrashOrRemove, _, _) => Deny(S::AsIs),                                         // rule 8: the person's stays
        (Vouch { written: true }, N::Same, T::File { .. }) => Allow,                    // rule 10: as librqbit left it (#859)
        (Vouch { written: false }, _, _) => Deny(S::AsIs),                              // rule 10: not written since: an edit since is checked at the start (#859)
        (Vouch { .. }, _, _) => Deny(S::AsIs),                                          // rule 1: not the file noted
    }
}

/// Whether librqbit wrote into a file of `len` bytes since it last said it had `was` of it (`None`:
/// it didn't), now that it says it has `now` (rule 10, #859): it hasn't all of it, or has more.
pub fn wrote(now: u64, len: u64, was: Option<u64>) -> bool {
    now < len || was.is_none_or(|was| now > was)
}

/// Rule 10's compare of one file as a start finds it, reading no bytes: whether it's as its note
/// keeps it (`noted`, `kept`), at its path now (`now`, `None`: not a file), the torrent getting it
/// (`gets`) or not. One it gets that isn't there is: it's made as the torrent starts, or missing. One
/// set Off and noted that isn't there isn't: deleted while Phantom was off, or before its let-go (rule
/// 6), librqbit may have saved its pieces.
pub fn as_kept(noted: Noted, kept: Option<Kept>, now: Option<&Stamp>, gets: bool) -> bool {
    match now {
        Some(now) => !differs_at_start(noted, kept, now),
        None => gets || noted == Noted::None,
    }
}

/// [`as_kept`] for a torrent added back with the pieces librqbit saved, any time but a start (its drive
/// back, a Move's end): one edited in place since it was noted passes too, as only its pieces are
/// checked again (rules 5 and 10).
pub fn as_kept_back(noted: Noted, kept: Option<Kept>, now: Option<&Stamp>, gets: bool) -> bool {
    noted == Noted::Same || as_kept(noted, kept, now, gets)
}

/// What [`may_all`] decides for a torrent as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum All {
    /// Let librqbit run it, its files granted (decided once, before any is).
    Start,
    /// Resume from the pieces librqbit had, with no Check (rule 10).
    ResumeWithoutCheck,
}

/// What [`may_all`] reads of a torrent, without reading a file's bytes. Each row reads its own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Torrent {
    /// Its drive doesn't answer (`drives::answers`). Whether its destination is there, the grant finds as it begins.
    pub away: bool,
    /// A file set Off is gone, and librqbit may offer its pieces: it's let go of first (rule 6).
    pub off_gone: bool,
    /// A file at a path can't be the torrent's as it was: of a size it can't have, or a hard link while
    /// incomplete (`disk::Disk::any_doesnt_match`).
    pub dont_match: bool,
    /// librqbit's check since the torrent was added is over, and what it read isn't noted yet.
    pub unnoted: bool,
    /// Every file it compares passes: at a start as its note keeps it ([`as_kept`]), added back any
    /// other time edited in place too ([`as_kept_back`]).
    pub as_kept: bool,
    /// The pieces librqbit saved are at hand.
    pub pieces: bool,
}

/// Whether `act` may be done to `torrent` as a whole: the rows go top to bottom.
#[rustfmt::skip]
pub fn may_all(act: All, torrent: &Torrent) -> May {
    use {All::*, May::*, Status as S};
    match act {
        Start if torrent.away => Deny(S::DestinationUnavailable),    // rule 3: nothing of it can be read nor written, nor checked (#890)
        Start if torrent.off_gone => Deny(S::LettingGo),             // rule 6: librqbit would offer pieces it can't read (#234)
        Start if torrent.dont_match => Deny(S::FilesDontMatch),      // rule 2: nothing is written into it till a size check (#374, #903)
        Start if torrent.unnoted => Deny(S::Waits),                  // rule 1: what the check read is noted first, at the next event
        Start => Allow,
        ResumeWithoutCheck if !torrent.pieces => Deny(S::CheckDue),  // rule 10: nothing to resume from
        ResumeWithoutCheck if !torrent.as_kept => Deny(S::CheckDue), // rule 10: a file differs from its note
        ResumeWithoutCheck => Allow,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The grant, file by file: each kind of fact and what it does with the file.
    #[test]
    fn the_grant_writes_the_torrents_own_and_nothing_else() {
        let file = |len, noted| Opened { len, size: 10, linked: false, complete: false, made_now: false, noted, gone: false, cut: false };
        let cases: [(&str, Opened, Grant); 16] = [
            ("made just now", Opened { made_now: true, ..file(0, Noted::None) }, Grant::Write),
            ("its note names it", file(5, Noted::Same), Grant::Write),
            ("its note names it, whole", Opened { complete: true, ..file(10, Noted::Same) }, Grant::Write),
            ("empty, no note", file(0, Noted::None), Grant::Adopt),
            ("empty, the note names another: it counts as none", file(0, Noted::Differs), Grant::Adopt),
            ("no note, not empty", file(5, Noted::None), Grant::Theirs),
            ("the note names another", file(5, Noted::Differs), Grant::Theirs),
            ("longer than the torrent's, noted (#903)", file(11, Noted::Same), Grant::Theirs),
            ("shorter than what was had of it, noted (#1407)", Opened { cut: true, ..file(5, Noted::Same) }, Grant::Theirs),
            ("cut to nothing, no note (#1407)", Opened { cut: true, ..file(0, Noted::None) }, Grant::Theirs),
            ("longer than the torrent's, made just now", Opened { made_now: true, ..file(11, Noted::None) }, Grant::Theirs),
            ("a hard link, incomplete", Opened { linked: true, ..file(5, Noted::Same) }, Grant::Theirs),
            ("a hard link, whole", Opened { linked: true, complete: true, ..file(10, Noted::Same) }, Grant::Read),
            ("its own, a noted file gone (#864)", Opened { gone: true, ..file(5, Noted::Same) }, Grant::Missing),
            ("empty, no note, a noted file gone (#864)", Opened { gone: true, ..file(0, Noted::None) }, Grant::Missing),
            ("the person's, a noted file gone: still theirs", Opened { gone: true, ..file(5, Noted::None) }, Grant::Theirs),
        ];
        for (says, opened, grants) in cases {
            assert_eq!(grant(&opened), grants, "{says}");
        }
    }

    /// [`may`], row by row: each row's facts and its answer, in the table's order.
    #[test]
    fn may_answers_each_row_of_its_table() {
        use {Act::*, Linked as L, May::*, Noted as N, Status as S, There as T};
        let file = |note, at| File { note, at, gone: false };
        let gone = |file: File| File { gone: true, ..file };
        let sized = |empty, too_long, linked| T::File { empty, too_long, cut: false, linked };
        let cut = |empty| T::File { empty, too_long: false, cut: true, linked: L::No };
        let plain = sized(false, false, L::No);
        let empty = sized(true, false, L::No);
        let rows: [(&str, Act, File, bool, May); 38] = [
            (
                "write, a whole hard link, a noted file gone",
                Write,
                gone(file(N::Same, sized(false, false, L::Whole))),
                false,
                Deny(S::AsIs),
            ),
            ("make, a noted file gone (#864)", Make, gone(file(N::None, T::Nothing)), false, Deny(S::MissingFiles)),
            ("write its own, a noted file gone (#864)", Write, gone(file(N::Same, plain)), false, Deny(S::MissingFiles)),
            ("adopt an empty one, a noted file gone (#864)", Adopt, gone(file(N::None, empty)), false, Deny(S::MissingFiles)),
            ("write the person's, a noted file gone: still theirs", Write, gone(file(N::None, plain)), false, Deny(S::FilesDontMatch)),
            ("make, no note", Make, file(N::None, T::Nothing), false, Allow),
            ("make, noted and gone (#757)", Make, file(N::Differs, T::Nothing), false, Deny(S::MissingFiles)),
            ("make over a file", Make, file(N::None, plain), false, Deny(S::Taken)),
            ("write, too long (#903)", Write, file(N::Same, sized(false, true, L::No)), false, Deny(S::FilesDontMatch)),
            ("adopt, too long (#903)", Adopt, file(N::None, sized(false, true, L::No)), false, Deny(S::FilesDontMatch)),
            ("write, cut (#1407)", Write, file(N::Same, cut(false)), false, Deny(S::FilesDontMatch)),
            ("adopt, cut to nothing (#1407)", Adopt, file(N::None, cut(true)), false, Deny(S::FilesDontMatch)),
            ("write, a whole hard link", Write, file(N::Same, sized(false, false, L::Whole)), false, Deny(S::AsIs)),
            ("write, an incomplete hard link", Write, file(N::Same, sized(false, false, L::Incomplete)), false, Deny(S::FilesDontMatch)),
            ("adopt, an empty hard link", Adopt, file(N::None, sized(true, false, L::Incomplete)), false, Deny(S::FilesDontMatch)),
            ("write its own", Write, file(N::Same, plain), false, Allow),
            ("adopt an empty one, no note", Adopt, file(N::None, empty), false, Allow),
            ("adopt an empty one, another's note", Adopt, file(N::Differs, empty), false, Allow),
            ("write the person's", Write, file(N::None, plain), false, Deny(S::FilesDontMatch)),
            ("write an empty one, no note: adopted instead", Write, file(N::None, empty), false, Deny(S::FilesDontMatch)),
            ("adopt the person's", Adopt, file(N::Differs, plain), false, Deny(S::FilesDontMatch)),
            ("write, nothing there", Write, file(N::Same, T::Nothing), false, Deny(S::MissingFiles)),
            ("carry its own", Carry, file(N::Same, T::FILE), false, Allow),
            ("carry, noted and gone", Carry, file(N::Differs, T::Nothing), false, Deny(S::MissingFiles)),
            ("carry the person's", Carry, file(N::Differs, T::FILE), false, Deny(S::AsIs)),
            ("carry, no note, nothing there", Carry, file(N::None, T::Nothing), false, Deny(S::AsIs)),
            ("carry, a folder there", Carry, file(N::Differs, T::NotFile), false, Deny(S::AsIs)),
            (
                "place over its own copy, its staged name gone: landed",
                PlaceOver { staged_here: false },
                file(N::Same, T::FILE),
                true,
                Deny(S::AsIs),
            ),
            (
                "place over the staged file's other name, its staged name still here (#863)",
                PlaceOver { staged_here: true },
                file(N::Same, T::FILE),
                false,
                Deny(S::Taken),
            ),
            ("place, the path free", PlaceOver { staged_here: true }, file(N::None, T::Nothing), false, Allow),
            ("place over what Replace chose", PlaceOver { staged_here: true }, file(N::None, T::FILE), true, Allow),
            ("place over one put there since", PlaceOver { staged_here: true }, file(N::None, T::FILE), false, Deny(S::Taken)),
            ("trash its own", TrashOrRemove, file(N::Same, T::FILE), false, Allow),
            ("trash the person's", TrashOrRemove, file(N::Differs, T::FILE), false, Deny(S::AsIs)),
            ("trash, nothing there", TrashOrRemove, file(N::Same, T::Nothing), false, Deny(S::AsIs)),
            ("vouch for one written", Vouch { written: true }, file(N::Same, T::FILE), false, Allow),
            ("vouch for one not written (#859)", Vouch { written: false }, file(N::Same, T::FILE), false, Deny(S::AsIs)),
            ("vouch for another file", Vouch { written: true }, file(N::Differs, T::FILE), false, Deny(S::AsIs)),
        ];
        for (says, act, file, asked, answer) in rows {
            assert_eq!(may(act, &file, asked), answer, "{says}");
        }
    }

    /// [`may_all`], row by row.
    #[test]
    fn may_all_answers_each_row_of_its_table() {
        use {All::*, May::*, Status as S};
        let t = Torrent::default();
        let rows: [(&str, All, Torrent, May); 9] = [
            (
                "start, its destination away",
                Start,
                Torrent { away: true, off_gone: true, dont_match: true, unnoted: true, ..t },
                Deny(S::DestinationUnavailable),
            ),
            ("start, a let-go first", Start, Torrent { off_gone: true, dont_match: true, unnoted: true, ..t }, Deny(S::LettingGo)),
            (
                "start, a file that can't be its own (#903)",
                Start,
                Torrent { dont_match: true, unnoted: true, ..t },
                Deny(S::FilesDontMatch),
            ),
            ("start, its check not noted yet", Start, Torrent { unnoted: true, ..t }, Deny(S::Waits)),
            ("start", Start, t, Allow),
            ("resume, no pieces", ResumeWithoutCheck, Torrent { as_kept: true, ..t }, Deny(S::CheckDue)),
            ("resume, a file differs", ResumeWithoutCheck, Torrent { pieces: true, ..t }, Deny(S::CheckDue)),
            ("resume", ResumeWithoutCheck, Torrent { as_kept: true, pieces: true, ..t }, Allow),
            ("resume reads none of the start's", ResumeWithoutCheck, Torrent { off_gone: true, as_kept: true, pieces: true, ..t }, Allow),
        ];
        for (says, act, torrent, answer) in rows {
            assert_eq!(may_all(act, &torrent), answer, "{says}");
        }
    }

    /// [`judge`], row by row, and how a check's pieces sum up to what it read.
    #[test]
    fn judge_answers_each_row_of_its_table() {
        let rows: [(&str, Noted, Reading, Verdict); 12] = [
            ("other bytes, noted", Noted::Same, Reading::Other, Verdict::Theirs),
            ("other bytes, no note", Noted::None, Reading::Other, Verdict::Theirs),
            ("a piece matches, no note", Noted::None, Reading::Matches, Verdict::Own),
            ("a piece matches, another's note", Noted::Differs, Reading::Matches, Verdict::Own),
            ("empty, no note", Noted::None, Reading::Empty, Verdict::Own),
            ("zeros, noted", Noted::Same, Reading::Zeros, Verdict::Own),
            ("zeros, no note: a blank image", Noted::None, Reading::Zeros, Verdict::Theirs),
            ("zeros, another's note", Noted::Differs, Reading::Zeros, Verdict::Theirs),
            ("empty, noted", Noted::Same, Reading::Empty, Verdict::Own),
            ("its bytes fill a shared piece, no note: read strictly (#858)", Noted::None, Reading::Shared, Verdict::Theirs),
            ("its bytes fill a shared piece, another's note (#858)", Noted::Differs, Reading::Shared, Verdict::Theirs),
            ("its bytes fill a shared piece, noted: its neighbour isn't downloaded yet", Noted::Same, Reading::Shared, Verdict::Own),
        ];
        for (says, noted, read, verdict) in rows {
            assert_eq!(judge(noted, read), verdict, "{says}");
        }
        let read = |pieces: &[Piece], empty| {
            let mut found = Found::default();
            pieces.iter().for_each(|p| found.add(*p));
            found.reading(empty)
        };
        assert_eq!(read(&[Piece::Hashes { nonzero: true }], false), Reading::Matches);
        assert_eq!(read(&[Piece::Hashes { nonzero: false }], false), Reading::Zeros, "zeros that hash prove nothing");
        assert_eq!(
            read(&[Piece::Hashes { nonzero: true }, Piece::Fails { filled: true, held: true }], false),
            Reading::Other,
            "other bytes outweigh"
        );
        assert_eq!(read(&[Piece::Fails { filled: false, held: false }], false), Reading::Zeros, "a block of zeros: not downloaded yet");
        assert_eq!(
            read(&[Piece::Hashes { nonzero: true }, Piece::Fails { filled: false, held: true }], false),
            Reading::Shared,
            "filled only strictly: a neighbour not downloaded yet (#858)"
        );
        assert_eq!(read(&[], true), Reading::Empty);
    }

    /// Rule 10's compare of one file, and whether librqbit wrote one (#859).
    #[test]
    fn a_file_is_as_kept_unless_it_differs_and_written_if_librqbit_has_more() {
        let now = Stamp { inode: 1, len: 10, modified: Some(std::time::UNIX_EPOCH) };
        let noted = Kept { len: 10, modified: now.modified };
        let kept = Some(noted);
        assert!(as_kept(Noted::Same, kept, Some(&now), true), "as noted");
        assert!(!as_kept(Noted::Same, Some(Kept { len: 9, ..noted }), Some(&now), true), "another size");
        assert!(!as_kept(Noted::None, None, Some(&now), false), "no note");
        assert!(as_kept(Noted::Differs, kept, None, true), "one it gets, gone: missing, not a check");
        assert!(!as_kept(Noted::Differs, kept, None, false), "one set Off and noted, gone (rule 6)");
        assert!(as_kept(Noted::None, None, None, false), "one set Off, never noted");
        let edited = Some(Kept { len: 9, ..noted });
        let rows = [
            ("edited in place", Noted::Same, edited, Some(&now), true, false, true),
            ("edited in place, set Off", Noted::Same, edited, Some(&now), false, false, true),
            ("another file", Noted::Differs, kept, Some(&now), true, false, false),
            ("no note", Noted::None, None, Some(&now), true, false, false),
            ("one it gets, gone", Noted::Differs, kept, None, true, true, true),
            ("one set Off and noted, gone", Noted::Differs, kept, None, false, false, false),
        ];
        for (says, noted, kept, now, gets, at_start, back) in rows {
            assert_eq!(as_kept(noted, kept, now, gets), at_start, "{says}, at a start");
            assert_eq!(as_kept_back(noted, kept, now, gets), back, "{says}, added back");
        }
        assert!(wrote(5, 10, Some(5)), "incomplete");
        assert!(wrote(10, 10, Some(5)), "more than it had");
        assert!(!wrote(10, 10, Some(10)), "whole, as it was");
        assert!(wrote(10, 10, None), "never said");
    }

    /// Rule 2's charge (#912) and rule 6's stub, row by row.
    #[test]
    fn a_changed_file_takes_a_failing_piece_and_an_off_file_not_its_own_is_a_stub() {
        assert!(charged(true, true), "changed: it takes it");
        assert!(!charged(false, true), "beside a changed one: not downloaded yet");
        assert!(charged(false, false), "none changed: as rule 2 reads it");
        let at = |s| Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(s));
        let now = Stamp { inode: 1, len: 10, modified: at(5) };
        let kept = Some(Kept { len: 10, modified: at(5) });
        assert_eq!(off(Noted::Same, kept, None), Off::Stub, "gone");
        assert_eq!(off(Noted::None, None, None), Off::Stub, "never there");
        assert_eq!(off(Noted::Same, kept, Some(&now)), Off::Kept, "as noted");
        assert_eq!(off(Noted::Same, Some(Kept { len: 10, modified: None }), Some(&now)), Off::Kept, "time not settled");
        assert_eq!(off(Noted::Same, Some(Kept { len: 9, modified: at(5) }), Some(&now)), Off::Read, "written since");
        assert_eq!(off(Noted::Differs, kept, Some(&now)), Off::Read, "another file");
        assert_eq!(off(Noted::None, None, Some(&now)), Off::Read, "never noted");
        assert_eq!(off_read(Noted::Same, Reading::Other), Off::Stub, "edited");
        assert_eq!(off_read(Noted::Same, Reading::Matches), Off::Kept, "written, still the torrent's");
        assert_eq!(off_read(Noted::None, Reading::Matches), Off::Kept, "the torrent's, never noted");
        assert_eq!(off_read(Noted::None, Reading::Zeros), Off::Stub, "a blank file of the person's");
    }

    const MATCHES: Found = Found { matches: true, other: false, shared: false };
    const OTHER: Found = Found { matches: false, other: true, shared: false };
    const ZEROS: Found = Found { matches: false, other: false, shared: false };

    fn read(gets: bool, at: At, found: Found) -> Read {
        Read { gets, missing: false, at, found }
    }

    const NOTED: At = At::File { noted: Noted::Same, empty: false };
    const UNNOTED: At = At::File { noted: Noted::None, empty: false };
    const ANOTHERS: At = At::File { noted: Noted::Differs, empty: false };
    const EMPTY: At = At::File { noted: Noted::None, empty: true };

    /// A check's end, file by file: each fact (rule 2) and what it makes of the file.
    #[test]
    fn a_checks_end_judges_each_file_by_what_it_reads_now() {
        let missing = |read: Read| Read { missing: true, ..read };
        let cases: [(&str, Read, bool, bool); 18] = [
            ("noted, zeros: not downloaded yet", read(true, NOTED, ZEROS), true, false),
            ("noted, a piece matches", read(true, NOTED, MATCHES), true, false),
            ("noted, other bytes: edited in place", read(true, NOTED, OTHER), false, true),
            ("noted, a piece matches and other bytes", read(true, NOTED, Found { matches: true, other: true, shared: false }), false, true),
            ("no note, a piece matches", read(true, UNNOTED, MATCHES), true, false),
            ("no note, zeros (Z1: a blank image of the person's)", read(true, UNNOTED, ZEROS), false, true),
            ("no note, other bytes", read(true, UNNOTED, OTHER), false, true),
            (
                "no note, a piece matches and other bytes",
                read(true, UNNOTED, Found { matches: true, other: true, shared: false }),
                false,
                true,
            ),
            ("another file's note counts as none: zeros", read(true, ANOTHERS, ZEROS), false, true),
            ("another file's note counts as none: a piece matches", read(true, ANOTHERS, MATCHES), true, false),
            ("empty, no note: no one's yet, so the torrent's", read(true, EMPTY, ZEROS), true, false),
            ("Off, not its own: it doesn't stop", read(false, UNNOTED, OTHER), false, false),
            ("Off, zeros, no note: not its own, and doesn't stop", read(false, UNNOTED, ZEROS), false, false),
            ("Off, a piece matches: noted, for when it's set Normal", read(false, UNNOTED, MATCHES), true, false),
            ("busy: judged by none of it", read(true, At::Busy, OTHER), false, false),
            ("nothing at its path: no verdict", read(true, At::Nothing, MATCHES), false, false),
            ("missing, not its own: it stays missing", missing(read(true, UNNOTED, OTHER)), false, false),
            ("missing, set Off: judged as any", missing(read(false, UNNOTED, MATCHES)), true, false),
        ];
        for (says, read, own, dont_match) in cases {
            let judged = judged(&BTreeMap::from([(0, read)]));
            assert_eq!((judged.own.contains(&0), judged.dont_match.contains(&0)), (own, dont_match), "{says}");
        }
    }

    /// Replace takes the files that don't match, unless one is another torrent's own: then
    /// it's refused, naming the first, and takes none.
    #[test]
    fn replace_takes_the_files_that_dont_match_unless_another_torrent_uses_one() {
        let phase = Phase::FilesDontMatch { files: BTreeSet::from([0, 2]), gone: BTreeMap::new(), resume_checks: false };
        assert_eq!(over(&phase, &BTreeMap::new()), Ok(BTreeSet::from([0, 2])));
        let named = |id| (proto::Named { id, name: format!("t{id}") }, proto::AbsolutePath::new(format!("/d/{id}")).unwrap());
        let others = BTreeMap::from([(1, named(7)), (2, named(8)), (3, named(9))]);
        assert_eq!(
            over(&phase, &others),
            Err(crate::Refusal::UsedBy { other: named(8).0, path: named(8).1 }),
            "file 2 is t8's; file 1 is t7's but matches, so it's no matter"
        );
    }

    #[test]
    fn what_a_delete_takes_follows_what_is_noted_at_its_paths() {
        let set = |of: &[usize]| of.iter().copied().collect::<BTreeSet<usize>>();
        let noted = set(&[1, 2]);
        assert_eq!(takes(&Phase::Ready, &set(&[1, 2]), &noted), Takes::All, "every file there is noted");
        assert_eq!(takes(&Phase::Ready, &set(&[1]), &noted), Takes::All, "a noted one gone: nothing of the person's");
        assert_eq!(takes(&Phase::Ready, &set(&[0, 1, 2]), &noted), Takes::Only(noted.clone()), "one there isn't noted: the person's");
        assert_eq!(takes(&Phase::Ready, &set(&[]), &set(&[])), Takes::All, "nothing there");
        let dont_match = Phase::FilesDontMatch { files: set(&[0]), gone: BTreeMap::new(), resume_checks: false };
        assert_eq!(takes(&dont_match, &set(&[1, 2]), &noted), Takes::Only(noted.clone()));
        let deleting = Phase::Deleting { was: Box::new(dont_match) };
        assert_eq!(takes(&deleting, &set(&[1, 2]), &noted), Takes::Only(noted), "as it was");
    }
}
