//! Where a torrent's files may be placed inside its own folder (#358): no two at one path, and none
//! where a folder on the way to another is. Judged on the paths now and once placed, so a swap (A to
//! B's path, B to A's) or a chain (A to B's path while B moves on) is refused: done in one go, each
//! would land where the torrent's own file still is. The engine, the GUI (before it sends a Place) and the GUI's fake all call it,
//! so it lives here, beside `FilePath`, which every build links.

use std::collections::{BTreeMap, BTreeSet};

/// `name` as a drive compares it: in any case alike, unless it `tells_cases` apart. Letter by letter, through
/// its capital, so that all a drive takes for one letter are (`σ`, `ς`; `ss`, `ß`, `ẞ`).
pub fn folded(name: &str, tells_cases: bool) -> String {
    match tells_cases {
        true => name.to_owned(),
        false => name.chars().flat_map(char::to_lowercase).flat_map(char::to_uppercase).flat_map(char::to_lowercase).collect(),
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
