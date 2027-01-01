//! Phantom's note of each of a torrent's files (#374, gate PR 5): which file at its path is the
//! torrent's ([`Identity`]), and why ([`Why`]). Kept in its record ([`Saved::notes`]), so it
//! outlasts a restart and comes back with an Undo.
//!
//! - A file is noted **Made** as Phantom makes it at its path (as the torrent is let run, or a write
//!   into a file set Off that isn't there, or an empty one at its path let write), **Matched** as a
//!   check that read it ends having found enough of it ([`enough`]), and **Chosen** as the person
//!   chose to replace the file there (`actor/over.rs`): theirs went to the Trash, and an empty
//!   one was made in its place. The gate (`slots.rs`) writes only into a file its note names, or an
//!   empty one with none (gate PR 6, closed by default).
//! - A file let go of (set Off and gone from its path, or moved to the Trash), or set Normal while it
//!   isn't there, has no note any more: it's downloaded from nothing, not missing.
//! - A note keeps its file's size and modified time too ([`Kept`], ADR 0015), read from the file
//!   itself ([`seen`]), with what the torrent has: as it's noted, and again ([`refresh`]) wherever
//!   librqbit may have written into it since (the actor's `writes`). A time within the file
//!   system's tick (`platform::tick`) isn't kept: a write in the same tick would leave it as it was.
//! - At a start (rule 10), a torrent with a file at its path that isn't as its note keeps it is checked
//!   in full ([`start_checks`]); every other one resumes from the pieces librqbit saved. A note's time is
//!   never newer than the data (it's read from the file), so a crash after a write it didn't see
//!   makes a Check, never a resume from pieces not on disk.
//! - A torrent added back with its saved pieces as Phantom runs (a let-go, an undo, a move) is checked
//!   in full instead if a file it gets is at its path that isn't the one noted ([`differs`]):
//!   librqbit's own look at a few pieces passes a file replaced by hand (#393).
//! - A size check tells the machine what the note says of each file ([`Noted`]): one noted that
//!   isn't there is missing, whatever was had of it (#385).
//!
//! [`Saved::notes`]: super::store::Saved::notes

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lifecycle::disk::{Kept, Noted, Stamp};
use lifecycle::gate::{self, Act, May, There};
use serde::{Deserialize, Serialize};

use crate::platform::fs::{self, MetadataExt};

/// Which file at a torrent's path is its own, and why.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Note {
    pub file: Identity,
    pub why: Why,
    /// Its size and modified time as last seen with what the torrent has; none until then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<Kept>,
}

/// Which file it is, wherever it's kept (a note, an undo, a Move's plan): its disk and inode, and when it
/// was made where the file system says. Two seen at the same time are the same file if equal; one seen
/// before, by [`is`](Identity::is).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Identity {
    pub dev: u64,
    pub ino: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub birth: Option<SystemTime>,
}

/// A file Phantom made, or changed as it granted it, as it left it: read off the file it has open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Made {
    pub file: Identity,
    pub kept: Kept,
}

impl Made {
    /// The file open as `file`, on a file system whose times tick by `tick`; none known, its time isn't kept.
    pub fn of(file: &std::fs::File, tick: Option<Duration>) -> Option<Self> {
        let meta = fs::opened(file).ok()?;
        let stamp = Stamp { inode: meta.ino(), len: meta.len(), modified: meta.modified().ok().filter(|_| tick.is_some()) };
        Some(Self { file: Identity::of(&meta), kept: seen(&stamp, SystemTime::now(), tick.unwrap_or_default()) })
    }
}

/// Why a file is the torrent's.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// Phantom made it, or lengthened it as it granted it, and it's no shorter since.
    Made,
    /// A check read it, or it was cut since Phantom made it.
    Matched,
    /// The person chose to replace it (gate PR 6).
    Chosen,
}

impl Identity {
    pub fn of(meta: &fs::Metadata) -> Self {
        // A time at or before 1970 isn't a real birth time (file systems without one report zero):
        // the file is then told by its disk and inode alone.
        let birth = meta.created().ok().filter(|b| *b > UNIX_EPOCH);
        Self { dev: meta.dev(), ino: meta.ino(), birth }
    }

    /// The file open as `file`.
    pub fn of_file(file: &std::fs::File) -> Option<Self> {
        fs::opened(file).ok().map(|m| Self::of(&m))
    }

    /// The file at `path`, never through a link; none if something else is there.
    pub fn at(path: &Path) -> Option<Self> {
        super::drives::wait_if_silenced(path);
        fs::symlink_metadata(path).ok().filter(|m| m.is_file()).map(|m| Self::of(&m))
    }

    /// Whether `other` is the same file: its inode, and when it was made. Its disk only where that
    /// isn't known: a drive mounted again can have another number.
    pub fn is(&self, other: &Identity) -> bool {
        self.ino == other.ino
            && match (self.birth, other.birth) {
                (Some(a), Some(b)) => a == b,
                _ => self.dev == other.dev,
            }
    }
}

/// What `note` says of the file at a path, `at`.
pub fn noted(note: Option<&Note>, at: Option<&Identity>) -> Noted {
    match (note, at) {
        (None, _) => Noted::None,
        (Some(note), Some(at)) if note.file.is(at) => Noted::Same,
        (Some(_), _) => Noted::Differs,
    }
}

/// What a note keeps of a file that was as `stamp` says, seen at `now` on a file system whose times tick
/// by `tick`: its modified time only once `tick` has passed since it (git's "racy clean"), so no
/// later write can share it. A time ahead of `now` (a clock set back) isn't kept either.
pub fn seen(stamp: &Stamp, now: SystemTime, tick: Duration) -> Kept {
    let modified = stamp.modified.filter(|m| now.duration_since(*m).is_ok_and(|since| since >= tick));
    Kept { len: stamp.len, modified }
}

/// What a file looked like before the read that a note is to vouch for (rules 6 and 10), by index: a
/// note keeps this, never what the file looks like once the read is over. A file written while it was
/// read then differs from its note at the next compare, instead of being taken for what was read.
pub type Before = BTreeMap<usize, Stamp>;

/// Keeps anew what `notes` keep of their files, those of `which` (by index) that are still the file noted: as
/// each is `at` its path, seen at `now` (see [`seen`]) or later. Asked of no other. Whether any
/// changed. A file in `before` keeps that, if it's still the same file.
pub fn refresh(
    notes: &mut BTreeMap<usize, Note>,
    which: impl Fn(usize) -> bool,
    at: impl Fn(usize) -> Option<(Stamp, Identity)>,
    now: SystemTime,
    tick: Duration,
    before: &Before,
) -> bool {
    let mut changed = false;
    for (&i, note) in notes.iter_mut() {
        if !which(i) {
            continue;
        }
        let Some((stamp, identity)) = at(i) else { continue };
        let file = gate::File { note: noted(Some(note), Some(&identity)), at: There::FILE, gone: false };
        if gate::may(Act::Vouch, &file) != May::Allow {
            continue;
        }
        // The very file that was read keeps what it looked like before the read; another at its path, as it is.
        let read = before.get(&i).filter(|b| b.inode == stamp.inode).copied();
        let kept = Some(seen(&read.unwrap_or(stamp), now, tick));
        // Phantom never cuts a file (#374): one shorter than it was is as someone else left it. Until it's read its note
        // keeps how long it was, or nothing would tell it was cut (rule 2, #1888).
        let cut = matches!((note.kept, kept), (Some(was), Some(now)) if now.len < was.len);
        if cut && read.is_none() {
            continue;
        }
        let why = if cut { Why::Matched } else { note.why };
        changed |= (note.kept, note.why) != (kept, why);
        (note.kept, note.why) = (kept, why);
    }
    changed
}

/// The files whose note keeps no time, one within their file system's tick: refreshed until it settles.
pub fn unsettled(notes: &BTreeMap<usize, Note>) -> impl Iterator<Item = usize> + '_ {
    notes.iter().filter(|(_, n)| n.kept.is_none_or(|k| k.modified.is_none())).map(|(i, _)| *i)
}

/// The drive didn't say how `files` are as they were set Off: each whose note keeps no time keeps one no file has, so
/// it's told as changed whatever is found there, and read (rule 6). A person may have changed it before it's seen again.
pub fn unseen(notes: &mut BTreeMap<usize, Note>, files: &BTreeSet<usize>) {
    // Not 1970 itself, which some drives say of every file. 100 ns, the least Windows' times tell apart.
    let never = UNIX_EPOCH + Duration::from_nanos(100);
    let untimed: BTreeSet<usize> = unsettled(notes).filter(|i| files.contains(i)).collect();
    for (_, note) in notes.iter_mut().filter(|(i, _)| untimed.contains(i)) {
        note.kept = Some(Kept { len: note.kept.map_or(0, |k| k.len), modified: Some(never) });
    }
}

/// What's at a file's path, by its index: as a look saw it (`look.rs`), or as it was found to be opened (`found.rs`).
type Found = (Stamp, Identity);

/// The regular files at `paths`, each asked of its drive.
pub fn at_paths(paths: &[PathBuf]) -> impl Fn(usize) -> Option<Found> {
    |i| super::look::At::of(paths.get(i)?).ok()?.file
}

/// Rule 10 at a start: whether a file of the torrent is at its path that makes it a Check
/// ([`gate::as_kept`]): one noted (whether it gets it or not), or one it gets (`gets`), each as it was found
/// `at` its path. One it gets that isn't there doesn't count: it's made
/// as the torrent starts, or missing. One set Off and noted that isn't there does: deleted while
/// Phantom was off, or before its let-go (rule 6), librqbit may have saved its pieces.
pub fn start_checks(notes: &BTreeMap<usize, Note>, gets: &BTreeSet<usize>, at: impl Fn(usize) -> Option<Found>) -> bool {
    compared(notes, gets, at, gate::as_kept).any(|(_, _, as_kept)| !as_kept)
}

/// [`start_checks`] for a torrent added back with the pieces librqbit saved, but at a start (a Move's end,
/// a destination back): one edited in place since it was noted ([`edited`]) doesn't make it a
/// Check, as only its pieces are checked again as it's added ([`gate::as_kept_back`]).
pub fn back_checks(notes: &BTreeMap<usize, Note>, gets: &BTreeSet<usize>, at: impl Fn(usize) -> Option<Found>) -> bool {
    compared(notes, gets, at, gate::as_kept_back).any(|(_, _, as_kept)| !as_kept)
}

/// Rules 5 and 10: the files at their paths that are the very file noted but not as its note keeps it,
/// edited in place since (by index), of those [`start_checks`] compares. A torrent added back with the
/// pieces librqbit saved, but at a start, has only their pieces checked again (`reuse::Layout::recheck`).
pub fn edited(notes: &BTreeMap<usize, Note>, gets: &BTreeSet<usize>, at: impl Fn(usize) -> Option<Found>) -> BTreeSet<usize> {
    compared(notes, gets, at, gate::as_kept).filter(|(_, noted, as_kept)| !as_kept && *noted == Noted::Same).map(|(i, ..)| i).collect()
}

/// Rule 10's compare of each file noted or got (by index): what its note says of the file at its path,
/// and whether it passes `rule` ([`gate::as_kept`] or [`gate::as_kept_back`]).
fn compared(
    notes: &BTreeMap<usize, Note>,
    gets: &BTreeSet<usize>,
    at: impl Fn(usize) -> Option<Found>,
    rule: fn(Noted, Option<Kept>, Option<&Stamp>, bool) -> bool,
) -> impl Iterator<Item = (usize, Noted, bool)> {
    let files: BTreeSet<usize> = notes.keys().chain(gets).copied().collect();
    files.into_iter().map(move |i| {
        let (now, identity) = at(i).unzip();
        let note = notes.get(&i);
        let noted = noted(note, identity.as_ref());
        (i, noted, rule(noted, note.and_then(|n| n.kept), now.as_ref(), gets.contains(&i)))
    })
}

/// Whether a file it `gets` is `at` its path that `notes` doesn't name:
/// another than the one noted, or one where none was. A torrent added back with its saved pieces is
/// checked in full then. One not there doesn't count: it's made as the torrent starts, or missing.
pub fn differs(notes: &BTreeMap<usize, Note>, gets: &BTreeSet<usize>, at: impl Fn(usize) -> Option<Found>) -> bool {
    gets.iter().any(|&i| at(i).is_some_and(|(_, at)| noted(notes.get(&i), Some(&at)) != Noted::Same))
}

/// `notes` with the files a check just read, `read` (by index), noted: each one the check found
/// the torrent's (`kept`), Matched unless it was noted as it is already (a file Phantom made stays
/// Made); those it read and didn't keep, and the files it found none at (`absent`), lose theirs.
pub fn checked(notes: &mut BTreeMap<usize, Note>, read: &BTreeMap<usize, Identity>, kept: &BTreeSet<usize>, absent: &BTreeSet<usize>) {
    for (&i, file) in read {
        if !kept.contains(&i) {
            notes.remove(&i);
            continue;
        }
        if !notes.get(&i).is_some_and(|n| n.file.is(file)) {
            notes.insert(i, Note { file: *file, why: Why::Matched, kept: None });
        }
    }
    for i in absent {
        notes.remove(i);
    }
}

/// `notes` with the files Phantom made, or changed as it granted them, `made` (by index), noted Made: one a
/// check read too, but not one the person chose, which stays Chosen. Each keeps the size and time it was left with; one
/// shorter than it was is as someone else left it, as in [`refresh`].
pub fn made(notes: &mut BTreeMap<usize, Note>, made: BTreeMap<usize, Made>) {
    for (i, Made { file, kept }) in made {
        let was = notes.get(&i).filter(|n| n.file.is(&file));
        let why = match was {
            Some(Note { kept: Some(was), .. }) if kept.len < was.len => Why::Matched,
            Some(Note { why: Why::Chosen, .. }) => Why::Chosen,
            Some(_) | None => Why::Made,
        };
        notes.insert(i, Note { file, why, kept: Some(kept) });
    }
}

/// Whether the file at a path, `now`, of which `note` says `noted`, is as Phantom left it: Phantom made or lengthened
/// it, it's as long as Phantom noted it, and no one cut it since. Only then is it short for a grant that stopped midway,
/// and not for a person.
pub fn as_left(note: Option<&Note>, noted: Noted, now: &Stamp) -> bool {
    let Some(Note { why: Why::Made | Why::Chosen, kept: Some(kept), .. }) = note else { return false };
    noted == Noted::Same && kept.len == now.len && !lifecycle::disk::changed_since_noted(noted, Some(*kept), Some(now))
}

/// How long the file at a path, `now`, must be at least, of which Phantom `had` that much (rule 2): Phantom never cuts a
/// file, so someone cut a shorter one. A check that fails a piece for a neighbour's sake counts it as had of neither file
/// (#1671), so of one shorter than its `note` keeps it, its `shared` bytes (those in pieces it shares) count too. One short
/// as Phantom left it, a grant stopped midway, needn't hold what's kept `aside` of it.
pub fn must_hold(note: Option<&Note>, noted: Noted, now: &Stamp, had: u64, shared: u64, aside: impl FnOnce() -> u64) -> u64 {
    if now.len < had && as_left(note, noted, now) {
        return had.saturating_sub(aside());
    }
    let was = note.and_then(|n| n.kept).map(|kept| kept.len).filter(|_| noted == Noted::Same);
    was.map(|was| was.min(had + shared)).filter(|&must| now.len < must).unwrap_or(had)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(ino: u64, birth: Option<u64>) -> Identity {
        Identity { dev: 1, ino, birth: birth.map(|s| UNIX_EPOCH + std::time::Duration::from_secs(s)) }
    }

    /// As Replace does: NTFS gives a file the time made of the one just gone from its new path.
    #[test]
    fn a_file_put_where_another_just_was_is_still_itself() {
        let dir = tempfile::tempdir().unwrap();
        let [ours, theirs, aside] = ["ours", "theirs", "aside"].map(|name| dir.path().join(name));
        std::fs::write(&theirs, b"theirs").unwrap();
        // Made long before `ours`, so that its time would show on `ours`.
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileTimesExt;
            let long_ago = std::fs::FileTimes::new().set_created(UNIX_EPOCH + std::time::Duration::from_secs(1));
            std::fs::File::options().write(true).open(&theirs).unwrap().set_times(long_ago).unwrap();
        }
        std::fs::write(&ours, b"ours").unwrap();
        let (is, was) = (Identity::at(&ours).unwrap(), Identity::at(&theirs).unwrap());
        crate::platform::rename_excl(&theirs, &aside).unwrap();
        crate::platform::rename_excl(&ours, &theirs).unwrap();
        let there = Identity::at(&theirs).unwrap();
        assert!(there == is && there.is(&is), "{there:?}, before {is:?}");
        assert!(!there.is(&was) && Identity::at(&aside).unwrap().is(&was));
    }

    #[test]
    fn a_file_is_the_same_by_its_inode_and_birth_on_any_disk_number() {
        let a = id(5, Some(10));
        assert!(a.is(&Identity { dev: 2, ..a }), "a drive mounted again under another number");
        assert!(!a.is(&id(5, Some(11))), "the inode given to another file");
        assert!(!a.is(&id(6, Some(10))));
        assert!(id(5, None).is(&id(5, None)));
        assert!(!id(5, None).is(&Identity { dev: 2, ..id(5, None) }), "without a birth, the disk tells");
    }

    #[test]
    fn what_a_note_says_of_a_path() {
        let note = Note { file: id(5, Some(10)), why: Why::Made, kept: None };
        assert_eq!(noted(None, Some(&id(5, Some(10)))), Noted::None);
        assert_eq!(noted(None, None), Noted::None);
        assert_eq!(noted(Some(&note), Some(&id(5, Some(10)))), Noted::Same);
        assert_eq!(noted(Some(&note), Some(&id(7, Some(10)))), Noted::Differs);
        assert_eq!(noted(Some(&note), None), Noted::Differs, "noted, and gone");
    }

    #[test]
    fn a_check_notes_what_it_kept_and_keeps_made_as_made() {
        let mut notes = BTreeMap::from([
            (0, Note { file: id(1, None), why: Why::Made, kept: None }),
            (1, Note { file: id(2, None), why: Why::Made, kept: None }),
        ]);
        let read = BTreeMap::from([(0, id(1, None)), (1, id(9, None)), (2, id(3, None)), (3, id(4, None))]);
        checked(&mut notes, &read, &BTreeSet::from([0, 1, 2]), &BTreeSet::new());
        assert_eq!(notes[&0].why, Why::Made, "the file Phantom made, read");
        assert_eq!(notes[&1], Note { file: id(9, None), why: Why::Matched, kept: None }, "another file there now, read");
        assert_eq!(notes[&2].why, Why::Matched);
        assert!(!notes.contains_key(&3), "read, not kept: missing again");
        checked(&mut notes, &BTreeMap::new(), &BTreeSet::new(), &BTreeSet::from([0]));
        assert!(!notes.contains_key(&0), "none there as it was checked");
    }

    /// A time is kept only once the file system's tick has passed since it, and never one ahead.
    #[test]
    fn a_note_keeps_a_time_once_its_tick_has_passed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a");
        std::fs::write(&path, b"abc").unwrap();
        let meta = crate::engine::look::At::of(&path).unwrap().stamp().unwrap();
        let mtime = meta.modified.unwrap();
        let tick = std::time::Duration::from_secs(2);
        assert_eq!(seen(&meta, mtime, std::time::Duration::ZERO), Kept { len: 3, modified: Some(mtime) }, "APFS: at once");
        assert_eq!(seen(&meta, mtime + tick / 2, tick), Kept { len: 3, modified: None }, "within the tick");
        assert_eq!(seen(&meta, mtime + tick, tick).modified, Some(mtime));
        assert_eq!(seen(&meta, mtime - tick, std::time::Duration::ZERO).modified, None, "a clock set back");
    }

    /// A start checks a torrent with a file not as its note keeps it, or one it gets with no note, and
    /// only those at their paths; added back but at a start, the file noted, edited in place, has only its
    /// pieces checked again.
    #[test]
    fn a_start_checks_only_a_file_not_as_noted() {
        let dir = tempfile::tempdir().unwrap();
        let paths: Vec<PathBuf> = ["a", "b"].iter().map(|n| dir.path().join(n)).collect();
        std::fs::write(&paths[0], b"abc").unwrap();
        let file = Identity::at(&paths[0]).unwrap();
        let mut notes = BTreeMap::from([(0, Note { file, why: Why::Made, kept: None })]);
        let gets = BTreeSet::from([0, 1]);
        let edited_only = |notes: &BTreeMap<usize, Note>| {
            !back_checks(notes, &gets, at_paths(&paths)) && edited(notes, &gets, at_paths(&paths)) == BTreeSet::from([0])
        };
        assert!(start_checks(&notes, &gets, at_paths(&paths)), "nothing kept yet");
        assert!(edited_only(&notes), "nothing kept yet, added back but at a start: only its pieces are checked again");
        let now = SystemTime::now() + std::time::Duration::from_secs(1);
        let at = at_paths(&paths);
        assert!(refresh(&mut notes, |_| true, &at, now, std::time::Duration::ZERO, &Before::new()));
        assert!(!start_checks(&notes, &gets, at_paths(&paths)), "b isn't there: made as it starts");
        assert!(edited(&notes, &gets, at_paths(&paths)).is_empty(), "as kept");
        assert!(!refresh(&mut notes, |_| true, &at, now, std::time::Duration::ZERO, &Before::new()), "as it was");
        std::fs::OpenOptions::new().write(true).open(&paths[0]).unwrap().set_len(4).unwrap();
        assert!(start_checks(&notes, &gets, at_paths(&paths)), "written since");
        assert!(edited_only(&notes), "written since, added back but at a start: only its pieces are checked again");
        refresh(&mut notes, |_| true, &at, now, std::time::Duration::ZERO, &Before::new());
        std::fs::write(&paths[1], b"theirs").unwrap();
        assert!(start_checks(&notes, &gets, at_paths(&paths)), "one it gets, with no note");
        assert!(back_checks(&notes, &gets, at_paths(&paths)), "one it gets, with no note, added back");
        assert!(!start_checks(&notes, &BTreeSet::from([0]), at_paths(&paths)), "one set Off with no note isn't compared");
        std::fs::remove_file(&paths[0]).unwrap();
        assert!(!start_checks(&notes, &BTreeSet::from([0]), at_paths(&paths)), "one it gets, gone: missing, not a check");
        assert!(start_checks(&notes, &BTreeSet::new(), at_paths(&paths)), "one set Off and noted, gone (rule 6)");
    }

    /// Its drive silent as it's set Off, a file whose time wasn't settled is read, whatever's found there, and no look
    /// settles its note first; one with a time is told by that (#1534).
    #[test]
    fn a_file_not_seen_as_it_was_set_off_is_told_as_changed() {
        let time = UNIX_EPOCH + Duration::from_secs(5);
        let note = |modified| Note { file: id(5, None), why: Why::Made, kept: Some(Kept { len: 10, modified }) };
        let mut notes = BTreeMap::from([(0, note(None)), (1, note(Some(time))), (2, note(None)), (3, Note { kept: None, ..note(None) })]);
        unseen(&mut notes, &BTreeSet::from([0, 1, 3]));
        assert_eq!(unsettled(&notes).collect::<Vec<_>>(), [2], "not set Off");
        let off = |i: usize, modified| gate::off(Noted::Same, notes[&i].kept, Some(&Stamp { inode: 5, len: 10, modified }));
        for modified in [None, Some(UNIX_EPOCH), Some(time)] {
            assert_eq!((off(0, modified), off(3, modified)), (gate::Off::Read, gate::Off::Read), "{modified:?}");
        }
        assert_eq!(off(1, Some(time)), gate::Off::Kept);
        let json = serde_json::to_string(&notes[&0]).unwrap();
        assert_eq!(serde_json::from_str::<Note>(&json).unwrap(), notes[&0], "{json}");
    }

    /// #1671: a file shorter than its note keeps it must hold what it shares too, though a check of its neighbour stopped
    /// counting that; another file, or one with no note, only what was had of it.
    #[test]
    fn a_file_shorter_than_noted_must_hold_what_it_shares_too() {
        let note = Note { file: id(5, None), why: Why::Matched, kept: Some(Kept { len: 100, modified: None }) };
        let must = |note: Option<&Note>, noted, len| must_hold(note, noted, &Stamp { inode: 5, len, modified: None }, 60, 30, || 0);
        assert_eq!(must(Some(&note), Noted::Same, 89), 90);
        assert_eq!(must(Some(&note), Noted::Same, 90), 60, "long enough for it");
        assert_eq!(must(Some(&note), Noted::Differs, 89), 60, "another file");
        assert_eq!(must(None, Noted::None, 89), 60);
        let short = Note { kept: Some(Kept { len: 80, modified: None }), ..note };
        assert_eq!(must(Some(&short), Noted::Same, 70), 80, "no more than was there");
    }

    #[test]
    fn a_note_round_trips() {
        let note = Note { file: id(5, Some(10)), why: Why::Matched, kept: None };
        let json = serde_json::to_string(&note).unwrap();
        assert_eq!(serde_json::from_str::<Note>(&json).unwrap(), note);
    }
}
