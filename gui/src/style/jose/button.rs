//! The shop's board ([SPEC: Buttons](../../../../design/persona5/SPEC.md#buttons-1)), the same wherever it lies: a cream rim round navy glass
//! for the button its group leads with, the glass alone for any other. Under the pointer a lemon sheet comes in behind the word, its corners wandering, and
//! the rim is black where the sheet is behind it. A press sinks it.
//!
//! A row's own button is its icon, bare on the row. One that takes something away is [`super::destructive`]'s, and a dropdown
//! [`super::dropdown`]'s, a chip [`super::chip`]'s. Every other kind (a word in a line) is the parent's until its own design is in, with the
//! parent's focus ring.

use rune::{Color, El, Shape, el, icon, row, text};

use kit::blocks::Button;
use kit::wiring::Flags;
use kit::{After, ButtonData, ButtonWiring, Emphasis, Ground, Icon, Size, Spring, Ui};

use super::backdrop::behind;
use super::chip::chip;
use super::destructive;
use super::dropdown::dropdown;
use super::focus::{self, Comet};
use super::fonts::face;
use super::palette::{CREAM, INK, LEMON, SMOKE};
use super::shapes::{Outline, clipped, flat, inflate, moved, noise, rounded, seed_of, soft, turned, wave};
use super::sway::swaying;
use super::text::{edged, on_flag};

const HOVER: Spring = Spring { omega: 17.0, zeta: 0.62 };
const LEAVE: Spring = Spring { omega: 16.0, zeta: 1.0 };
const PRESS: Spring = Spring { omega: 24.0, zeta: 1.0 };
const DIMS: Spring = Spring { omega: 13.0, zeta: 1.0 };

/// A board's height, the room either side of its word, and the word's size.
const REGULAR: [f32; 3] = [30.0, 17.0, 15.0];
const SMALL: [f32; 3] = [24.0, 12.0, 13.0];
const RIM: f32 = 3.0;
/// The largest word on a board that lies on something: it's no larger than what else is there.
const LAID: f32 = 14.0;
pub(super) const GLASS: f32 = 0.58;
/// How much of a board's drawing is left where it's off.
pub(super) const OFF: f32 = 0.45;
/// An icon alone on a board, and the room either side of it.
const SIGN: [f32; 2] = [14.0, 9.0];
/// A row's icon.
const GLYPH: f32 = 16.0;

/// The button's slot, over its `parent`'s.
pub fn button(ui: &Ui, b: &ButtonData, wiring: &ButtonWiring, parent: &Button) -> El {
    if let (Size::InRow(size), Some(glyph)) = (b.size, b.icon) {
        return in_row(ui, b, glyph, size);
    }
    if let Some(open) = b.opens {
        return dropdown(ui, b, open);
    }
    if let (Some(picture), Size::Regular) = (b.picture, b.size) {
        return chip(ui, b, picture);
    }
    let sizes = match b.size {
        Size::Regular => REGULAR,
        Size::Small => SMALL,
        // A tiny one follows words, which change at once: gliding after them it would cross them.
        Size::Tiny => return parent(ui, b, wiring).instant_changes(),
        _ => return parent(ui, b, wiring),
    };
    let plain = b.picture.is_none() && (b.icon.is_some() || !b.label.is_empty());
    // One that asks first is as wide as the wider of its words; with something after them it's the parent's to size.
    let plain = plain && (b.asks.is_none() || b.after.is_none());
    match b.emphasis {
        Emphasis::Primary if plain => board(ui, b, sizes, true),
        Emphasis::Secondary if plain => {
            if b.asks.is_some() {
                destructive::unlit(ui, b.key);
            }
            board(ui, b, sizes, false)
        }
        Emphasis::Destructive if plain => destructive::falling_star(ui, b, sizes, seed_of(b.key)),
        _ => parent(ui, b, wiring),
    }
}

/// How far each state has come: under the pointer, a touch past 1 as it comes in, held and off.
#[derive(Clone, Copy)]
pub(super) struct Amounts {
    pub(super) over: f32,
    pub(super) held: f32,
    pub(super) off: f32,
}

pub(super) fn amounts(ui: &Ui, key: &str, f: Flags) -> Amounts {
    let go = |name, on: bool, spring| {
        let to = f32::from(u8::from(on));
        if ui.reduced_motion() { to } else { ui.spring(key, name, to, spring) }
    };
    let over = (f.hovered || f.pressed) && !f.disabled;
    Amounts {
        over: go("over", over, if over { HOVER } else { LEAVE }).clamp(0.0, 1.1),
        held: go("held", f.pressed && !f.disabled, PRESS).clamp(0.0, 1.0),
        off: go("off", f.disabled, DIMS).clamp(0.0, 1.0),
    }
}

/// How large a word of `size` is where its board lies.
pub(super) fn word_size(ui: &Ui, size: f32) -> f32 {
    if ui.ground() == Ground::Main { size } else { size.min(LAID) }
}

/// `label` on a board as far as `a`: cream on the glass, black on the lemon.
pub(super) fn word(ui: &Ui, label: &str, size: f32, a: Amounts) -> El {
    let k = a.over.min(1.0);
    let word = text(label.to_owned()).font(face(size)).color(ink(k, a.off));
    let glazed = matches!(ui.ground(), Ground::Secondary | Ground::Raised);
    if k < 0.5 && !glazed { edged(word) } else { word }
}

/// A word's ink on a board, `k` of the way to the lemon and `off` of the way to off: fainter then, and still read over the heap.
pub(super) fn ink(k: f32, off: f32) -> Color {
    let ink = Color::srgb(CREAM).mix(Color::srgb(INK), k);
    ink.alpha(1.0 - 0.4 * off)
}

/// A board's `drawing`, fainter than its word where it's off.
pub(super) fn off(drawing: El, a: Amounts) -> El {
    drawing.opacity(1.0 - (1.0 - OFF) * a.off)
}

/// How wide the word of `b` is set at `size`: of one that asks first, the wider of its two, so asking never resizes it.
pub(super) fn word_width(b: &ButtonData, size: f32) -> f32 {
    let words = [Some(b.label), b.asks.map(|asks| asks.other)].into_iter().flatten();
    words.map(|word| rune::text::advance(word, face(size))).fold(0.0, f32::max).ceil()
}

/// `leads`: it's the one with a rim.
fn board(ui: &Ui, b: &ButtonData, [h, pad, size]: [f32; 3], leads: bool) -> El {
    let (a, seed) = (amounts(ui, b.key, b.flags), seed_of(b.key));
    let (k, size) = (a.over.min(1.0), word_size(ui, size));
    let look = look(ui, b, a, leads);
    let drawing = swaying(ui, move || k > 0.003 || look.comet.shows(), move |size, t, shape| drawn(look, t, size, shape));
    let ink = ink(k, a.off);
    let (word, wide, pad) = match b.icon {
        Some(glyph) => (icon(ui.icon(glyph), SIGN[0]).color(ink), SIGN[0], SIGN[1]),
        None => (word(ui, b.label, size, a), rune::text::advance(b.label, face(size)), pad),
    };
    let after = match b.after {
        Some(After::Icon(glyph)) => Some(icon(ui.icon(glyph), size).color(ink)),
        Some(After::Keys(keys)) => Some(text(keys.to_owned()).font(face(size - 3.0)).color(ink.alpha(0.75 * ink.a))),
        None => None,
    };
    let content = row().w_full().h(h).center().gap(ui.spacing().s3).px(pad).child(off(behind(drawing), a)).child(word).children(after);
    let (scale, lift) = (1.0 + 0.06 * a.over, -a.over);
    let (scale, lift) = (scale + (0.94 - scale) * a.held, lift + (1.5 - lift) * a.held);
    // Each hangs a little askew, its own way; one as wide as its room hangs straight.
    let askew = if b.fill { 0.0 } else { (1.6 / (wide + 2.0 * pad)).min(0.025) };
    let askew = if noise(seed) < 0.5 { askew } else { -askew };
    let content = content.offset(0.0, lift).scale(scale).rotate(askew).instant_changes();
    // What moves is inside; what takes the pointer stays.
    let content = if b.asks.is_some() && !b.fill { content.w(word_width(b, size) + 2.0 * pad) } else { content };
    let button = el().radius(4.0).no_focus_ring().child(content);
    if b.fill { button.w_full() } else { button }
}

#[derive(Clone, Copy)]
pub(super) struct Look {
    over: f32,
    held: f32,
    leads: bool,
    seed: u32,
    pub(super) comet: Comet,
    /// How far from its left a fire has eaten it.
    burnt: f32,
}

/// How the board of `b`, as far as `a`, looks.
pub(super) fn look(ui: &Ui, b: &ButtonData, a: Amounts, leads: bool) -> Look {
    Look { over: a.over, held: a.held, leads, seed: seed_of(b.key), comet: focus::comet(ui, b), burnt: f32::MIN }
}

impl Look {
    /// What a fire has left of it, `burnt` points in from its left. Its comet is gone.
    pub(super) fn left(self, burnt: f32) -> Look {
        Look { comet: self.comet.unseen(), burnt, ..self }
    }
}

/// The outline of a board in its box.
pub(super) fn board_shape([w, h]: [f32; 2]) -> Outline {
    moved(&rounded(w - 4.0, h - 4.0, 2.5), 2.0, 2.0)
}

/// `shape` with a board's glass on it, `shown` of it.
pub(super) fn glazed(shape: Shape, size: [f32; 2], shown: f32) -> Shape {
    shape.fill_gradient(board_shape(size), flat(Color::srgb(SMOKE).alpha(GLASS * shown)))
}

/// The board, `w` × `h`, at `t` seconds.
pub(super) fn drawn(b: Look, t: f64, [w, h]: [f32; 2], mut shape: Shape) -> Shape {
    let k = b.over.min(1.0);
    let (cream, ink) = (Color::srgb(CREAM), Color::srgb(INK));
    let frame = board_shape([w, h]);
    shape = glazed(shape, [w, h], 1.0 - k);
    // Focused, the comet runs where the sheet's edge was, and the sheet, leaning less, is within it.
    let come = b.comet.come;
    let corners = sheet(b, t, [w, h], 1.0 - 0.5 * come);
    let sheet = soft(&inflate(&corners, -(5.0 - 1.4 * b.held) * come), 2.5);
    shape = focus::run(shape, b.comet, t, [&frame, &soft(&inflate(&corners, -0.6), 5.0)], b.over, b.held);
    let far = w + h;
    let left = |piece: Outline| {
        if b.burnt < -h { piece } else { clipped(&piece, &[[b.burnt, -h], [far, -h], [far, 2.0 * h], [b.burnt, 2.0 * h]]) }
    };
    let sheet = left(sheet);
    if k > 0.003 && sheet.len() >= 3 {
        shape = shape.fill(sheet.clone(), Color::srgb(LEMON).alpha(k));
    }
    let shown = 1.0 - come;
    let strong = if b.leads { shown } else { k * shown };
    if strong <= 0.003 {
        return shape;
    }
    for piece in rim(&frame, RIM).into_iter().map(left).filter(|piece| piece.len() >= 3) {
        // A little over the cream, so none of it shows between the pieces.
        let inside = if k > 0.003 && sheet.len() >= 3 { clipped(&inflate(&piece, 0.3), &sheet) } else { Outline::new() };
        shape = shape.fill(piece, cream.alpha(strong));
        if inside.len() >= 3 {
            shape = shape.fill(inside, ink.alpha(k * shown));
        }
    }
    shape
}

/// The lemon sheet's corners: it's a little narrower than the board, leaning its own way (`leans` of it), its corners wandering the more
/// it's pointed at.
fn sheet(b: Look, t: f64, [w, h]: [f32; 2], leans: f32) -> Outline {
    let r = |k: u32| noise(b.seed.wrapping_add(k));
    let at = t * 1.95 + f64::from(r(0)) * 5.0;
    // Less on a wide one, so its sheet stays in the toolbar.
    let lean = (17.0 / w).min(0.2) * leans * if noise(b.seed ^ 0x51) < 0.5 { 1.0 } else { -1.0 };
    let drift = [
        wave(at, 0.9, 0.0) * 1.6 + wave(at, 2.3, 1.0) * 1.2 + wave(at, 3.7, 2.0) * 0.6,
        wave(at, 1.3, 1.57) + wave(at, 2.9, 0.5) * 0.8 + wave(at, 4.1, 1.5) * 0.4,
    ];
    let side = w * 0.04;
    let base = turned(&[[side, 0.0], [w - side, 0.0], [w - side, h], [side, h]], lean, [w / 2.0, h / 2.0]);
    base.iter()
        .zip(0..)
        .map(|(p, k)| {
            let (speed, phase) = (1.1 + 1.4 * r(k), r(k + 9) * 6.0);
            let off = [wave(at, speed, phase) * 3.3, wave(at, speed * 0.8, phase * 1.7 + 1.57) * 2.3];
            [p[0] + drift[0] + off[0] * b.over, p[1] + drift[1] + off[1] * b.over]
        })
        .collect()
}

/// A rim `width` thick along `frame`, in pieces that each fill as drawn and meet along its corners.
pub(super) fn rim(frame: &[[f32; 2]], width: f32) -> Vec<Outline> {
    let [out, within] = [inflate(frame, width / 2.0), inflate(frame, -width / 2.0)];
    // A quarter of a point into the next, so no seam shows.
    let past = |a: [f32; 2], b: [f32; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let long = dx.hypot(dy).max(1e-3);
        [b[0] + dx / long * 0.25, b[1] + dy / long * 0.25]
    };
    let n = frame.len();
    (0..n).map(|i| (i, (i + 1) % n)).map(|(i, j)| vec![out[i], past(out[i], out[j]), past(within[i], within[j]), within[i]]).collect()
}

/// A row's own button: its icon in the row's ink, larger under the pointer, and lemon where the row isn't.
fn in_row(ui: &Ui, b: &ButtonData, glyph: Icon, [w, h]: [f32; 2]) -> El {
    let (f, chosen) = (b.flags, on_flag(ui));
    let ink = match (chosen, f.hovered && !f.disabled) {
        (true, _) => Color::srgb(INK),
        (false, true) => Color::srgb(LEMON),
        (false, false) => Color::srgb(CREAM),
    };
    let scale = match (f.hovered, f.pressed) {
        _ if f.disabled => 1.0,
        (_, true) => 0.92,
        (true, false) => 1.2,
        (false, false) => 1.0,
    };
    let glyph = icon(ui.icon(glyph), GLYPH).color(if f.disabled { ink.alpha(0.4) } else { ink }).scale(scale);
    row().size(w, h).center().child(glyph)
}
