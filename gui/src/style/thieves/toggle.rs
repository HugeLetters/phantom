//! The Phantom Thieves' switch and checkbox. The spec has neither; the switch is borrowed from the
//! game's own settings screen, the checkbox carries the button over
//! ([SPEC: Buttons](../../../../design/persona5/SPEC.md#buttons)). Both are cut on the slant, black
//! and paper over a black shadow, and drawn from amounts that spring toward what the toggle is
//! doing and toward its value ([ADR 0010]):
//! - **on:** the value Phantom keeps, landing as a row's selection does (an overshoot going on,
//!   none going off);
//! - **hovered:** it swells and tilts, fresh each activation, while cyan and red copies slide out
//!   from behind it and the shadow fades;
//! - **pressed:** it shrinks to 92%;
//! - **focused:** a cyan copy held under its lower right, and a slight swell;
//! - **disabled:** neither a hover nor a press changes it. The checkbox greys: its box grey for
//!   paper, its red wipe a darker grey, its label muted. The switch greys too (the bar and wedges
//!   grey, its word dark grey in a light grey rim) and a fat deep red strike runs through it,
//!   rising to the right, past both ends (the user's pick, desk 7f224815).
//!
//! - **Switch:** a pale bar in a black and paper rim; the set value, ON or OFF, a big word in
//!   Jost* breaking out of it askew, the other small in paper on a black wedge at its other end.
//!   The value changing swaps them, each growing or shrinking at its own end.
//! - **Checkbox:** a paper box, cut loose as the button's slab is; ticked, red wipes across it
//!   from the left, a paper tick on its side of the wipe. Its label is in Nunito.
//!
//! The wiring goes on the idle shape (the bar or the box, leaned about as it's cut; the checkbox's
//! label and the rest of its line with it) and reaches the shape the hover gives it ([`ToggleWiring::reach`]), as the button's
//! does: a swell or a press shrinking it never moves the area from under the pointer. Rune's ring
//! is off: the cyan copy is the focus. What's drawn past the toggle's box (copies, the shadow, the
//! swell) overflows it, so a row of settings keeps its height.
//!
//! [ADR 0010]: ../../../../docs/adr/0010-component-state-as-eased-amounts.md

use rune::{Color, El, Family, Shape, TextStyle, canvas, el, row, text};

use super::fonts;
use super::shapes::{activation_seed, clip_convex, cut, inflate, key_seed, loose, moved, noise, tilt};
use crate::ui::{Spring, ToggleData, ToggleKind, ToggleWiring, Ui};

/// The button's springs: hover in with a slight overshoot, hover out, press.
const HOVER_IN: Spring = Spring { omega: 17.0, zeta: 0.62 };
const HOVER_OUT: Spring = Spring { omega: 16.0, zeta: 1.0 };
const PRESS: Spring = Spring { omega: 24.0, zeta: 1.0 };
const FOCUS: Spring = HOVER_IN;
/// The value going on lands as a row's selection does, with an overshoot; going off, it draws back
/// as a deselection.
const ON: Spring = Spring { omega: 20.0, zeta: 0.55 };
const OFF: Spring = Spring { omega: 30.0, zeta: 1.0 };

/// How far the copies, the shadow and the swell reach past the toggle's box.
const PAD: f32 = 6.0;

fn hex(s: &str) -> Color {
    rune::color::hex(s).expect("a hex color")
}
fn red() -> Color {
    hex("#e60012")
}
fn black() -> Color {
    hex("#0b0b0b")
}
fn paper() -> Color {
    hex("#f4f2ec")
}
fn cyan() -> Color {
    hex("#3fe0f0")
}

/// How many times the toggle was activated, and whether it was active last frame.
#[derive(Default)]
struct Activations {
    count: u32,
    active: bool,
}

/// What a toggle is drawn from: each 0–1, on its spring.
struct Amounts {
    hovered: f32,
    pressed: f32,
    focused: f32,
    on: f32,
    /// How disabled it is: it greys (the switch strikes through too), and neither a hover nor a
    /// press changes it.
    off: f32,
    /// This activation's seed: its tilt.
    seed: u32,
}

fn amounts(ui: &Ui, t: &ToggleData) -> Amounts {
    let f = t.flags;
    let active = (f.hovered || f.pressed) && !f.disabled;
    let memory = ui.local::<Activations>(t.key);
    let seed = {
        let mut m = memory.borrow_mut();
        if active && !m.active {
            m.count += 1;
        }
        m.active = active;
        activation_seed(t.key, m.count)
    };
    let amount = |b: bool| f32::from(u8::from(b));
    Amounts {
        hovered: ui.spring(t.key, "hovered", amount(active), if active { HOVER_IN } else { HOVER_OUT }).max(0.0),
        pressed: ui.spring(t.key, "pressed", amount(f.pressed && !f.disabled), PRESS).clamp(0.0, 1.0),
        focused: ui.spring(t.key, "focused", amount(f.focused), FOCUS),
        on: ui.spring(t.key, "on", amount(t.checked), if t.checked { ON } else { OFF }),
        off: ui.spring(t.key, "disabled", amount(f.disabled), OFF).clamp(0.0, 1.0),
        seed,
    }
}

impl Amounts {
    /// The pose the hover gives it (swollen by `swell`, tilted), and the one it shows now, with
    /// the press shrinking it: each a scale and a turn.
    fn poses(&self, swell: f32) -> ((f32, f32), (f32, f32)) {
        let e = self.hovered;
        let scale = 1.0 + swell * e + 0.03 * self.focused * (1.0 - e.min(1.0));
        let turn = tilt(self.seed, 0.03, 0.07) * e;
        let reach = (scale, turn);
        let now = (scale + (0.92 - scale) * self.pressed, turn + (tilt(self.seed, 0.01, 0.03) - turn) * self.pressed);
        (reach, now)
    }

    /// Behind the shape: the focus's cyan copy, the hover's copies sliding out, the shadow fading.
    fn back(&self, shape: &[[f32; 2]], slide: f32) -> Shape {
        let e = self.hovered.min(1.0);
        let focus_copy = self.focused.clamp(0.0, 1.0) * (1.0 - e);
        let mut back = Shape::new();
        if focus_copy > 0.001 {
            back = back.fill(moved(shape, 3.5, 3.5), cyan().alpha(focus_copy));
        }
        if e > 0.001 {
            let d = slide * e;
            back = back.fill(moved(shape, -d, -d * 0.7), cyan()).fill(moved(shape, d, d * 0.7), red());
        }
        back.fill(moved(shape, 3.0, 3.0), black().alpha((1.0 - e) * (1.0 - focus_copy)))
    }
}

/// The toggle's slot ([`crate::ui::blocks::Toggle`]).
pub fn toggle(ui: &Ui, t: &ToggleData, wiring: &ToggleWiring) -> El {
    let a = amounts(ui, t);
    match t.kind {
        ToggleKind::Switch => switch(t, &a, wiring),
        ToggleKind::Checkbox => checkbox(ui, t, &a, wiring),
    }
}

/// A drawing that takes no pointer, pinned over the `w` × `h` box at its top left.
fn layer(shape: Shape, w: f32, h: f32) -> El {
    canvas(shape).size(w, h).pin(Some(0.0), Some(0.0), None, None).inert()
}

/// The toggle's shape for the wiring to go on: `inner` (`w` × `h`) and the `rim` its drawing
/// puts around it, leaning `slope` of its height as it's cut; `back` and `face` drawn (from
/// `inner`'s top left) in the pose it shows now, `over` on top (labels), and what takes the pointer
/// past it the shape the hover gives it. Its box is `inner` with the rim; what it draws past that
/// (copies, the shadow, the swell) overflows.
#[allow(clippy::too_many_arguments)]
fn posed(
    wiring: &ToggleWiring,
    (iw, ih): (f32, f32),
    rim: f32,
    slope: f32,
    back: Shape,
    face: Shape,
    over: Option<El>,
    (reach, now): ((f32, f32), (f32, f32)),
) -> El {
    let (w, h) = (iw + 2.0 * rim, ih + 2.0 * rim);
    let angle = slope.atan();
    let shape = || el().size(w, h).slant(angle).pin(Some(PAD), Some(PAD), None, None);
    let pose = |(scale, turn): (f32, f32)| {
        el().size(w + 2.0 * PAD, h + 2.0 * PAD).pin(Some(-PAD), Some(-PAD), None, None).scale(scale).rotate(turn).instant_changes()
    };
    let mut front = shape().child(layer(face, iw, ih).pin(Some(rim), Some(rim), None, None));
    if let Some(over) = over {
        front = front.child(el().size(iw, ih).pin(Some(rim), Some(rim), None, None).child(over).inert());
    }
    let drawn = pose(now).child(layer(back, iw, ih).pin(Some(PAD + rim), Some(PAD + rim), None, None)).child(front).inert();
    let reached = pose(reach).child(wiring.reach(shape()));
    // Inside the leaned part, the same box leaned back, so what's in it stands as drawn.
    el().size(w, h).slant(angle).child(el().size(w, h).slant(-angle).child(drawn).child(reached))
}

/// The switch's bar, inside its rim.
const BAR: (f32, f32) = (76.0, 14.0);
/// How the bar leans: less than the button's slab, as the game's do.
const BAR_LEAN: f32 = 0.2;
/// How much of the bar the other value's black wedge takes: at rest, and holding its word.
const SLIVER: f32 = 0.14;
const WEDGE: f32 = 0.4;
/// The bar's rim: black, then a paper line outside it, as the game rims it.
const BAR_RIM: f32 = 3.0;
/// How narrow the big word's letters are set: the game's are tall and narrow.
const NARROW: f32 = 0.72;
/// The words' sizes: the set value's, breaking out of the bar, and the other's, on its wedge.
const BIG: f32 = 24.0;
const SMALL: f32 = 9.0;

fn grey() -> Color {
    hex("#c4c1ba")
}

/// A disabled switch's words: the big one's ink and rim, and the small one's ink. Fixed, so the
/// ground behind the switch never tints them.
fn off_words() -> [Color; 3] {
    [hex("#343331"), hex("#959393"), hex("#d1cfca")]
}

/// The strike through a disabled switch.
fn deep() -> Color {
    hex("#a8000c")
}

/// The switch, borrowed from the game's settings: a slanted pale bar in a black and paper rim, the
/// set value a big lettered word breaking out of it askew (ON at its left, OFF at its right), the
/// other small in paper on a black wedge at the bar's other end. Off, it's all grey where it was
/// paper, as the game's are.
///
/// The value changing swaps the words, each at its own end: the new one grows big there (landing
/// with the value's overshoot going on), the old one shrinks away (into its wedge, hovered), and
/// the old wedge draws back as the new one wipes in. Every part follows the value's spring, so no
/// frame drops one look for another. The words grow by their type size, never by scaling, which
/// Rune draws from a coarser raster until it rests.
///
/// Disabled, the bar and wedges grey, the word is dark grey in a light grey rim (two greys far
/// enough apart to stay lettered) and a fat deep red strike runs through the bar and the word,
/// rising to the right, past both ends.
///
/// At rest the wedge is a sliver; hovered or focused (the game's selected row), it widens and
/// shows the other word.
fn switch(t: &ToggleData, a: &Amounts, wiring: &ToggleWiring) -> El {
    // The words grey by colour: a narrowed, tilted word drawn under an opacity goes through a
    // coarse layer and blurs.
    let [off_ink, off_rim, off_small] = off_words();
    let d = a.off;
    let (w, h) = BAR;
    let lean = h * BAR_LEAN;
    let bar = cut(w, h, lean, 0.5, key_seed(t.key));
    let on = a.on.clamp(0.0, 1.0);
    let pale = grey().mix(paper(), on).mix(super::grey(paper()), d);
    let rim_ink = black().mix(hex("#54524e"), d);
    // How selected it is: the game's selected row, here the hover or the focus.
    let picked = a.hovered.max(a.focused).clamp(0.0, 1.0);
    let wedge = w * (SLIVER + (WEDGE - SLIVER) * picked);
    // The paper patch between the wedges: each wedge is out as far as its word is small.
    let (left, right) = (wedge * (1.0 - on), w - wedge * on);
    // The wedges narrow toward the bar's foot, their inner edges leaning against the bar's.
    let back = h * 0.25;
    let left_wedge = vec![[-20.0, -2.0], [left + back, -2.0], [left - back, h + 2.0], [-20.0, h + 2.0]];
    let right_wedge = vec![[right - back, -2.0], [w + 20.0, -2.0], [w + 20.0, h + 2.0], [right + back, h + 2.0]];
    let mut face = Shape::new().fill(inflate(&bar, BAR_RIM), pale).fill(inflate(&bar, BAR_RIM - 1.2), rim_ink).fill(bar.clone(), pale);
    for (side, out) in [(left_wedge, left), (right_wedge, w - right)] {
        let part = clip_convex(&side, &bar);
        if out > 0.01 && part.len() >= 3 {
            face = face.fill(part, rim_ink);
        }
    }
    // About how wide a word is at `size`, narrowed: for setting a small one in its wedge's middle.
    let wide = |word: &str, size: f32| word.chars().count() as f32 * size * 0.62 * NARROW;
    // Each word stands on its own end of the bar: ON's left edge, OFF's right. Big, it breaks out
    // past that end a little; small, it's in the middle of its wedge at its widest.
    let full = w * WEDGE;
    let ends = |word: &str, word_on: bool| -> (f32, f32) {
        if word_on { (-4.0, full / 2.0 - wide(word, SMALL) / 2.0) } else { (w + 4.0, w - full / 2.0 + wide(word, SMALL) / 2.0) }
    };
    // Every copy is always there, in its own ink, shown by its opacity, which lands at once: Rune
    // eases a colour, and a word coming into the tree fades in, either greying a word as it comes.
    let mut over = el().size(w, h);
    for (word, word_on) in [("ON", true), ("OFF", false)] {
        // How set this word is, with the value's overshoot: its size, place and ink follow it.
        let mine = if word_on { a.on } else { 1.0 - a.on };
        let m = mine.clamp(0.0, 1.0);
        let size = SMALL + (BIG - SMALL) * mine.max(0.0);
        let (at_big, at_small) = ends(word, word_on);
        let x = at_small + (at_big - at_small) * m;
        // Big, it's black in its value's own rim; small, paper. It changes ink at once, while it's
        // hardly bigger than the small word: a narrowed, tilted word drawn half seen goes through
        // a coarse layer and blurs, a grey ghost over the bar.
        let big_seen = if m > 0.06 { 1.0 } else { 0.0 };
        let small_seen = (1.0 - big_seen) * ((picked - 0.5) * 2.0).clamp(0.0, 1.0);
        let rim = if word_on { paper() } else { grey() }.mix(off_rim, d);
        let big_ink = black().mix(off_ink, d);
        let small_ink = paper().mix(off_small, d);
        let seed = key_seed(t.key) ^ key_seed(word);
        // Askew, as the game's words sit: each its own way, a little low, breaking out of the
        // bar's foot.
        let turn = tilt(seed, 0.09, 0.15);
        let (bw, bh) = (BIG * 3.0, BIG * 2.0);
        for (ink, rim, seen) in [(big_ink, rim, big_seen), (small_ink, rim.alpha(0.0), small_seen)] {
            let lettered = big_word(word, size, ink, rim, seed);
            let line =
                row().size(bw, bh).center_y().pin(Some(if word_on { x } else { x - bw }), Some(h / 2.0 - bh / 2.0 + 1.0 * m), None, None);
            let placed = if word_on { line.origin(0.0, 0.5) } else { line.justify_end().origin(1.0, 0.5) };
            over = over.child(placed.child(lettered).scale_xy(NARROW, 1.0).rotate(turn * m).opacity(seen).instant_changes());
        }
    }
    if d > 0.001 {
        // A fat deep red strike through the bar and its word, rising to the right.
        let strike = Shape::new().line([-9.0, h * 1.15], [w + 9.0, h * -0.15], 5.0, rune::LineCap::Butt, deep().alpha(d));
        over = over.child(layer(strike, w, h));
    }
    let posed_el =
        posed(wiring, (w, h), BAR_RIM, BAR_LEAN, a.back(&inflate(&bar, BAR_RIM), 3.5), face, Some(over.instant_changes()), a.poses(0.06));
    wiring.attach(posed_el)
}

/// A word as the game letters its ON and OFF: heavy capitals in Jost*, the first a little larger,
/// each tilted and set off its line a little, in `ink`, in a thick `rim`.
fn big_word(word: &str, size: f32, ink: Color, rim: Color, seed: u32) -> El {
    let mut r = row().items_center();
    for (i, ch) in word.chars().enumerate() {
        let n = seed.wrapping_add(i as u32 * 13);
        let grow = if i == 0 { 1.1 } else { 0.94 + 0.08 * noise(n + 5) };
        let font = TextStyle::new(size * grow, 800.0).family(Family::Named(fonts::GEOMETRIC)).lh(size * grow);
        let mut letter = text(ch.to_string()).font(font).color(ink);
        if rim.a > 0.01 {
            letter = letter.text_stroke(size * 0.1, rim);
        }
        let lift = (noise(n + 7) - 0.5) * size * 0.12;
        r = r.child(letter.rotate((noise(n + 2) - 0.5) * 0.22).mt(lift));
    }
    r
}

/// The checkbox: a paper box in a black rim, cut loose as the button's slab is (each its own, from
/// its key), its label beside it in Nunito. Ticked, red wipes across it from the left, a paper tick
/// on its side of the wipe.
fn checkbox(ui: &Ui, t: &ToggleData, a: &Amounts, wiring: &ToggleWiring) -> El {
    // Inside its 1.5-point rim: 19 × 18 in all.
    let (w, h) = (16.0, 15.0);
    let slant = h * 0.35;
    let boxed = loose(w, h, slant, key_seed(t.key));
    // The leaned box the wiring goes on, about as the loose cut leans.
    let slope = slant * 0.75 / h;
    // Disabled, the box goes grey instead of paper and the red wipe a darker grey; the tick stays paper.
    let d = a.off;
    let mut face = Shape::new().fill(inflate(&boxed, 1.5), black()).fill(boxed.clone(), paper().mix(super::grey(paper()), d));
    // The tick's two strokes, each a quad, from the box's lower left up past its upper right.
    let stroke = |p: [f32; 2], q: [f32; 2], thick: f32| {
        let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
        let l = (dx * dx + dy * dy).sqrt();
        let (nx, ny) = (-dy / l * thick / 2.0, dx / l * thick / 2.0);
        vec![[p[0] + nx, p[1] + ny], [q[0] + nx, q[1] + ny], [q[0] - nx, q[1] - ny], [p[0] - nx, p[1] - ny]]
    };
    let edge = (w + 4.0) * a.on.clamp(0.0, 1.0) - 2.0;
    let side = [[-4.0, -4.0], [edge, -4.0], [edge, h + 4.0], [-4.0, h + 4.0]];
    for (clip, color) in [(inflate(&boxed, 1.5), black()), (boxed.clone(), red().mix(hex("#77746e"), d))] {
        let part = clip_convex(&side, &clip);
        if part.len() >= 3 {
            face = face.fill(part, color);
        }
    }
    for s in [stroke([3.5, 7.5], [6.8, 11.0], 2.6), stroke([5.8, 11.5], [13.0, 3.0], 2.6)] {
        let part = clip_convex(&s, &side);
        if part.len() >= 3 {
            face = face.fill(part, paper());
        }
    }
    let k = ui.tokens();
    let font = TextStyle::new(k.ty.text_small.size, 700.0).family(Family::Named(fonts::ROUNDED)).lh(24.0);
    let label = text(t.label.to_owned()).font(font).color(k.c.text_base.mix(k.c.text_muted, d)).a11y_hidden();
    let boxed_el = posed(wiring, (w, h), 1.5, slope, a.back(&boxed, 3.0), face, None, a.poses(0.08));
    // The whole line takes the pointer, as Phantom's does.
    wiring.attach(row().w_full().gap(10.0).center_y().child(boxed_el).child(label))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disabled_switch_letters_in_greys() {
        for c in off_words() {
            let [_, a, b, alpha] = c.to_oklab();
            assert!(a.abs() < 0.01 && b.abs() < 0.01, "{c:?} is tinted: {a}, {b}");
            assert!((alpha - 1.0).abs() < 1e-3, "{c:?} lets the ground through");
        }
    }
}
