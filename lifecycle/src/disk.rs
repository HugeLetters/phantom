//! What a size check finds of a torrent's files, as plain data: the engine reads it from disk, the
//! GUI's fake service makes it up. What it means for the torrent is the machine's to decide
//! (`lib.rs`).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

/// A file a torrent is getting, and what must be on disk for it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Expected {
    pub index: usize,
    pub path: PathBuf,
    pub size_bytes: u64,
    /// What librqbit has of it.
    pub progress_bytes: u64,
}

/// A missing file, by what librqbit had of it before it went.
#[derive(Debug, Clone, PartialEq)]
pub struct Gone {
    pub path: PathBuf,
    pub size_bytes: u64,
    /// What librqbit had of it before it went.
    pub progress_bytes: u64,
}

/// Which file is at a path, and its size and when it was last changed: another file, or the same
/// one changed, differs in one of them.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Stamp {
    pub inode: u64,
    pub len: u64,
    pub modified: Option<SystemTime>,
}

/// What Phantom's note of a torrent's file keeps of it besides which file it is: its size, and when it
/// last changed, once that's settled (`None`: written too recently for the file system's clock to
/// tell a later write in the same tick). Rule 10 of how Phantom treats your files compares them at
/// a start.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kept {
    pub len: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<SystemTime>,
}

/// Rule 10, for a file at its path as a torrent starts (`now`), by what its note says of it
/// (`noted`) and keeps (`kept`): whether it makes the start a Check. Only the noted file, of the
/// size and modified time noted, doesn't. A time not settled, or none kept (an older build's note),
/// is a Check: wrong only toward one. Times are compared for equality, never order, so a clock set
/// back can't make a file seem older.
pub(crate) fn differs_at_start(noted: Noted, kept: Option<Kept>, now: &Stamp) -> bool {
    match noted {
        Noted::None | Noted::Differs => true,
        Noted::Same => kept.is_none_or(|k| k.len != now.len || k.modified.is_none() || k.modified != now.modified),
    }
}

/// Whether the file at a path, `now`, changed since Phantom noted it there (`noted`, `kept`): another file
/// than the one noted, or the one noted of another size or settled modified time. With no note there's
/// nothing to compare, and a time not settled (`None`) isn't a change; nothing there is gone, not changed.
/// Rule 2 charges a piece that fails to such a file (#912), and rule 6 stubs one set Off.
pub fn changed_since_noted(noted: Noted, kept: Option<Kept>, now: Option<&Stamp>) -> bool {
    match (noted, now) {
        (Noted::Differs, Some(_)) => true,
        (Noted::Same, Some(now)) => kept.is_some_and(|k| k.modified.is_some() && (k.len != now.len || k.modified != now.modified)),
        (Noted::None, _) | (_, None) => false,
    }
}

/// What Phantom's note of a torrent's file (which file is the torrent's, #374) says of what's at its
/// path now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Noted {
    /// No note: Phantom never made the file, nor did a check read one there.
    None,
    /// The noted file is at its path.
    Same,
    /// Another file is at its path than the one noted, or none.
    Differs,
}

/// What a size check found: each file the torrent is getting (every one not Off), by index, and what's
/// at its path. Facts only: what they mean for the torrent is the machine's to decide.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Disk {
    pub files: BTreeMap<usize, Found>,
    /// Every file of the torrent, noted or got, compared with its note as it's added back, not at a
    /// start ([`as_kept_back`](crate::gate::as_kept_back), rule 10), and none fails: it may resume
    /// ([`Disk::resumes`]). Only the engine compares them; false unless it says so.
    pub as_kept: bool,
    /// What librqbit saved of its pieces is at hand (saved, or kept aside). Only the engine knows;
    /// false unless it says so.
    pub pieces: bool,
}

/// A file a torrent is getting, and what a size check found at its path (`None`: no file).
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub file: Expected,
    pub at: Option<Stamp>,
    /// How many names the file there has: more than one, it's another file's too (a hard link).
    pub links: u64,
    /// Something other than a file is at its path (a folder, a symbolic link).
    pub taken: bool,
    /// What Phantom's note of the file says of what's at its path (#374).
    pub noted: Noted,
    /// Its bytes in pieces it shares with other files: librqbit can't have those without them.
    pub shared: u64,
    /// What's at its path isn't as the last read of it found it (`at` differs, or nothing was there).
    /// Only the engine and the fake know; false unless they say so, and for a file never read.
    pub changed: bool,
}

impl Found {
    /// What's at `file`'s path: a file with one name, or nothing.
    pub fn of(file: Expected, at: Option<Stamp>) -> Self {
        Self { file, at, links: 1, taken: false, noted: Noted::None, shared: 0, changed: false }
    }

    /// A file of the torrent's full size is there, changed since it was last read: one a Resume at Files
    /// don't match checks instead of asking (rule 2).
    pub(crate) fn changed_to_full_size(&self) -> bool {
        self.changed && self.at.is_some_and(|at| at.len == self.file.size_bytes)
    }

    /// A file a note names isn't at its path (ADR 0014: Phantom made it, or a check read it).
    pub(crate) fn noted_gone(&self) -> bool {
        (self.taken || self.at.is_none()) && self.noted != Noted::None
    }

    /// A file is at its path that its note doesn't name: replaced by hand since it was noted (rule 3).
    pub(crate) fn replaced(&self) -> bool {
        self.at.is_some() && !self.taken && self.noted == Noted::Differs
    }

    /// It isn't on disk as it must be (rule 3): nothing is at its path though some of it was had or
    /// Phantom noted a file there (one never had nor noted is made as the torrent starts, #374, #385),
    /// or something other than a file is. A file there is never missing, whatever its size (#903).
    pub fn is_missing(&self) -> bool {
        self.taken || (self.at.is_none() && (self.file.progress_bytes > 0 || self.noted != Noted::None))
    }

    /// A file is there that can't be the torrent's as it was (rule 2, #903): of another size than it
    /// can have (longer than the torrent's, or shorter than what was had of it), or another file's too
    /// while it's incomplete (a hard link: written, the other would change, #374). Its files don't
    /// match, whatever a check finds in it, and nothing writes into it.
    pub fn doesnt_match(&self) -> bool {
        self.at.is_some_and(|at| at.len > self.file.size_bytes || self.cut_short() || (self.links > 1 && !self.whole_but_shared()))
    }

    /// A file is there, shorter than what was had of it (rule 2, #903).
    pub fn cut_short(&self) -> bool {
        self.at.is_some_and(|at| at.len < self.file.progress_bytes)
    }

    /// librqbit has every piece of it but those it shares with other files, which only they complete.
    pub(crate) fn whole_but_shared(&self) -> bool {
        self.file.progress_bytes + self.shared >= self.file.size_bytes
    }
}

impl Disk {
    /// Whether a file there [can't be the torrent's as it was](Found::doesnt_match): nothing may be
    /// written into it, so the torrent isn't run, nor checked unasked (#374, #903).
    pub fn any_doesnt_match(&self) -> bool {
        self.files.values().any(Found::doesnt_match)
    }

    /// Rule 10: a torrent added back where its files are (its destination back, or a Move's end, which
    /// carries its `Disk`) resumes from the pieces it had if they're at hand and no file differs from
    /// its note ([`Disk::as_kept`]); else it's checked.
    pub fn resumes(&self) -> bool {
        let facts = crate::gate::Torrent { as_kept: self.as_kept, pieces: self.pieces, ..Default::default() };
        crate::gate::may_all(crate::gate::All::ResumeWithoutCheck, &facts) == crate::gate::May::Allow
    }
}

impl Gone {
    /// Gone as found.
    pub fn found(found: &Found) -> Self {
        let Expected { path, size_bytes, progress_bytes, .. } = found.file.clone();
        Self { path, size_bytes, progress_bytes }
    }

    /// Whether `found`, at its path now, is a file it can be: not missing, nor longer than the
    /// torrent's, nor shorter than what librqbit had of it before it went (what it has now can be
    /// nothing: out of librqbit, nothing is known). Only such a file is checked: nothing writes into
    /// one that can't be it (#374), and a file there that isn't one doesn't match (#903).
    pub(crate) fn fits(&self, found: &Found) -> bool {
        found.at.is_some_and(|at| at.len <= self.size_bytes && at.len >= self.progress_bytes) && !found.is_missing()
    }
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use super::*;

    const SIZE: u64 = 100;
    const PROGRESS: u64 = 40;
    const NOW: u64 = 2;

    fn stamp(inode: u64, len: u64) -> Stamp {
        Stamp { inode, len, modified: None }
    }

    fn found(len: u64) -> Found {
        let file = Expected { index: 0, path: "a".into(), size_bytes: SIZE, progress_bytes: PROGRESS };
        Found::of(file, Some(stamp(NOW, len)))
    }

    /// A file holding exactly what's counted has every counted byte: one byte less has lost some, so
    /// it isn't the torrent's as it was. It's there all the same: it doesn't match, never missing (#903).
    #[test]
    fn a_file_as_long_as_its_progress_is_on_disk_and_one_byte_shorter_doesnt_match() {
        assert!(!found(PROGRESS).is_missing() && !found(PROGRESS).doesnt_match());
        assert!(!found(PROGRESS - 1).is_missing() && found(PROGRESS - 1).doesnt_match());
    }

    /// A file put where one went fits it while it holds what was had of it, and isn't longer than the
    /// torrent's, whatever librqbit says it has now.
    #[test]
    fn a_file_put_where_one_went_fits_it_between_what_was_had_and_its_size() {
        let gone = Gone::found(&found(0));
        let now = |len| Found { file: Expected { progress_bytes: 0, ..found(len).file }, ..found(len) };
        assert!(gone.fits(&now(PROGRESS)) && gone.fits(&now(SIZE)));
        assert!(!gone.fits(&now(PROGRESS - 1)), "shorter than what was had");
        assert!(!gone.fits(&now(SIZE + 1)), "longer than the torrent's");
        assert!(!gone.fits(&Found { at: None, ..now(SIZE) }), "nothing there");
    }

    /// A file as long as its torrent is the torrent's: one byte longer is not as it was, and doesn't
    /// match (#903).
    #[test]
    fn a_file_as_long_as_its_torrent_is_on_disk_and_one_byte_longer_doesnt_match() {
        assert!(!found(SIZE).is_missing() && !found(SIZE).doesnt_match());
        assert!(!found(SIZE + 1).is_missing() && found(SIZE + 1).doesnt_match());
    }

    /// A hard link to another file: while incomplete it can't be the torrent's (writing it would write
    /// the other), complete it can (only read).
    #[test]
    fn a_hard_link_doesnt_match_until_complete() {
        let linked = |progress, shared| Found {
            links: 2,
            noted: Noted::Same,
            shared,
            file: Expected { progress_bytes: progress, ..found(SIZE).file },
            ..found(SIZE)
        };
        assert!(linked(PROGRESS, 0).doesnt_match() && !linked(PROGRESS, 0).is_missing(), "it's there, only not the torrent's");
        assert!(!linked(SIZE, 0).is_missing() && !linked(SIZE, 0).doesnt_match());
        assert!(!linked(PROGRESS, SIZE - PROGRESS).doesnt_match(), "but for what it shares, which only the other files complete");
    }

    /// Rule 10: only the noted file, its size and settled time as noted, starts without a Check.
    #[test]
    fn a_start_checks_a_file_unless_its_note_kept_it_as_it_is() {
        let at = |s| Some(UNIX_EPOCH + std::time::Duration::from_secs(s));
        let now = Stamp { inode: 1, len: 10, modified: at(5) };
        let kept = |len, modified| Some(Kept { len, modified });
        assert!(!differs_at_start(Noted::Same, kept(10, at(5)), &now));
        assert!(differs_at_start(Noted::Same, kept(10, at(6)), &now), "written since");
        assert!(differs_at_start(Noted::Same, kept(10, at(4)), &now), "a time put back");
        assert!(differs_at_start(Noted::Same, kept(9, at(5)), &now), "another size");
        assert!(differs_at_start(Noted::Same, kept(10, None), &now), "noted within its file system's tick");
        assert!(differs_at_start(Noted::Same, None, &now), "an older build's note");
        assert!(differs_at_start(Noted::Same, kept(10, at(5)), &Stamp { modified: None, ..now }), "no time now");
        assert!(differs_at_start(Noted::Differs, kept(10, at(5)), &now), "another file");
        assert!(differs_at_start(Noted::None, kept(10, at(5)), &now), "no note");
    }

    /// A file changed since noted: another one, or the one noted written since; not without a note, a
    /// time not settled, or nothing there (#912).
    #[test]
    fn a_file_changed_since_noted_is_another_or_written_since() {
        let at = |s| Some(UNIX_EPOCH + std::time::Duration::from_secs(s));
        let now = Stamp { inode: 1, len: 10, modified: at(5) };
        let kept = |len, modified| Some(Kept { len, modified });
        assert!(!changed_since_noted(Noted::Same, kept(10, at(5)), Some(&now)), "as noted");
        assert!(changed_since_noted(Noted::Same, kept(10, at(6)), Some(&now)), "written since");
        assert!(changed_since_noted(Noted::Same, kept(9, at(5)), Some(&now)), "another size");
        assert!(!changed_since_noted(Noted::Same, kept(9, None), Some(&now)), "a time not settled: no telling");
        assert!(changed_since_noted(Noted::Differs, kept(10, at(5)), Some(&now)), "another file");
        assert!(!changed_since_noted(Noted::None, None, Some(&now)), "no note to compare");
        assert!(!changed_since_noted(Noted::Differs, kept(10, at(5)), None), "gone");
    }

    /// Replaced by hand (rule 3): a file is at its path, and its note names another. Not one its note
    /// names, one with no note, nothing there, or something other than a file.
    #[test]
    fn a_file_is_replaced_only_when_one_is_there_that_its_note_doesnt_name() {
        let noted = |noted, at: bool, taken| Found { noted, taken, at: if at { found(SIZE).at } else { None }, ..found(SIZE) };
        assert!(noted(Noted::Differs, true, false).replaced());
        assert!(!noted(Noted::Same, true, false).replaced(), "the one its note names");
        assert!(!noted(Noted::None, true, false).replaced(), "no note");
        assert!(!noted(Noted::Differs, false, false).replaced(), "nothing there: gone, not replaced");
        assert!(!noted(Noted::Differs, true, true).replaced(), "a folder or a link there");
    }

    /// A torrent's files don't match when any one of them doesn't.
    #[test]
    fn a_disk_doesnt_match_when_any_file_doesnt() {
        let disk = |lens: &[u64]| Disk {
            files: lens
                .iter()
                .enumerate()
                .map(|(i, &len)| (i, Found { file: Expected { index: i, ..found(len).file }, ..found(len) }))
                .collect(),
            ..Disk::default()
        };
        assert!(!disk(&[]).any_doesnt_match());
        assert!(!disk(&[SIZE, PROGRESS]).any_doesnt_match());
        assert!(disk(&[SIZE, SIZE + 1]).any_doesnt_match());
    }

    /// Nothing at its path: missing once some of it was had or a file of it was noted, or when
    /// something else is there.
    #[test]
    fn nothing_at_its_path_is_missing_only_once_some_of_it_was_had() {
        let none = |progress, taken, noted: bool| Found {
            at: None,
            taken,
            noted: if noted { Noted::Differs } else { Noted::None },
            file: Expected { progress_bytes: progress, ..found(0).file },
            links: 1,
            shared: 0,
            changed: false,
        };
        assert!(!none(0, false, false).is_missing(), "never had nor made: made as it starts");
        assert!(none(1, false, false).is_missing());
        assert!(none(0, false, true).is_missing(), "made or checked, and gone since (#385)");
        assert!(none(0, true, false).is_missing(), "a folder or a link there");
    }
}
