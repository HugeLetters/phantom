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

/// `text` shortened in the middle until `fits` says it does, as Finder shortens a path: its end
/// (the folder's or file's own name) is kept whole while the start can give way, then the end gives
/// way too, from its middle.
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

/// A path shortened until `fits` says it does, keeping its end: the file's name and at least its parent
/// folder (more while they fit), and as much of the start as fits, the cut ("…") in the earlier part.
/// It cuts whole components first: the start's own, then characters inside the component the cut falls
/// in. Only when even the last two parts don't fit does the start give way further, and the file's
/// name is cut last, from its middle ([`shorten_middle`]). A Windows path's "\\" is a "/" here. A text
/// with no "/" is cut as [`shorten_middle`] cuts it.
pub fn shorten_path(path: &str, fits: impl Fn(&str) -> bool) -> String {
    shorten_path_after(path, 0, fits)
}

/// [`shorten_path`] for a path whose first `place` characters are where it is (`~`, a volume's name):
/// those are kept whole and the cut comes after them, down to `place…` and as much of the file's name
/// as fits. With `place` 0, [`shorten_path`].
pub fn shorten_path_after(path: &str, place: usize, fits: impl Fn(&str) -> bool) -> String {
    if fits(path) {
        return path.to_owned();
    }
    let chars: Vec<char> = path.chars().collect();
    let place = place.min(chars.len());
    // Where each part starts: its "/" (a Windows "\\" too), but not a leading one.
    let seps: Vec<usize> = chars.iter().enumerate().filter(|&(i, &c)| (c == '/' || c == '\\') && i > 0).map(|(i, _)| i).collect();
    let joined = |head: usize, tail: usize| -> String { chars[..head].iter().chain(['…'].iter()).chain(chars[tail..].iter()).collect() };
    // The start kept at least, so the drive or the first folder still says where: up to the second "/".
    let anchor = seps.first().copied().unwrap_or(0).max(place);
    // The longest tail of two parts or more (each starting at a "/"), with the most of the start that fits.
    let tails = || seps.iter().copied().take(seps.len().saturating_sub(1));
    for tail in tails() {
        if let Some(head) = (anchor..tail).rev().find(|&head| fits(&joined(head, tail))) {
            return joined(head, tail);
        }
    }
    for tail in tails() {
        if let Some(head) = (place..tail).rev().find(|&head| fits(&joined(head, tail))) {
            return joined(head, tail);
        }
    }
    if place == 0 {
        return shorten_middle(path, fits);
    }
    // The place, then as much of the end as fits.
    (place..chars.len()).map(|tail| joined(place, tail)).find(|t| fits(t)).unwrap_or_else(|| joined(place, chars.len()))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{shorten_middle, shorten_path, shorten_path_after};

    proptest! {
        /// The text as it is when it fits; otherwise it fits, has one "…", and keeps its last part
        /// whole whenever "…" and that part alone fit.
        #[test]
        fn a_path_is_shortened_in_the_middle(parts in proptest::collection::vec("[a-zA-Z ()0-9]{1,16}", 1..6), room in 1usize..80) {
            let path = format!("~/{}", parts.join("/"));
            let fits = |t: &str| t.chars().count() <= room;
            let shown = shorten_middle(&path, fits);
            if path.chars().count() <= room {
                prop_assert_eq!(shown, path);
            } else {
                prop_assert!(fits(&shown) || shown == "…");
                prop_assert_eq!(shown.matches('…').count(), 1);
                let last = &path[path.rfind('/').unwrap()..];
                if last.chars().count() < room {
                    prop_assert!(shown.ends_with(last), "{} keeps {}", shown, last);
                }
            }
        }
    }

    /// `path` cut to at most `room` characters.
    fn cut(path: &str, room: usize) -> String {
        shorten_path(path, |t| t.chars().count() <= room)
    }

    #[test]
    fn a_path_that_fits_is_kept() {
        assert_eq!(cut("/Volumes/Archive/Films/a.mkv", 40), "/Volumes/Archive/Films/a.mkv");
    }

    #[test]
    fn the_cut_falls_in_the_start_and_the_name_with_its_folder_stay() {
        let path = "/Volumes/My Very Long External Drive/deeper/still/file.torrent";
        assert_eq!(cut(path, 56), "/Volumes/My Very Long Externa…/deeper/still/file.torrent");
        // Narrower: the start's own characters go first, then its parts; the end stays.
        for room in (34..=55).rev() {
            let short = cut(path, room);
            assert!(short.chars().count() <= room && short.starts_with("/Volumes") && short.matches('…').count() == 1, "{room}: {short}");
            assert!(short.ends_with("/still/file.torrent"), "{room}: the folder and the name stay: {short}");
        }
    }

    #[test]
    fn the_start_gives_way_to_keep_the_parent_folder_whole() {
        let path = "/Volumes/Archive/Films/Big Buck Bunny (2008)/Big Buck Bunny (2008) 1080p.mkv";
        let short = cut(path, 70);
        assert!(short.chars().count() <= 70 && short.starts_with("/Volumes") && short.contains('…'), "{short}");
        assert!(short.ends_with("/Big Buck Bunny (2008)/Big Buck Bunny (2008) 1080p.mkv"), "{short}");
        // Too narrow for the folder too: the name stays whole.
        let narrow = cut(path, 40);
        assert!(narrow.chars().count() <= 40 && narrow.ends_with("/Big Buck Bunny (2008) 1080p.mkv"), "{narrow}");
    }

    #[test]
    fn the_file_name_is_cut_last_and_from_its_middle() {
        let path = "/Volumes/Archive/Big Buck Bunny (2008) 1080p.mkv";
        assert_eq!(cut(path, 24).chars().count(), 24);
        assert!(cut(path, 24).contains('…') && cut(path, 24).matches('…').count() == 1);
        let tiny = cut(path, 3);
        assert!(tiny.chars().count() <= 3);
    }

    /// A Windows path is cut at its `\` as a path is at its `/`: its file's name and folder stay (#1250).
    #[test]
    fn a_windows_path_keeps_its_name_and_folder() {
        let path = r"C:\Users\me\Some very long folder name\Another long one\deeper\file.torrent";
        for room in 26..=60 {
            let short = cut(path, room);
            assert!(short.chars().count() <= room && short.matches('…').count() == 1, "{room}: {short}");
            assert!(short.ends_with(r"\deeper\file.torrent"), "{room}: the folder and the name stay: {short}");
            assert!(short.starts_with("C:"), "{room}: its start stays: {short}");
        }
    }

    /// A path that starts at a place (`~`, a volume's name) keeps that place whole, the cut after it,
    /// however narrow, until the file's name alone is left to cut (#1250).
    #[test]
    fn a_place_at_the_start_is_kept_whole() {
        let path = "Archive/Films and series/Documentaries about the long and winding road/Season 01";
        for room in 20..60 {
            let short = shorten_path_after(path, "Archive".len(), |t| t.chars().count() <= room);
            assert!(short.chars().count() <= room, "{room}: {short}");
            assert!(short.starts_with("Archive") && short.matches('…').count() == 1, "{room}: the place kept whole: {short}");
        }
        let home = "~/Films and series/Documentaries about the long and winding road/Season 01";
        let short = shorten_path_after(home, 1, |t| t.chars().count() <= 24);
        assert!(short.starts_with('~') && short.chars().count() <= 24, "{short}");
        // With no place, as `shorten_path`.
        assert_eq!(shorten_path_after(path, 0, |t| t.chars().count() <= 30), cut(path, 30));
    }

    #[test]
    fn a_text_without_a_slash_is_cut_in_the_middle() {
        assert_eq!(cut("A very long preset name", 11), shorten_middle("A very long preset name", |t| t.chars().count() <= 11));
    }
}
