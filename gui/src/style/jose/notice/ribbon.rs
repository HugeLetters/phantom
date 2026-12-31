//! The second: the tape is a ribbon, and turns over: a twist runs along it, a star riding on it, and behind the twist is the ribbon's other side, the
//! night with a lemon hem. The notice is on that. The count is in a moon in eclipse. An error's stretch is torn along its foot.
//! A newer notice turns the ribbon round once more.

use rune::{Color, Shape};

use super::super::palette::{ERROR, LEMON, LEMON_GLOW, NIGHT, TAPE};
use super::super::shapes::{Outline, circle, ease, flat, glow, moved, noise, phase, wave};
use super::{GLASS, Kind, Stage, lit_star, snap, swell};

/// How long a twist is, and how far its two edges are out of step: its crease lies aslant.
const TWIST: f32 = 24.0;
const ASLANT: f32 = 6.0;
/// How long it takes to turn.
const TURNS: f32 = 0.5;

fn ramp(x: f32) -> f32 {
    ease(0.0, 1.0, x)
}

/// The ribbon: where it's turned.
struct Ribbon<'a> {
    s: &'a Stage,
    /// The middles of the two twists.
    at: [f32; 2],
    /// A whole turn that runs along it: its middle, and how far it reaches.
    again: Option<[f32; 2]>,
    /// How far it still flutters.
    loose: f32,
    /// How much of an error's tear is gone at its lower edge: all of it, or less where the paper's own cream shows.
    bite: f32,
}

impl<'a> Ribbon<'a> {
    fn of(s: &'a Stage) -> Ribbon<'a> {
        let from = s.from - 3.0;
        let runs = |secs: f32| 1.0 - (1.0 - (secs / TURNS).clamp(0.0, 1.0)).powf(2.4);
        let came = if s.turned { 1.0 } else { runs(s.open) } * (1.0 - ease(0.0, 0.9, s.gone));
        let till = from + (s.till + 9.0 - from) * came;
        let again = (s.turned && s.newest < TURNS).then(|| {
            // Between the twists: narrow as it starts, and as it ends.
            let [a, b] = [from + TWIST / 2.0, (till - TWIST / 2.0).max(from + TWIST)];
            let x = a + (b - a) * runs(s.newest);
            [x, (x - a).min(b - x).clamp(0.5, TWIST)]
        });
        let loose = (-4.5 * s.newest).exp() * 4.0 * ease(0.0, 0.08, s.newest) + 2.5 * s.gone * (1.0 - s.gone) * 4.0;
        Ribbon { s, at: [from, till], again, loose, bite: 1.0 }
    }

    /// Which side is up at `x`: 1 the tape's, -1 its back, and in between it's seen from its edge.
    fn side(&self, x: f32) -> f32 {
        let half = TWIST / 2.0;
        let mut turned = ramp((x - self.at[0] + half) / TWIST) - ramp((x - self.at[1] + half) / TWIST);
        if let Some([middle, reach]) = self.again {
            turned += 2.0 * (1.0 - ramp((x - middle + reach) / (2.0 * reach)));
        }
        (turned * std::f32::consts::PI).cos()
    }

    fn flutter(&self, x: f32) -> f32 {
        self.loose * (x * 0.045 - self.s.newest * 26.0).sin()
    }

    fn middle(&self, x: f32) -> f32 {
        (self.s.top(x) + self.s.foot(x)) / 2.0 + self.flutter(x)
    }

    /// How high it stands at `x`: narrower where it turns.
    fn half(&self, x: f32) -> f32 {
        (self.s.foot(x) - self.s.top(x)) / 2.0 * pinch(self.side(x))
    }

    /// How far its two edges are out of step at `x`: they turn one after the other, so the crease lies aslant.
    fn upper(&self, x: f32) -> [f32; 2] {
        [x + ASLANT * (1.0 - self.side(x).abs()), self.middle(x) - self.half(x)]
    }

    /// An error's back is torn along its foot.
    fn lower(&self, x: f32) -> [f32; 2] {
        let torn = if self.s.kind == Kind::Error { flat_back(self.side(x)) * self.bite * torn_off(x - self.at[0]) } else { 0.0 };
        [x - ASLANT * (1.0 - self.side(x).abs()), self.middle(x) + self.half(x) - torn]
    }

    /// Where it turns from one side to the other.
    fn creases(&self) -> Vec<f32> {
        let [from, till] = [self.at[0] - TWIST, self.at[1] + TWIST];
        let steps = ((till - from) / STEP).ceil().max(1.0) as usize;
        let xs = (0..steps).map(|k| from + STEP * k as f32).map(|x| [x, x + STEP]);
        xs.filter_map(|[a, b]| {
            let [p, q] = [self.side(a), self.side(b)];
            (p * q < 0.0).then(|| a + STEP * p / (p - q))
        })
        .collect()
    }

    /// Stretches of one side, between the creases: `back` its back.
    fn runs(&self, back: bool) -> Vec<Vec<f32>> {
        let mut ends = vec![self.at[0] - TWIST];
        ends.extend(self.creases());
        ends.push(self.at[1] + TWIST);
        let all = ends.windows(2).filter(|two| (self.side((two[0] + two[1]) / 2.0) < 0.0) == back);
        all.map(|two| stretch(two[0], two[1])).collect()
    }

    fn piece(&self, xs: &[f32]) -> Outline {
        xs.iter().map(|x| self.upper(*x)).chain(xs.iter().rev().map(|x| self.lower(*x))).collect()
    }

    /// Darker by its creases.
    fn shaded(&self, shape: Shape) -> Shape {
        self.creases().into_iter().fold(shape, |shape, at| creased(shape, |x| self.upper(x), |x| self.lower(x), at))
    }
}

fn stretch(from: f32, till: f32) -> Vec<f32> {
    let steps = ((till - from) / STEP).ceil().max(1.0) as usize;
    (0..=steps).map(|k| from + (till - from) * k as f32 / steps as f32).collect()
}

fn pinch(side: f32) -> f32 {
    0.66 + 0.34 * side.abs()
}

/// 1 where its back lies flat.
fn flat_back(side: f32) -> f32 {
    (-side - 0.6).max(0.0) / 0.4
}

/// The shade by the crease at `at`, in a few bands.
fn creased(shape: Shape, upper: impl Fn(f32) -> [f32; 2], lower: impl Fn(f32) -> [f32; 2], at: f32) -> Shape {
    [1.0, 2.5, 4.5, 7.0, 10.0].into_iter().fold(shape, |shape, off| {
        let xs = [at - off, at, at + off];
        let band: Outline = xs.iter().map(|x| upper(*x)).chain(xs.iter().rev().map(|x| lower(*x))).collect();
        shape.fill_gradient(band, flat(Color::srgb(0x0a1440).alpha(0.13)))
    })
}

const STEP: f32 = 3.0;

/// How deep a tear is at `x` along it: long bites, and small ones in them.
fn torn_off(x: f32) -> f32 {
    let at = |step: f32, seed: u32| {
        let k = (x / step).floor();
        let [a, b] = [0, 1].map(|next| noise((k as i32 + 500) as u32 * 7 + seed + next * 7));
        a + (b - a) * (x / step - k)
    };
    5.2 * at(13.0, 1).powi(2) + 1.8 * at(STEP, 2) - 0.6
}

pub fn under(s: &Stage, mut shape: Shape) -> Shape {
    let ribbon = Ribbon::of(s);
    let torn = s.kind == Kind::Error;
    let hem = Color::srgb(if torn { ERROR } else { LEMON });
    for xs in ribbon.runs(true) {
        let back = ribbon.piece(&xs);
        shape = shape.fill_gradient(moved(&back, 1.5, 3.5), flat(Color::srgb(0x020a2c).alpha(0.4)));
        if torn {
            let core = Ribbon { bite: 0.55, at: ribbon.at, again: ribbon.again, ..ribbon };
            shape = shape.fill_gradient(core.piece(&xs), flat(Color::srgb(TAPE)));
        }
        shape = shape.fill_gradient(back, flat(Color::srgb(GLASS).alpha(if torn { 1.0 } else { 0.94 })));
        let [from, till] = [xs[0], xs[xs.len() - 1]];
        for k in 0..((till - from) / 15.0) as u32 {
            let r = |n: u32| noise(k * 13 + n + 60);
            let x = from + 12.0 + (till - from - 24.0) * r(1);
            let shows = (0.4 + 0.3 * wave(s.t, 0.8 + r(3), 6.0 * r(4))) * (-ribbon.side(x)).max(0.0);
            let y = ribbon.middle(x) - 9.0 + 18.0 * r(2);
            shape = shape.fill_gradient(circle(x, y, 0.5 + 0.55 * r(5)), flat(Color::srgb(0xbfd4ff).alpha(shows)));
        }
        let hems = [xs.iter().map(|x| ribbon.upper(*x)).collect::<Vec<_>>(), xs.iter().map(|x| ribbon.lower(*x)).collect()];
        for edge in hems.into_iter().take(if torn { 1 } else { 2 }) {
            shape = shape.stroke(edge.clone(), 5.0, Color::srgb(if torn { ERROR } else { LEMON_GLOW }).alpha(0.16));
            shape = shape.stroke(edge, 1.8, hem);
        }
    }
    moon(s, shape)
}

/// The moon the count is in: dark, lit along its right side.
fn moon(s: &Stage, shape: Shape) -> Shape {
    let grown = if s.turned { swell(0.2, 0.3, 0.2, s.newest) } else { snap(0.32, 0.28, s.open) } * (1.0 - ease(0.0, 0.35, s.gone));
    if s.count.is_empty() || grown < 0.03 {
        return shape;
    }
    let at = s.badge();
    let r = (12.0 + 2.0 * (s.count.len() as f32 - 1.0)) * grown * (1.0 + 0.12 * s.over - 0.14 * s.held);
    let [lit, light] = if s.bad { [ERROR, 0xff2a3a] } else { [LEMON, LEMON_GLOW] };
    let disc = circle(at[0], at[1], r);
    let shape = glow(shape, &disc, 5.0, Color::srgb(light), 0.5).fill_gradient(disc, flat(Color::srgb(NIGHT)));
    let shape = phase(at, r, 0.17 + 0.02 * wave(s.t, 0.9, 0.0))
        .into_iter()
        .fold(shape, |shape, slice| shape.fill_gradient(slice, flat(Color::srgb(lit))));
    let mut ring = circle(at[0], at[1], r - 0.6);
    ring.push(ring[0]);
    shape.stroke(ring, 1.2, Color::srgb(lit))
}

pub fn over(s: &Stage, mut shape: Shape) -> Shape {
    let ribbon = Ribbon::of(s);
    let cream = Color::srgb(TAPE).alpha(0.9);
    let runs = ribbon.runs(false);
    let last = runs.len().saturating_sub(1);
    for (k, xs) in runs.iter().enumerate() {
        // The first goes on to the tape's left end, and the last to its right one.
        let mut upper: Outline = xs.iter().map(|x| ribbon.upper(*x)).collect();
        let mut lower: Outline = xs.iter().map(|x| ribbon.lower(*x)).collect();
        if k == 0 {
            let flat = |low: bool| {
                s.edge(super::TAPE_IN, ribbon.at[0] - TWIST - STEP, low).map(|[x, y]| [x, y + ribbon.flutter(x)]).collect::<Vec<_>>()
            };
            upper.splice(0..0, flat(false));
            lower.splice(0..0, flat(true));
        }
        if k == last {
            let end = s.w - super::TAPE_IN;
            let from = ribbon.at[1] + TWIST + STEP;
            let flat = |low: bool| s.edge(from, end - 10.0, low).map(|[x, y]| [x, y + ribbon.flutter(x)]).collect::<Vec<_>>();
            upper.extend(flat(false));
            upper.push([end, s.mid + s.lift(end, false) + ribbon.flutter(end)]);
            lower.extend(flat(true));
        }
        let mut piece = upper;
        piece.extend(lower.into_iter().rev());
        if k == 0 {
            let x = super::TAPE_IN;
            piece.push([x + 14.0, s.mid + s.lift(x, false) + ribbon.flutter(x)]);
        }
        shape = glow(shape, &piece, 6.0, Color::srgb(TAPE), 0.2).fill_gradient(piece, flat(cream));
    }
    shape = ribbon.shaded(shape);
    // A star where it turns, and one that rode along the twist.
    let left = 1.0 - ease(0.1, 0.7, s.gone);
    let first = if s.turned { 1.0 } else { snap(0.0, 0.22, s.open) } * left;
    let hit = if s.turned { swell(TURNS - 0.1, 0.3, 0.35, s.newest) } else { swell(TURNS - 0.08, 0.32, 0.4, s.open) };
    for (x, r, turn) in [(ribbon.at[0], 5.0 * first, 0.3), (ribbon.at[1], 8.5 * hit * first, 0.022 * ribbon.at[1])] {
        if r > 0.4 {
            shape = lit_star(shape, [x, ribbon.middle(x)], r, turn + 0.1 * wave(s.t, 0.8, x), true);
        }
    }
    if let Some([x, reach]) = ribbon.again {
        shape = lit_star(shape, [x, ribbon.middle(x)], 7.0 * (reach / TWIST).min(1.0), 0.05 * x, true);
    }
    shape
}

/// Under a field: a length of the same ribbon unrolls from the left. Its ends turn over, so that they show the tape's cream.
pub fn note([w, h]: [f32; 2], t: f64, secs: f32, mut shape: Shape) -> Shape {
    let out = 1.0 - (1.0 - (secs / 0.42).clamp(0.0, 1.0)).powf(2.4);
    let loose = (-5.0 * secs).exp() * 5.0;
    /// How much of each end is the tape's side.
    const END: f32 = 24.0;
    let left = -30.0;
    let till = left + ((w + 60.0) * out).max(2.0 * END + 4.0);
    let creases = [left + END, till - END];
    let middle = |x: f32| h / 2.0 + 0.5 + wave(t, 1.3, x * 0.012) * 0.8 + loose * (x * 0.05 - secs * 24.0).sin();
    let side = |x: f32| {
        let turned = ramp((x - creases[0]) / TWIST + 0.5) - ramp((x - creases[1]) / TWIST + 0.5);
        (turned * std::f32::consts::PI).cos()
    };
    let half = |x: f32| (h / 2.0 + 4.0) * pinch(side(x));
    let upper = |x: f32| [x + ASLANT * (1.0 - side(x).abs()), middle(x) - half(x)];
    // Its back is torn along the foot, and the paper's own cream shows in the tear.
    let lower =
        |x: f32, bite: f32| [x - ASLANT * (1.0 - side(x).abs()), middle(x) + half(x) - flat_back(side(x)) * bite * torn_off(x - left)];
    let piece =
        |xs: &[f32], bite: f32| -> Outline { xs.iter().map(|x| upper(*x)).chain(xs.iter().rev().map(|x| lower(*x, bite))).collect() };
    // The ends are cut to a swallowtail.
    let mut ends = [piece(&stretch(left, creases[0]), 0.0), piece(&stretch(creases[1], till), 0.0)];
    ends[0].push([left + 7.0, middle(left)]);
    let at = ends[1].len() / 2;
    ends[1].insert(at, [till - 7.0, middle(till)]);
    let xs = stretch(creases[0], creases[1]);
    let back = piece(&xs, 1.0);
    for each in [&ends[0], &ends[1], &back] {
        shape = shape.fill_gradient(moved(each, 2.0, 5.0), flat(Color::BLACK.alpha(0.35)));
    }
    for end in ends {
        shape = shape.fill_gradient(end, flat(Color::srgb(TAPE)));
    }
    shape = shape.fill_gradient(piece(&xs, 0.5), flat(Color::srgb(TAPE))).fill_gradient(back, flat(Color::srgb(GLASS)));
    for k in 0..12u32 {
        let r = |n: u32| noise(k * 11 + n + 700);
        let x = creases[0] + 12.0 + (creases[1] - creases[0] - 24.0) * r(1);
        let shows = (0.4 + 0.3 * wave(t, 0.8 + r(3), 6.0 * r(4))) * (-side(x)).max(0.0);
        shape = shape.fill_gradient(circle(x, h * r(2), 0.5 + 0.5 * r(5)), flat(Color::srgb(0xbfd4ff).alpha(shows)));
    }
    let hem: Vec<_> = xs.iter().map(|x| upper(*x)).collect();
    shape = shape.stroke(hem.clone(), 5.0, Color::srgb(ERROR).alpha(0.18)).stroke(hem, 1.8, Color::srgb(ERROR));
    for (x, r) in [(creases[0], 5.5), (creases[1], 7.5)] {
        shape = creased(shape, upper, |x| lower(x, 1.0), x);
        shape = lit_star(shape, [x, middle(x)], r * swell(0.36, 0.3, 0.4, secs), 0.03 * x, true);
    }
    shape
}
