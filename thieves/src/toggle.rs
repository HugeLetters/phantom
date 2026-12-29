//! The Phantom Thieves' switch and checkbox. The spec has neither; the switch is borrowed from the
//! game's own settings screen, the checkbox carries the button over
//! ([SPEC: Buttons](../../design/persona5/SPEC.md#buttons)). Both are cut on the slant, black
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
//! - **Switch:** a control of two words, ON and OFF ([`super::two_words`]).
//! - **Checkbox:** a paper box, cut loose as the button's slab is; ticked, red wipes across it
//!   from the left, a paper tick on its side of the wipe. Its label is in Nunito.
//!
//! The wiring goes on the idle shape (the bar or the box, leaned about as it's cut; the checkbox's
//! label and the rest of its line with it) and reaches the shape the hover gives it ([`ToggleWiring::reach`]), as the button's
//! does: a swell or a press shrinking it never moves the area from under the pointer. Rune's ring
//! is off: the cyan copy is the focus. What's drawn past the toggle's box (copies, the shadow, the
//! swell) overflows it, so a row of settings keeps its height.
//!
//! [ADR 0010]: ../../docs/adr/0010-component-state-as-eased-amounts.md

use rune::{El, Family, Shape, TextStyle, canvas, el, row, text};

use super::palette::Palette;
use super::shapes::{activation_seed, clip_convex, inflate, key_seed, loose, moved, tilt};
use super::{fonts, two_words};
use kit::wiring::{Flags, Part, Wiring};
use kit::{Spring, ToggleData, ToggleKind, ToggleWiring, Ui};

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

/// How many times the toggle was activated, and whether it was active last frame.
#[derive(Default)]
struct Activations {
    count: u32,
    active: bool,
}

/// What a toggle is drawn from: each 0–1, on its spring.
pub(super) struct Amounts {
    pub hovered: f32,
    pressed: f32,
    pub focused: f32,
    /// The value: 1 on, or on the first of two words.
    pub on: f32,
    /// How disabled it is: it greys (the switch strikes through too), and neither a hover nor a
    /// press changes it.
    pub off: f32,
    /// This activation's seed: its tilt.
    seed: u32,
}

/// The amounts of the toggle keyed `key`, doing `f`, `on` or not.
pub(super) fn amounts(ui: &Ui, key: &str, f: Flags, on: bool) -> Amounts {
    let active = (f.hovered || f.pressed) && !f.disabled;
    let memory = ui.local::<Activations>(key);
    let seed = {
        let mut m = memory.borrow_mut();
        if active && !m.active {
            m.count += 1;
        }
        m.active = active;
        activation_seed(key, m.count)
    };
    // Under Reduce Motion everything is where it ends at once, as a button's is.
    let at_once = ui.reduced_motion();
    let amount = |name, b: bool, spring| {
        let target = f32::from(u8::from(b));
        if at_once { target } else { ui.spring(key, name, target, spring) }
    };
    Amounts {
        hovered: amount("hovered", active, if active { HOVER_IN } else { HOVER_OUT }).max(0.0),
        pressed: amount("pressed", f.pressed && !f.disabled, PRESS).clamp(0.0, 1.0),
        focused: amount("focused", f.focused, FOCUS),
        on: amount("on", on, if on { ON } else { OFF }),
        off: amount("disabled", f.disabled, OFF).clamp(0.0, 1.0),
        seed,
    }
}

impl Amounts {
    /// The pose the hover gives it (swollen by `swell`, tilted), and the one it shows now, with
    /// the press shrinking it: each a scale and a turn.
    pub(super) fn poses(&self, swell: f32) -> ((f32, f32), (f32, f32)) {
        let e = self.hovered;
        let scale = 1.0 + swell * e + 0.03 * self.focused * (1.0 - e.min(1.0));
        let turn = tilt(self.seed, 0.03, 0.07) * e;
        let reach = (scale, turn);
        let now = (scale + (0.92 - scale) * self.pressed, turn + (tilt(self.seed, 0.01, 0.03) - turn) * self.pressed);
        (reach, now)
    }

    /// Behind the shape: the focus's cyan copy, the hover's copies sliding out, the shadow fading.
    pub(super) fn back(&self, pal: Palette, shape: &[[f32; 2]], slide: f32) -> Shape {
        let e = self.hovered.min(1.0);
        let focus_copy = self.focused.clamp(0.0, 1.0) * (1.0 - e);
        let mut back = Shape::new();
        if focus_copy > 0.001 {
            back = back.fill(moved(shape, 3.5, 3.5), pal.cyan.alpha(focus_copy));
        }
        if e > 0.001 {
            let d = slide * e;
            back = back.fill(moved(shape, -d, -d * 0.7), pal.cyan).fill(moved(shape, d, d * 0.7), pal.primary);
        }
        back.fill(moved(shape, 3.0, 3.0), pal.black.alpha((1.0 - e) * (1.0 - focus_copy)))
    }
}

/// The toggle's slot ([`kit::blocks::Toggle`]).
pub fn toggle(pal: Palette, ui: &Ui, t: &ToggleData, wiring: &ToggleWiring) -> El {
    match t.kind {
        ToggleKind::Switch => two_words::switch(pal, ui, t, wiring),
        ToggleKind::Checkbox => checkbox(pal, ui, t, &amounts(ui, t.key, t.flags, t.checked), wiring),
    }
}

/// A drawing that takes no pointer, pinned over the `w` × `h` box at its top left.
pub(super) fn layer(shape: Shape, w: f32, h: f32) -> El {
    canvas(shape).size(w, h).pin(Some(0.0), Some(0.0), None, None).inert()
}

/// The toggle's shape for the wiring to go on: `inner` (`w` × `h`) and the `rim` its drawing
/// puts around it, leaning `slope` of its height as it's cut; `back` and `face` drawn (from
/// `inner`'s top left) in the pose it shows now, `over` on top (labels), and what takes the pointer
/// past it the shape the hover gives it. Its box is `inner` with the rim; what it draws past that
/// (copies, the shadow, the swell) overflows.
#[allow(clippy::too_many_arguments)]
pub(super) fn posed<P: Part>(
    wiring: &Wiring<P>,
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

/// The checkbox: a paper box in a black rim, cut loose as the button's slab is (each its own, from
/// its key), its label beside it in Nunito. Ticked, red wipes across it from the left, a paper tick
/// on its side of the wipe.
fn checkbox(pal: Palette, ui: &Ui, t: &ToggleData, a: &Amounts, wiring: &ToggleWiring) -> El {
    // Inside its 1.5-point rim: 19 × 18 in all.
    let (w, h) = (16.0, 15.0);
    let slant = h * 0.35;
    let boxed = loose(w, h, slant, key_seed(t.key));
    // The leaned box the wiring goes on, about as the loose cut leans.
    let slope = slant * 0.75 / h;
    // Disabled, the box goes grey instead of paper and the red wipe a darker grey; the tick stays paper.
    let d = a.off;
    let mut face = Shape::new().fill(inflate(&boxed, 1.5), pal.black).fill(boxed.clone(), pal.paper.mix(pal.grey(pal.paper), d));
    // The tick's two strokes, each a quad, from the box's lower left up past its upper right.
    let stroke = |p: [f32; 2], q: [f32; 2], thick: f32| {
        let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
        let l = (dx * dx + dy * dy).sqrt();
        let (nx, ny) = (-dy / l * thick / 2.0, dx / l * thick / 2.0);
        vec![[p[0] + nx, p[1] + ny], [q[0] + nx, q[1] + ny], [q[0] - nx, q[1] - ny], [p[0] - nx, p[1] - ny]]
    };
    let edge = (w + 4.0) * a.on.clamp(0.0, 1.0) - 2.0;
    let side = [[-4.0, -4.0], [edge, -4.0], [edge, h + 4.0], [-4.0, h + 4.0]];
    for (clip, color) in [(inflate(&boxed, 1.5), pal.black), (boxed.clone(), pal.primary.mix(pal.off_wipe, d))] {
        let part = clip_convex(&side, &clip);
        if part.len() >= 3 {
            face = face.fill(part, color);
        }
    }
    for s in [stroke([3.5, 7.5], [6.8, 11.0], 2.6), stroke([5.8, 11.5], [13.0, 3.0], 2.6)] {
        let part = clip_convex(&s, &side);
        if part.len() >= 3 {
            face = face.fill(part, pal.on_primary.mix(pal.paper, d));
        }
    }
    let k = ui.tokens();
    let font = TextStyle::new(k.ty.text_small.size, 700.0).family(Family::Named(fonts::ROUNDED)).lh(24.0);
    let label = text(t.label.to_owned()).font(font).color(k.c.text_base.mix(k.c.text_muted, d)).a11y_hidden();
    let boxed_el = posed(wiring, (w, h), 1.5, slope, a.back(pal, &boxed, 3.0), face, None, a.poses(0.08));
    // The whole line takes the pointer, as Phantom's does.
    wiring.attach(row().w_full().gap(10.0).center_y().child(boxed_el).child(label))
}
