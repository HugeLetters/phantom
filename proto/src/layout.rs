//! Where a torrent's files may be placed inside its own folder (#358): [`place`], which files move
//! and why none may. No two files at one path, and none where a folder on the way to another is
//! ([`check`]), judged on the paths now and once placed, so a swap (A to B's path, B to A's) or a
//! chain (A to B's path while B moves on) is refused: done in one go, each would land where the
//! torrent's own file still is. The engine, the GUI (before it sends a Place) and the GUI's fake all
//! call it, so it lives here, beside `FilePath`, which every build links.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::{FilePath, NotMoved, NotPlaced, TorrentRefusal};

/// `name` as a drive compares it: in any case alike, unless it `tells_cases` apart. Letter by letter, through
/// its capital, so that all a drive takes for one letter are (`σ`, `ς`; `ss`, `ß`, `ẞ`).
pub fn folded(name: &str, tells_cases: bool) -> String {
    match tells_cases {
        true => name.to_owned(),
        false => name.chars().flat_map(char::to_lowercase).flat_map(char::to_uppercase).flat_map(char::to_lowercase).collect(),
    }
}

/// How a drive compares names: each caller's facts about its own.
pub trait Spelling {
    /// `name` in the one spelling that all the names the drive takes for one share.
    fn key(&self, name: &str) -> String;

    /// `name` in one Unicode form, cases told apart: names alike so differ by no more than form.
    fn composed(&self, name: &str) -> String {
        name.to_owned()
    }

    /// Each part of `path` in its [`key`](Spelling::key).
    fn parts(&self, path: &Path) -> Vec<String> {
        path.components().map(|c| self.key(&c.as_os_str().to_string_lossy())).collect()
    }
}

/// A drive known only by whether it tells cases apart ([`folded`]).
#[derive(Debug, Clone, Copy)]
pub struct Folding {
    pub tells_cases: bool,
}

impl Spelling for Folding {
    fn key(&self, name: &str) -> String {
        folded(name, self.tells_cases)
    }
}

/// The files a Place moves, by index, each to its new path inside the torrent's own folder.
pub type Moves = BTreeMap<usize, PathBuf>;

/// Which of the files `to` places (by index, each at its new path) move from where they are in
/// `files` (every file's path inside the torrent's own folder, padding too), or why none may, with
/// the file at fault: the first in index order. A file at its path already doesn't move; one whose
/// new path the drive takes for its own, in another case or Unicode form, is refused; and no two
/// files may meet ([`check`]). An index of `to` that isn't one of `files` is left out. The refusal
/// names no files: the caller lists them ([`TorrentRefusal::listing`]).
pub fn place(files: &Moves, to: &Moves, spelling: &impl Spelling) -> Result<Moves, (usize, TorrentRefusal)> {
    let mut moves = Moves::new();
    for (&i, target) in to {
        let Some(current) = files.get(&i).filter(|current| *current != target) else { continue };
        if spelling.parts(target) == spelling.parts(current) {
            let form = |p: &Path| -> Vec<String> { p.components().map(|c| spelling.composed(&c.as_os_str().to_string_lossy())).collect() };
            let why = match form(target) == form(current) {
                true => TorrentRefusal::OnlyNormalization,
                false => TorrentRefusal::OnlyCase,
            };
            return Err((i, why));
        }
        moves.insert(i, target.clone());
    }
    let now: BTreeMap<usize, Vec<String>> = files.iter().map(|(&i, p)| (i, spelling.parts(p))).collect();
    let mut after = now.clone();
    after.extend(moves.iter().map(|(&i, p)| (i, spelling.parts(p))));
    check(&now, &after, &moves.keys().copied().collect()).map_err(|problem| {
        let (Problem::SamePath(i) | Problem::OnTheWay(i)) = problem;
        let parts: Vec<String> = moves[&i].components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        let why = match FilePath::new(parts.join("/")) {
            Ok(path) => NotPlaced::of(problem, path),
            // A path its info names, which isn't one a file is placed at.
            Err(name) => NotPlaced::Failed { why: NotMoved::Failed { detail: format!("its info's path: {name:?}") } },
        };
        (i, TorrentRefusal::NotPlaced { files: Vec::new(), why })
    })?;
    Ok(moves)
}

impl TorrentRefusal {
    /// This refusal of a Place, listing `names`, the files it asked to place.
    pub fn listing(mut self, names: Vec<String>) -> Self {
        if let TorrentRefusal::NotPlaced { files, .. } = &mut self {
            *files = names;
        }
        self
    }
}

impl NotPlaced {
    fn of(problem: Problem, path: FilePath) -> Self {
        match problem {
            Problem::SamePath(_) => NotPlaced::SamePath { path },
            Problem::OnTheWay(_) => NotPlaced::OnTheWay { path },
        }
    }
}

/// Why files can't be placed so, with the placed file whose new path it's about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// Another file is at its new path, now or once placed.
    SamePath(usize),
    /// Its new path is a folder on the way to another file, or another file is a folder on its way,
    /// now or once placed.
    OnTheWay(usize),
}

/// Whether the files `placed` (by index) may go to their paths in `after`: every file's path, by
/// index, inside the torrent's own folder, `now` and once placed, each split into its parts as the
/// drive compares them (folded: case and Unicode form, on a drive that tells neither apart). Padding
/// files count too: nothing goes at their paths. The first problem found, in index order.
pub fn check(now: &BTreeMap<usize, Vec<String>>, after: &BTreeMap<usize, Vec<String>>, placed: &BTreeSet<usize>) -> Result<(), Problem> {
    for &i in placed {
        let Some(target) = after.get(&i) else { continue };
        let others = now.iter().chain(after).filter(|(j, _)| **j != i).map(|(_, p)| p);
        for other in others {
            if other == target {
                return Err(Problem::SamePath(i));
            }
            if other.starts_with(target) || target.starts_with(other) {
                return Err(Problem::OnTheWay(i));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drive that tells neither case nor Unicode form apart (the two forms of one letter here).
    struct Forms;

    impl Spelling for Forms {
        fn key(&self, name: &str) -> String {
            folded(&self.composed(name), false)
        }

        fn composed(&self, name: &str) -> String {
            name.replace("e\u{301}", "é")
        }
    }

    /// Only the files that go elsewhere move; a path the drive takes for the file's own is refused,
    /// by case or by form; two that meet are refused for the placed file, naming its new path.
    #[test]
    fn place_moves_what_goes_elsewhere_or_says_why_not() {
        let of = |paths: &[(usize, &str)]| -> Moves { paths.iter().map(|&(i, p)| (i, PathBuf::from(p))).collect() };
        let files = of(&[(0, "a"), (1, "é"), (2, "s/c")]);
        let path = |p: &str| FilePath::new(p).unwrap();
        let not_placed = |why| TorrentRefusal::NotPlaced { files: Vec::new(), why };
        for (to, want) in [
            (vec![(0, "a"), (2, "c"), (7, "x")], Ok(of(&[(2, "c")]))),
            (vec![(0, "x"), (2, "s/C")], Err((2, TorrentRefusal::OnlyCase))),
            (vec![(1, "e\u{301}")], Err((1, TorrentRefusal::OnlyNormalization))),
            (vec![(1, "É")], Err((1, TorrentRefusal::OnlyCase))),
            (vec![(0, "S/C")], Err((0, not_placed(NotPlaced::SamePath { path: path("S/C") })))),
            (vec![(0, "s")], Err((0, not_placed(NotPlaced::OnTheWay { path: path("s") })))),
        ] {
            assert_eq!(place(&files, &of(&to), &Forms), want, "{to:?}");
        }
    }

    fn paths(of: &[&str]) -> BTreeMap<usize, Vec<String>> {
        of.iter().enumerate().map(|(i, p)| (i, p.split('/').map(String::from).collect())).collect()
    }

    /// Each way two files meet, now or once placed: refused for the placed file; every other placing
    /// that keeps them apart goes.
    #[test]
    fn no_two_files_meet_now_or_once_placed() {
        let now = paths(&["a", "b", "s/c"]);
        for (after, placed, want) in [
            (vec!["x/a", "b", "s/c"], vec![0], Ok(())),
            (vec!["s/a", "b", "s/c"], vec![0], Ok(())),
            (vec!["a", "b", "s/c"], vec![], Ok(())),
            // Onto another's path, or onto one another's.
            (vec!["b", "b", "s/c"], vec![0], Err(Problem::SamePath(0))),
            (vec!["x", "x", "s/c"], vec![0, 1], Err(Problem::SamePath(0))),
            // A swap and a chain: each lands where the other is now.
            (vec!["b", "a", "s/c"], vec![0, 1], Err(Problem::SamePath(0))),
            (vec!["b", "z", "s/c"], vec![0, 1], Err(Problem::SamePath(0))),
            // A file where a folder on another's way is, and under another file.
            (vec!["s", "b", "s/c"], vec![0], Err(Problem::OnTheWay(0))),
            (vec!["b/a", "b", "s/c"], vec![0], Err(Problem::OnTheWay(0))),
            (vec!["x", "x/b", "s/c"], vec![0, 1], Err(Problem::OnTheWay(0))),
        ] {
            let placed: BTreeSet<usize> = placed.into_iter().collect();
            assert_eq!(check(&now, &paths(&after), &placed), want, "{after:?} {placed:?}");
        }
    }
}
