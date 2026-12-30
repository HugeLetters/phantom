//! The signs. A mark that's an icon is the set's sign ([`super::icons`]), and the status's dot has a shape for each
//! state: a disc when all's well, a ring while it's still at it, the warning's triangle and the error's "!".

use std::rc::Rc;

use rune::{El, el, icon};

use super::palette::Palette;
use super::{On, on};
use kit::mark::DrawMark;
use kit::{Icon, Mark, MarkData, Tone, Ui};

/// The room the dot takes, the parent's. Its shapes are drawn past it.
const ROOM: f32 = 7.0;
/// How much more the triangle takes after it, whose foot is wide: as clear of the word as the others are.
const FOOT: f32 = 3.0;
/// How wide the disc and the ring are, and the ring's line.
const DISC: f32 = 8.4;
const RING: f32 = 8.9;
const LINE: f32 = 1.7;
/// The box of a dot that's a sign: the triangle comes out 12.75 points tall in it, and the "!" 13.75.
const SIGN: f32 = 15.0;

/// The block, in `pal`.
pub fn block(pal: &Rc<Palette>) -> DrawMark {
    let pal = pal.clone();
    Rc::new(move |ui, d| mark(ui, d, &pal))
}

fn mark(ui: &Ui, d: &MarkData, pal: &Palette) -> El {
    let gauge = &pal.gauge;
    // Dark on the white bar, and what failed in a color of its own.
    let ink = match (on(ui), d.tone) {
        (On::Bar, _) => gauge.dark,
        (_, Tone::Error) => gauge.failing_mark,
        (_, tone) => ui.tone_color(tone),
    };
    let sign = |of: Icon, size: f32| icon(ui.icon(of), size).color(ink);
    let (shape, size, key) = match (d.mark, d.tone) {
        (Mark::Icon { icon: of, size }, _) => return sign(of, size),
        (Mark::Dot, Tone::Warning) => (sign(Icon::Warning, SIGN), SIGN, "dot-warning"),
        (Mark::Dot, Tone::Error) => (sign(Icon::Error, SIGN), SIGN, "dot-error"),
        // Muted is what the app says while it's still at it.
        (Mark::Dot, Tone::Muted) => (el().size(RING, RING).radius(RING / 2.0).border(LINE, ink), RING, "dot-ring"),
        (Mark::Dot, Tone::Good | Tone::Normal) => (el().size(DISC, DISC).radius(DISC / 2.0).fill(ink), DISC, "dot-disc"),
    };
    let out = (ROOM - size) / 2.0;
    let wide = if key == "dot-warning" { ROOM + FOOT } else { ROOM };
    el().size(wide, ROOM).inert().a11y_hidden().child(shape.key(key).pin(Some(out), Some(out), None, None))
}
