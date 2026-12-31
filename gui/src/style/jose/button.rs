//! The shop's board ([SPEC: Buttons](../../../../design/persona5/SPEC.md#buttons-1)): a cream rim round navy glass for the button its group
//! leads with, the glass alone for any other. Under the pointer a lemon sheet comes in behind the word, its corners wandering, and
//! the rim is black where the sheet is behind it. A press sinks it.
//!
//! A row's own button is its icon, bare on the row. Every other kind (one that takes something away or asks first, a dropdown, one with a
//! picture or an icon alone, a word in a line) is the parent's until its own design is in, and so is the keyboard's ring.

use rune::{Color, El, Shape, el, icon, row, text};

use kit::blocks::Button;
use kit::wiring::Flags;
use kit::{After, ButtonData, ButtonWiring, Emphasis, Ground, Icon, Size, Spring, Ui};

use super::backdrop::behind;
use super::body;
use super::chip::chip;
use super::destructive;
use super::dropdown::dropdown;
use super::fonts::face;
use super::options;
use super::palette::{CREAM, INK, LEMON, SMOKE};
use super::shapes::{Outline, clipped, inflate, moved, noise, rounded, seed_of, soft, turned, wave};
use super::sway::swaying;
use super::text::{edged, on_flag};

const HOVER: Spring = Spring { omega: 17.0, zeta: 0.62 };
const LEAVE: Spring = Spring { omega: 16.0, zeta: 1.0 };
const PRESS: Spring = Spring { omega: 24.0, zeta: 1.0 };
const OFF: Spring = Spring { omega: 13.0, zeta: 1.0 };

/// A board's height, the room either side of its word, and the word's size.
const REGULAR: [f32; 3] = [30.0, 17.0, 15.0];
const SMALL: [f32; 3] = [24.0, 12.0, 13.0];
const RIM: f32 = 3.0;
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
        return chip(ui, b.key, b.selected, b.flags, picture);
    }
    let sizes = match b.size {
        Size::Regular => REGULAR,
        Size::Small => SMALL,
        _ => return parent(ui, b, wiring),
    };
    let plain = b.icon.is_some() || !b.label.is_empty();
    // One that asks first is as wide as the wider of its words; with something after them it's the parent's to size.
    let plain = plain && b.opens.is_none() && b.picture.is_none() && (b.asks.is_none() || b.after.is_none());
    match b.emphasis {
        Emphasis::Primary if plain => board(ui, b, sizes, true),
        Emphasis::Secondary if plain => {
            if b.asks.is_some() {
                destructive::unlit(ui, b.key);
            }
            board(ui, b, sizes, false)
        }
        Emphasis::Destructive if plain => destructive::falling_star(ui, b, sizes),
        _ => parent(ui, b, wiring),
    }
}

/// Whether what's drawn lies on a card, a dialog or what floats, as dark as a board's glass.
pub fn on_dark(ui: &Ui) -> bool {
    matches!(ui.ground(), Ground::Panel | Ground::Secondary | Ground::Raised)
}

/// How far each state has come: under the pointer, a touch past 1 as it comes in, held and off.
#[derive(Clone, Copy)]
pub struct Amounts {
    pub over: f32,
    pub held: f32,
    pub off: f32,
}

pub fn amounts(ui: &Ui, key: &str, f: Flags) -> Amounts {
    let go = |name, on: bool, spring| {
        let to = f32::from(u8::from(on));
        if ui.reduced_motion() { to } else { ui.spring(key, name, to, spring) }
    };
    let over = (f.hovered || f.pressed) && !f.disabled;
    Amounts {
        over: go("over", over, if over { HOVER } else { LEAVE }).clamp(0.0, 1.1),
        held: go("held", f.pressed && !f.disabled, PRESS).clamp(0.0, 1.0),
        off: go("off", f.disabled, OFF).clamp(0.0, 1.0),
    }
}

/// How large a word of `size` is where the button lies: on a card no larger than what else is there.
pub fn word_size(ui: &Ui, size: f32) -> f32 {
    if on_dark(ui) { size.min(14.0) } else { size }
}

/// How wide the word of `b` is set at `size`: of one that asks first, the wider of its two, so asking never resizes it.
pub(super) fn word_width(b: &ButtonData, size: f32) -> f32 {
    let words = [Some(b.label), b.asks.map(|asks| asks.other)].into_iter().flatten();
    words.map(|word| rune::text::advance(word, face(size))).fold(0.0, f32::max).ceil()
}

/// A button with a word or an icon alone, as [`button`] draws one.
pub fn plain(ui: &Ui, b: &ButtonData) -> El {
    board(ui, b, REGULAR, b.emphasis == Emphasis::Primary)
}

/// `leads`: it's the one with a rim.
fn board(ui: &Ui, b: &ButtonData, [h, pad, size]: [f32; 3], leads: bool) -> El {
    let (a, seed) = (amounts(ui, b.key, b.flags), seed_of(b.key));
    let k = a.over.min(1.0);
    // On a card or a dialog, as dark as the glass, it's made of something else.
    let light = on_dark(ui);
    let ink = Color::srgb(CREAM).mix(Color::srgb(INK), k);
    let size = word_size(ui, size);
    let pad = if b.icon.is_some() { 9.0 } else { pad };
    let word = match b.icon {
        Some(glyph) => icon(ui.icon(glyph), 14.0).color(ink),
        None => {
            let word = text(b.label.to_owned()).font(face(size)).color(ink);
            if k < 0.5 && (!light || ui.ground() == Ground::Panel) { edged(word) } else { word }
        }
    };
    let after = match b.after {
        Some(After::Icon(glyph)) => Some(icon(ui.icon(glyph), size).color(ink)),
        Some(After::Keys(keys)) => Some(text(keys.to_owned()).font(face(size - 3.0)).color(ink.alpha(0.75))),
        None => None,
    };
    let wide = match b.icon {
        Some(_) => 14.0,
        None => rune::text::advance(b.label, face(size)),
    };
    let look = Look { over: a.over, leads, on: light.then(options::button), word: wide, seed };
    let drawing = swaying(ui, move || k > 0.003, move |size, t, shape| drawn(look, t, size, shape));
    let content = row().w_full().h(h).center().gap(ui.spacing().s3).px(pad);
    let content = content.child(behind(drawing)).child(word).children(after).children(look.on.and_then(|on| body::night(on, seed, k)));
    let (scale, lift) = (1.0 + 0.06 * a.over, -a.over);
    let (scale, lift) = (scale + (0.94 - scale) * a.held, lift + (1.5 - lift) * a.held);
    // Each hangs a little askew, its own way; one as wide as its room hangs straight.
    let askew = if b.fill { 0.0 } else { (1.6 / (rune::text::advance(b.label, face(size)) + 2.0 * pad)).min(0.025) };
    let askew = if noise(seed) < 0.5 { askew } else { -askew };
    let content = content.offset(0.0, lift).scale(scale).rotate(askew).opacity(1.0 - 0.55 * a.off).instant_changes();
    // What moves is inside; what takes the pointer stays.
    let content = if b.asks.is_some() && !b.fill { content.w(word_width(b, size) + 2.0 * pad) } else { content };
    let button = el().radius(4.0).focus_ring(2.0, 2.5, ui.tokens().c.border_focus).child(content);
    if b.fill { button.w_full() } else { button }
}

#[derive(Clone, Copy)]
pub struct Look {
    pub over: f32,
    pub leads: bool,
    /// On a card or a dialog: which of [`body`]'s it's made of.
    pub on: Option<u8>,
    /// How wide what's on it is.
    pub word: f32,
    pub seed: u32,
}

/// The board, `w` × `h`, at `t` seconds.
pub fn drawn(b: Look, t: f64, [w, h]: [f32; 2], mut shape: Shape) -> Shape {
    let k = b.over.min(1.0);
    let (cream, ink) = (Color::srgb(CREAM), Color::srgb(INK));
    let frame = moved(&rounded(w - 4.0, h - 4.0, 2.5), 2.0, 2.0);
    shape = match b.on {
        Some(on) if b.leads => body::led(on, shape, [w, h], b.word, b.seed, 1.0 - k),
        Some(on) => body::body(on, shape, [w, h], b.word, b.seed, 1.0 - k),
        None => shape.fill(frame.clone(), Color::srgb(SMOKE).alpha(0.58 * (1.0 - k))),
    };
    let sheet = sheet(b, t, [w, h]);
    if k > 0.003 {
        shape = shape.fill(sheet.clone(), Color::srgb(LEMON).alpha(k));
    }
    let strong = if b.leads { 1.0 } else { k };
    if strong <= 0.003 {
        return shape;
    }
    for piece in rim(&frame, RIM) {
        // A little over the cream, so none of it shows between the pieces.
        let inside = if k > 0.003 { clipped(&inflate(&piece, 0.3), &sheet) } else { Outline::new() };
        shape = shape.fill(piece, cream.alpha(strong));
        if inside.len() >= 3 {
            shape = shape.fill(inside, ink.alpha(k));
        }
    }
    shape
}

/// The lemon sheet: a little narrower than the board, leaning its own way, its corners wandering the more it's pointed at.
fn sheet(b: Look, t: f64, [w, h]: [f32; 2]) -> Outline {
    let r = |k: u32| noise(b.seed.wrapping_add(k));
    let at = t * 1.95 + f64::from(r(0)) * 5.0;
    // Less on a wide one, so its sheet stays in the toolbar.
    let lean = (17.0 / w).min(0.2) * if noise(b.seed ^ 0x51) < 0.5 { 1.0 } else { -1.0 };
    let drift = [
        wave(at, 0.9, 0.0) * 1.6 + wave(at, 2.3, 1.0) * 1.2 + wave(at, 3.7, 2.0) * 0.6,
        wave(at, 1.3, 1.57) + wave(at, 2.9, 0.5) * 0.8 + wave(at, 4.1, 1.5) * 0.4,
    ];
    let side = w * 0.04;
    let base = turned(&[[side, 0.0], [w - side, 0.0], [w - side, h], [side, h]], lean, [w / 2.0, h / 2.0]);
    let corners: Outline = base
        .iter()
        .zip(0..)
        .map(|(p, k)| {
            let (speed, phase) = (1.1 + 1.4 * r(k), r(k + 9) * 6.0);
            let off = [wave(at, speed, phase) * 3.3, wave(at, speed * 0.8, phase * 1.7 + 1.57) * 2.3];
            [p[0] + drift[0] + off[0] * b.over, p[1] + drift[1] + off[1] * b.over]
        })
        .collect();
    soft(&corners, 2.5)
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
