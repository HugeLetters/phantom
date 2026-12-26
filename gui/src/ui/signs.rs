//! The signs a sentence has among its words, drawn as icons (#1434): "Album → Album 2", "Settings ▸
//! Network", "↓ 68 MiB/s". The words keep them as letters, which is what a screen reader, the CLI and Copy
//! have; on the screen each is the look's own drawing, so none depends on which font has it. Punctuation
//! (· … –) is text.

use rune::text::{InlineAlign, InlineBox};
use rune::{Color, El, TextStyle, el, icon, text};

use super::{Icon, Text, Ui};

/// The signs, and what each is drawn as.
const SIGNS: [(char, Icon); 8] = [
    ('↓', Icon::Down),
    ('↑', Icon::Up),
    ('→', Icon::Becomes),
    ('▸', Icon::Into),
    ('›', Icon::Into),
    ('☀', Icon::Light),
    ('☾', Icon::Dark),
    ('◐', Icon::Both),
];

/// How high over the line a sign's middle is, in the text's sizes: at the middle of a capital.
const MIDDLE: f32 = 0.36;

/// The icon `c` is drawn as, if it's a sign.
fn sign(c: char) -> Option<Icon> {
    SIGNS.iter().find(|(sign, _)| *sign == c).map(|(_, icon)| *icon)
}

/// How wide a sign's room in its line is, in the text's sizes. Its drawing is a square of one, centred in
/// that room: the narrow ones have air at their sides, which a letter wouldn't.
fn advance(icon: Icon) -> f32 {
    match icon {
        Icon::Into => 0.44,
        Icon::Down | Icon::Up => 0.8,
        _ => 1.0,
    }
}

/// `said` without its signs, and where each was and its room there. A sign stays on the line of the words on
/// both its sides.
pub(super) fn apart(said: &str, font: TextStyle) -> (String, Vec<(usize, InlineBox)>, Vec<Icon>) {
    let (mut words, mut rooms, mut icons) = (String::with_capacity(said.len()), Vec::new(), Vec::new());
    for c in said.chars() {
        let Some(icon) = sign(c) else {
            words.push(c);
            continue;
        };
        let room = InlineBox::new(advance(icon) * font.size, font.size)
            .align(InlineAlign::Baseline)
            .baseline((0.5 + MIDDLE) * font.size)
            .keep_with_prev(true)
            .keep_with_next(true);
        rooms.push((words.len(), room));
        icons.push(icon);
    }
    (words, rooms, icons)
}

/// How large `said` is drawn by [`Ui::signed`], on one line or wrapped at a width.
pub(crate) fn signed_size(said: &str, font: TextStyle, wrap: Option<f32>) -> (f32, f32) {
    let (words, rooms, _) = apart(said, font);
    if rooms.is_empty() {
        return rune::text::measure(said, &[], font, wrap);
    }
    rune::text::measure_inline(&words, &[], &rooms, font, wrap)
}

impl Ui {
    /// `said` in `font` and `ink`, its signs as icons on its line. A screen reader hears it as it's written.
    pub(crate) fn signed(&self, said: &str, font: TextStyle, ink: Color) -> El {
        let (words, rooms, icons) = apart(said, font);
        let line = text(words).font(font).color(ink);
        if rooms.is_empty() {
            return line;
        }
        let drawn = rooms.into_iter().zip(icons);
        drawn.fold(line, |line, ((at, room), icon)| line.inline(at, room, self.mark_of(icon, font, ink))).label(said)
    }

    /// `icon` alone where a sign would be a text, beside `text` or in its place: in its size and ink, and
    /// silent.
    pub fn sign(&self, icon: Icon, text: &Text) -> El {
        self.mark_of(icon, text.font(), text.ink())
    }

    /// How wide [`sign`](Self::sign) is.
    pub fn sign_width(&self, icon: Icon, text: &Text) -> f32 {
        advance(icon) * text.font().size
    }

    pub(super) fn mark_of(&self, sign: Icon, font: TextStyle, ink: Color) -> El {
        let (side, wide) = (font.size, advance(sign) * font.size);
        let drawn = icon(self.icon(sign), side).key("sign").color(ink).absolute((wide - side) / 2.0, 0.0);
        el().w(wide).min_w(wide).h(side).child(drawn).a11y_hidden()
    }
}

/// Whether `text` has a sign written as a letter.
pub(crate) fn has_sign(text: &str) -> bool {
    text.chars().any(|c| sign(c).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_makes_no_line_taller_and_stays_with_its_words() {
        let font = TextStyle::new(13.0, 400.0).lh(18.0);
        let said = "Memento Mori → Phantom Thief";
        let (whole, line) = signed_size(said, font, None);
        assert_eq!(line, 18.0, "as tall as its words");
        // From where the arrow no longer fits after its word: it goes to the next line with that word, or the
        // word after it comes with it, and never ends or starts a line.
        for room in (90..whole as u32).step_by(3) {
            let (_, tall) = signed_size(said, font, Some(room as f32));
            assert_eq!(tall % 18.0, 0.0, "every line as tall as its words at {room}");
        }
        // A room that holds "Mori →" after "Album" and not the word after the arrow.
        let after = signed_size("Mori → Phantasmagoria", font, None).0;
        let (widest, tall) = signed_size("Album Mori → Phantasmagoria", font, Some(after + 1.0));
        assert_eq!((widest, tall), (after, 36.0), "the arrow keeps the words on both its sides");
    }
}
