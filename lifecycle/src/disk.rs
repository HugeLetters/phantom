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
pub fn differs_at_start(noted: Noted, kept: Option<Kept>, now: &Stamp) -> bool {
    match noted {
        Noted::None | Noted::Differs => true,
        Noted::Same => kept.is_none_or(|k| k.len != now.len || k.modified.is_none() || k.modified != now.modified),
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

/// What a size check found: each file the torrent is getting (those Normal), by index, and what's
/// at its path. Facts only: what they mean for the torrent is the machine's to decide.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Disk {
    pub files: BTreeMap<usize, Found>,
    /// Every file of the torrent, noted or got, compared with its note as at a start
    /// ([`differs_at_start`], rule 10), and none differs: a file found as its note keeps it isn't
    /// missing at a Move's new place (#517). Only the engine knows the notes; false unless it says so.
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
}

impl Found {
    /// What's at `file`'s path: a file with one name, or nothing.
    pub fn of(file: Expected, at: Option<Stamp>) -> Self {
        Self { file, at, links: 1, taken: false, noted: Noted::None, shared: 0 }
    }

    /// It isn't on disk as it must be: nothing is at its path though some of it was had or Phantom
    /// noted a file there (one never had nor noted is made as the torrent starts, #374, #385),
    /// something other than a file is, or a file it can't be.
    pub fn is_missing(&self) -> bool {
        self.taken
            || (self.at.is_none() && (self.file.progress_bytes > 0 || self.noted != Noted::None))
            || (self.is_impossible() && !self.doesnt_match())
    }

    /// A file of a size it can have is there, but it's another file's too while the torrent hasn't
    /// all of it (a hard link): read, never written, so it isn't the torrent's to finish (#374).
    pub(crate) fn doesnt_match(&self) -> bool {
        self.at.is_some_and(|at| at.len <= self.file.size_bytes && at.len >= self.file.progress_bytes)
            && self.links > 1
            && !self.whole_but_shared()
    }

    /// A file is there that can't be the torrent's: longer than the torrent's, shorter than what was
    /// had of it, or another file's too while it's incomplete (written, the other would change). It
    /// isn't the torrent's file as it was, whatever a check finds in it, and nothing writes into it.
    pub(crate) fn is_impossible(&self) -> bool {
        self.at.is_some_and(|at| {
            at.len > self.file.size_bytes || at.len < self.file.progress_bytes || (self.links > 1 && !self.whole_but_shared())
        })
    }

    /// librqbit has every piece of it but those it shares with other files, which only they complete.
    pub(crate) fn whole_but_shared(&self) -> bool {
        self.file.progress_bytes + self.shared >= self.file.size_bytes
    }
}

impl Disk {
    /// Whether a file there [is of a size it can't have](Found::is_impossible): nothing may be
    /// written into it, so the torrent isn't run, nor checked unasked (#374).
    pub fn any_impossible(&self) -> bool {
        self.files.values().any(Found::is_impossible)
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
    /// one that can't be it (#374).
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

    /// A file holding exactly what's counted has every counted byte: one byte less has lost some.
    #[test]
    fn a_file_as_long_as_its_progress_is_on_disk_and_one_byte_shorter_is_missing() {
        assert!(!found(PROGRESS).is_missing());
        assert!(found(PROGRESS - 1).is_missing());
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

    /// A file as long as its torrent is the torrent's: one byte longer is not as it was.
    #[test]
    fn a_file_as_long_as_its_torrent_is_on_disk_and_one_byte_longer_is_missing() {
        assert!(!found(SIZE).is_missing());
        assert!(found(SIZE + 1).is_missing());
    }

    /// A hard link to another file: while incomplete it can't be the torrent's (writing it would write
    /// the other), complete it can (only read).
    #[test]
    fn a_hard_link_is_impossible_until_complete() {
        let linked = |progress, shared| Found {
            links: 2,
            noted: Noted::Same,
            shared,
            file: Expected { progress_bytes: progress, ..found(SIZE).file },
            ..found(SIZE)
        };
        assert!(linked(PROGRESS, 0).is_impossible());
        assert!(linked(PROGRESS, 0).doesnt_match() && !linked(PROGRESS, 0).is_missing(), "it's there, only not the torrent's");
        assert!(!linked(SIZE, 0).is_missing() && !linked(SIZE, 0).doesnt_match());
        assert!(!linked(PROGRESS, SIZE - PROGRESS).is_missing(), "but for what it shares, which only the other files complete");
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
        };
        assert!(!none(0, false, false).is_missing(), "never had nor made: made as it starts");
        assert!(none(1, false, false).is_missing());
        assert!(none(0, false, true).is_missing(), "made or checked, and gone since (#385)");
        assert!(none(0, true, false).is_missing(), "a folder or a link there");
    }
}
