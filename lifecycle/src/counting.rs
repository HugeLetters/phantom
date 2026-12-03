//! What progress counts (#783): how much of each of a torrent's files is shown had, and its bar. One
//! rule for the engine, its model and the GUI's fake service, shaped like [`crate::moving`]'s: each
//! works out the facts as it knows them ([`Torrent`]), and [`counted`] decides.
//!
//! ```text
//! a cancelled check                                             -> none of any file
//! a file missing, unreadable, not its own, or let go of         -> none of it
//! a file whose note differs, librqbit not holding the torrent   -> none of it (ADR 0014: no check read it)
//! any other                                                     -> what librqbit says of it
//! ```
//!
//! The bar is the files set Normal, as counted; a check under way shows how far it got, and one due
//! or cancelled shows nothing known.

use proto::Priority;

/// Where the torrent's check is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    /// None is due or under way: what librqbit says stands.
    Done,
    /// One waits to start.
    Due,
    /// One runs, and has read `checked` bytes so far (0 where that isn't known).
    UnderWay { checked: u64 },
    /// One was cancelled (Unchecked): nothing is known of what's on disk.
    Cancelled,
}

/// Whether librqbit holds the torrent, and so reads its files as it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// It holds it, running or stopped (a moving one's too, which goes back with its pieces).
    Holds,
    /// Out of it, its destination reachable.
    Out,
    /// Out of reach: its destination is gone (#694), or it's partly deleted there (#724).
    Away,
}

/// Where a file is, as far as what librqbit has of it can be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    /// At its path.
    Present,
    /// Missing: the torrent says Missing files for it.
    Missing,
    /// Its bytes can't be read now (missing as its destination went, or as a Delete failed).
    Unreadable,
    /// What's at its path isn't the torrent's (Files don't match).
    NotItsOwn,
    /// Its pieces are let go of (Move to Trash, or set Off and found gone).
    LetGo,
}

/// The file at its path against Phantom's note of it, as last seen there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Note {
    /// The one noted, or nothing known against it.
    Same,
    /// Another than the one noted: replaced by hand since.
    Differs,
}

/// One of the torrent's files, as its caller knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct File {
    pub size: u64,
    /// What librqbit says it has of it, or last said.
    pub had: u64,
    /// Its priority as shown.
    pub wanted: Priority,
    pub at: At,
    pub note: Note,
}

/// The facts [`counted`] decides from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Torrent<'a> {
    pub check: Check,
    pub librqbit: Held,
    pub files: &'a [File],
}

/// The torrent's bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    /// The bytes it has of the files set Normal.
    Bytes(u64),
    /// How far its check has got.
    Checking(u64),
    /// Nothing known: a check is due, or was cancelled. Shown as none.
    Unknown,
}

impl Shown {
    /// The bytes the bar shows.
    pub fn bytes(self) -> u64 {
        match self {
            Shown::Bytes(b) | Shown::Checking(b) => b,
            Shown::Unknown => 0,
        }
    }
}

/// What [`counted`] decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counted {
    /// The bytes shown of each file, in the order of [`Torrent::files`], set Off or not.
    pub files: Vec<u64>,
    pub progress: Shown,
}

impl Counted {
    /// Whether each file set Off is shown had whole, in order: what librqbit offers of them.
    pub fn off_had(&self, t: &Torrent) -> Vec<bool> {
        t.files.iter().zip(&self.files).filter(|(f, _)| f.wanted == Priority::Off).map(|(f, &b)| b == f.size).collect()
    }
}

/// How much of `t`'s files is shown had, and its bar.
pub fn counted(t: &Torrent) -> Counted {
    let files: Vec<u64> = t.files.iter().map(|f| file(t, f)).collect();
    let normal = || t.files.iter().zip(&files).filter(|(f, _)| f.wanted == Priority::Normal);
    let progress = match t.check {
        Check::Done => Shown::Bytes(normal().map(|(_, &b)| b).sum()),
        Check::UnderWay { checked } => Shown::Checking(checked.min(normal().map(|(f, _)| f.size).sum())),
        Check::Due | Check::Cancelled => Shown::Unknown,
    };
    Counted { files, progress }
}

/// What's shown of file `f` of `t`.
fn file(t: &Torrent, f: &File) -> u64 {
    let known = match t.check {
        Check::Done | Check::Due | Check::UnderWay { .. } => true,
        Check::Cancelled => false,
    };
    let readable = match f.at {
        At::Present => true,
        At::Missing | At::Unreadable | At::NotItsOwn | At::LetGo => false,
    };
    let held = match t.librqbit {
        Held::Holds => true,
        Held::Out | Held::Away => false,
    };
    let read = match f.note {
        Note::Same => true,
        Note::Differs => held,
    };
    if known && readable && read { f.had } else { 0 }
}

#[cfg(test)]
mod tests {
    use machine::{Every, Row, every, table};

    use super::*;

    const SIZE: u64 = 100;

    every!(Check {
        Check::Done => [Check::Done],
        Check::Due => [Check::Due],
        Check::UnderWay { .. } => [Check::UnderWay { checked: 0 }, Check::UnderWay { checked: 40 }, Check::UnderWay { checked: 500 }],
        Check::Cancelled => [Check::Cancelled],
    });

    every!(Held { Held::Holds => [Held::Holds], Held::Out => [Held::Out], Held::Away => [Held::Away] });

    every!(At {
        At::Present => [At::Present],
        At::Missing => [At::Missing],
        At::Unreadable => [At::Unreadable],
        At::NotItsOwn => [At::NotItsOwn],
        At::LetGo => [At::LetGo],
    });

    every!(Note { Note::Same => [Note::Same], Note::Differs => [Note::Differs] });

    /// A torrent's own facts, without its files.
    #[derive(Debug, Clone, Copy)]
    struct Whole {
        check: Check,
        librqbit: Held,
    }

    impl Every for Whole {
        fn every() -> Vec<Self> {
            Check::every().into_iter().flat_map(|check| Held::every().into_iter().map(move |librqbit| Whole { check, librqbit })).collect()
        }
    }

    impl Every for File {
        fn every() -> Vec<Self> {
            let mut all = Vec::new();
            for at in At::every() {
                for note in Note::every() {
                    for wanted in [Priority::Normal, Priority::Off] {
                        for had in [0, 30, SIZE] {
                            // Each field named, so a new one doesn't compile until it has samples.
                            let File { size, had, wanted, at, note } = File { size: SIZE, had, wanted, at, note };
                            all.push(File { size, had, wanted, at, note });
                        }
                    }
                }
            }
            all
        }
    }

    /// A torrent of the one file `f`.
    fn one(w: &Whole, f: &File) -> Counted {
        counted(&Torrent { check: w.check, librqbit: w.librqbit, files: std::slice::from_ref(f) })
    }

    fn cancelled(w: &Whole) -> bool {
        w.check == Check::Cancelled
    }

    fn readable(f: &File) -> bool {
        f.at == At::Present
    }

    fn held(w: &Whole) -> bool {
        w.librqbit == Held::Holds
    }

    #[test]
    fn each_file_counts_as_its_row_says() {
        let rows: [Row<Whole, File, Counted>; 4] = [
            Row { says: "a cancelled check counts nothing", when: |w, _| cancelled(w), then: |_, _, c| c.files == [0] },
            Row {
                says: "a file missing, unreadable, not its own or let go of counts none",
                when: |w, f| !cancelled(w) && !readable(f),
                then: |_, _, c| c.files == [0],
            },
            Row {
                says: "a file whose note differs counts none while librqbit doesn't hold the torrent",
                when: |w, f| !cancelled(w) && readable(f) && f.note == Note::Differs && !held(w),
                then: |_, _, c| c.files == [0],
            },
            Row {
                says: "any other counts what librqbit says",
                when: |w, f| !cancelled(w) && readable(f) && (f.note == Note::Same || held(w)),
                then: |_, f, c| c.files == [f.had],
            },
        ];
        table(one, &rows, &[]);
    }

    #[test]
    fn the_bar_is_as_its_row_says() {
        let rows: [Row<Whole, File, Counted>; 3] = [
            Row {
                says: "with no check due or under way, the bar is the files set Normal, as counted",
                when: |w, _| w.check == Check::Done,
                then: |_, f, c| c.progress == Shown::Bytes(if f.wanted == Priority::Normal { c.files[0] } else { 0 }),
            },
            Row {
                says: "a check under way shows how far it got, up to the size of the files set Normal",
                when: |w, _| matches!(w.check, Check::UnderWay { .. }),
                then: |w, f, c| {
                    let Check::UnderWay { checked } = w.check else { return false };
                    let size = if f.wanted == Priority::Normal { f.size } else { 0 };
                    c.progress == Shown::Checking(checked.min(size))
                },
            },
            Row {
                says: "a check due or cancelled shows nothing known, as none",
                when: |w, _| matches!(w.check, Check::Due | Check::Cancelled),
                then: |_, _, c| c.progress == Shown::Unknown && c.progress.bytes() == 0,
            },
        ];
        table(one, &rows, &[]);
    }

    #[test]
    fn off_had_tells_each_file_set_off_shown_whole() {
        let f = |had, wanted, at| File { size: SIZE, had, wanted, at, note: Note::Same };
        let files = [
            f(SIZE, Priority::Normal, At::Present),
            f(SIZE, Priority::Off, At::Present),
            f(30, Priority::Normal, At::Present),
            f(SIZE, Priority::Off, At::LetGo),
            f(30, Priority::Off, At::Present),
        ];
        let t = Torrent { check: Check::Done, librqbit: Held::Holds, files: &files };
        let c = counted(&t);
        assert_eq!((c.files.as_slice(), c.progress), (&[SIZE, SIZE, 30, 0, 30][..], Shown::Bytes(SIZE + 30)));
        assert_eq!(c.off_had(&t), [true, false, false]);
    }
}
