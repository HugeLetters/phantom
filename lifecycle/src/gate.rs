//! The gate's decisions (#374, ADR 0015), over plain facts: which files a check's end finds the torrent's own
//! and which not, which files Download over them takes, which a Delete or a Move takes, and which
//! file at its path the grant lets librqbit write ([`grant`]). The engine reads the facts from its
//! disk and its notes; the GUI's fake makes them up. Both decide the check's end, Download over them
//! and what a Delete or a Move takes here, so the fake's tests prove those rules of the engine. The
//! fake writes nothing, so only the engine asks [`grant`].

use std::collections::{BTreeMap, BTreeSet};

use crate::Phase;
use crate::disk::Noted;

/// Pieces of a torrent, by their index in it.
pub type Pieces = BTreeSet<u32>;

/// What a check read of one file, from its own bytes only (ADR 0015, rule 2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Found {
    /// A piece of it hashes, and isn't made of zeros alone: any file of zeros holds those.
    pub matches: bool,
    /// A piece of it that doesn't hash holds other bytes (or the file couldn't be read): someone's data.
    pub other: bool,
}

impl Found {
    /// `self` with one more piece of the file, as the check read it.
    pub fn add(&mut self, piece: Piece) {
        match piece {
            Piece::Hashes { nonzero } => self.matches |= nonzero,
            Piece::Fails { filled } => self.other |= filled,
        }
    }

    /// What it all comes to, for a file that's `empty` (0 bytes) or not: other bytes outweigh a piece
    /// that matches.
    pub fn reading(self, empty: bool) -> Reading {
        match self {
            Found { other: true, .. } => Reading::Other,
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
    /// that has bytes in it (a block of zeros, or one past a file's end, isn't downloaded yet).
    Fails { filled: bool },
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
    /// 0 bytes.
    Empty,
}

/// Whose a file is once a check read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Own,
    Theirs,
}

/// The Check's verdict on a file whose note says `noted` of it, from what it `read` now (rule 2).
/// A note naming another file counts as none.
#[rustfmt::skip]
pub fn judge(noted: Noted, read: Reading) -> Verdict {
    match (noted, read) {
        (_, Reading::Other) => Verdict::Theirs,                          // rule 2: any other bytes are someone's data
        (_, Reading::Matches) => Verdict::Own,                           // rule 2: a piece matches
        (_, Reading::Empty) => Verdict::Own,                             // rule 2: empty is safe to download into
        (Noted::Same, Reading::Zeros) => Verdict::Own,                   // rule 2: its own, not downloaded yet
        (Noted::None | Noted::Differs, Reading::Zeros) => Verdict::Theirs, // rule 2's exception: a blank image of yours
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
/// own        = !found.other && (noted == Same || found.matches || empty)
/// dont_match = gets && !own
/// ```
///
/// Any other bytes make it the person's; zeros alone don't make it the torrent's, but an empty file is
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
        | Phase::CheckDue
        | Phase::Checking
        | Phase::Ready
        | Phase::Unchecked
        | Phase::DestinationUnavailable { .. }
        | Phase::Error { .. }
        | Phase::DeleteFailed { .. }
        | Phase::Deleted => BTreeSet::new(),
    }
}

/// What Download over them takes of a torrent in `phase`: its files that don't match, by index.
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
    /// Longer than the torrent's file: it can't be its (a size check finds it Missing files).
    TooLong,
    /// The person's: no note names it and it isn't empty, or it's a hard link while incomplete. Its
    /// files don't match.
    Theirs,
}

/// What the grant does with the file `opened` at its path: closed by default, it writes only the
/// torrent's own (#374).
pub fn grant(opened: &Opened) -> Grant {
    let Opened { len, size, linked, complete, made_now, noted } = *opened;
    if len > size {
        return Grant::TooLong;
    }
    if linked {
        return if complete { Grant::Read } else { Grant::Theirs };
    }
    match noted {
        _ if made_now => Grant::Write,
        Noted::Same => Grant::Write,
        Noted::None | Noted::Differs if len == 0 => Grant::Adopt,
        Noted::None | Noted::Differs => Grant::Theirs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The grant, file by file: each kind of fact and what it does with the file.
    #[test]
    fn the_grant_writes_the_torrents_own_and_nothing_else() {
        let file = |len, noted| Opened { len, size: 10, linked: false, complete: false, made_now: false, noted };
        let cases: [(&str, Opened, Grant); 11] = [
            ("made just now", Opened { made_now: true, ..file(0, Noted::None) }, Grant::Write),
            ("its note names it", file(5, Noted::Same), Grant::Write),
            ("its note names it, whole", Opened { complete: true, ..file(10, Noted::Same) }, Grant::Write),
            ("empty, no note", file(0, Noted::None), Grant::Adopt),
            ("empty, the note names another: it counts as none", file(0, Noted::Differs), Grant::Adopt),
            ("no note, not empty", file(5, Noted::None), Grant::Theirs),
            ("the note names another", file(5, Noted::Differs), Grant::Theirs),
            ("longer than the torrent's, noted", file(11, Noted::Same), Grant::TooLong),
            ("longer than the torrent's, made just now", Opened { made_now: true, ..file(11, Noted::None) }, Grant::TooLong),
            ("a hard link, incomplete", Opened { linked: true, ..file(5, Noted::Same) }, Grant::Theirs),
            ("a hard link, whole", Opened { linked: true, complete: true, ..file(10, Noted::Same) }, Grant::Read),
        ];
        for (says, opened, grants) in cases {
            assert_eq!(grant(&opened), grants, "{says}");
        }
    }

    const MATCHES: Found = Found { matches: true, other: false };
    const OTHER: Found = Found { matches: false, other: true };
    const ZEROS: Found = Found { matches: false, other: false };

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
            ("noted, a piece matches and other bytes", read(true, NOTED, Found { matches: true, other: true }), false, true),
            ("no note, a piece matches", read(true, UNNOTED, MATCHES), true, false),
            ("no note, zeros (Z1: a blank image of the person's)", read(true, UNNOTED, ZEROS), false, true),
            ("no note, other bytes", read(true, UNNOTED, OTHER), false, true),
            ("no note, a piece matches and other bytes", read(true, UNNOTED, Found { matches: true, other: true }), false, true),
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

    /// Download over them takes the files that don't match, unless one is another torrent's own: then
    /// it's refused, naming the first, and takes none.
    #[test]
    fn download_over_them_takes_the_files_that_dont_match_unless_another_torrent_uses_one() {
        let phase = Phase::FilesDontMatch { files: BTreeSet::from([0, 2]), gone: BTreeMap::new() };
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
        let dont_match = Phase::FilesDontMatch { files: set(&[0]), gone: BTreeMap::new() };
        assert_eq!(takes(&dont_match, &set(&[1, 2]), &noted), Takes::Only(noted.clone()));
        let deleting = Phase::Deleting { was: Box::new(dont_match) };
        assert_eq!(takes(&deleting, &set(&[1, 2]), &noted), Takes::Only(noted), "as it was");
    }
}
