//! What Replace keeps of the person's files (#903): before each goes to the Trash, the pieces of
//! it that still hash as the torrent says are found, and once the torrent's file is made again in
//! its place, those pieces' bytes are copied into it from the person's copy, which stays open (the
//! Trash renames it, or copies it whole). The rest is left a hole, zeros, which the Check after
//! Replace reads as not downloaded yet: librqbit's check marks the pieces copied, and only the rest is
//! downloaded. A line added at a file's end costs nothing, one cut short only its tail, an edit in
//! the middle the pieces from it on. The person's copy is only read, and goes to the Trash whole.
//!
//! A piece shared with other files is kept only if every byte of it comes from files being
//! replaced (their person's copies) or files at their paths (the torrent's own, read, never
//! written); padding is zeros. Anything else (a neighbour gone, cut short, unreadable) leaves it to
//! be downloaded.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::PathBuf;

use sha1w::ISha1;

use super::store::Info;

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

/// The file at `path`, opened to read, never through a link.
pub fn open(path: &std::path::Path) -> Option<File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .ok()
        .filter(|f| f.metadata().is_ok_and(|m| m.is_file()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIECE: u64 = 4;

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
