//! Text that isn't part of another block: a heading over an area; a text shortened in its middle.

use rune::{El, text};

use super::Ui;

impl Ui {
    /// The name of what an area shows, cut to one line.
    pub fn heading(&self, s: impl Into<String>) -> El {
        text(s.into()).font(self.k.ty.ui_medium).color(self.k.c.text_base).truncate()
    }

    /// How wide `s` is set as a [`heading`](Self::heading).
    pub fn heading_width(&self, s: &str) -> f32 {
        rune::text::measure(s, &[], self.k.ty.ui_medium, None).0
    }
}

/// `text`, which isn't a path (a name, a link), shortened in the middle until `fits` says it does: its end
/// from the last separator, if it has one, is kept whole while the start can give way, then the end gives
/// way too, from its middle. A path is shortened by [`shorten_path`].
pub fn shorten_middle(text: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(text) {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    // The last part, from its separator, kept whole while there's room for it.
    let tail_from = text.rfind(['/', '\\']).map_or(0, |i| text[..i].chars().count());
    let joined = |head: usize, tail: usize| -> String {
        chars[..head].iter().chain(['…'].iter()).chain(chars[chars.len() - tail..].iter()).collect()
    };
    let tail = chars.len() - tail_from;
    // As much of the start as fits before the whole end.
    if let Some(head) = (0..tail_from).rev().find(|&head| fits(&joined(head, tail))) {
        return joined(head, tail);
    }
    // Then the end too: its middle goes, as much of each side as fits.
    (0..chars.len()).rev().map(|n| joined(n / 2, n - n / 2)).find(|t| fits(t)).unwrap_or_else(|| "…".into())
}

/// The fewest letters worth showing of a name that's cut.
const READABLE: usize = 3;

/// A path as it reads in `room`, `width` measuring a text: whole if it fits, otherwise a start of it and an
/// end of it with one "…" for all that's cut: `~/Movies/…/Behind the Scenes`.
///
/// Segments are kept in pairs from the outside in (first and last, second and second to last, …), as many
/// whole pairs as fit. The next pair is cut from the inside: the left one keeps its start, the right one its
/// end. The right one has priority: the left one keeps [`READABLE`] letters (or all of it, if shorter), the
/// right one takes what it needs of the rest, and the left one what's then left over. A whole left one keeps
/// its separator beside the "…", a whole right one doesn't. The middle segment of an odd number is cut in
/// its own middle, equally. A cut name shows at least [`READABLE`] letters, or its pair is left out; with no
/// room for that of the first segment, "…" and the end of the path are shown.
////// `~`, a leading `/` and a drive (`C:\`) are part of the first segment, never one alone. Separators stay as they are.
pub fn shorten_path(path: &str, room: f32, width: impl Fn(&str) -> f32) -> String {
    let fits = |t: &str| width(t) <= room;
    if fits(path) {
        return path.to_owned();
    }
    let segments = segments(path);
    let n = segments.len();
    // `path` up to `head`, "…", and `path` from `tail`.
    let line = |head: usize, tail: usize| format!("{}…{}", &path[..head], &path[tail..]);
    // As many whole pairs as fit, and a segment or two still between them.
    let pairs = |k: usize| line(segments[k].start, segments[n - 1 - k].end);
    let whole = (1..).take_while(|&k| 2 * k < n && fits(&pairs(k))).last().unwrap_or(0);
    // The next pair, or the middle segment alone, cut.
    let (i, j) = (whole, n - 1 - whole);
    let (left, right) = (&segments[i], &segments[j]);
    if i < j {
        // Where `path` may be cut in each, the least shown first.
        let mut heads: Vec<usize> = cuts(path, left, Keep::Start).collect();
        heads.push(segments[i + 1].start);
        let mut tails: Vec<usize> = cuts(path, right, Keep::End).collect();
        tails.push(right.name);
        let least = heads[0];
        let fitting = tails.partition_point(|&tail| fits(&line(least, tail)));
        if fitting > 0 {
            let tail = tails[fitting - 1];
            return line(heads[heads.partition_point(|&head| fits(&line(head, tail))) - 1], tail);
        }
    } else {
        let letters = letters(&path[left.name..left.end]).count();
        // `kept` letters in all, half from each end.
        let cut = |kept: usize| Some(line(cut_at(path, left, Keep::Start, kept / 2)?, cut_at(path, left, Keep::End, kept - kept / 2)?));
        if let Some(cut) = (2 * READABLE..letters).rev().filter_map(cut).find(|t| fits(t)) {
            return cut;
        }
    }
    if whole > 0 {
        return pairs(whole);
    }
    // No room for the first segment: the last one with its separator, or the end of its name.
    let last = &segments[n - 1];
    let before = segments[..n - 1].last().map(|s| s.end);
    let ends = letters(&path[last.name..last.end]).skip(usize::from(n > 1)).map(|at| last.name + at);
    let found = before.into_iter().chain(ends).map(|tail| format!("…{}", path[tail..].trim_start())).find(|t| fits(t));
    found.unwrap_or_else(|| "…".into())
}

/// A segment of a path, in bytes: from `start` to `end`, its `name` after the root if it's the first
/// (`~/`, `/`, `C:\`). Separators are between one's `end` and the next's `start`.
struct Segment {
    start: usize,
    name: usize,
    end: usize,
}

fn segments(path: &str) -> Vec<Segment> {
    let separator = |c: char| c == '/' || c == '\\';
    let place = match path.as_bytes() {
        [b'~', b'/' | b'\\', ..] => 1,
        [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic() => 2,
        _ => 0,
    };
    let root = path.len() - path[place..].trim_start_matches(separator).len();
    // A separator at the very end stays with the last segment.
    let last = root.max(path.trim_end_matches(separator).len());
    let mut found = Vec::new();
    let (mut start, mut name) = (0, root);
    while let Some(i) = path[name..last].find(separator) {
        let end = name + i;
        found.push(Segment { start, name, end });
        start = last - path[end..last].trim_start_matches(separator).len();
        name = start;
    }
    found.push(Segment { start, name, end: path.len() });
    found
}

/// Which end of a cut name stays.
#[derive(Clone, Copy)]
enum Keep {
    Start,
    End,
}

/// Where `path` is cut to keep `kept` letters at one end of `segment`'s name, the spaces beside the cut
/// dropped: none if that leaves fewer than [`READABLE`].
fn cut_at(path: &str, segment: &Segment, keep: Keep, kept: usize) -> Option<usize> {
    let (from, to) = (segment.name, segment.end);
    let name = &path[from..to];
    let at = |letter: usize| letters(name).nth(letter).unwrap_or(name.len());
    let (cut, shown) = match keep {
        Keep::Start => {
            let cut = from + name[..at(kept)].trim_end().len();
            (cut, &path[from..cut])
        }
        Keep::End => {
            let cut = to - name[at(letters(name).count().saturating_sub(kept))..].trim_start().len();
            (cut, &path[cut..to])
        }
    };
    (letters(shown).count() >= READABLE).then_some(cut)
}

/// Every [`cut_at`] that drops a letter of `segment`'s name, the fewest kept first.
fn cuts<'a>(path: &'a str, segment: &'a Segment, keep: Keep) -> impl Iterator<Item = usize> + 'a {
    let letters = letters(&path[segment.name..segment.end]).count();
    (READABLE..letters).filter_map(move |kept| cut_at(path, segment, keep, kept))
}
/// Where each letter of `text` starts. An accent of its own (macOS writes "й" as two) is part of its letter.
fn letters(text: &str) -> impl Iterator<Item = usize> + '_ {
    text.char_indices().filter(|(_, c)| !('\u{300}'..='\u{36f}').contains(c)).map(|(i, _)| i)
}
#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{READABLE, shorten_middle, shorten_path};

    /// `path` in `room` letters, every letter as wide.
    fn cut(path: &str, room: usize) -> String {
        shorten_path(path, room as f32, |t| t.chars().count() as f32)
    }

    #[test]
    fn a_path_is_cut_once_from_the_middle_out() {
        for (path, shown) in [
            (
                "~/Movies/Archive of Films/Sintel (2010)/Extras and Bonus Features/Behind the Scenes/Making of the Dragon.mkv",
                [
                    "~/Movies/Archive of F…Behind the Scenes/Making of the Dragon.mkv",
                    "~/Movies/Arc…cenes/Making of the Dragon.mkv",
                    "~/Mov…ing of the Dragon.mkv",
                ],
            ),
            (
                "~/Movies/Archive of Films/Season One Complete/Extras and Bonus Features/Behind the Scenes",
                [
                    "~/Movies/Archive of…Extras and Bonus Features/Behind the Scenes",
                    "~/Movies/Arc…nus Features/Behind the Scenes",
                    "~/Movies/…Behind the Scenes",
                ],
            ),
            (
                "Archive/Films and series/Documentaries about the long and winding road/Season 01",
                [
                    "Archive/Fil…umentaries about the long and winding road/Season 01",
                    "Archive/Fil…long and winding road/Season 01",
                    "Archive/Film…road/Season 01",
                ],
            ),
            (
                "Extras and bonus material from the collector's edition box set/Interviews/The director on the opening sequence.mkv",
                [
                    "Extras and bonus materi…The director on the opening sequence.mkv",
                    "Ext…he director on the opening sequence.mkv",
                    "Ext…he opening sequence.mkv",
                ],
            ),
            (
                "~/Downloads/Big Buck Bunny (2008)/Big Buck Bunny (2008) 1080p.mkv",
                [
                    "~/Downloads/Big Buck…nny (2008)/Big Buck Bunny (2008) 1080p.mkv",
                    "~/Download…Big Buck Bunny (2008) 1080p.mkv",
                    "~/Dow…unny (2008) 1080p.mkv",
                ],
            ),
        ] {
            for (room, shown) in [64, 43, 27].into_iter().zip(shown) {
                assert_eq!(cut(path, room), shown, "{room}");
            }
        }
    }

    /// A Windows path keeps its `\` and its drive with the first folder (#1250).
    #[test]
    fn a_windows_path_is_cut_at_its_own_separators() {
        let path = r"C:\Users\me\Some very long folder name\Another long one\file.torrent";
        assert_eq!(cut(path, 24), r"C:\Users\…\file.torrent");
        assert_eq!(cut(path, 44), r"C:\Users\me\…\Another long one\file.torrent");
        assert_eq!(cut(r"~\Downloads\Films\Sintel\a.mkv", 20), r"~\Downloads\…\a.mkv");
    }

    #[test]
    fn a_name_alone_is_cut_in_its_middle_then_from_its_start() {
        assert_eq!(cut("Making of the Dragon.mkv", 10), "Maki…n.mkv");
        assert_eq!(cut("/Making of the Dragon.mkv", 11), "/Maki…n.mkv");
        assert_eq!(cut("~/A very long folder name", 12), "~/A ver…name");
        assert_eq!(cut("~/A very long folder name", 6), "…name");
        assert_eq!(cut("~/Movies/Sintel.mkv", 1), "…");
        // An accent stays with its letter.
        assert_eq!(cut("/a/Музе\u{438}\u{306}ные записи прошлого.mkv", 8), "/a/….mkv");
        assert_eq!(cut("Музе\u{438}\u{306}ные записи", 12), "Музе\u{438}\u{306}…аписи");
    }

    /// A path of up to 7 segments, each its own first letter, as each platform writes one.
    fn paths() -> impl Strategy<Value = (String, String, char, Vec<String>)> {
        let root = prop::sample::select(vec![("", '/'), ("~/", '/'), ("/", '/'), ("C:\\", '\\'), ("~\\", '\\')]);
        let name = "( ?[a-z0-9]\u{301}?){0,12}";
        (root, prop::collection::vec(name, 1..8)).prop_map(|((root, separator), names)| {
            let names: Vec<String> = names.iter().zip('A'..).map(|(name, first)| format!("{first}{name}")).collect();
            let path = format!("{root}{}", names.join(&separator.to_string()));
            (path, root.to_owned(), separator, names)
        })
    }

    proptest! {
        /// At every room: the whole path if it fits, else no wider than the room, a start and an end of it
        /// around one "…", as many whole segments from each, give or take one; the left of two cut names
        /// barely over its least; and more room never shows fewer whole segments at the end.
        #[test]
        fn a_path_is_shortened_in_pairs((path, root, separator, names) in paths()) {
            let whole = path.chars().count();
            let mut most = 0;
            for room in 1..=whole + 1 {
                let shown = cut(&path, room);
                if room >= whole {
                    prop_assert_eq!(&shown, &path);
                    continue;
                }
                let at = format!("{room}: {shown}");
                prop_assert!(shown.chars().count() <= room, "too wide: {}", at);
                prop_assert_eq!(shown.matches('…').count(), 1, "{}", at);
                prop_assert!(!shown.contains("~…"), "{}", at);
                let (left, right) = shown.split_once('…').unwrap();
                prop_assert!(path.starts_with(left) && path.ends_with(right), "not the path's ends: {}", at);
                prop_assert!(!left.ends_with(' ') && !right.starts_with(' '), "a space by the …: {}", at);
                if left.is_empty() {
                    continue;
                }
                prop_assert!(left.starts_with(&root), "its root with the first: {}", at);
                let heads: Vec<&str> = left[root.len()..].split(separator).collect();
                let tails: Vec<&str> = right.rsplit(separator).collect();
                let start = heads.iter().zip(&names).take_while(|(part, name)| *part == name).count();
                let end = tails.iter().zip(names.iter().rev()).take_while(|(part, name)| *part == name).count();
                prop_assert!(start.abs_diff(end) <= 1, "not in pairs: {}", at);
                let [head, tail] = [heads.get(start), tails.get(end)].map(|part| part.map_or("", |p| p));
                let count = |part: &str| part.chars().filter(|&c| c != '\u{301}').count();
                for part in [head, tail] {
                    prop_assert!(part.is_empty() || count(part) >= READABLE, "too short to read: {}", at);
                }
                // Two different names cut: the left one grows only by what the right one can't use.
                if !head.is_empty() && !tail.is_empty() && start + end + 1 < names.len() && !names[names.len() - 1 - end].ends_with(head) {
                    prop_assert!(!names[names.len() - 1 - end].ends_with(tail) || count(head) <= READABLE + 3, "the left one first: {}", at);
                }                prop_assert!(end >= most, "fewer whole at the end than with less room: {}", at);
                most = end;
            }
        }
        /// The text as it is when it fits; otherwise it fits, has one "…", and keeps its last part
        /// whole whenever "…" and that part alone fit.
        #[test]
        fn a_link_is_shortened_in_the_middle(parts in prop::collection::vec("[a-zA-Z ()0-9]{1,16}", 1..6), room in 1usize..80) {
            let link = format!("https://{}", parts.join("/"));
            let fits = |t: &str| t.chars().count() <= room;
            let shown = shorten_middle(&link, fits);
            if link.chars().count() <= room {
                prop_assert_eq!(shown, link);
            } else {
                prop_assert!(fits(&shown) || shown == "…");
                prop_assert_eq!(shown.matches('…').count(), 1);
                let last = &link[link.rfind('/').unwrap()..];
                if last.chars().count() < room {
                    prop_assert!(shown.ends_with(last), "{} keeps {}", shown, last);
                }
            }
        }
    }
}
