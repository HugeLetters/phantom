//! What Replace keeps of the person's files (#903): before each goes to the Trash, the pieces of
//! it that still hash as the torrent says are found, and once the torrent's file is made again in
//! its place, those pieces' bytes are copied into it from the person's copy, which stays open (the
//! Trash renames it, or copies it whole). The rest is left a hole, zeros, which the Check after
//! Replace reads as not downloaded yet: librqbit's check marks the pieces copied, and only the rest is
//! downloaded. A line added at a file's end costs nothing, one cut short only its tail, an edit in
//! the middle the pieces from it on. The person's copy is only read, and goes to the Trash whole.
//!
//! The same reading tells which pieces of a file set Off that changed since it was noted still hash
//! ([`Layout::read_off`], rule 6): those stay had, and a stub in Phantom's folder gets their bytes if the
//! file isn't the torrent's any more.
//!
//! A piece shared with other files is kept only if every byte of it comes from files being
//! replaced (their person's copies) or files at their paths (the torrent's own, read, never
//! written); padding is zeros. Anything else (a neighbour gone, cut short, unreadable) leaves it to
//! be downloaded.
//!
//! The same hashing re-checks a file changed since Phantom noted it, as its torrent is added back with
//! the pieces librqbit saved (rules 5 and 10, [`Layout::recheck`]): only that file's pieces are read,
//! and those that don't hash any more are dropped from what's handed back, so librqbit's own sample of
//! them always passes. A file set Off that changed is read so too (rule 6, #942): a piece it shares with
//! a file the torrent gets that fails is charged to it, and isn't handed back.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::path::PathBuf;

use sha1w::ISha1;

use lifecycle::gate;

use super::storage::Marks;
use super::store::Info;
use crate::platform::fs::FileExt;

/// What a re-check of some of a torrent's files read ([`Layout::recheck`]).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Recheck {
    /// The pieces those files have bytes in that hash now: had, as a check would find them.
    pub hashes: BTreeSet<u64>,
    /// Those that don't: what librqbit saved of them is dropped.
    pub fails: BTreeSet<u64>,
    /// What it found of each file, by index, as a check's end finds it (rule 2).
    pub found: BTreeMap<usize, gate::Found>,
}

/// Where a torrent's files lie in its pieces, and what each piece hashes to.
pub struct Layout {
    piece_length: u64,
    /// Each file's start in the torrent, its length, and whether it's BEP 47 padding.
    files: Vec<(u64, u64, bool)>,
    hashes: Vec<u8>,
}

impl Layout {
    /// Of torrent `info`: none if its pieces can't be read from it.
    pub fn of(info: &Info) -> Option<Self> {
        let hashes = librqbit::torrent_from_bytes(&info.bytes).ok()?.info.data.pieces.as_ref().to_vec();
        let mut start = 0;
        let files = info
            .files
            .iter()
            .map(|f| {
                let at = start;
                start += f.len;
                (at, f.len, f.padding)
            })
            .collect();
        Some(Self { piece_length: u64::from(info.piece_length), files, hashes })
    }

    fn total(&self) -> u64 {
        self.files.last().map_or(0, |(start, len, _)| start + len)
    }

    /// Piece `piece`'s range in the torrent.
    fn piece(&self, piece: u64) -> (u64, u64) {
        let from = piece * self.piece_length;
        (from, (from + self.piece_length).min(self.total()))
    }

    /// The pieces file `index` has bytes in.
    fn pieces_of(&self, index: usize) -> std::ops::Range<u64> {
        match self.files.get(index) {
            Some(&(start, len, _)) if len > 0 && self.piece_length > 0 => {
                start / self.piece_length..(start + len).div_ceil(self.piece_length)
            }
            _ => 0..0,
        }
    }

    /// Whether `bytes` are piece `piece`'s.
    fn hashes(&self, piece: u64, bytes: &[u8]) -> bool {
        let at = piece as usize * 20;
        let Some(want) = self.hashes.get(at..at + 20) else { return false };
        let mut sha = sha1w::Sha1::new();
        sha.update(bytes);
        sha.finish() == want
    }

    /// Piece `piece`'s bytes, each file's part read from `theirs` (a person's copy, by index) or else
    /// the file at its path in `paths`: none if a part can't be read whole.
    fn read(&self, piece: u64, theirs: &BTreeMap<usize, File>, paths: &[PathBuf]) -> Option<Vec<u8>> {
        let (from, to) = self.piece(piece);
        let mut bytes = vec![0; (to - from) as usize];
        for (i, &(start, len, padding)) in self.files.iter().enumerate() {
            let (a, b) = (start.max(from), (start + len).min(to));
            if a >= b || padding {
                continue;
            }
            let part = &mut bytes[(a - from) as usize..(b - from) as usize];
            match theirs.get(&i) {
                Some(file) => file.read_exact_at(part, a - start).ok()?,
                None => open(paths.get(i)?)?.read_exact_at(part, a - start).ok()?,
            }
        }
        Some(bytes)
    }

    /// The pieces of the files in `theirs` (a person's copy open, by index) that hash as the torrent
    /// says, read as [`Layout::read`] does.
    pub fn matching(&self, theirs: &BTreeMap<usize, File>, paths: &[PathBuf]) -> BTreeSet<u64> {
        let pieces: BTreeSet<u64> = theirs.keys().flat_map(|&i| self.pieces_of(i)).collect();
        pieces.into_iter().filter(|&p| self.read(p, theirs, paths).is_some_and(|bytes| self.hashes(p, &bytes))).collect()
    }

    /// What a check reads of file `index` as the person's copy `theirs` holds it (its neighbours read at
    /// their `paths`), by rule 2: the pieces of it that hash, and what they come to ([`gate::Found`]), its
    /// own bytes counted 16 KiB block by block as librqbit writes them. Longer than the torrent's file,
    /// it's other bytes (#903).
    pub fn read_off(&self, index: usize, theirs: &File, paths: &[PathBuf]) -> (BTreeSet<u64>, lifecycle::gate::Found) {
        use lifecycle::gate::{Found, Piece};
        const BLOCK: u64 = 16 << 10;
        let Some(&(start, len, _)) = self.files.get(index) else { return Default::default() };
        let opened: BTreeMap<usize, File> = theirs.try_clone().map(|f| BTreeMap::from([(index, f)])).unwrap_or_default();
        let matching = self.matching(&opened, paths);
        let mut found = Found { other: theirs.metadata().map_or(true, |m| m.len() > len), ..Found::default() };
        for piece in self.pieces_of(index) {
            let (from, to) = self.piece(piece);
            let (a, b) = (from.max(start), to.min(start + len));
            let mut own = vec![0; (b - a) as usize];
            let read = theirs.read_exact_at(&mut own, a - start).is_ok();
            found.add(if matching.contains(&piece) {
                Piece::Hashes { nonzero: own.iter().any(|b| *b != 0) }
            } else {
                // Every block of the piece that has bytes of it holds one of them other than zero.
                let filled = read
                    && (0..(to - from).div_ceil(BLOCK)).all(|k| {
                        let (x, y) = ((from + k * BLOCK).max(a), (from + (k + 1) * BLOCK).min(b));
                        x >= y || own[(x - a) as usize..(y - a) as usize].iter().any(|b| *b != 0)
                    });
                Piece::Fails { filled, held: filled }
            });
        }
        (matching, found)
    }

    /// Copies file `index`'s bytes in each of `pieces` from the person's copy `from` into `into`, the
    /// torrent's file made again: the rest stays a hole. The bytes copied.
    pub fn copy(&self, index: usize, pieces: &BTreeSet<u64>, from: &File, into: &File) -> std::io::Result<u64> {
        let Some(&(start, len, _)) = self.files.get(index) else { return Ok(0) };
        let mut copied = 0;
        for piece in self.pieces_of(index).filter(|p| pieces.contains(p)) {
            let (a, b) = self.piece(piece);
            let (a, b) = (a.max(start) - start, b.min(start + len) - start);
            let mut part = vec![0; (b - a) as usize];
            from.read_exact_at(&mut part, a)?;
            into.write_all_at(&part, a)?;
            copied += b - a;
        }
        Ok(copied)
    }
}

impl Layout {
    /// Reads again every piece files `files` (by index) have bytes in, each file's part from its path in
    /// `paths`: which don't hash now, and what each of `files` holds by rule 2, as a check's end judges
    /// a file from what librqbit's storage read (`actor::found`): a piece that hashes is the torrent's,
    /// one that doesn't is other bytes if every block of it holds a byte other than zero. A part cut short
    /// or that can't be read doesn't hash; one that can't be read makes its file other bytes. `went` hears
    /// the bytes of each piece as it's read, and says whether to go on: none if not, nor if one of the files that were
    /// `there` can't be opened now (it, or its drive, went: what was read says nothing then, rule 3).
    pub fn recheck(
        &self,
        files: &BTreeSet<usize>,
        there: &BTreeSet<usize>,
        paths: &[PathBuf],
        went: impl Fn(u64) -> bool,
    ) -> Option<Recheck> {
        let gone = |i: usize| there.contains(&i) && paths.get(i).and_then(|p| open(p)).is_none();
        let mut marks = Marks::new(self.piece_length, self.files.iter().map(|&(start, len, _)| (start, len)));
        let mut opened: BTreeMap<usize, Option<File>> = BTreeMap::new();
        let pieces: BTreeSet<u64> = files.iter().flat_map(|&i| self.pieces_of(i)).collect();
        let (mut hashes, mut fails) = (BTreeSet::new(), BTreeSet::new());
        for &piece in &pieces {
            let (from, to) = self.piece(piece);
            let mut bytes = vec![0; (to - from) as usize];
            let mut whole = true;
            for (i, &(start, len, padding)) in self.files.iter().enumerate() {
                let (a, b) = (start.max(from), (start + len).min(to));
                if a >= b || padding {
                    continue;
                }
                let part = &mut bytes[(a - from) as usize..(b - from) as usize];
                let file = opened.entry(i).or_insert_with(|| paths.get(i).and_then(|p| open(p)));
                let Some(file) = file else {
                    if gone(i) {
                        return None;
                    }
                    marks.cut(i, 0);
                    whole = false;
                    continue;
                };
                match read_up_to(file, part, a - start) {
                    Ok(n) => {
                        marks.saw(i, a - start, &part[..n]);
                        if n < part.len() {
                            marks.cut(i, a - start + n as u64);
                            whole = false;
                        }
                    }
                    Err(_) if gone(i) => return None,
                    Err(_) => {
                        marks.unreadable(i);
                        whole = false;
                    }
                }
            }
            match whole && self.hashes(piece, &bytes) {
                true => hashes.insert(piece),
                false => fails.insert(piece),
            };
            if !went(to - from) {
                return None;
            }
        }
        let found = files
            .iter()
            .map(|&i| {
                let padding = self.files.get(i).is_some_and(|f| f.2);
                let mut found = gate::Found { matches: false, other: !padding && marks.is_unreadable(i), shared: false };
                for p in self.pieces_of(i).filter(|_| !padding) {
                    found.add(match fails.contains(&p) {
                        false => gate::Piece::Hashes { nonzero: marks.holds(i, p) },
                        true => gate::Piece::Fails { filled: marks.filled(i, p), held: marks.held(i, p) },
                    });
                }
                (i, found)
            })
            .collect();
        Some(Recheck { hashes, fails, found })
    }
}

/// Reads into `buf` from `file` at `offset` until it's full or the file ends: how much it read.
fn read_up_to(file: &File, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
    let mut done = 0;
    while done < buf.len() {
        match file.read_at(&mut buf[done..], offset + done as u64) {
            Ok(0) => break,
            Ok(n) => done += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(done)
}

/// The file at `path`, opened to read, never through a link.
pub fn open(path: &std::path::Path) -> Option<File> {
    use crate::platform::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).open_no_follow(path).ok().filter(|f| f.metadata().is_ok_and(|m| m.is_file()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIECE: u64 = 4;

    /// A file that was there and can't be opened as it's read, or its neighbour, went: nothing is said of either (#1966). One
    /// that wasn't there is not downloaded yet.
    #[test]
    fn a_recheck_of_a_file_that_went_says_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let layout = layout(&[6, 6], &(1..=12).collect::<Vec<u8>>());
        let paths = [file_of(dir.path(), "a", &[1, 2, 3, 4, 5, 6]), dir.path().join("b")];
        let recheck = |there: &[usize]| layout.recheck(&[0].into(), &there.iter().copied().collect(), &paths, |_| true);
        assert_eq!(recheck(&[0, 1]), None, "b.bin went, and a piece of a.bin is in it too");
        assert_eq!(recheck(&[0]).unwrap().fails, BTreeSet::from([1]), "b.bin was never there");
        std::fs::remove_file(&paths[0]).unwrap();
        assert_eq!(recheck(&[0]), None);
    }

    /// A layout of files of `lens`, pieces of 4 bytes, hashing as `bytes` (the torrent end to end).
    fn layout(lens: &[u64], bytes: &[u8]) -> Layout {
        let mut start = 0;
        let files = lens
            .iter()
            .map(|&len| {
                let at = start;
                start += len;
                (at, len, false)
            })
            .collect();
        let hashes = bytes
            .chunks(PIECE as usize)
            .flat_map(|piece| {
                let mut sha = sha1w::Sha1::new();
                sha.update(piece);
                sha.finish()
            })
            .collect();
        Layout { piece_length: PIECE, files, hashes }
    }

    fn file_of(dir: &std::path::Path, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    /// A line added keeps every piece, one cut short all but its tail, an edit those before it.
    #[test]
    fn the_pieces_kept_are_those_that_still_hash() {
        let dir = tempfile::tempdir().unwrap();
        let torrent: Vec<u8> = (1..=12).collect();
        let layout = layout(&[12], &torrent);
        let kept = |bytes: &[u8]| {
            let path = file_of(dir.path(), "a", bytes);
            layout.matching(&BTreeMap::from([(0, open(&path).unwrap())]), &[path])
        };
        assert_eq!(kept(&[&torrent[..], b"more"].concat()), BTreeSet::from([0, 1, 2]), "a line added");
        assert_eq!(kept(&torrent[..10]), BTreeSet::from([0, 1]), "cut short");
        let mut edited = torrent.clone();
        edited.insert(5, 0xee);
        assert_eq!(kept(&edited), BTreeSet::from([0]), "a byte put in at 5");
    }

    /// A re-check finds the pieces that don't hash now: an edit's are other bytes, zeros aren't
    /// (rule 2); a file as it was fails none.
    #[test]
    fn a_recheck_finds_the_pieces_that_dont_hash_and_whose_they_are() {
        let dir = tempfile::tempdir().unwrap();
        let torrent: Vec<u8> = (1..=12).collect();
        let layout = layout(&[12], &torrent);
        let recheck = |bytes: &[u8]| layout.recheck(&[0].into(), &[0].into(), &[file_of(dir.path(), "a", bytes)], |_| true).unwrap();
        let found = [(0, gate::Found { matches: true, ..Default::default() })].into();
        assert_eq!(recheck(&torrent), Recheck { hashes: BTreeSet::from([0, 1, 2]), fails: BTreeSet::new(), found });
        let mut edited = torrent.clone();
        edited[5] = 0xee;
        let found = recheck(&edited);
        assert_eq!((found.hashes, found.fails), (BTreeSet::from([0, 2]), BTreeSet::from([1])), "the edited piece");
        assert!(found.found[&0].other, "an edit is other bytes");
        let mut zeroed = torrent.clone();
        zeroed[8..].fill(0);
        let found = recheck(&zeroed);
        assert_eq!(found.fails, BTreeSet::from([2]));
        assert!(!found.found[&0].other, "zeros are not downloaded yet");
    }

    /// A piece shared with a neighbour is kept only if the neighbour's bytes are right too, whether
    /// read at its path or from its own person's copy; the copy writes only this file's part.
    #[test]
    fn a_shared_piece_is_kept_only_if_every_files_part_is_right() {
        let dir = tempfile::tempdir().unwrap();
        let torrent: Vec<u8> = (1..=12).collect();
        let layout = layout(&[6, 6], &torrent);
        let theirs = file_of(dir.path(), "a.theirs", &[&torrent[..6], b"!"].concat());
        let b = file_of(dir.path(), "b", &torrent[6..]);
        let paths = [dir.path().join("a"), b.clone()];
        let open_theirs = || BTreeMap::from([(0, open(&theirs).unwrap())]);
        assert_eq!(layout.matching(&open_theirs(), &paths), BTreeSet::from([0, 1]), "its neighbour right");
        std::fs::write(&b, &torrent[6..7]).unwrap();
        assert_eq!(layout.matching(&open_theirs(), &paths), BTreeSet::from([0]), "its neighbour cut short");
        std::fs::remove_file(&b).unwrap();
        assert_eq!(layout.matching(&open_theirs(), &paths), BTreeSet::from([0]), "its neighbour gone");

        let into = std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(dir.path().join("a")).unwrap();
        assert_eq!(layout.copy(0, &BTreeSet::from([0, 1]), &open(&theirs).unwrap(), &into).unwrap(), 6);
        assert_eq!(std::fs::read(dir.path().join("a")).unwrap(), torrent[..6], "only its own part, none of the person's extra");
        let into = std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(dir.path().join("c")).unwrap();
        assert_eq!(layout.copy(0, &BTreeSet::from([1]), &open(&theirs).unwrap(), &into).unwrap(), 2);
        assert_eq!(std::fs::read(dir.path().join("c")).unwrap(), [0, 0, 0, 0, 5, 6], "a hole before it");
    }
}
