//! A look at a torrent's files (#1407): what's at every path of it, a stat each and nothing read, made by a job
//! beside its drive's thread for as long as it takes. A torrent has at most one under way
//! (`actor/looking.rs`); what it finds counts once it's whole, and never half.
//!
//! What a look finds is judged by what Phantom knew as it began ([`Asked`]): how much was had of each file, and
//! the note of each. What was had or noted since says nothing of a file seen before. Once Phantom has other files
//! in mind (a path changed, another file noted), the look says nothing any more ([`Look::stands`]).

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use lifecycle::disk::{Disk, Expected, Found, Noted, Stamp, changed_since_noted};
use proto::{AbsolutePath, Unavailable};

use super::files;
use super::notes::{self, Identity, Note};
use super::store::Record;
use crate::platform::Names;
use crate::platform::fs::{self, MetadataExt};

/// What's at one path.
#[derive(Debug, Clone, Default)]
pub struct At {
    /// The regular file there, if there is one.
    pub file: Option<(Stamp, Identity)>,
    /// How many names it has.
    links: u64,
    /// Something other than a file is there.
    taken: bool,
}

impl At {
    /// An error if what's there can't be told: nothing is there only if the path isn't, or can't be on its drive (a name
    /// too long for it).
    pub fn of(path: &Path) -> io::Result<Self> {
        super::drives::wait_if_silenced(path);
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory | io::ErrorKind::InvalidFilename) => {
                return Ok(Self { links: 1, ..Self::default() });
            }
            Err(e) => return Err(e),
        };
        let file = meta.is_file().then(|| {
            let stamp = Stamp { inode: meta.ino(), len: meta.len(), modified: meta.modified().ok() };
            (stamp, Identity::of(&meta))
        });
        Ok(Self { taken: file.is_none(), links: meta.nlink(), file })
    }

    pub fn stamp(&self) -> Option<Stamp> {
        self.file.map(|(stamp, _)| stamp)
    }

    pub fn identity(&self) -> Option<Identity> {
        self.file.map(|(_, identity)| identity)
    }
}

/// What a look goes by, as it begins.
pub struct Asked {
    /// Every file of the torrent but padding, whatever its priority, with what was had of it.
    pub files: Vec<Expected>,
    /// Each one's bytes in pieces it shares with other files, by index.
    pub shared: Vec<u64>,
    pub notes: BTreeMap<usize, Note>,
    /// Those set Off and not stubbed.
    pub off: BTreeSet<usize>,
}

/// What was at every path of a torrent, from one whole pass.
pub struct Look {
    asked: Asked,
    /// Without the files set Off that couldn't be looked at: nothing is said of those.
    at: BTreeMap<usize, At>,
    /// How many bytes were kept aside of each file short of what was had of it.
    aside: BTreeMap<usize, u64>,
    /// How its drive takes names, and how coarse its times are.
    pub names: Names,
    pub tick: Duration,
    /// When it began: before it saw any file.
    pub began: SystemTime,
}

pub enum Looked {
    Files(Look),
    /// The destination can't be reached, or went meanwhile, or the folder of a file the torrent gets can't be looked into.
    Away(Unavailable),
}

/// Looks at every file `asked` names, however long that takes, while `go_on`; `aside`: how many bytes of one are kept
/// aside. The files set Off first: one gone from beside others that were seen before it went would be let go of, though
/// the whole folder went (#773 `3734cab8`). None once nobody waits for it.
pub fn look(destination: &AbsolutePath, asked: Asked, aside: impl Fn(usize) -> u64, go_on: impl Fn() -> bool) -> Option<Looked> {
    loop {
        if let Some(reason) = files::reachable(destination) {
            return Some(Looked::Away(reason));
        }
        let (folder, began) = (files::folder(destination), SystemTime::now());
        let (mut at, mut kept_aside) = (BTreeMap::new(), BTreeMap::new());
        let (off, rest): (Vec<_>, Vec<_>) = asked.files.iter().partition(|f| asked.off.contains(&f.index));
        for file in off.into_iter().chain(rest) {
            if !go_on() {
                return None;
            }
            let found = match At::of(&file.path) {
                Ok(found) => found,
                // The torrent never stops for a file set Off (rule 6).
                Err(_) if asked.off.contains(&file.index) => continue,
                Err(e) => return Some(Looked::Away(files::reachable(destination).unwrap_or_else(|| files::cant_open(&e, &file.path)))),
            };
            if found.stamp().is_some_and(|now| now.len < file.progress_bytes) {
                kept_aside.insert(file.index, aside(file.index));
            }
            at.insert(file.index, found);
        }
        // Gone meanwhile, every file seemed missing: it's the destination that is (#366).
        if let Some(reason) = files::reachable(destination) {
            return Some(Looked::Away(reason));
        }
        if files::folder(destination) == folder {
            let (names, tick) = (Names::of(destination), crate::platform::tick(destination));
            return Some(Looked::Files(Look { asked, at, aside: kept_aside, names, tick, began }));
        }
    }
}

impl Look {
    /// Whether it's still about the files of `record`: at the same paths, the same file noted at each.
    pub fn stands(&self, record: &Record) -> bool {
        let paths = record.paths();
        let noted = |i: usize| self.asked.notes.contains_key(&i) == record.notes.contains_key(&i);
        self.asked.files.iter().all(|f| self.is_of(f, record, &paths) && noted(f.index))
    }

    /// Whether `file` is at the same path in `record`, and no other file noted there.
    fn is_of(&self, file: &Expected, record: &Record, paths: &[PathBuf]) -> bool {
        let was = self.asked.notes.get(&file.index);
        paths.get(file.index) == Some(&file.path)
            && record.notes.get(&file.index).is_none_or(|now| was.is_some_and(|was| was.file.is(&now.file)))
    }

    /// The regular file at the path of `file`, if there was one.
    pub fn at(&self, file: usize) -> Option<(Stamp, Identity)> {
        self.at.get(&file).and_then(|at| at.file)
    }

    /// Whether there was no regular file at the path of `file`; not of one that couldn't be looked at.
    pub fn gone(&self, file: usize) -> bool {
        self.at.get(&file).is_some_and(|at| at.file.is_none())
    }

    fn noted(&self, file: usize) -> Noted {
        notes::noted(self.asked.notes.get(&file), self.at.get(&file).and_then(At::identity).as_ref())
    }

    /// What's at the paths of the files the torrent `gets`, for its lifecycle to decide on.
    pub fn disk(&self, gets: &BTreeSet<usize>) -> Disk {
        let found = |file: &Expected| {
            let at = self.at.get(&file.index)?;
            let (noted, note) = (self.noted(file.index), self.asked.notes.get(&file.index));
            let mut file = file.clone();
            let shared = self.asked.shared.get(file.index).copied().unwrap_or(0);
            if let Some(now) = at.stamp() {
                let aside = || self.aside.get(&file.index).copied().unwrap_or(0);
                file.progress_bytes = notes::must_hold(note, noted, &now, file.progress_bytes, shared, aside);
            }
            Some((file.index, Found { file, at: at.stamp(), links: at.links, taken: at.taken, noted, shared, changed: false }))
        };
        let files = self.asked.files.iter().filter(|f| gets.contains(&f.index)).filter_map(found).collect();
        Disk { files, as_kept: !notes::back_checks(&self.asked.notes, gets, |i| self.at(i)), pieces: false }
    }

    /// Whether the file at the path of `file` isn't the one its note in `record` names: replaced by hand.
    pub fn replaced(&self, file: usize, record: &Record) -> bool {
        let at = self.at.get(&file).and_then(At::identity);
        at.is_some() && notes::noted(record.notes.get(&file), at.as_ref()) == Noted::Differs
    }

    /// Whether the file at the path of `file` was the very one its note in `record` names, as the note keeps it, and has no
    /// other name (a hard link).
    pub fn as_noted(&self, file: usize, record: &Record) -> bool {
        let (Some(at), note) = (self.at.get(&file), record.notes.get(&file)) else { return false };
        let noted = notes::noted(note, at.identity().as_ref());
        at.links == 1 && noted == Noted::Same && !changed_since_noted(noted, note.and_then(|n| n.kept), at.stamp().as_ref())
    }

    /// The files Off in `record`, not stubbed, that were so as it began too, each with what was at its path and what
    /// its note says of that. It's of each still, whatever came of the others since. One set Off since is told by the
    /// next look, as librqbit may have written it meanwhile.
    pub fn off<'a>(&'a self, record: &'a Record) -> impl Iterator<Item = (usize, &'a At, Noted, Option<&'a Note>)> {
        let paths = record.paths();
        let still = move |f: &&Expected| {
            let i = f.index;
            self.asked.off.contains(&i) && !record.gets(i) && !record.stubs.contains(&i) && self.is_of(f, record, &paths)
        };
        let seen = |f: &'a Expected| {
            let (at, note) = (self.at.get(&f.index)?, record.notes.get(&f.index));
            Some((f.index, at, notes::noted(note, at.identity().as_ref()), note))
        };
        self.asked.files.iter().filter(still).filter_map(seen)
    }
}

#[cfg(test)]
pub mod tests {
    use std::cell::Cell;

    use super::super::notes::Why;
    use super::*;

    fn expected(path: PathBuf, size_bytes: u64, progress_bytes: u64) -> Expected {
        Expected { index: 0, path, size_bytes, progress_bytes }
    }

    fn asked(files: &[Expected], notes: BTreeMap<usize, Note>) -> Asked {
        Asked { files: files.to_vec(), shared: Vec::new(), notes, off: BTreeSet::new() }
    }

    /// What a look finds of `files`, each got and noted as `notes` say, `aside` bytes of each kept aside.
    pub fn disk_of(files: &[Expected], notes: BTreeMap<usize, Note>, aside: u64) -> Disk {
        let destination = AbsolutePath::new(files[0].path.parent().unwrap()).unwrap();
        match look(&destination, asked(files, notes), |_| aside, || true) {
            Some(Looked::Files(look)) => look.disk(&files.iter().map(|f| f.index).collect()),
            Some(Looked::Away(reason)) => panic!("{reason:?}"),
            None => unreachable!("it goes on"),
        }
    }

    /// A drive that goes while its files are looked at, at whichever of them, is out of reach: none of its files counts as
    /// missing (#366, #773).
    #[test]
    fn a_folder_that_goes_mid_look_is_out_of_reach_not_without_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let (there, gone) = (dir.path().join("there"), dir.path().join("gone"));
        std::fs::create_dir(&there).unwrap();
        let files = [0, 1, 2].map(|index| Expected { index, ..expected(there.join(index.to_string()), 1, 1) });
        for file in &files {
            std::fs::write(&file.path, [0]).unwrap();
        }
        let folder = AbsolutePath::new(&there).unwrap();
        for goes_at in 0..files.len() {
            let looked_at = Cell::new(0);
            let go_on = || {
                if looked_at.replace(looked_at.get() + 1) == goes_at {
                    std::fs::rename(&there, &gone).unwrap();
                }
                true
            };
            let found = look(&folder, asked(&files, BTreeMap::new()), |_| 0, go_on);
            let missing = Unavailable::FolderMissing { path: folder.clone() };
            assert!(matches!(found, Some(Looked::Away(reason)) if reason == missing), "gone at file {goes_at}");
            std::fs::rename(&gone, &there).unwrap();
        }
    }

    /// Windows: a share that's out while one of three files is looked at, and back before the look ends, leaves none missing.
    #[cfg(windows)]
    #[test]
    fn a_share_out_for_a_moment_leaves_no_file_missing() {
        let dir = tempfile::tempdir().unwrap();
        let share = crate::platform::Share::new(dir.path(), "look");
        let files = [0, 1, 2].map(|index| Expected { index, ..expected(share.path().join(index.to_string()), 1, 1) });
        for file in &files {
            std::fs::write(&file.path, [0]).unwrap();
        }
        let looked_at = Cell::new(0);
        let go_on = || {
            match looked_at.replace(looked_at.get() + 1) {
                1 => share.goes(),
                2 => share.comes(),
                _ => {}
            }
            true
        };
        let away = match look(&AbsolutePath::new(share.path()).unwrap(), asked(&files, BTreeMap::new()), |_| 0, go_on).unwrap() {
            Looked::Away(reason) => reason,
            Looked::Files(look) => panic!("told missing: {:?}", (0..3).filter(|i| look.gone(*i)).collect::<Vec<_>>()),
        };
        assert!(matches!(away, Unavailable::DriveNotConnected { .. }), "{away:?}");
    }

    /// A grant that stopped midway leaves its file short, and what's downloaded of it since is kept aside: only the
    /// bytes that aren't must be in it. Only of the file as Phantom left it, though: one of the person's, one cut
    /// since, or one a check read is to be as long as what was had of it (#903).
    #[test]
    fn only_a_file_as_phantom_left_it_may_be_short_by_what_is_kept_aside_of_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a");
        std::fs::write(&path, [0; 40]).unwrap();
        let of = |path: &Path| Identity::at(path).unwrap();
        let time = |path: &Path| std::fs::metadata(path).unwrap().modified().unwrap();
        let note = |why, len, modified| Note { file: of(&path), why, kept: Some(lifecycle::disk::Kept { len, modified }) };
        let refused = |note: Option<Note>, aside: u64| {
            let notes: BTreeMap<_, _> = note.into_iter().map(|n| (0, n)).collect();
            disk_of(&[expected(path.clone(), 100, 90)], notes, aside).any_doesnt_match()
        };
        let as_left = note(Why::Made, 40, Some(time(&path)));
        assert!(!refused(Some(as_left), 90) && !refused(Some(as_left), 50), "all that isn't in it is kept aside");
        assert!(!refused(Some(note(Why::Chosen, 40, None)), 90), "made by a Replace, its time not settled");
        assert!(refused(Some(as_left), 49), "a byte had is neither in it nor kept");
        assert!(refused(Some(note(Why::Matched, 40, Some(time(&path)))), 90), "a check read it");
        assert!(refused(None, 90), "no note");
        assert!(refused(Some(note(Why::Made, 100, None)), 90), "cut since");
        assert!(refused(Some(note(Why::Made, 40, Some(std::time::UNIX_EPOCH))), 90), "written since");
        assert!(refused(Some(Note { kept: None, ..as_left }), 90), "of no known length");
        // Its note kept anew after it was cut, as wherever librqbit may have written into it.
        let mut notes = BTreeMap::from([(0, note(Why::Made, 100, None))]);
        let now = SystemTime::now() + Duration::from_secs(1);
        let mut refresh = |before| {
            notes::refresh(&mut notes, |_| true, |_| At::of(&path).unwrap().file, now, Duration::ZERO, &before);
            (notes[&0].why, notes[&0].kept.unwrap().len)
        };
        assert_eq!(refresh(notes::Before::new()), (Why::Made, 100), "nothing read it: its note still tells it was cut (#1888)");
        assert_eq!(refresh(BTreeMap::from([(0, At::of(&path).unwrap().stamp().unwrap())])), (Why::Matched, 40));
        assert!(refused(Some(notes[&0]), 90), "cut, then noted again");
        // Another put over it, of its length and time.
        let other = dir.path().join("b");
        std::fs::write(&other, [9; 40]).unwrap();
        std::fs::File::options().write(true).open(&other).unwrap().set_modified(time(&path)).unwrap();
        std::fs::rename(&other, &path).unwrap();
        assert!(refused(Some(as_left), 90), "replaced");
    }

    #[test]
    fn a_file_is_missing_when_gone_and_doesnt_match_when_of_a_size_it_cannot_have() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        std::fs::write(&path, [0; 100]).unwrap();
        let found = |path: PathBuf, size, had| disk_of(&[expected(path, size, had)], BTreeMap::new(), 0).files.remove(&0).unwrap();
        let there = |found: Found| (found.is_missing(), found.doesnt_match());
        assert_eq!(there(found(path.clone(), 100, 100)), (false, false), "complete");
        assert_eq!(there(found(path.clone(), 200, 50)), (false, false), "partly downloaded, written up to 100");
        assert_eq!(there(found(path.clone(), 50, 0)), (false, true), "larger than it can be (#903)");
        assert_eq!(there(found(path.clone(), 200, 150)), (false, true), "shorter than what librqbit has of it (#903)");
        assert!(!found(dir.path().join("b.bin"), 100, 0).is_missing(), "gone, but nothing was downloaded: made as it starts");
        assert!(found(dir.path().join("b.bin"), 100, 1).is_missing(), "gone");
        std::fs::create_dir(dir.path().join("folder")).unwrap();
        assert!(found(dir.path().join("folder"), 100, 0).is_missing(), "a folder in its place");
    }

    /// The first of two files is there still, the second gone with the folder: neither says anything.
    #[test]
    fn files_looked_at_while_their_destination_goes_arent_taken_for_the_files() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("downloads");
        std::fs::create_dir(&destination).unwrap();
        let files: Vec<Expected> =
            (0..2).map(|index| Expected { index, ..expected(destination.join(index.to_string()), 100, 100) }).collect();
        files.iter().for_each(|f| std::fs::write(&f.path, [0; 100]).unwrap());
        let at = AbsolutePath::new(&destination).unwrap();
        let left = Cell::new(1);
        let goes = || {
            if left.replace(left.get() - 1) == 0 {
                std::fs::rename(&destination, dir.path().join("away")).unwrap();
            }
            true
        };
        let looked = look(&at, asked(&files, BTreeMap::new()), |_| 0, goes);
        assert!(matches!(looked, Some(Looked::Away(Unavailable::FolderMissing { path })) if path == at));
    }

    #[test]
    fn a_look_nobody_waits_for_stops_at_its_next_file() {
        let dir = tempfile::tempdir().unwrap();
        let files: Vec<Expected> = (0..3).map(|index| Expected { index, ..expected(dir.path().join(index.to_string()), 1, 0) }).collect();
        let asked_on = Cell::new(0);
        let go_on = || asked_on.replace(asked_on.get() + 1) < 1;
        assert!(look(&AbsolutePath::new(dir.path()).unwrap(), asked(&files, BTreeMap::new()), |_| 0, go_on).is_none());
        assert_eq!(asked_on.get(), 2);
    }
}
