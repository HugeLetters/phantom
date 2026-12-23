//! The list a clash dialog's "Show all N" unfolds (#1332): every file asked about, with what was
//! answered so far. Only to read: the dialog asks about one file at a time.

use std::path::Path;

use rune::{El, ScrollSpec, col, el, row};

use super::{On, Place, Shape, Ui};

/// A file of the list.
pub struct FileLine<'a> {
    pub path: &'a Path,
    /// What of the path the line shows.
    pub below: &'a Path,
    /// The dialog asks about it now.
    pub current: bool,
    /// What was answered for it.
    pub answer: Option<&'a str>,
}

/// How tall a line is, how many show before the list scrolls, and what the dialog takes around it.
const LINE: f32 = 22.0;
const LINES: f32 = 8.0;
const AROUND: f32 = 222.0;
/// The most of a line an answer takes ("Rename: a long name (2).mkv"), cut in its middle past it.
const ANSWER: f32 = 0.45;
impl Ui {
    /// `lines` one under another, the one asked about now as the look draws a chosen row (in Phantom,
    /// a band, its path in the text's own color), what was answered at the end of its line. About eight show, fewer in a short window (one at least);
    /// the rest scroll, the edges fading. Its key is `key`, its lines' `<key>-<n>`.
    pub fn file_lines<'a>(&self, key: &str, lines: impl Iterator<Item = FileLine<'a>>, window: Option<(f32, f32)>) -> El {
        let pad = self.spacing.s3;
        let room = self.dialog_room(window) - 2.0 * pad;
        let lines = lines.enumerate().map(|(i, l)| {
            let ink = self.on_chosen(l.current);
            let answer = l.answer.map(|answer| {
                let shown = super::shorten_middle(answer, |t| self.caption_fits(t, room * ANSWER));
                let line = ink.dialog_small(&shown, true).key(format!("{key}-{i}-answer")).max_lines(1);
                if shown == answer { line } else { line.help(answer.to_owned()) }
            });
            let taken = l.answer.map_or(0.0, |a| self.caption_width(a).min(room * ANSWER) + self.spacing.s4);
            let path = ink.path_of(&format!("{key}-{i}-path"), l.below).whole(l.path.to_path_buf()).room(room - taken);
            let path = if l.current { path.lit() } else { path };
            let line = row().key(format!("{key}-{i}")).w_full().h(LINE).px(pad).gap(self.spacing.s4).center_y().radius(self.k.radius.sm);
            let line = line.child(path.build().shrink().min_w(0.0)).child(el().grow(1.0)).children(answer);
            // Only to read: off, so it takes no press and no style marks it under the pointer.
            self.highlight(format!("{key}-{i}"), Shape::Row, On::Float, Place::Asked)
                .index(i)
                .room(self.spacing.list_bleed)
                .selected(l.current)
                .off(true)
                .build(line)
        });
        let most = LINES * LINE;
        let list = super::fading(
            col()
                .key(key.to_owned())
                .max_h(window.map_or(most, |(_, h)| (h - AROUND).clamp(LINE, most)))
                .scroll(ScrollSpec { stick_bottom: false }),
        );
        // As wide as the dialog's body, and past it by the room the look draws its highlight in.
        self.list_room(list, 0.0).children(lines.collect::<Vec<_>>())
    }
}
