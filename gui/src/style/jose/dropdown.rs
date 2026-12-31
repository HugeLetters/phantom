//! A dropdown's button: the secondary board with a lemon end that holds a triangle, so it's told from a button that acts at once. Under the
//! pointer the lemon sheet comes in and the end turns black. While its list is open it stays lit, its triangle pointing up.

use rune::{Color, El, Shape, el, row};

use kit::wiring::Flags;
use kit::{ButtonData, Ui};

use super::backdrop::behind;
use super::button::{amounts, board_shape, drawn, look, off, word, word_size};
use super::fonts::face;
use super::palette::{INK, LEMON};
use super::shapes::{Outline, clipped, inflate, soft};
use super::sway::swaying;

const HEIGHT: f32 = 28.0;
/// The room before the value, between it and the lemon end, and that end.
const PAD: f32 = 13.0;
const GAP: f32 = 10.0;
const END: f32 = 24.0;

pub fn dropdown(ui: &Ui, b: &ButtonData, open: bool) -> El {
    // Open, it's lit as under the pointer, and not sunk.
    let a = amounts(ui, b.key, Flags { hovered: b.flags.hovered || open, pressed: b.flags.pressed && !open, ..b.flags });
    let k = a.over.min(1.0);
    let look = look(ui, b, a, false);
    let come = look.comet.come;
    let drawing =
        swaying(ui, move || k > 0.003 || look.comet.shows(), move |size, t, shape| ended(drawn(look, t, size, shape), size, k, come, open));
    let size = word_size(ui, 14.0);
    let value = word(ui, b.label, size, a).truncate();
    let wide = (rune::text::advance(b.label, face(size)) + PAD + GAP + END).ceil();
    let content = row().w_full().h(HEIGHT).center_y().pl(PAD).pr(GAP + END).child(off(behind(drawing), a)).child(value.min_w(0.0).shrink());
    let scale = 1.0 + 0.03 * a.over;
    let content = content.scale(scale + (0.96 - scale) * a.held).instant_changes();
    let button = el().radius(4.0).no_focus_ring().min_w(0.0).shrink().child(content);
    if b.fill { button.w_full() } else { button.w(wide) }
}

/// `shape`, the board, with its lemon end, black where the sheet has come in. It keeps within the keyboard's comet, `come` of the way.
fn ended(shape: Shape, [w, h]: [f32; 2], k: f32, come: f32, open: bool) -> Shape {
    let left = w - 2.0 - END;
    let end = clipped(&inflate(&board_shape([w, h]), -2.5 * come), &[[left + 5.0, 0.0], [w, 0.0], [w, h], [left, h]]);
    let [lemon, ink] = [LEMON, INK].map(Color::srgb);
    let [x, y] = [w - END / 2.0 - 0.5, h / 2.0];
    let up = if open { -1.0 } else { 1.0 };
    let corners: Outline = vec![[x - 5.6, y - 3.0 * up], [x + 5.6, y - 3.0 * up], [x, y + 4.2 * up]];
    shape.fill(end, lemon.mix(ink, k)).fill(soft(&corners, 1.8), ink.mix(lemon, k))
}
