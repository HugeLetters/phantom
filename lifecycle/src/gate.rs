//! The gate's decisions (#374), over plain facts: which files a check's end finds the torrent's own
//! and which not, which files Download over them takes, which a Delete or a Move takes, and which
//! file at its path the grant lets librqbit write ([`grant`]). The engine reads the facts from its
//! disk and its notes; the GUI's fake makes them up. Both decide the check's end, Download over them
//! and what a Delete or a Move takes here, so the fake's tests prove those rules of the engine. The
//! fake writes nothing, so only the engine asks [`grant`].

use std::collections::{BTreeMap, BTreeSet};

use crate::Phase;
use crate::disk::Noted;

/// What a check's end knows of one of a torrent's files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Read {
    /// The torrent gets it (Normal), rather than it being set Off.
    pub gets: bool,
    /// The torrent says it's missing. Only one it gets is: set Off, it isn't (its next size check).
    pub missing: bool,
    /// What's at its path, as the check read it.
    pub at: At,
    /// The bar the check must clear for it: what was had of it as the check began, never lowered by
    /// a check that found the file not its own ([`enough`]).
    pub bar: u64,
    /// What the check found of it: the bytes of its pieces that hash, but those made of zero bytes
    /// alone, which any file of zeros holds.
    pub have: u64,
}

/// What's at a file's path as a check ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    /// No file.
    Nothing,
    /// A file librqbit holds busy just now: which one isn't known, so it's judged by none of this
    /// check (a new one must clear the bar).
    Busy,
    /// The file the check read: what the note says of it, and whether it's empty.
    File { noted: Noted, empty: bool },
}

/// What a check's end found of a torrent's files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Judged {
    /// The torrent's own: noted (Matched, unless noted as it is), their bar met. One it gets that the
    /// check found nothing at, with enough had of it, only meets its bar.
    pub own: BTreeSet<usize>,
    /// Those it gets that aren't its own: it stops, Files don't match, and nothing writes into them.
    pub dont_match: BTreeSet<usize>,
    /// Every file at its path that isn't its own, set Off or missing too: a Delete or a Move leaves
    /// them.
    pub theirs: BTreeSet<usize>,
}

/// Whether a check found enough of a file at its path for it to be the torrent's: `has` bytes of it
/// where `had` was had as the check began. At least one piece where none was had, else at least what
/// was had: a file holding less isn't the one that was, whatever pieces of it match.
pub fn enough(had: u64, has: u64) -> bool {
    if had == 0 { has > 0 } else { has >= had }
}

/// What a check's end makes of each of a torrent's `files`, by index. A file busy is judged by none
/// of it; an empty one with no note is no one's yet: the gate makes it the torrent's. One it gets
/// that's missing still is never its own, and never stops it: it's Missing files. But a file at its
/// path that the check read and found not its own is the person's, and a Delete or a Move leaves it
/// (#607). One set Off isn't missing: what the check read of it is judged as any, so a Delete leaves
/// it if it isn't the torrent's own, however it was missing as the check began.
pub fn judged(files: &BTreeMap<usize, Read>) -> Judged {
    let mut judged = Judged::default();
    for (&i, read) in files {
        let found = enough(read.bar, read.have);
        if read.missing && read.gets {
            if let At::File { noted, empty: false } = read.at
                && noted != Noted::Same
                && !found
            {
                judged.theirs.insert(i);
            }
            continue;
        }
        match read.at {
            At::Busy => {}
            At::Nothing if read.gets && found => drop(judged.own.insert(i)),
            At::Nothing => {}
            At::File { noted, .. } if noted == Noted::Same || found => drop(judged.own.insert(i)),
            At::File { empty: true, .. } => {}
            At::File { empty: false, .. } => {
                judged.theirs.insert(i);
                if read.gets {
                    judged.dont_match.insert(i);
                }
            }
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
        | Phase::Unchecked { .. }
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
    /// Every one, its folder whole: none is known not to be its own (a file replaced by hand and never
    /// checked goes with the rest, #374's decision).
    All,
    /// Only these, its own: some aren't (its files don't match, or the last check found one not its
    /// own), and the person's stay where they are.
    Only(BTreeSet<usize>),
}

/// What a Delete or a Move takes of a torrent in `phase`, whose last check found `theirs` not its own,
/// and whose notes name the files `noted` (by index) at their paths now.
pub fn takes(phase: &Phase, theirs: &BTreeSet<usize>, noted: &BTreeSet<usize>) -> Takes {
    if theirs.is_empty() && mismatched(phase).is_empty() { Takes::All } else { Takes::Only(noted.clone()) }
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
    /// Empty, no note naming any file there: no one's yet, so the torrent's once it writes it, noted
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
        Noted::None if len == 0 => Grant::Adopt,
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
            ("empty, the note names another", file(0, Noted::Differs), Grant::Theirs),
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

    fn read(gets: bool, at: At, bar: u64, have: u64) -> Read {
        Read { gets, missing: false, at, bar, have }
    }

    const NOTED: At = At::File { noted: Noted::Same, empty: false };
    const UNNOTED: At = At::File { noted: Noted::None, empty: false };

    /// A check's end, file by file: each kind of fact and what it makes of it.
    #[test]
    fn a_checks_end_judges_each_file_by_its_note_and_its_bar() {
        let cases: [(&str, Read, bool, bool, bool); 15] = [
            ("noted, whatever it holds", read(true, NOTED, 3, 0), true, false, false),
            ("one piece where none was had", read(true, UNNOTED, 0, 1), true, false, false),
            ("nothing where none was had", read(true, UNNOTED, 0, 0), false, true, true),
            ("less than was had", read(true, UNNOTED, 3, 2), false, true, true),
            ("as much as was had", read(true, UNNOTED, 3, 3), true, false, false),
            ("Off, not its own: left by a Delete, but it doesn't stop", read(false, UNNOTED, 3, 0), false, false, true),
            ("empty, no note: no one's yet", read(true, At::File { noted: Noted::None, empty: true }, 0, 0), false, false, false),
            ("busy: judged by none of it", read(true, At::Busy, 0, 5), false, false, false),
            ("nothing there, enough had: its bar is met", read(true, At::Nothing, 0, 1), true, false, false),
            (
                "missing, not its own: left by a Delete, but it stays missing",
                Read { missing: true, ..read(true, UNNOTED, 3, 0) },
                false,
                false,
                true,
            ),
            ("missing, noted: no one else's", Read { missing: true, ..read(true, NOTED, 3, 0) }, false, false, false),
            (
                "missing, enough of it: not its own yet, nor theirs",
                Read { missing: true, ..read(true, UNNOTED, 3, 3) },
                false,
                false,
                false,
            ),
            ("missing, nothing at its path: no one's", Read { missing: true, ..read(true, At::Nothing, 0, 0) }, false, false, false),
            (
                "missing, empty, no note: no one's yet",
                Read { missing: true, ..read(true, At::File { noted: Noted::None, empty: true }, 0, 0) },
                false,
                false,
                false,
            ),
            ("missing, set Off: judged as any", Read { missing: true, ..read(false, UNNOTED, 3, 0) }, false, false, true),
        ];
        for (says, read, own, dont_match, theirs) in cases {
            let judged = judged(&BTreeMap::from([(0, read)]));
            assert_eq!(
                (judged.own.contains(&0), judged.dont_match.contains(&0), judged.theirs.contains(&0)),
                (own, dont_match, theirs),
                "{says}"
            );
        }
    }

    /// The grant's fourth case (#374): a check that opened the file found a piece of one none was had
    /// of, else at least what was had.
    #[test]
    fn a_check_finds_enough_of_a_file_with_a_piece_where_none_was_had_else_what_was() {
        assert!(enough(0, 1), "a piece, none had");
        assert!(!enough(0, 0), "nothing of it matches");
        assert!(enough(100, 100) && enough(100, 150), "what was had, or more");
        assert!(!enough(100, 99), "less than was had: another file");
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
    fn what_a_delete_takes_follows_what_is_known_not_its_own() {
        let noted = BTreeSet::from([1]);
        assert_eq!(takes(&Phase::Ready, &BTreeSet::new(), &noted), Takes::All, "nothing known: all of it");
        assert_eq!(takes(&Phase::Ready, &BTreeSet::from([0]), &noted), Takes::Only(noted.clone()), "the last check found one");
        let dont_match = Phase::FilesDontMatch { files: BTreeSet::from([0]), gone: BTreeMap::new() };
        assert_eq!(takes(&dont_match, &BTreeSet::new(), &noted), Takes::Only(noted.clone()));
        let deleting = Phase::Deleting { was: Box::new(dont_match) };
        assert_eq!(takes(&deleting, &BTreeSet::new(), &noted), Takes::Only(noted), "as it was");
    }
}
