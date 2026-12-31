//! A dropdown's button: the secondary board with a lemon end that holds a triangle, so it's told from a button that acts at once. Under the
//! pointer the lemon sheet comes in and the end turns black. While its list is open it stays lit, its triangle pointing up.

use rune::{Color, El, Shape, el, row, text};

use kit::wiring::Flags;
use kit::{ButtonData, Ui};

use super::backdrop::behind;
use super::body;
use super::button::{Look, amounts, drawn, on_dark};
use super::fonts::face;
use super::options;
use super::palette::{CREAM, INK, LEMON};
use super::shapes::{Outline, clipped, moved, rounded, seed_of, soft};
use super::sway::swaying;

const HEIGHT: f32 = 28.0;
const SIZE: f32 = 14.0;
/// The room before the value, and the lemon end with what's between the two.
const PAD: f32 = 13.0;
const END: f32 = 24.0;
const GAP: f32 = 10.0;

pub fn dropdown(ui: &Ui, b: &ButtonData, open: bool) -> El {
    button(ui, b.key, b.label, open, b.flags, b.fill)
}

pub fn button(ui: &Ui, key: &str, value: &str, open: bool, f: Flags, fill: bool) -> El {
    // Open, it's lit as under the pointer, and not sunk.
    let a = amounts(ui, key, Flags { hovered: f.hovered || open, pressed: f.pressed && !open, ..f });
    let k = a.over.clamp(0.0, 1.0);
    let (on, seed) = (on_dark(ui).then(options::button), seed_of(key));
    // Its word begins at its left: its stars lie before its end.
    let look = Look { over: a.over, leads: false, on, word: 1.0e3, seed };
    let drawing = swaying(ui, move || k > 0.003, move |size, t, shape| ended(drawn(look, t, size, shape), size, k, open));
    let ink = Color::srgb(CREAM).mix(Color::srgb(INK), k);
    let words = text(value.to_owned()).font(face(SIZE)).color(ink).truncate();
    let wide = (rune::text::advance(value, face(SIZE)) + PAD + GAP + END).ceil();
    let (scale, sunk) = (1.0 + 0.03 * a.over, 0.96);
    let content = row()
        .w_full()
        .h(HEIGHT)
        .center_y()
        .pl(PAD)
        .pr(GAP + END)
        .child(behind(drawing))
        .child(words.min_w(0.0).shrink())
        .children(on.and_then(|on| body::night(on, seed, k)));
    let content = content.scale(scale + (sunk - scale) * a.held).opacity(1.0 - 0.55 * a.off).instant_changes();
    let button = el().radius(4.0).focus_ring(2.0, 2.5, ui.tokens().c.border_focus).min_w(0.0).shrink().child(content);
    if fill { button.w_full() } else { button.w(wide) }
}

/// `shape`, the board, with its lemon end, black where the sheet has come in.
fn ended(shape: Shape, [w, h]: [f32; 2], k: f32, open: bool) -> Shape {
    let frame = moved(&rounded(w - 4.0, h - 4.0, 2.5), 2.0, 2.0);
    let left = w - 2.0 - END;
    let end = clipped(&frame, &[[left + 5.0, 0.0], [w, 0.0], [w, h], [left, h]]);
    let [lemon, ink] = [LEMON, INK].map(Color::srgb);
    let at = [w - END / 2.0 - 0.5, h / 2.0];
    let up = if open { -1.0 } else { 1.0 };
    let corners: Outline = vec![[at[0] - 5.6, at[1] - 3.0 * up], [at[0] + 5.6, at[1] - 3.0 * up], [at[0], at[1] + 4.2 * up]];
    shape.fill(end, lemon.mix(ink, k)).fill(soft(&corners, 1.8), ink.mix(lemon, k))
}
