//! A list's row ([SPEC: List](../../../../design/persona5/SPEC.md#list-1)): the chosen one lies on a lemon flag with a swallowtail at
//! its left, its edges swaying; the one under the pointer on the same flag, faint. Every row steps right by a little of its own, and in further
//! while it's chosen or pointed at. A star in the swallowtail marks the keyboard's row. A thin pale line lies under each.
//!
//! It's all drawn round the content from amounts on springs, as they're painted, with no view built for them. What's
//! chosen anywhere else, in a menu, a dialog or the palette, is the parent's.

use rune::{Color, El, LineCap, Live, Shape as Drawing, canvas_with, el};

use kit::blocks::Highlight;
use kit::{Glide, Ground, HighlightData, HighlightWiring, Moves, Shape, Spring, Ui};

use super::backdrop::behind;
use super::palette::{LEMON, LEMON_GLOW, NAVY, PALE_LEMON, SHEEN};
use super::shapes::{Outline, flat, glow, living, moved, noise, seed_of, star};
use super::sway::swaying;

const HOVER: Spring = Spring { omega: 22.0, zeta: 1.0 };
const SELECT: Spring = Spring { omega: 20.0, zeta: 0.55 };
/// Quick, so a name already back in its pale ink is hardly over a fading flag.
const DESELECT: Spring = Spring { omega: 30.0, zeta: 1.0 };
/// What a row moves on, with a bounce.
const KICK: Spring = Spring { omega: std::f32::consts::TAU / 0.28, zeta: 0.55 };

/// How strong the flag under the pointer is.
const FAINT: f32 = 0.25;
/// How far a row goes in, and how far the rows' own steps go.
const NUDGE: f32 = 8.0;
const STEP: f32 = 7.0;
/// The room a table keeps for that at its rows' right end.
pub const ROW_STEP: f32 = STEP + NUDGE;
/// How far past its place's ends a row reaches: further than it ever goes, so it takes the pointer all over.
const REACH: f32 = ROW_STEP + 5.0;
/// How far the flag's glow goes past it.
const GLOW: f32 = 7.0;

/// How far row `i` steps right: one of five levels, never the level of the row above or one next to it.
fn step(i: usize) -> f32 {
    let levels = 5u32;
    let mut prev = noise(11) as u32 % levels;
    for k in 1..=i {
        let r = (noise(1000 + k as u32) * levels as f32) as u32 % levels;
        prev = if r.abs_diff(prev) <= 1 { (prev + 2 + r % 2) % levels } else { r };
    }
    prev as f32 * STEP / (levels - 1) as f32
}

/// The flag over a `w` × `h` row at `t` seconds.
pub(super) fn flag(t: f64, w: f32, h: f32) -> Outline {
    const BENDS: usize = 14;
    let sway = |x: f32, k: f32| super::shapes::wave(t, 2.2, x * 0.012 + k) * 2.0;
    let bow = |x: f32| 1.2 - 2.6 * (1.0 - (2.0 * (x / w).clamp(0.0, 1.0) - 1.0).powi(2));
    let x = |k: usize| 4.0 + (w - 8.0) * k as f32 / BENDS as f32;
    let mut points: Outline = (0..=BENDS).map(|k| [x(k), sway(x(k), 0.0) + bow(x(k))]).collect();
    points.push([w + 1.0, h * 0.5]);
    points.extend((0..=BENDS).rev().map(|k| [x(k) - 4.0, h + sway(x(k), 1.3) + bow(x(k))]));
    points.push([14.0, h * 0.5]);
    points
}

/// What a row is doing, as the view last saw it.
#[derive(Clone, Copy, Default)]
struct Doing {
    chosen: bool,
    hovered: bool,
    cursor: bool,
    /// The window reduces motion: it's there at once.
    still: bool,
    /// Where its row stands at rest, and the empty room at its right end.
    step: f32,
    end_room: f32,
}

/// How much of each shows, 0 to 1.
#[derive(Clone, Copy, Default)]
struct Shown {
    chosen: f32,
    hovered: f32,
    cursor: f32,
}

impl Shown {
    fn flag(self) -> f32 {
        self.chosen + (1.0 - self.chosen) * FAINT * self.hovered
    }
}

#[derive(Clone)]
struct Springs {
    doing: Doing,
    chosen: Glide,
    hovered: Glide,
    cursor: Glide,
    inset: Glide,
    at: Shown,
    /// The room at the row's left end and at its right one.
    left: Live<f32>,
    right: Live<f32>,
}

impl Default for Springs {
    fn default() -> Self {
        let (doing, chosen, hovered, cursor, inset, at) = Default::default();
        Springs { doing, chosen, hovered, cursor, inset, at, left: Live::new(0.0), right: Live::new(0.0) }
    }
}

impl Moves for Springs {
    fn step(&mut self, now: f64) -> bool {
        let d = self.doing;
        let on = |on: bool| f32::from(u8::from(on));
        let go = |g: &mut Glide, to: f32, spring: Spring| if d.still { g.land(to, now) } else { g.toward(to, spring, now) };
        self.at = Shown {
            chosen: go(&mut self.chosen, on(d.chosen), if d.chosen { SELECT } else { DESELECT }).clamp(0.0, 1.0),
            hovered: go(&mut self.hovered, on(d.hovered), HOVER).clamp(0.0, 1.0),
            cursor: go(&mut self.cursor, on(d.cursor), SELECT).max(0.0),
        };
        let inset = go(&mut self.inset, d.step + NUDGE * on(d.chosen || d.hovered), KICK).clamp(0.0, REACH);
        self.left.set(inset);
        self.right.set((d.end_room - inset).max(0.0));
        ![&self.chosen, &self.hovered, &self.cursor, &self.inset].iter().all(|g| g.rests())
    }
}

/// What's behind a row's content, in its `w` × `h` box.
fn drawn(a: Shown, t: f64, seed: u32, [w, h]: [f32; 2], mut shape: Drawing) -> Drawing {
    let k = a.flag();
    if a.chosen < 0.999 {
        shape =
            shape.line([12.0, h - 0.5], [w - 12.0, h - 0.5], 1.0, LineCap::Butt, Color::srgb(PALE_LEMON).alpha(0.16 * (1.0 - a.chosen)));
    }
    if k > 0.003 {
        let flag = flag(t, w, h);
        shape = glow(shape, &flag, GLOW, Color::srgb(LEMON_GLOW), 0.32 * k);
        if a.chosen > 0.003 {
            let sheen = moved(&living([w * 0.36, h - 5.0], 3.0, t, seed), w * 0.6, 2.5);
            shape = shape.fill_gradient(sheen, flat(Color::srgb(SHEEN).alpha(0.6 * a.chosen)));
        }
        shape = shape.fill_gradient(flag, flat(Color::srgb(LEMON).alpha(0.94 * k)));
    }
    if a.cursor > 0.01 {
        // In the swallowtail, where the night shows.
        shape = shape
            .fill(star([5.0, h / 2.0], 6.2 * a.cursor, 0.0), Color::srgb(NAVY))
            .fill(star([5.0, h / 2.0], 4.6 * a.cursor, 0.0), Color::srgb(LEMON));
    }
    shape
}

/// The Highlight's slot, over its `parent`'s.
pub fn highlight(ui: &Ui, d: &HighlightData, content: El, wiring: &HighlightWiring, parent: &Highlight) -> El {
    let index = match (d.shape, d.index) {
        (Shape::Row, Some(index)) if ui.ground() == Ground::Panel => index,
        // As the tabs' line leaves it: over the bar's foot, where that lies ([`super::tabs`]).
        (Shape::Tab, _) => return wiring.attach(rune::col().h_full().justify_end().pb(super::tabs::UNDER).child(content)),
        _ if super::finder::is_row(ui, d) => return super::finder::highlight(ui, d, content, wiring, parent),
        (Shape::Segment, _) => return super::choice::segment(ui, d, content, wiring),
        (Shape::Row, None) if ui.ground() == Ground::Secondary => return super::tile::tile(ui, d, content, wiring),
        (Shape::Heading, _) => return super::heading::heading(ui, d, content, wiring),
        _ => return parent(ui, d, content, wiring),
    };
    let f = d.flags;
    let doing = Doing {
        chosen: f.selected,
        hovered: f.hovered && !f.off,
        cursor: d.several && f.focused,
        still: ui.reduced_motion(),
        step: step(index),
        end_room: d.end_room,
    };
    let springs = ui.moves::<Springs>(d.key, |s| s.doing = doing);
    let (on_its_way, at, seed) = (springs.borrow().on_its_way(), springs.borrow().at, seed_of(d.key));
    let drawing = if on_its_way || at.flag() > 0.003 {
        let (now, then) = (springs.clone(), springs.clone());
        swaying(ui, move || then.borrow().at.flag() > 0.003, move |size, t, shape| drawn(now.borrow().at, t, seed, size, shape))
    } else {
        canvas_with(move |size, _| drawn(at, 0.0, seed, size, Drawing::new()))
    };
    let side = d.bleed.max(0.0);
    let drawing = behind(drawing).pin(Some(side), Some(0.0), Some(side), Some(0.0));
    // The whole row moves, over the empty room at its table's right end, its cells as wide as the titles over them. The room at each end is an
    // element of its own, whose width Rune lays out again with no view built.
    let end = |room: &Live<f32>| {
        let end = el().instant_changes();
        if on_its_way { end.live_width(room) } else { end.w(room.get()) }
    };
    let content = content.no_focus_ring().ml(-REACH).pl(REACH).mr(-d.end_room).grow(1.0).instant_changes();
    let place = rune::row().w_full().instant_changes().a11y_clip();
    let place = match content.key_ref() {
        Some(key) => place.key(key.to_owned()),
        None => place,
    };
    let s = springs.borrow();
    let place = place.child(drawing).child(end(&s.left)).child(wiring.attach(content));
    if d.end_room > 0.0 { place.child(end(&s.right)) } else { place }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row goes no further than the room its table keeps for it, so none of its figures leave the list.
    #[test]
    fn rows_rest_within_the_room_kept_for_them() {
        let mut last = f32::NAN;
        for i in 0..200 {
            let at = step(i);
            assert!((0.0..=STEP).contains(&at) && at != last, "row {i} at {at}, the one above at {last}");
            last = at;
        }
        assert_eq!(ROW_STEP, STEP + NUDGE);
    }
}
