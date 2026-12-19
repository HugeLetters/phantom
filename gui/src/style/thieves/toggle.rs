//! The Phantom Thieves' switch and checkbox: the spec has neither, so these carry its button over
//! ([SPEC: Buttons](../../../../design/persona5/SPEC.md#buttons)): cut on the slant, black and
//! paper over a black shadow, red for what's chosen, drawn from amounts that spring toward what
//! the toggle is doing and toward its value ([ADR 0010]):
//! - **on:** the value Phantom keeps, landing as a row's selection does (an overshoot going on,
//!   none going off);
//! - **hovered:** it swells and tilts, fresh each activation, while cyan and red copies slide out
//!   from behind it and the shadow fades;
//! - **pressed:** it shrinks to 92%;
//! - **focused:** a cyan copy held under its lower right, and a slight swell.
//!
//! Two of each, for the reviewer to pick from (`P5_TOGGLE=b` draws the second):
//! - switch **A, slider:** a paper knob slides along a black track, red filling the track behind
//!   it; **B, words:** OFF and ON in ransom letters on a black slab, a red slab sliding under the
//!   one that's set;
//! - checkbox **A, tick:** a red tick slams onto a paper box, breaking out past its corner; **B,
//!   wipe:** red wipes across the box from the left, a paper tick on its side of the wipe.
//!
//! The wiring goes on the idle shape (the track or the box, leaned as it's cut; the checkbox's
//! label and the rest of its line with it) and reaches the shape the hover gives it ([`ToggleWiring::reach`]), as the button's
//! does: a swell or a press shrinking it never moves the area from under the pointer. Rune's ring
//! is off: the cyan copy is the focus. What's drawn past the toggle's box (copies, the shadow, the
//! swell) overflows it, so a row of settings keeps its height.
//!
//! [ADR 0010]: ../../../../docs/adr/0010-component-state-as-eased-amounts.md

use rune::{Color, El, Family, Shape, TextStyle, canvas, el, row, text};

use super::shapes::{activation_seed, clip_convex, cut, inflate, key_seed, moved, noise, tilt};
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
/// How the toggles lean: as the button's slab, a third of their height.
const LEAN: f32 = 0.34;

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

/// Whether to draw the second option of each (`P5_TOGGLE=b`), until the reviewer picks.
fn second() -> bool {
    std::env::var("P5_TOGGLE").is_ok_and(|v| v == "b")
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
    /// This activation's seed: its tilt.
    seed: u32,
}

fn amounts(ui: &Ui, t: &ToggleData) -> Amounts {
    let f = t.flags;
    let active = f.hovered || f.pressed;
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
        pressed: ui.spring(t.key, "pressed", amount(f.pressed), PRESS).clamp(0.0, 1.0),
        focused: ui.spring(t.key, "focused", amount(f.focused), FOCUS),
        on: ui.spring(t.key, "on", amount(t.checked), if t.checked { ON } else { OFF }),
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
    match (t.kind, second()) {
        (ToggleKind::Switch, false) => slider(t, &a, wiring),
        (ToggleKind::Switch, true) => words(t, &a, wiring),
        (ToggleKind::Checkbox, b) => checkbox(ui, t, &a, wiring, b),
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

/// Switch A: a paper knob slides along a black track, red filling the track behind it.
fn slider(t: &ToggleData, a: &Amounts, wiring: &ToggleWiring) -> El {
    // Inside its 2-point rim: 46 × 22 in all.
    let (w, h) = (42.0, 18.0);
    let lean = h * LEAN;
    let track = cut(w, h, lean, 0.8, key_seed(t.key));
    // The knob leans as the track does, 3 points in from its top and bottom, 2.5 from its ends.
    let (kw, kh) = (18.0, h - 6.0);
    let (from, to) = (lean * (1.0 - 3.0 / h) + 2.5 - kh * LEAN, w - lean * 3.0 / h - 2.5 - kw);
    let at = from + (to - from) * a.on.clamp(-0.03, 1.06);
    let knob = moved(&cut(kw, kh, kh * LEAN, 0.6, key_seed(t.key) ^ 0x9e37), at, 3.0);
    // Red behind the knob, its edge leaned as the knob is, never past the knob's middle.
    let edge = (at + kw / 2.0 - lean / 2.0) * a.on.clamp(0.0, 1.0);
    let lit = clip_convex(&[[-10.0, 0.0], [edge + lean, 0.0], [edge, h], [-10.0, h]], &track);
    let mut face = Shape::new().fill(inflate(&track, 2.0), paper()).fill(track.clone(), black());
    if lit.len() >= 3 {
        face = face.fill(lit, red());
    }
    face = face.fill(inflate(&knob, 1.5), black()).fill(knob, paper());
    wiring.attach(posed(wiring, (w, h), 2.0, LEAN, a.back(&track, 3.5), face, None, a.poses(0.06)))
}

/// Switch B: OFF and ON in ransom letters on a black slab, a red slab sliding under the one that's
/// set; the other word dims.
fn words(t: &ToggleData, a: &Amounts, wiring: &ToggleWiring) -> El {
    // Inside its 2-point rim: 68 × 22 in all.
    let (w, h) = (64.0, 18.0);
    let lean = h * LEAN;
    let slab = cut(w, h, lean, 0.8, key_seed(t.key));
    let pick_w = w / 2.0 + lean / 2.0;
    let at = (w - pick_w) * a.on.clamp(-0.04, 1.04);
    let pick = clip_convex(&moved(&cut(pick_w, h, lean, 0.6, key_seed(t.key) ^ 0x51ed), at, 0.0), &slab);
    let mut face = Shape::new().fill(inflate(&slab, 2.0), paper()).fill(slab.clone(), black());
    if pick.len() >= 3 {
        face = face.fill(pick, red());
    }
    let on = a.on.clamp(0.0, 1.0);
    let word = |s: &str, lit: f32| ransom(s, paper().alpha(0.4 + 0.6 * lit), key_seed(s)).w(w / 2.0).center();
    let over = row().size(w, h).center_y().child(word("OFF", 1.0 - on).ml(lean * 0.25)).child(word("ON", on).ml(-lean * 0.25));
    wiring.attach(posed(wiring, (w, h), 2.0, LEAN, a.back(&slab, 3.5), face, Some(over.instant_changes()), a.poses(0.06)))
}

/// A short word in ransom letters, small: a serif capital first, the rest rounded or geometric,
/// each tilted a little.
fn ransom(word: &str, ink: Color, seed: u32) -> El {
    let face = |name: &'static str, size: f32, weight: f32| TextStyle::new(size, weight).family(Family::Named(name));
    let mut r = row().items_end();
    for (i, ch) in word.chars().enumerate() {
        let n = seed.wrapping_add(i as u32 * 13);
        let font = if i == 0 {
            face("Superclarendon, DejaVu Serif", 12.0, 900.0)
        } else if noise(n) > 0.5 {
            face("Futura, DejaVu Sans", 9.5, 800.0)
        } else {
            face("Arial Rounded MT Bold, DejaVu Sans", 9.5, 700.0)
        };
        r = r.child(text(ch.to_string()).font(font).color(ink).rotate((noise(n + 2) - 0.5) * 0.14));
    }
    r
}

/// The checkbox: a paper box, its label beside it in the look's text. A: a red tick slams onto it,
/// breaking out past its corner; B (`wipe`): red wipes across it from the left, a paper tick on
/// its side of the wipe.
fn checkbox(ui: &Ui, t: &ToggleData, a: &Amounts, wiring: &ToggleWiring, wipe: bool) -> El {
    // Inside its 1.5-point rim: 19 × 18 in all.
    let (w, h) = (16.0, 15.0);
    let slope = LEAN * 0.6;
    let lean = h * slope;
    let boxed = cut(w, h, lean, 0.5, key_seed(t.key));
    let mut face = Shape::new().fill(inflate(&boxed, 1.5), black()).fill(boxed.clone(), paper());
    // The tick's two strokes, each a quad, from the box's lower left up past its upper right.
    let stroke = |p: [f32; 2], q: [f32; 2], thick: f32| {
        let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
        let l = (dx * dx + dy * dy).sqrt();
        let (nx, ny) = (-dy / l * thick / 2.0, dx / l * thick / 2.0);
        vec![[p[0] + nx, p[1] + ny], [q[0] + nx, q[1] + ny], [q[0] - nx, q[1] - ny], [p[0] - nx, p[1] - ny]]
    };
    if wipe {
        let edge = (w + 4.0) * a.on.clamp(0.0, 1.0) - 2.0;
        let side = [[-4.0, -4.0], [edge, -4.0], [edge, h + 4.0], [-4.0, h + 4.0]];
        for (clip, color) in [(inflate(&boxed, 1.5), black()), (boxed.clone(), red())] {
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
    } else {
        // Slammed: it lands from half again as large, and bounces with the value's overshoot.
        let on = a.on.max(0.0);
        let alpha = (on * 3.0).min(1.0);
        if alpha > 0.001 {
            let s = 1.0 + 0.5 * (1.0 - on);
            let (cx, cy) = (8.0, 8.0);
            let scaled = |pts: Vec<[f32; 2]>| pts.into_iter().map(|p| [cx + (p[0] - cx) * s, cy + (p[1] - cy) * s]).collect::<Vec<_>>();
            for st in [stroke([2.5, 7.0], [7.0, 12.5], 4.0), stroke([6.0, 13.0], [19.0, -3.5], 4.0)] {
                face = face.fill(scaled(inflate(&st, 1.2)), black().alpha(alpha)).fill(scaled(st), red().alpha(alpha));
            }
        }
    }
    let k = ui.tokens();
    let label = text(t.label.to_owned()).font(k.ty.text_small.lh(24.0)).color(k.c.text_base).a11y_hidden();
    let boxed_el = posed(wiring, (w, h), 1.5, slope, a.back(&boxed, 3.0), face, None, a.poses(0.08));
    // The whole line takes the pointer, as Phantom's does.
    wiring.attach(row().w_full().gap(10.0).center_y().child(boxed_el).child(label))
}
