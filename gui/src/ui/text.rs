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
    let tail_from = text.rfind('/').map_or(0, |i| text[..i].chars().count());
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

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::shorten_middle;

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
}
