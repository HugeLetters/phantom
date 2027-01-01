//! The status bar's connection state in Phantom Thieves: Phantom's masked ghost, in place of the look's dot (#1012). Connected, it's
//! whole and still. Peers can't connect: it leans away from the yellow star it holds up. Not connected yet: only its
//! outline. Lost: red, its sheet torn. The poses and springs are the approved sketch's
//! (`design/persona5/src/foundation/text_r4/ghost.rs` on branch `1012-p5-ghost-r1`).
//!
//! Drawn from amounts that spring toward the tone ([ADR 0010]), so any state follows any other midway. At rest it
//! asks for no frame.
//!
//! [ADR 0010]: ../../../../docs/adr/0010-component-state-as-eased-amounts.md

use std::rc::Rc;

use rune::{El, Path, Shape, canvas, el};

use kit::mark::DrawMark;
use kit::{Glide, Mark, MarkData, Moves, Spring, Tone, Ui};
use thieves::palette::Palette;
use thieves::shapes::{circle, clip_convex, inflate, moved, turned};
use thieves::warning_parts;

/// The box it's drawn in, square. The star in its hand reaches a little past it.
const SIZE: f32 = 30.0;
/// What the slot takes of the bar: room before the ghost and its box, which put the words where the sketch had
/// them; as tall as Phantom's dot, so the bar is no taller.
const LEAD: f32 = 8.0;
const HEIGHT: f32 = 7.0;
/// How far its box starts above the slot's: where the sketch had it over the bar, its head under the rim.
const RAISE: f32 = 12.5;

const FILL: Spring = Spring { omega: 18.0, zeta: 1.0 };
const DYE: Spring = Spring { omega: 24.0, zeta: 1.0 };
const TEAR_OPEN: Spring = Spring { omega: 22.0, zeta: 0.5 };
const STAR_IN: Spring = Spring { omega: 20.0, zeta: 0.5 };
const STAR_OUT: Spring = Spring { omega: 26.0, zeta: 1.0 };

/// What it shows, as the view last saw it.
#[derive(Clone, Copy)]
struct Doing {
    tone: Tone,
    /// The window reduces motion: the new pose at once.
    still: bool,
}

impl Default for Doing {
    fn default() -> Self {
        Doing { tone: Tone::Good, still: false }
    }
}

/// How far each part of a pose has come: 0 to 1, but for the springs that bounce.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pose {
    /// Its sheet filled, from the foot up; 0 is the outline alone.
    full: f32,
    /// Red, wiped in from the right.
    lost: f32,
    tear: f32,
    /// The star in its hand, and its lean away from it.
    star: f32,
}

impl Pose {
    fn of(tone: Tone) -> [f32; 4] {
        [tone != Tone::Muted, tone == Tone::Error, tone == Tone::Error, tone == Tone::Warning].map(|on| f32::from(u8::from(on)))
    }
}

#[derive(Clone, Default)]
struct Ghost {
    doing: Doing,
    glides: [Glide; 4],
    at: Pose,
}

impl Moves for Ghost {
    fn step(&mut self, now: f64) -> bool {
        let Doing { tone, still } = self.doing;
        let targets = Pose::of(tone);
        let springs = [FILL, DYE, TEAR_OPEN, if tone == Tone::Warning { STAR_IN } else { STAR_OUT }];
        let mut at = [0.0; 4];
        for ((at, glide), (target, spring)) in at.iter_mut().zip(&mut self.glides).zip(targets.into_iter().zip(springs)) {
            *at = if still { glide.land(target, now) } else { glide.toward(target, spring, now) }.max(0.0);
        }
        let [full, lost, tear, star] = at;
        self.at = Pose { full: full.min(1.0), lost: lost.min(1.0), tear, star };
        !self.glides.iter().all(Glide::rests)
    }
}

// The parts, on the app icon's 1024 grid.

fn curve(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> impl Iterator<Item = [f32; 2]> {
    (1..=24).map(move |i| {
        let t = i as f32 / 24.0;
        let u = 1.0 - t;
        [0, 1].map(|k| u * u * u * a[k] + 3.0 * u * u * t * b[k] + 3.0 * u * t * t * c[k] + t * t * t * d[k])
    })
}

/// Its sheet: the head's two curves, then the ragged hem.
fn sheet() -> Vec<[f32; 2]> {
    let mut q = vec![[292.0, 500.0]];
    q.extend(curve([292.0, 500.0], [292.0, 330.0], [392.0, 226.0], [516.0, 226.0]));
    q.extend(curve([516.0, 226.0], [648.0, 226.0], [736.0, 330.0], [736.0, 490.0]));
    q.extend([[742.0, 640.0], [812.0, 800.0], [700.0, 738.0], [664.0, 822.0], [594.0, 730.0], [532.0, 812.0]]);
    q.extend([[480.0, 722.0], [408.0, 786.0], [384.0, 700.0], [318.0, 742.0], [300.0, 620.0]]);
    q
}

const MASK: [[f32; 2]; 10] = [
    [514.0, 420.0],
    [470.0, 398.0],
    [214.0, 344.0],
    [312.0, 473.0],
    [435.0, 507.0],
    [514.0, 471.0],
    [593.0, 507.0],
    [716.0, 473.0],
    [814.0, 344.0],
    [558.0, 398.0],
];
const EYES: [[[f32; 2]; 3]; 2] = [[[318.0, 418.0], [471.0, 441.0], [422.0, 481.0]], [[710.0, 418.0], [557.0, 441.0], [606.0, 481.0]]];
/// The tear, from under the mask to the hem: its left side, and its right.
const TEAR: [[[f32; 2]; 4]; 2] =
    [[[640.0, 470.0], [530.0, 590.0], [610.0, 640.0], [505.0, 830.0]], [[720.0, 470.0], [600.0, 575.0], [690.0, 620.0], [560.0, 830.0]]];

/// Where the star in its hand is, and how large.
const HAND: [f32; 2] = [27.2, 22.6];
const STAR: f32 = 15.0;

/// From the icon's grid to the box, turned as the icon's ghost is.
fn boxed(q: &[[f32; 2]]) -> Vec<[f32; 2]> {
    turned(q, -9f32.to_radians(), 512.0, 512.0).iter().map(|p| [(p[0] - 212.0) * 0.05, (p[1] - 212.0) * 0.05]).collect()
}

fn put(shape: Shape, q: &[[f32; 2]], color: rune::Color) -> Shape {
    if q.len() < 3 { shape } else { shape.fill_path(&Path::new().polygon(q.to_vec()), color) }
}

/// The ghost in pose `p`, `k` times as large as in the status bar.
fn draw(pal: Palette, p: Pose, k: f32, shape: Shape) -> Shape {
    const FAR: f32 = 2000.0;
    let lean = (-7.0 * p.star).to_radians();
    let posed = |q: &[[f32; 2]]| -> Vec<[f32; 2]> { turned(&boxed(q), lean, 15.0, 28.0).iter().map(|p| p.map(|v| v * k)).collect() };
    let body = sheet();
    let mut sh = shape;
    // The red copy behind, which only a filled white sheet has.
    let shadow = 26.0 * (p.full * 2.0 - 1.0).max(0.0) * (1.0 - p.lost);
    if shadow > 0.5 {
        sh = put(sh, &posed(&moved(&body, shadow, shadow)), pal.primary_on_black);
    }
    sh = put(sh, &posed(&body), pal.white);
    if p.lost > 0.001 {
        // The wipe's edge leans, as a pressed button's does.
        let x = 960.0 - 820.0 * p.lost;
        let side = [[x + 60.0, -FAR], [FAR, -FAR], [FAR, FAR], [x - 60.0 - 0.06 * FAR, FAR]];
        let part = if p.lost > 0.99 { body.clone() } else { clip_convex(&body, &side) };
        sh = put(sh, &posed(&part), pal.wrong);
    }
    if p.full < 0.999 {
        // Thicker at the foot than at the head, as the icons' strokes are.
        let inside = moved(&inflate(&body, -40.0), -5.0, -8.0);
        let y = 880.0 - 700.0 * p.full;
        let above = [[-FAR, -FAR], [FAR, -FAR], [FAR, y - 0.12 * FAR], [-FAR, y + 0.12 * FAR]];
        sh = put(sh, &posed(&clip_convex(&inside, &above)), pal.black);
    }
    if p.tear > 0.01 {
        let [l, r] = TEAR;
        let side = |a: [f32; 2], b: [f32; 2]| [0, 1].map(|k| (a[k] + b[k]) / 2.0 + (a[k] - b[k]) / 2.0 * p.tear);
        let mut q: Vec<_> = (0..4).map(|i| side(l[i], r[i])).collect();
        q.extend((0..4).rev().map(|i| side(r[i], l[i])));
        sh = put(sh, &posed(&q), pal.black);
    }
    sh = put(sh, &posed(&inflate(&MASK, 11.0 + 5.0 * (1.0 - p.full))), pal.white);
    sh = put(sh, &posed(&MASK), pal.black);
    sh = EYES.iter().fold(sh, |sh, eye| put(sh, &posed(eye), pal.white));
    held(pal, p.star, k, sh)
}

/// The notices' warning star and its "!", `amount` of the way into the ghost's hand.
fn held(pal: Palette, amount: f32, k: f32, shape: Shape) -> Shape {
    // Large, he holds a smaller one, or there's more star than ghost.
    let size = STAR * amount * if k > 2.0 { 0.66 } else { 1.0 };
    if size < 0.5 {
        return shape;
    }
    let [star, bar, dot] = warning_parts();
    let set = |q: &[[f32; 2]]| -> Vec<[f32; 2]> { q.iter().map(|p| [0, 1].map(|i| (HAND[i] + (p[i] - 12.0) * size / 24.0) * k)).collect() };
    // No crumb of the hem shows between the star's points.
    let sh = put(shape, &circle(HAND[0] * k, HAND[1] * k, 6.8 * amount * k * size / STAR.max(size)), pal.black);
    let star = set(&star);
    let sh = put(sh, &inflate(&star, 1.3 * k), pal.black);
    // Large, yellow would be a third color over the whole sheet.
    let (paper, ink) = if k > 2.0 { (pal.white, pal.primary) } else { (pal.yellow, pal.black) };
    let sh = put(sh, &star, paper);
    put(put(sh, &set(&bar), ink), &set(&dot), ink)
}

/// The mark's slot: the ghost for a dot, and `rest` for the other marks.
pub fn block(pal: Palette, rest: DrawMark) -> DrawMark {
    Rc::new(move |ui, d| match d.mark {
        Mark::Dot => ghost(pal, ui, d),
        Mark::Icon { .. } => rest(ui, d),
    })
}

fn ghost(pal: Palette, ui: &Ui, d: &MarkData) -> El {
    let doing = Doing { tone: d.tone, still: ui.reduced_motion() };
    let moving = ui.moves::<Ghost>(d.key, |g| g.doing = doing);
    // On its way, it's drawn from its springs as it's painted, and the view isn't built for it.
    let drawing = if moving.borrow().on_its_way() {
        let now = moving.clone();
        ui.canvas_on_clock(|_| f64::INFINITY, move |_, _, shape| draw(pal, now.borrow().at, 1.0, shape))
    } else {
        canvas(draw(pal, moving.borrow().at, 1.0, Shape::new()))
    };
    let drawing = drawing.key("status-ghost").size(SIZE, SIZE).pin(Some(LEAD), Some(-RAISE), None, None);
    el().size(LEAD + SIZE, HEIGHT).instant_changes().inert().a11y_hidden().child(drawing)
}

/// The same ghost `size` large, in the pose of `tone`.
pub fn large(pal: Palette, ui: &Ui, key: &str, tone: Tone, size: f32) -> El {
    let doing = Doing { tone, still: ui.reduced_motion() };
    let moving = ui.moves::<Ghost>(&format!("{key}\u{0}ghost"), |g| g.doing = doing);
    let drawing = if moving.borrow().on_its_way() {
        let now = moving.clone();
        ui.canvas_on_clock(|_| f64::INFINITY, move |_, _, shape| draw(pal, now.borrow().at, size / SIZE, shape))
    } else {
        canvas(draw(pal, moving.borrow().at, size / SIZE, Shape::new()))
    };
    drawing.size(size, size).inert().a11y_hidden()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f64 = 1.0 / 60.0;

    /// Its pose after each of `frames` frames of `tone`.
    fn go(g: &mut Ghost, now: &mut f64, tone: Tone, frames: usize) -> Vec<Pose> {
        g.doing.tone = tone;
        let step = |_| {
            *now += FRAME;
            g.step(*now);
            g.at
        };
        (0..frames).map(step).collect()
    }

    /// Turned round midway, it goes on from where it is, with no jump, and lands on the pose it started in.
    #[test]
    fn turned_round_midway_it_goes_on_from_where_it_is() {
        for tone in [Tone::Warning, Tone::Muted, Tone::Error] {
            let (mut g, mut now) = (Ghost::default(), 0.0);
            let start = go(&mut g, &mut now, Tone::Good, 1)[0];
            let mut seen = go(&mut g, &mut now, tone, 6);
            assert!(seen[5] != start && g.glides.iter().any(|g| !g.rests()), "{tone:?}: midway");
            seen.extend(go(&mut g, &mut now, Tone::Good, 90));
            let parts = |p: &Pose| [p.full, p.lost, p.tear, p.star];
            for two in seen.windows(2) {
                let [a, b] = [parts(&two[0]), parts(&two[1])];
                assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.25), "{tone:?} jumps: {a:?} to {b:?}");
            }
            assert_eq!(seen.last(), Some(&start), "{tone:?}");
            assert!(g.glides.iter().all(Glide::rests), "{tone:?}");
        }
    }

    /// The state it opens in is there, with no way in.
    #[test]
    fn its_first_state_is_simply_there() {
        for tone in [Tone::Good, Tone::Warning, Tone::Muted, Tone::Error] {
            let mut g = Ghost::default();
            g.doing.tone = tone;
            assert!(!g.step(1.0), "{tone:?}");
            assert_eq!([g.at.full, g.at.lost, g.at.tear, g.at.star], Pose::of(tone), "{tone:?}");
        }
    }
}
