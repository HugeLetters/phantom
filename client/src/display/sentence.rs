//! A sentence as its pieces: Phantom's words, and the paths and names in them, each a piece of its
//! own down to the screen, like a `span`. The CLI prints it whole; the app cuts a path to the line's
//! room and shows the whole of it on that path's own hover (#1345).

use std::ops::Range;
use std::path::Path;

/// Words with paths and names in them. A plain string is one with neither: `"Cancelled".into()`.
/// With them, [`said!`] joins the pieces: `said!["Folder ", path, " doesn't exist"]`.
///
/// [`Display`](std::fmt::Display) and [`as_str`](Self::as_str) are the whole sentence, its paths
/// uncut: what the CLI prints, a screen reader reads and Copy copies.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sentence {
    whole: String,
    /// The paths and names in `whole`, in order, apart from each other.
    marked: Vec<(Range<usize>, Mark)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    Path,
    Name,
}

/// A piece of a [`Sentence`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece<'a> {
    Text(&'a str),
    /// A path on disk.
    Path(&'a Path),
    /// A torrent's name, which gives way where the sentence has one line.
    Name(&'a str),
}

impl Sentence {
    /// `name`, a torrent's, as a piece of its own.
    pub fn name(name: &str) -> Self {
        Self::marked(name.to_owned(), Mark::Name)
    }

    fn marked(whole: String, mark: Mark) -> Self {
        let marked = if whole.is_empty() { Vec::new() } else { vec![(0..whole.len(), mark)] };
        Self { whole, marked }
    }

    /// `self`, then `more`.
    pub fn and(mut self, more: impl Into<Sentence>) -> Self {
        let more = more.into();
        let at = self.whole.len();
        self.whole.push_str(&more.whole);
        self.marked.extend(more.marked.into_iter().map(|(r, mark)| (at + r.start..at + r.end, mark)));
        self
    }

    /// The whole sentence, its paths as the operating system writes them.
    pub fn as_str(&self) -> &str {
        &self.whole
    }

    pub fn is_empty(&self) -> bool {
        self.whole.is_empty()
    }

    /// Its pieces in order, none of them empty.
    pub fn pieces(&self) -> Vec<Piece<'_>> {
        let mut pieces = Vec::new();
        let mut at = 0;
        for (range, mark) in &self.marked {
            if at < range.start {
                pieces.push(Piece::Text(&self.whole[at..range.start]));
            }
            let piece = &self.whole[range.clone()];
            pieces.push(match mark {
                Mark::Path => Piece::Path(Path::new(piece)),
                Mark::Name => Piece::Name(piece),
            });
            at = range.end;
        }
        if at < self.whole.len() {
            pieces.push(Piece::Text(&self.whole[at..]));
        }
        pieces
    }

    /// It with a capital first letter, as [`sentence`](super::sentence) makes one of a string; a
    /// path or a name it starts with stays as it is.
    pub(crate) fn capital(self) -> Self {
        self.first(super::sentence)
    }

    /// It with its first letter lowercase, as another sentence's tail; a path or a name it starts
    /// with stays as it is.
    pub(crate) fn lower(self) -> Self {
        self.first(super::lower)
    }

    /// It with the words before its first path or name as `f` makes them.
    fn first(self, f: impl Fn(&str) -> String) -> Self {
        let end = self.marked.first().map_or(self.whole.len(), |(r, _)| r.start);
        let start = f(&self.whole[..end]);
        let moved = |at: usize| at - end + start.len();
        let marked = self.marked.iter().map(|(r, mark)| (moved(r.start)..moved(r.end), *mark)).collect();
        let whole = start.clone() + &self.whole[end..];
        Self { whole, marked }
    }
}

/// A [`Sentence`] of its pieces in order: strings, paths, other sentences.
macro_rules! said {
    ($($piece:expr),+ $(,)?) => { $crate::display::Sentence::default()$(.and($piece))+ };
}
pub(crate) use said;

impl std::fmt::Display for Sentence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(&self.whole)
    }
}

impl From<String> for Sentence {
    fn from(whole: String) -> Self {
        Self { whole, marked: Vec::new() }
    }
}

impl From<&str> for Sentence {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

impl From<&String> for Sentence {
    fn from(text: &String) -> Self {
        text.as_str().into()
    }
}

impl From<&Path> for Sentence {
    fn from(path: &Path) -> Self {
        Self::marked(path.display().to_string(), Mark::Path)
    }
}

impl From<&std::path::PathBuf> for Sentence {
    fn from(path: &std::path::PathBuf) -> Self {
        path.as_path().into()
    }
}

impl From<&proto::AbsolutePath> for Sentence {
    fn from(path: &proto::AbsolutePath) -> Self {
        let path: &Path = path;
        path.into()
    }
}

impl PartialEq<str> for Sentence {
    fn eq(&self, whole: &str) -> bool {
        self.whole == whole
    }
}

impl PartialEq<&str> for Sentence {
    fn eq(&self, whole: &&str) -> bool {
        self.whole == *whole
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Piece, Sentence};

    #[test]
    fn a_sentence_keeps_its_paths_and_names_apart_from_its_words() {
        let a = Path::new("/d/a.mkv");
        let s = said!["couldn't move ", Sentence::name("Album"), ": ", a, ", ", a];
        assert_eq!(s, "couldn't move Album: /d/a.mkv, /d/a.mkv");
        let pieces =
            [Piece::Text("Couldn't move "), Piece::Name("Album"), Piece::Text(": "), Piece::Path(a), Piece::Text(", "), Piece::Path(a)];
        assert_eq!(s.capital().pieces(), pieces);
    }

    #[test]
    fn only_words_change_case_never_a_path() {
        let path = Path::new("Ümlaut/a");
        assert_eq!(said![path, " is changing"].lower(), "Ümlaut/a is changing");
        // A letter that grows as it changes case moves the path after it.
        let grown = said!["ß ", path].capital();
        assert_eq!((grown.as_str(), grown.pieces()[1]), ("SS Ümlaut/a", Piece::Path(path)));
    }

    #[test]
    fn a_plain_string_is_one_piece() {
        assert_eq!(Sentence::from("Cancelled").pieces(), [Piece::Text("Cancelled")]);
        assert!(Sentence::from("").pieces().is_empty());
    }
}
