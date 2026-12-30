//! The switch and the checkbox. A switch says ON and OFF, its white part over the one it's on, greyer while it's off,
//! and slides from one to the other as it's flipped. A checkbox fills white from its middle, its tick drawn in after.
//! Neither shows a press ([`super::capsule`] has the rest).

use std::rc::Rc;

use rune::{Color, El, LineCap, Shape, el, row, text};

use super::capsule::{Body, Inks, SHADOW_SMALL, reach};
use super::fonts;
use super::motion::{Doing, Motion, PAD, drawn};
use super::palette::Palette;
use kit::{Role, ToggleData, ToggleKind, ToggleWiring, Ui};

/// A switch's size, how wide its white part is, its words' size and how far in from its ends their middles are.
const SWITCH: [f32; 2] = [78.0, 24.0];
const PART: f32 = 43.0;
const WORDS: [f32; 2] = [15.0, 20.5];
/// A checkbox's size, how round it is, and the room before its label.
const BOX: f32 = 18.0;
const ROUND: f32 = 5.0;
const BEFORE: f32 = 13.0;

/// The toggle's slot, in `pal`.
pub fn toggle(ui: &Ui, t: &ToggleData, wiring: &ToggleWiring, pal: &Rc<Palette>) -> El {
    let f = t.flags;
    let doing = Doing {
        hovered: f.hovered && !f.disabled,
        focused: f.focused && !f.disabled,
        on: t.checked,
        part: [SWITCH[0] - PART, 0.0, PART, SWITCH[0]],
        ..Default::default()
    };
    let motion = Motion::of(ui, t.key, doing);
    match t.kind {
        ToggleKind::Switch => switch(ui, t, wiring, pal, &motion),
        ToggleKind::Checkbox => checkbox(ui, t, wiring, pal, &motion),
    }
}

type Moved = Rc<std::cell::RefCell<kit::Moving<Motion>>>;

fn switch(ui: &Ui, t: &ToggleData, wiring: &ToggleWiring, pal: &Rc<Palette>, motion: &Moved) -> El {
    let inks = Inks::of(ui, pal);
    let c = &pal.controls;
    let off = t.flags.disabled;
    let body = if off { Body::pill(&inks).off(c) } else { Body::pill(&inks) };
    let [w, h] = SWITCH;
    let (muted, ink) = if off { (c.off_ink, c.off_fill) } else { (c.muted, c.on_chosen) };
    let (part_off, part_on) = if off { (muted, muted) } else { (c.unlit, c.chosen) };
    let words = |ink: Color| {
        let [size, at] = WORDS;
        let word = |s: &str, x: f32| {
            let word = text(s.to_owned()).font(fonts::control(size).lh(h)).color(ink).a11y_hidden();
            row().absolute(x - PART / 2.0, 0.0).size(PART, h).center().child(word)
        };
        el().size(w, h).child(word("ON", at)).child(word("OFF", w - at)).inert()
    };
    let behind = drawn(ui, motion, move |m, size| body.draw(m.at, size));
    let white = drawn(ui, motion, move |m, _| {
        let x = (w - PART) * (1.0 - m.at.on);
        Shape::new().rounded_rect([PAD + x, PAD, PART, h], h / 2.0, part_off.mix(part_on, m.at.on))
    });
    let over = motion.borrow().window.onto(words(ink), SWITCH, h / 2.0);
    let past = t.flags.hovered.then(|| reach(wiring, body.out, h / 2.0));
    let part = el().size(w, h).radius(h / 2.0).child(behind).child(words(muted).absolute(0.0, 0.0)).child(white).child(over);
    wiring.attach(part.children(past))
}

fn checkbox(ui: &Ui, t: &ToggleData, wiring: &ToggleWiring, pal: &Rc<Palette>, motion: &Moved) -> El {
    let inks = Inks::of(ui, pal);
    let c = &pal.controls;
    let off = t.flags.disabled;
    let body = Body { round: Some(ROUND), out: SHADOW_SMALL, ..Body::pill(&inks) };
    let body = if off { body.off(c) } else { body };
    let (white, ink) = if off { (c.off_ink, c.off_fill) } else { (c.chosen, c.on_chosen) };
    let drawing = drawn(ui, motion, move |m, size| {
        let d = body.draw(m.at, size);
        let on = m.at.on;
        if on <= 0.0 {
            return d;
        }
        let inset = (1.0 - on) * BOX / 2.0;
        let d = d.rounded_rect([PAD + inset, PAD + inset, BOX - 2.0 * inset, BOX - 2.0 * inset], ROUND.min(BOX / 2.0 - inset), white);
        tick(d, ((on - 0.35) / 0.65).clamp(0.0, 1.0), ink)
    });
    let past = t.flags.hovered.then(|| reach(wiring, body.out, ROUND));
    let boxed = el().size(BOX, BOX).radius(ROUND).child(drawing).children(past);
    let label = ui.text(Role::Text, t.label).build();
    let label = if off { label.opacity(0.5) } else { label };
    // The whole line takes the pointer, as the parent's does.
    wiring.attach(row().w_full().gap(BEFORE).center_y().child(boxed).child(label.a11y_hidden()))
}

/// The tick, drawn as far as `much` of it.
fn tick(d: Shape, much: f32, ink: Color) -> Shape {
    let at = |x: f32, y: f32| [PAD + BOX * x, PAD + BOX * y];
    let [a, b, c] = [at(0.22, 0.53), at(0.43, 0.74), at(0.8, 0.27)];
    let toward = |p: [f32; 2], q: [f32; 2], k: f32| [p[0] + (q[0] - p[0]) * k, p[1] + (q[1] - p[1]) * k];
    // The first stroke is about a third of it.
    const FIRST: f32 = 0.33;
    let wide = BOX * 0.15;
    if much <= 0.0 {
        d
    } else if much < FIRST {
        d.line(a, toward(a, b, much / FIRST), wide, LineCap::Butt, ink)
    } else {
        d.stroke([a, b, toward(b, c, (much - FIRST) / (1.0 - FIRST))], wide, ink)
    }
}
