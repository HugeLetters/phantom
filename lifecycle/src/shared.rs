//! Which file holds another back by a piece they share: display only, it decides nothing. A v1
//! piece spans the end of one file and the start of the next, and either one's bytes in it can keep
//! it from hashing, so a file the person never touched can be short of complete, or not match, for
//! its neighbour alone. Clients name that neighbour beside it.
//!
//! ```text
//! a file set Normal, its own or not matching, short by its bytes of its first piece,
//! its last, or both, each shared with a file set Off, Missing or not matching           -> that file
//! any other                                                                              -> none
//! ```
//!
//! What a file is short by is in whole pieces, as librqbit counts them ([`File::had`]). Where that
//! could also be pieces in its middle (they add up the same), it says none.

/// Where one of a torrent's files stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stands {
    /// BEP 47 padding: never written, and no one's neighbour.
    Padding,
    /// Set Normal, and the torrent's own as far as known.
    Normal,
    /// Set Normal, and what's at its path isn't the torrent's (Files don't match).
    DoesntMatch,
    /// Set Normal, and gone from disk (Missing files).
    Missing,
    /// Set Off: its bytes of a piece are whatever is at its path, or none at all.
    Off,
}

/// One of a torrent's files, in the order its info lists them, BEP 47 padding included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct File {
    pub len: u64,
    /// What librqbit says it has of it: the bytes of each piece it has that fall in the file.
    pub had: u64,
    pub stands: Stands,
}

/// For each of `files`, in pieces of `piece_length` bytes, the file (by its index in `files`)
/// whose part of a piece they share is all that keeps it from complete, as the module's table says.
pub fn held_by(files: &[File], piece_length: u32) -> Vec<Option<usize>> {
    let piece = u64::from(piece_length.max(1));
    let starts: Vec<u64> = files
        .iter()
        .scan(0, |at, f| {
            let start = *at;
            *at += f.len;
            Some(start)
        })
        .collect();
    let end = |i: usize| starts[i] + files[i].len;
    let in_piece = |p: u64, i: usize| files[i].len > 0 && starts[i] < (p + 1) * piece && end(i) > p * piece;
    // A file other than `me` with bytes in piece `p` whose state keeps the piece from hashing.
    let holding = |p: u64, me: usize| {
        (0..files.len()).filter(|&o| o != me && in_piece(p, o)).find(|&o| match files[o].stands {
            Stands::Off | Stands::Missing | Stands::DoesntMatch => true,
            Stands::Padding | Stands::Normal => false,
        })
    };
    let one = |i: usize| -> Option<usize> {
        let f = &files[i];
        match f.stands {
            Stands::Normal | Stands::DoesntMatch => {}
            Stands::Padding | Stands::Missing | Stands::Off => return None,
        }
        let short = f.len.saturating_sub(f.had);
        if short == 0 {
            return None;
        }
        let (first, last) = (starts[i] / piece, (end(i) - 1) / piece);
        let part = |p: u64| end(i).min((p + 1) * piece) - starts[i].max(p * piece);
        let ends: Vec<u64> = if first == last { vec![first] } else { vec![first, last] };
        let middle = (last - first).saturating_sub(1);
        // Every way to be short by `short`: some of its end pieces, and how many whole ones between.
        let ways: Vec<(Vec<u64>, u64)> = (0..1u32 << ends.len())
            .filter_map(|mask| {
                let chosen: Vec<u64> = ends.iter().enumerate().filter(|(bit, _)| mask & (1 << bit) != 0).map(|(_, &p)| p).collect();
                let rest = short.checked_sub(chosen.iter().map(|&p| part(p)).sum())?;
                (rest % piece == 0 && rest / piece <= middle).then_some((chosen, rest / piece))
            })
            .collect();
        // A piece in its middle could be what's missing: no one to name.
        if ways.is_empty() || ways.iter().any(|(_, between)| *between > 0) {
            return None;
        }
        let mut holders = ways.iter().flat_map(|(chosen, _)| chosen).map(|&p| holding(p, i));
        let named = holders.next()??;
        holders.all(|h| h.is_some()).then_some(named)
    };
    (0..files.len()).map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::Stands::{DoesntMatch, Missing, Normal, Off, Padding};
    use super::*;

    const PIECE: u32 = 16;

    fn f(len: u64, had: u64, stands: Stands) -> File {
        File { len, had, stands }
    }

    #[test]
    fn each_torrent_names_the_files_its_row_says() {
        // (says, files in pieces of 16 bytes, what each is held by)
        #[rustfmt::skip]
        let rows: Vec<(&str, Vec<File>, Vec<Option<usize>>)> = vec![
            ("complete files hold nothing back",
                vec![f(24, 24, Normal), f(40, 40, Off)], vec![None, None]),
            ("a file let go of (Off and gone) takes the piece it shares: its neighbour is short by its part of it",
                vec![f(24, 0, Off), f(40, 32, Normal)], vec![None, Some(0)]),
            ("the same at a file's end",
                vec![f(40, 32, Normal), f(24, 0, Off)], vec![Some(1), None]),
            ("short by both ends, each shared with a file set Off: the first is named",
                vec![f(8, 0, Off), f(44, 32, Normal), f(12, 0, Off)], vec![None, Some(0), None]),
            ("short by one end of two alike, each shared with a file set Off: the first is named",
                vec![f(8, 0, Off), f(48, 40, Normal), f(8, 0, Off)], vec![None, Some(0), None]),
            ("both ends add up to a whole piece, as one in its middle does: none",
                vec![f(8, 0, Off), f(48, 32, Normal), f(8, 0, Off)], vec![None, None, None]),
            ("a file changed beside it: its neighbour doesn't match for that piece alone",
                vec![f(24, 16, DoesntMatch), f(40, 32, DoesntMatch)], vec![Some(1), Some(0)]),
            ("the changed file, short by more than the piece it shares, isn't held",
                vec![f(40, 0, DoesntMatch), f(24, 16, DoesntMatch)], vec![None, Some(0)]),
            ("a file set Off and changed beside one that doesn't match",
                vec![f(24, 16, DoesntMatch), f(40, 40, Off)], vec![Some(1), None]),
            ("a missing neighbour",
                vec![f(24, 0, Missing), f(40, 32, Normal)], vec![None, Some(0)]),
            ("a neighbour set Normal and downloading explains nothing: neither is there yet",
                vec![f(24, 16, Normal), f(40, 32, Normal)], vec![None, None]),
            ("short by more than its shared piece: a piece of its own is missing too",
                vec![f(24, 0, Off), f(56, 32, Normal)], vec![None, None]),
            ("short by as much as a whole piece in its middle: none",
                vec![f(24, 24, Off), f(56, 40, Normal)], vec![None, None]),
            ("files inside one piece, short by all of it, beside one set Off",
                vec![f(4, 0, Off), f(8, 0, Normal), f(4, 0, Normal)], vec![None, Some(0), Some(0)]),
            ("aligned to pieces, a file shares none",
                vec![f(16, 0, Off), f(32, 16, Normal)], vec![None, None]),
            ("padding is no one's neighbour",
                vec![f(24, 0, Off), f(8, 0, Padding), f(32, 16, Normal)], vec![None, None, None]),
            ("a file set Off or missing isn't held",
                vec![f(24, 16, Off), f(40, 32, Missing)], vec![None, None]),
            ("an empty file is in no piece, nor held",
                vec![f(8, 0, Off), f(0, 0, Normal), f(24, 16, Normal)], vec![None, None, Some(0)]),
            ("an empty file set Off holds nothing back",
                vec![f(24, 16, Normal), f(0, 0, Off), f(40, 32, Normal)], vec![None, None, None]),
        ];
        for (says, files, want) in &rows {
            assert_eq!(&held_by(files, PIECE), want, "{says}: {files:?}");
        }
    }
}
