//! The Phantom Thieves' divider ([SPEC: Divider](../../design/persona5/SPEC.md#divider), by the user's
//! choice): the poster alone at rest. Under the pointer, exactly where a press starts the drag, a black
//! plate fades in with an arrow each way, the button's cyan and red copies behind it. Dragged, it's red and
//! stays wherever the pointer goes; an arrow dims when it can't go further that way.

use rune::{El, Live, Shape, canvas, el};

use super::palette::Palette;
use super::shapes::{inflate, moved};
use kit::{DividerData, Glide, Moves, Spring, Ui};

const W: f32 = 52.0;
const H: f32 = 12.0;
/// Its off-white rim, and the black edge round that.
const RIM: [f32; 2] = [1.6, 2.7];
const SPRING: Spring = Spring { omega: 24.0, zeta: 1.0 };

/// What the divider is doing, as the view last saw it.
#[derive(Clone, Copy, Default)]
struct Doing {
    shown: bool,
    held: bool,
    up: bool,
    down: bool,
    /// The window reduces motion: it's there, or not, at once.
    still: bool,
}

/// How far each has come, 0–1.
#[derive(Clone, Copy, Default)]
struct Amounts {
    shown: f32,
    held: f32,
    /// It can't go up, or down.
    up_ends: f32,
    down_ends: f32,
}

#[derive(Clone)]
struct Plate {
    doing: Doing,
    glides: [Glide; 4],
    at: Amounts,
    opacity: Live<f32>,
}

impl Default for Plate {
    fn default() -> Self {
        Plate { doing: Doing::default(), glides: Default::default(), at: Amounts::default(), opacity: Live::new(0.0) }
    }
}

impl Moves for Plate {
    fn step(&mut self, now: f64) -> bool {
        let d = self.doing;
        // Unseen, it comes as it is now: no arrow dims as the plate appears.
        let unseen = self.at.shown <= 0.0;
        let targets = [d.shown, d.held, !d.up, !d.down].map(|on| f32::from(u8::from(on)));
        let mut at = [0.0; 4];
        for (i, glide) in self.glides.iter_mut().enumerate() {
            let at_once = d.still || (unseen && i > 0);
            at[i] = if at_once { glide.land(targets[i], now) } else { glide.toward(targets[i], SPRING, now) }.clamp(0.0, 1.0);
        }
        let [shown, held, up_ends, down_ends] = at;
        self.at = Amounts { shown, held, up_ends, down_ends };
        self.opacity.set(shown);
        !self.glides.iter().all(Glide::rests)
    }
}

/// The plate over its `W` × `H` box; nothing at all while it isn't shown.
fn plate(pal: Palette, a: Amounts, sh: Shape) -> Shape {
    if a.shown <= 0.0 {
        return sh;
    }
    let grown = |q: &[[f32; 2]]| -> Vec<[f32; 2]> {
        let k = 1.0 + 0.10 * a.shown - 0.06 * a.held;
        q.iter().map(|[x, y]| [W / 2.0 + (x - W / 2.0) * k, H / 2.0 + (y - H / 2.0) * k]).collect()
    };
    let q = [[4.0, 0.0], [W + 1.0, 0.6], [W - 4.0, H], [-1.0, H - 0.6]];
    let [rim, edge] = RIM;
    let face = pal.black.mix(pal.primary, a.held);
    let ink = |ends: f32| pal.paper.mix(pal.on_primary, a.held).mix(face, 0.78 * ends);
    let (left, right, mid) = (W / 2.0 - 8.0, W / 2.0 + 8.0, H / 2.0);
    sh.fill(grown(&moved(&q, -4.5 * a.shown, -2.0 * a.shown)), pal.cyan)
        .fill(grown(&moved(&q, 5.0 * a.shown, 2.0 * a.shown)), pal.primary)
        .fill(grown(&inflate(&q, edge)), pal.black)
        .fill(grown(&inflate(&q, rim)), pal.paper)
        .fill(grown(&q), face)
        .fill(grown(&[[left - 5.5, mid + 3.0], [left + 0.5, mid - 3.4], [left + 5.0, mid + 2.6]]), ink(a.up_ends))
        .fill(grown(&[[right - 5.0, mid - 2.6], [right + 5.5, mid - 3.0], [right - 0.5, mid + 3.4]]), ink(a.down_ends))
}

/// The divider's slot ([`kit::divider::Divider`]).
pub fn divider(pal: Palette, ui: &Ui, d: &DividerData, gap: El) -> El {
    let doing = Doing { shown: d.hovered || d.dragging, held: d.dragging, up: d.up, down: d.down, still: ui.reduced_motion() };
    let moving = ui.moves::<Plate>(d.key, |p| p.doing = doing);
    // On its way, it's drawn from its springs as it's painted, and the view isn't built for it. At rest it's
    // a plain drawing, or an empty one.
    let on_its_way = moving.borrow().on_its_way();
    let drawing = if on_its_way {
        let now = moving.clone();
        ui.canvas_on_clock(|_| f64::INFINITY, move |_, _, shape| plate(pal, now.borrow().at, shape))
    } else {
        let at = moving.borrow().at;
        canvas(plate(pal, at, Shape::new()))
    };
    // One layer, so it fades as a whole.
    let layer = el().size(W, H).instant_changes().inert().a11y_hidden();
    let layer = if on_its_way { layer.live_opacity(&moving.borrow().opacity) } else { layer.opacity(moving.borrow().at.shown) };
    // Over the rims of the panels above and below, which draw past their boxes into the gap.
    gap.paint_order(1).child(layer.child(drawing.size(W, H)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f64 = 1.0 / 60.0;

    /// The plate after `frames` frames of `doing`, and how opaque it was on each.
    fn go(p: &mut Plate, now: &mut f64, doing: Doing, frames: usize) -> Vec<f32> {
        p.doing = doing;
        let step = |_| {
            *now += FRAME;
            p.step(*now);
            p.at.shown
        };
        (0..frames).map(step).collect()
    }

    /// Turned round midway, it goes on from where it is, with no jump, and lands on nothing at all.
    #[test]
    fn turned_round_midway_it_goes_on_from_where_it_is() {
        let (mut p, mut now) = (Plate::default(), 0.0);
        let on = Doing { shown: true, up: true, down: true, ..Doing::default() };
        let off = Doing { shown: false, ..on };
        go(&mut p, &mut now, off, 2);
        let mut seen = go(&mut p, &mut now, on, 6);
        let turned = *seen.last().expect("six frames");
        assert!((0.2..0.9).contains(&turned), "midway: {seen:?}");
        seen.extend(go(&mut p, &mut now, off, 4));
        assert!(*seen.last().expect("ten frames") > 0.05, "still leaving: {seen:?}");
        seen.extend(go(&mut p, &mut now, on, 60));
        assert!(seen.windows(2).all(|w| (w[1] - w[0]).abs() < 0.2), "no jump: {seen:?}");
        assert_eq!(seen.last(), Some(&1.0));
        assert_eq!(go(&mut p, &mut now, off, 60).last(), Some(&0.0), "nothing left of it");
    }

    /// It appears with the arrow of a way it can't go dim already, and dims one while it shows.
    #[test]
    fn an_arrow_is_dim_from_the_first_frame_it_shows() {
        let (mut p, mut now) = (Plate::default(), 0.0);
        let on = Doing { shown: true, up: false, down: true, ..Doing::default() };
        go(&mut p, &mut now, Doing { shown: false, up: true, ..on }, 2);
        let shown = go(&mut p, &mut now, on, 2);
        assert!(shown[1] > 0.0);
        assert_eq!((p.at.up_ends, p.at.down_ends), (1.0, 0.0));
        go(&mut p, &mut now, Doing { down: false, ..on }, 2);
        assert!((0.01..0.99).contains(&p.at.down_ends), "on its way: {}", p.at.down_ends);
    }
}
