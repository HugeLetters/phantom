//! The foam of one opening of a modal in Full Moon: every ball and bubble of it, made from a seed, the panel's size, the
//! room round it and where its buttons and words are, and where each is at a time. It draws nothing and reads no clock:
//! that's [`super::opening`]'s. The numbers are those of the mockup it was approved as.
//!
//! Lengths are points from the panel's top left corner before it tilts, times are milliseconds after it hits the water.
//! The same seed and sizes always make the same foam. All of it is in `f64`, as the mockup's is, so the two agree to the
//! last ball.

use std::collections::HashMap;

/// The mockup's own round.
#[allow(clippy::approx_constant)]
const TAU: f64 = 6.2832;
/// And its degrees in a radian.
const DEGREES: f64 = 57.2958;

/// Throws for the place of one lump.
const TRIES: u32 = 64;
/// The free edge between two lumps in front: this, and this much of their half widths; and at most so much more.
const SLIT: [f64; 2] = [8.0, 0.52];
const SPREAD: f64 = 104.0;
/// How far a lump may drift under a button.
const EDGE: f64 = 6.0;
/// The half widths of a small, a middle and a big lump, and how many are small, and small or middle.
const WIDTHS: [[f64; 2]; 3] = [[12.0, 17.0], [23.0, 30.0], [35.0, 41.0]];
const MIX: [f64; 2] = [0.32, 0.62];
/// How much neighbors differ at least.
const BAND: f64 = 0.28;
/// A hole wider than this is filled with looser rules.
const WIDE: f64 = 195.0;
/// When a lump lets go, and how far from its neighbor.
const LETS_GO: [f64; 2] = [106.0, 168.0];
const LETS_GO_APART: f64 = 18.0;
/// How clear of the default button a lump in front stays, and how much of another's width it may stand under.
const DEFAULT_ROOM: f64 = 9.0;
const BUTTON_SHARE: f64 = 0.46;
/// The most balls and bubbles there are.
pub const MOST: usize = 1100;
/// When the row of buttons, the title and all of it are clear: from when, and how long it takes.
const CLEAR_ROW: [f64; 2] = [300.0, 62.0];
const CLEAR_TITLE: [f64; 2] = [395.0, 70.0];
const GONE: [f64; 2] = [655.0, 70.0];
const READ: [f64; 2] = [306.0, 62.0];
/// How the foam lives longer than it takes to burst: how long the lumps take to open, how much of its speed one keeps
/// once it floats and when that is after it let go, how far its pieces drift apart, and how much later the last is gone.
const OPENS: f64 = 300.0;
const KEEPS: f64 = 0.6;
const SLOWS: f64 = 95.0;
const APART: f64 = 1.1;
const LATER: f64 = 330.0;
const LOW: f64 = OPENS * 0.8;
/// After this there's none of it.
pub const OVER: f64 = 740.0 + LATER;

/// A box: from where, and how large.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// What an opening is made for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Room {
    /// The panel's size, and how far it dips after the hit.
    pub w: f64,
    pub h: f64,
    pub sink: f64,
    /// From the panel's foot to the window's, and the narrower gap beside it.
    pub below: f64,
    pub side: f64,
    /// The button Return presses, and the row's others.
    pub default: Option<Place>,
    pub others: Vec<Place>,
    /// All else there is to read or press in it.
    pub words: Vec<Place>,
}

/// The panel's tilt in degrees, and its dip.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub tilt: f64,
    pub dip: f64,
}

/// Where a ball is, how large, and how far it has opened: 0 white foam, 1 a clear bubble.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct At {
    pub x: f64,
    pub y: f64,
    pub r: f64,
    pub open: f64,
}

/// What of the panel something burst out of.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum From {
    #[default]
    Top,
    Left,
    Right,
    Below,
}

impl From {
    /// Which way is out, across; 0 for up and down.
    fn out(self) -> f64 {
        match self {
            From::Right => 1.0,
            From::Left => -1.0,
            From::Top | From::Below => 0.0,
        }
    }

    fn is_side(self) -> bool {
        self.out() != 0.0
    }
}

/// How a ball's lump moves.
#[derive(Clone, Copy, Debug, Default)]
struct Lump {
    /// Which it is.
    sway: u32,
    from: From,
    /// In front of the panel.
    front: bool,
    speed: f64,
    /// When it lets go, and when its balls part.
    lets_go: f64,
    parts: f64,
    x: f64,
    y: f64,
    /// How far it's pulled down.
    down: f64,
    b: f64,
    by: f64,
    cx: f64,
    lap: f64,
    px: f64,
    py: f64,
    swirl: f64,
}

/// A ball of foam, which opens to a clear bubble or bursts.
#[derive(Clone, Debug, Default)]
pub struct Ball {
    pub seed: u32,
    lump: Lump,
    ox: f64,
    oy: f64,
    pub r: f64,
    /// A head, and not one of the smaller ones round it.
    pub main: bool,
    /// Drawn a shade darker.
    pub far: bool,
    opens: f64,
    bursts: bool,
    bubble: f64,
    end: f64,
    vb: f64,
    dx: f64,
    sw: f64,
    /// How its cell drifts from the lump, from when; when it slows down, and what of its speed goes.
    cell: [f64; 2],
    drifts: f64,
    slows: f64,
    keeps: f64,
    hold: f64,
    /// When it would have opened and been gone, had its lump opened at once.
    at_first: [f64; 2],
    /// When it has shrunk away over something to read.
    cut: Option<f64>,
}

impl Ball {
    pub fn front(&self) -> bool {
        self.lump.front
    }

    pub fn lets_go(&self) -> f64 {
        self.lump.lets_go
    }
}

/// A drop of the splash thrown out of the sides.
#[derive(Clone, Debug, Default)]
pub struct Drop {
    pub ball: Ball,
    thin: f64,
    x: f64,
    y: f64,
    c: f64,
    n: f64,
    reach: f64,
    lean: f64,
    u: f64,
    speed: f64,
    lets_go: f64,
}

/// A clear bubble left behind under the panel.
#[derive(Clone, Debug, Default)]
pub struct Left {
    pub seed: u32,
    x: f64,
    y: f64,
    r: f64,
    born: f64,
    speed: f64,
    end: f64,
    drift: f64,
    sw: f64,
}

/// A clear bubble out of the sides and the top, or one that crosses the panel, for so far.
#[derive(Clone, Debug, Default)]
pub struct Ring {
    pub seed: u32,
    from: From,
    crosses: Option<f64>,
    x: f64,
    y: f64,
    r: f64,
    down: f64,
    b: f64,
    by: f64,
    lets_go: f64,
    speed: f64,
    end: f64,
    pub front: bool,
    late: bool,
    swirl: f64,
    sw: f64,
}

#[derive(Debug, Default)]
pub struct Foam {
    room: Room,
    tall: f64,
    buttons: Vec<Place>,
    pub balls: Vec<Ball>,
    pub drops: Vec<Drop>,
    pub trail: Vec<Left>,
    pub rings: Vec<Ring>,
}

fn lerp(a: f64, b: f64, x: f64) -> f64 {
    a + (b - a) * x
}

pub fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// How far something goes in `s` that takes `c` to be quick.
fn run(s: f64, c: f64) -> f64 {
    if s <= 0.0 { 0.0 } else { s - c * (1.0 - (-s / c).exp()) }
}

/// The only chance there is: 0 to 1, always the same for the same three.
pub fn chance(seed: u32, a: u32, b: u32) -> f64 {
    let one = |x: u32, by: u32| x.wrapping_mul(by);
    let h = one(seed ^ 0x5bd1_e995, 0x9e37_79b1) ^ one(a.wrapping_add(1), 0x85eb_ca6b) ^ one(b.wrapping_add(1), 0xc2b2_ae35);
    let h = one(h ^ (h >> 15), 0x2c1b_3ce7);
    let h = one(h ^ (h >> 12), 0x297a_2d39);
    f64::from(h ^ (h >> 15)) / 4_294_967_296.0
}

/// Between `lo` and `hi`, and never within `band` of the one before, `prev`, if there's one (0: none).
fn apart(x: f64, lo: f64, hi: f64, prev: f64, band: f64) -> f64 {
    if prev == 0.0 {
        return lerp(lo, hi, x);
    }
    let within = |v: f64| v.min(hi).max(lo);
    let (a, b) = (within(prev * (1.0 - band)), within(prev * (1.0 + band)));
    let v = lo + x * (hi - lo - (b - a));
    if v < a { v } else { v + (b - a) }
}

/// A lump along the panel's foot: its middle, half its width, and how deep it hangs.
#[derive(Clone, Copy, Default)]
struct Hangs {
    c: f64,
    hw: f64,
    speed: f64,
    lets_go: f64,
    front: bool,
    lap: f64,
    deep: f64,
}

/// Those along the foot, from right to left. Both corners always have one in front; what's between two in front is filled
/// from behind. A throw counts only if it keeps every rule, and if the row could end there too: then no later step can
/// break one.
#[allow(clippy::many_single_char_names)] // The mockup's, to be read beside it.
fn along_the_foot(seed: u32, w: f64, default: Option<Place>, others: &[Place]) -> Vec<Hangs> {
    let r = |a, b| chance(seed, a, b);
    let first = Hangs {
        c: w + lerp(10.0, 26.0, r(1, 1)),
        hw: lerp(36.0, 44.0, r(1, 2)),
        speed: lerp(1.02, 1.14, r(1, 3)),
        lets_go: lerp(128.0, 150.0, r(1, 4)),
        front: true,
        lap: 6.0,
        deep: lerp(1.05, 1.18, r(1, 5)),
    };
    let mut end = Hangs {
        c: -lerp(6.0, 20.0, r(2, 1)),
        hw: lerp(19.0, 26.0, r(2, 2)),
        speed: lerp(1.0, 1.1, r(2, 3)),
        lets_go: 0.0,
        front: true,
        lap: 6.0,
        deep: lerp(0.42, 0.56, r(2, 5)),
    };
    let share = |c: f64, hw: f64, b: &Place| ((c + hw + EDGE).min(b.x + b.w) - (c - hw - EDGE).max(b.x)).max(0.0) / b.w.max(1.0);
    let mut used: Vec<f64> = others.iter().map(|b| share(end.c, end.hw, b)).collect();
    let slit = |x: f64| x + SLIT[0] + SLIT[1] * x;
    let (mut front, mut g) = (vec![first], 0.0);
    for i in 3..30 {
        let p = front[front.len() - 1];
        let mut best: Option<(f64, f64, f64)> = None;
        for k in 0..TRIES * 3 {
            if k >= TRIES && (best.is_some() || p.c - end.c < WIDE) {
                break;
            }
            let ease = [1.0, 0.75, 0.5][(k / TRIES) as usize];
            let far = |a: f64, b: f64| (a / b).ln().abs() >= BAND * ease;
            let q = |j: u32| chance(seed, 200 * i + k, 10 + j);
            let z = WIDTHS[if q(0) < MIX[0] { 0 } else { usize::from(q(0) >= MIX[1]) + 1 }];
            let hw = lerp(z[0], z[1], q(1));
            let lo = slit(p.hw + hw);
            let mut c = p.c - apart(q(2), lo, lo + SPREAD, g, BAND * ease);
            // Never on the default button: one that lands there goes on to the far side of it.
            if let Some(b) = default
                && c + hw > b.x - DEFAULT_ROOM
                && c - hw < b.x + b.w + DEFAULT_ROOM
            {
                c = c.min(b.x - DEFAULT_ROOM - hw - 96.0 * q(3));
            }
            let (gap, rest) = (p.c - c, c - end.c);
            let breaks = rest < slit(hw + end.hw)
                || !far(hw, p.hw)
                || (g != 0.0 && !far(gap, g))
                || !far(gap, rest)
                || (rest < WIDE && !far(hw, end.hw))
                || others.iter().zip(&used).any(|(b, used)| {
                    let q = share(c, hw, b);
                    q > 0.0 && used + q > BUTTON_SHARE + 0.1 * (1.0 - ease)
                });
            if breaks {
                continue;
            }
            // Big ones rather to the right.
            let cost = 0.5 * q(4) + (gap - 165.0).max(0.0) * 0.02 + if hw < 20.0 { 0.12 } else { 0.25 * (1.0 - c / w) };
            if best.is_none_or(|(least, ..)| cost < least) {
                best = Some((cost, c, hw));
            }
        }
        let Some((_, c, hw)) = best else { break };
        let (u, big) = (c / w, hw / 38.0);
        others.iter().zip(&mut used).for_each(|(b, used)| *used += share(c, hw, b));
        g = p.c - c;
        front.push(Hangs {
            c,
            hw,
            speed: lerp(1.14, 1.5, r(i, 31)),
            lets_go: apart(r(i, 30), LETS_GO[0], LETS_GO[1], p.lets_go, LETS_GO_APART / p.lets_go),
            front: true,
            lap: lerp(5.0, 20.0, r(i, 32)) + 12.0 * big,
            deep: (0.8 + 0.42 * big) * lerp(0.9, 1.08, u),
        });
    }
    let p = front[front.len() - 1].lets_go;
    end.lets_go = apart(r(2, 4), 118.0, 164.0, p, LETS_GO_APART / p);
    front.push(end);
    let mut all = front.clone();
    for (i, two) in (0u32..).zip(front.windows(2)) {
        let a = two[1].c + two[1].hw * 0.8;
        let len = two[0].c - two[0].hw * 0.8 - a;
        if len < 16.0 {
            continue;
        }
        let n = (len / 64.0).round().max(1.0) as u32;
        let mut wide: Vec<f64> = Vec::new();
        for j in 0..n {
            wide.push(apart(r(40 + i * 8 + j, 33), 0.62, 1.4, wide.last().copied().unwrap_or(0.0), 0.25));
        }
        let (sum, mut x) = (wide.iter().sum::<f64>(), a);
        for (j, wide) in (0..n).zip(wide) {
            let part = len * wide / sum;
            let (c, k) = (x + part / 2.0, 40 + i * 8 + j);
            x += part;
            all.push(Hangs {
                c,
                hw: (part * 0.58).max(15.0),
                speed: lerp(0.9, 0.98, r(k, 34)),
                lets_go: lerp(140.0, 164.0, r(k, 35)),
                front: false,
                lap: lerp(3.0, 7.0, r(k, 36)),
                deep: lerp(0.38, 0.78, smooth((c / w - 0.5) / 0.4)) * lerp(0.82, 1.15, r(k, 37)),
            });
        }
    }
    all.sort_by(|a, b| b.c.total_cmp(&a.c));
    all
}

/// A lump at a side or along the top.
struct Heap {
    x: f64,
    y: f64,
    r: f64,
    down: f64,
    from: From,
    heads: u32,
    front: bool,
    opens: f64,
    speed: f64,
    lap: f64,
}

/// Those up one side from its lower corner: fewer and smaller at the left.
fn up_a_side(seed: u32, w: f64, h: f64, from: From, tall: f64, default: Option<Place>) -> Vec<Heap> {
    let r = |a, b| chance(seed, a, b);
    let right = from == From::Right;
    let id = if right { 300 } else { 400 };
    let thin = if right { 1.0 } else { 0.76 };
    let room = default.map_or(60.0, |b| h - b.y + 16.0);
    let mut all = Vec::new();
    let mut add = |x: f64, y: f64, size: f64, front: bool, lap: f64, k: u32| {
        let lap = if y < 170.0 { lap.min((x - size * 1.3 + 20.0).max(0.0)) } else { lap };
        let u = (y / h).clamp(0.0, 1.0);
        let down = lerp(54.0, 66.0, r(k, 40)) + 0.26 * (h - y - 60.0).max(0.0) * lerp(0.8, 1.1, r(k, 41));
        all.push(Heap {
            x: if right { w + x } else { -x },
            y,
            r: size,
            down: down.min(150.0),
            from,
            heads: (size * 0.36).round().max(4.0) as u32,
            front,
            opens: lerp(190.0, 250.0, u) + 14.0 * r(k, 42) - if right { 0.0 } else { 16.0 },
            speed: lerp(0.96, 1.1, r(k, 43)) + 0.16 * tall + if front { 0.1 + 0.08 * tall } else { 0.0 },
            lap,
        });
    };
    if right {
        add(lerp(6.0, 12.0, r(id, 1)), h - lerp(2.0, 10.0, r(id, 2)), lerp(20.0, 23.0, r(id, 3)), false, 0.0, id);
        add(lerp(32.0, 42.0, r(id, 4)), h + lerp(-4.0, 8.0, r(id, 5)), lerp(17.0, 21.0, r(id, 6)), false, 0.0, id + 1);
    } else {
        add(lerp(5.0, 12.0, r(id, 1)), h - lerp(6.0, 16.0, r(id, 2)), lerp(14.0, 18.0, r(id, 3)), false, 0.0, id);
    }
    let (mut y, mut gap, mut size, mut out, mut last) = (h - 6.0, 0.0, 0.0, 0.0, 1e9);
    for i in 0..20 {
        let k = id + 10 + i;
        gap = apart(r(k, 44), lerp(24.0, 44.0, tall) / thin, lerp(52.0, 100.0, tall) / thin, gap, BAND);
        y -= gap;
        if y < h * 0.03 {
            break;
        }
        size = apart(r(k, 45), 11.0, 24.0, size, BAND) * thin;
        out = apart(r(k, 46), 3.0, if right { 44.0 } else { 26.0 }, out, 0.4);
        // Some of the bigger ones lap over the panel: beside the buttons only a little, at the left only above them.
        let front = last - y > 95.0
            && size > if right { 14.0 } else { 12.0 }
            && (r(k, 47) < 0.62 || (right && i == 0))
            && (right || y < h - room - 60.0);
        if front {
            out = out.min(18.0);
            last = y;
        }
        let lap = if !front {
            0.0
        } else if y > h - room - 40.0 {
            14.0
        } else {
            lerp(20.0, 34.0, r(k, 48))
        };
        add(out, y, size, front, lap, k);
        size /= thin;
    }
    all
}

/// Those along the top, from right to left, wider apart and smaller as it goes.
fn along_the_top(seed: u32, w: f64) -> Vec<Heap> {
    let r = |a, b| chance(seed, a, b);
    let (mut x, mut gap, mut size) = (w - lerp(8.0, 30.0, r(500, 1)), 0.0, 0.0);
    let mut all = Vec::new();
    for k in 510..570 {
        if x <= 0.0 {
            break;
        }
        let u = x / w;
        size = apart(r(k, 50), 7.0, 26.0, size, BAND);
        let r0 = size * lerp(0.68, 1.0, smooth(u * 1.2));
        all.push(Heap {
            x,
            y: -lerp(1.0, 5.0, r(k, 51)),
            r: r0,
            down: 40.0 + r0 * 1.22,
            from: From::Top,
            heads: (r0 * 0.3).round().max(2.0) as u32,
            front: false,
            opens: lerp(130.0, 150.0, r(k, 52)) + 40.0 * smooth((u - 0.7) / 0.2),
            speed: lerp(0.94, 1.02, r(k, 53)),
            lap: 0.0,
        });
        gap = apart(r(k, 54), 32.0, 88.0 + 56.0 * (1.0 - u), gap, BAND);
        x -= gap;
    }
    all
}

impl Foam {
    /// The foam of the opening that `seed` makes in `room`.
    pub fn new(seed: u32, room: Room) -> Foam {
        let Room { w, h, sink, .. } = room;
        let tall = ((h - 150.0) / 330.0).clamp(0.0, 1.0);
        let buttons: Vec<_> = room.default.into_iter().chain(room.others.iter().copied()).collect();
        let mut foam = Foam { tall, buttons, ..Foam::default() };
        let foot = along_the_foot(seed, w, room.default, &room.others);
        let mut heaps = up_a_side(seed, w, h, From::Right, tall, room.default);
        heaps.extend(up_a_side(seed, w, h, From::Left, tall, room.default));
        heaps.extend(along_the_top(seed, w));
        let deepest = 56.0 + 14.0 * ((room.below - 20.0) / 70.0).clamp(0.0, 1.0);
        foam.under(seed, [w, h, sink], &foot, deepest);
        for (g, heap) in (0..).zip(&heaps) {
            foam.heap(seed, w, g, heap);
        }
        foam.crossing(seed, [w, h], room.default);
        foam.splash(seed, [w, h], room.side);
        foam.left_behind(seed, [w, h, sink], &foot, deepest);
        foam.room = room;
        foam.no_more_than_most();
        foam.lives_longer(seed);
        foam
    }

    fn ball(&mut self, seed: u32, ball: Ball) {
        let r = |b| chance(seed, ball.seed, b);
        self.balls.push(Ball { vb: -0.04 + 0.5 * r(65), dx: (r(66) - 0.5) * 34.0, sw: r(68) * TAU, main: true, ..ball });
    }

    /// What hangs under the panel, in front and behind.
    fn under(&mut self, seed: u32, [w, h, sink]: [f64; 3], foot: &[Hangs], deepest: f64) {
        let mut n = 0;
        for (g, &Hangs { c, hw, speed, lets_go, front, lap, deep }) in (0..).zip(foot) {
            let many = ((2.0 * hw / if front { 11.0 } else { 12.5 }).round() as u32 + 1).max(3);
            for i in 0..many {
                let e = f64::from(i) / f64::from(many - 1) * 2.0 - 1.0;
                let (x, bow) = (c + e * hw, 1.0 - 0.55 * e * e);
                n += 1;
                let d = deepest * deep * bow * (0.86 + 0.28 * chance(seed, n, 81));
                let k = (((d + lap * bow) / 12.0).round() as u32 + 1).max(2);
                for j in 0..k {
                    let (f, s) = (f64::from(j) / f64::from(k - 1), 5000 + n * 17 + j);
                    let r = |b| chance(seed, s, b);
                    let size = (6.4 + 13.5 * r(82).powf(1.5) * (0.45 + 0.55 * deep)) * (1.0 - 0.34 * f * r(83)) * (1.0 - 0.18 * e.abs())
                        + if j > 0 { 0.0 } else { 2.5 };
                    let opens = lets_go
                        + if front {
                            52.0 + 112.0 * r(85) - 22.0 * f + 26.0 * self.tall * r(79)
                        } else {
                            30.0 + 96.0 * r(85) * (1.0 - 0.25 * f)
                        };
                    let far = r(84) < 0.42;
                    let dies = if front { 0.36 } else { 0.42 } + if far { 0.12 } else { 0.0 } + if front { 0.16 * f } else { 0.0 };
                    let lives = if front { 150.0 + 40.0 * self.tall + 200.0 * r(89) } else { 200.0 + 230.0 * r(89) };
                    let lump = Lump {
                        sway: g,
                        from: From::Below,
                        front,
                        speed: speed * (1.0 - if front { 0.15 } else { 0.28 } * f) * (0.96 + 0.1 * r(86)),
                        lets_go: lets_go + 12.0 * (1.0 - f) + 8.0 * r(90),
                        parts: lets_go + 18.0 * r(95) - 10.0,
                        x: x + 7.0 * (r(91) - 0.5),
                        y: h - lap * bow * (0.75 + 0.5 * chance(seed, n, 78)) + 4.0 + f * (12.0 + d * 0.42 + lap * bow),
                        down: sink - 1.0 + d * (0.12 + 0.5 * f) + 5.0 * (r(93) - 0.5),
                        b: 2.8,
                        cx: x,
                        px: -e * hw * 0.22 + (r(94) - 0.5) * if front { 22.0 } else { 12.0 },
                        py: -4.0 + 10.0 * f,
                        ..Lump::default()
                    };
                    let bubble = (1.6 + size * (0.18 + 0.6 * r(88).powf(1.6))).min(if front { 10.5 } else { 11.0 });
                    let end = (opens + lives).min(706.0);
                    self.ball(seed, Ball { seed: s, lump, r: size, far, opens, bursts: r(87) < dies, bubble, end, ..Ball::default() });
                }
            }
        }
        // A shallow row joins the lumps until they tear off: a step is at most 1.35 of a ball, so they always overlap.
        let (mut x, mut s) = (-0.05 * w, 20_000);
        while x < w + 30.0 {
            let r = |b| chance(seed, s, b);
            let size = 7.0 + 8.0 * r(82).powf(1.6);
            let opens = 150.0 + 70.0 * r(85);
            let lump = Lump {
                sway: 40,
                from: From::Below,
                speed: 0.86 + 0.2 * r(86),
                lets_go: 118.0 + 26.0 * r(90),
                parts: 120.0,
                x,
                y: h + 2.0 + 7.0 * r(92),
                down: sink + 14.0 * r(93),
                b: 2.8,
                cx: x,
                px: (r(94) - 0.5) * 26.0,
                ..Lump::default()
            };
            let (bubble, end) = (2.0 + size * 0.45 * r(88), opens + 170.0 + 190.0 * r(89));
            let (far, bursts) = (r(84) < 0.5, r(87) < 0.6);
            self.ball(seed, Ball { seed: s, lump, r: size, far, opens, bursts, bubble, end, ..Ball::default() });
            x += size * (1.0 + 0.35 * r(91));
            s += 1;
        }
        for i in 0..(w / 35.0).round() as u32 {
            let s = 21_000 + i;
            let r = |b| chance(seed, s, b);
            let u = -0.03 + 1.09 * r(100).powf(0.72);
            let (size, opens) = (1.8 + 5.2 * r(101).powf(1.7), 150.0 + 150.0 * r(103));
            let lump = Lump {
                sway: 41 + i,
                from: From::Below,
                speed: 0.62 + 0.4 * r(106),
                lets_go: 112.0 + 34.0 * r(107),
                parts: 160.0,
                x: u * w,
                y: h + 8.0,
                down: sink + 2.0 + deepest * 0.7 + 20.0 * r(102),
                b: 2.8,
                cx: u * w,
                ..Lump::default()
            };
            let (bubble, end) = (size * 0.95, opens + 190.0 + 170.0 * r(105));
            self.ball(seed, Ball { seed: s, lump, r: size, opens, bursts: r(104) < 0.3, bubble, end, ..Ball::default() });
        }
    }

    /// The `g`th heap at the sides and the top: a few heads, each one ball with smaller ones round it, and the clear bubbles
    /// that come out of it.
    fn heap(&mut self, seed: u32, w: f64, g: u32, heap: &Heap) {
        let &Heap { x, y, r: size, down, from, heads, front, opens, speed, lap } = heap;
        let (side, tall) = (from.is_side(), self.tall);
        let lets_go = 112.0 + if front { 22.0 } else { 12.0 } * chance(seed, 600 + g, 60);
        let swirl = 0.5 + 0.8 * chance(seed, 600 + g, 15);
        let trails = 1.0 - if side { 0.5 } else { 0.3 };
        for j in 0..heads {
            let (s, v) = (30_000 + g * 64 + j, f64::from(j) / f64::from(heads - 1));
            let c = |b| chance(seed, s, b);
            let r = size * (1.0 - 0.5 * v) * (0.62 + 0.5 * c(7));
            let b = 3.0 + size * 0.45 * c(9);
            let [px, py] = [[-1.0, 0.5], [1.0, -0.2], [0.25, -1.0]][j as usize % 3];
            let lump = Lump {
                sway: 60 + g,
                from,
                front,
                speed,
                swirl,
                lets_go: lets_go + 10.0 * (1.0 - v),
                lap: lap * (0.5 + c(59)),
                x: x + size * (c(4) - 0.5) * if side { 1.5 } else { 2.1 },
                y: y + size * (c(5) - 0.5) * if side { 1.9 } else { 0.7 },
                down: down * (1.0 - (1.0 - trails) * v) * (0.92 + 0.16 * c(8)),
                b,
                by: if side { (c(14) - 0.6) * b } else { -b },
                cx: x,
                px: px * (9.0 + size * 0.42) * (0.7 + 0.6 * chance(seed, 700 + g * 3 + j % 3, 61)),
                py: py * (6.0 + size * 0.45),
                parts: opens - 52.0,
            };
            let q = 100_000 + s * 8;
            let mut add = |ox: f64, oy: f64, r: f64, s: u32, main: bool| {
                let c = |b| chance(seed, s, b);
                let u = c(62);
                let opens = opens
                    + if main { 22.0 + 54.0 * u + if j > 0 { 0.0 } else { 20.0 } } else { -28.0 + 66.0 * u }
                    + if side { 0.0 } else { 20.0 * u };
                let dies = match (side, main) {
                    (true, true) => 0.14,
                    (true, false) => 0.36,
                    _ => lerp(0.82, 0.35, smooth((x / w - 0.55) / 0.3)),
                };
                self.balls.push(Ball {
                    seed: s,
                    lump,
                    ox,
                    oy,
                    r,
                    main,
                    far: side && if front { c(84) < 0.42 } else { g.is_multiple_of(2) },
                    opens,
                    bursts: c(64) < dies,
                    bubble: (r * if main { 0.52 + 0.2 * c(63) } else { 0.62 + 0.22 * c(63) }).min(if front { 11.0 } else { 10.0 }),
                    end: (opens + 200.0 + 220.0 * c(67)).min(690.0),
                    vb: -0.06 + 0.46 * c(65),
                    dx: (c(66) - 0.5) * 36.0,
                    sw: c(68) * TAU,
                    ..Ball::default()
                });
            };
            let a = chance(seed, q, 41) * TAU;
            if r < 17.0 {
                add(0.0, 0.0, r * 0.92, q, true);
                add(a.cos() * r * 0.85, a.sin() * r * 0.6, r * 0.62, q + 1, false);
                add((a + 2.3).cos() * r * 0.9, (a + 2.3).sin() * r * 0.7, r * 0.42, q + 2, false);
            } else {
                add(0.0, 0.0, r, q, true);
                for i in 0..7 {
                    let a = (f64::from(i) + chance(seed, q, i + 40) * 0.8) / 7.0 * TAU;
                    let z = r * (0.32 + 0.3 * chance(seed, q, i + 20));
                    add(a.cos() * r * 0.82, a.sin() * r * 0.82, z, q + i + 1, false);
                }
            }
        }
        for j in 0..(size * if side { lerp(0.44, 0.34, tall) } else { 0.24 }).round() as u32 {
            let s = 60_000 + g * 32 + j;
            let c = |b| chance(seed, s, b);
            if !side && x < w * 0.78 && c(70) < 0.6 {
                continue;
            }
            let b = 8.0 + size * 0.8 * c(9);
            let lets_go = if side { 94.0 } else { 116.0 } + 20.0 * (1.0 - c(1)) + 14.0 * c(3);
            self.rings.push(Ring {
                seed: s,
                from,
                crosses: None,
                x: x + size * (c(4) - 0.5) * if side { 0.9 } else { 2.1 },
                y: y + size * (c(5) - 0.5) * if side { 2.2 } else { 0.7 },
                r: 2.2 + 10.5 * c(6).powi(2),
                down: down * (1.0 - (1.0 - trails) * c(1)) * (0.92 + 0.16 * c(8)),
                b,
                by: if side { (c(14) - 0.6) * b } else { -b },
                lets_go,
                speed: lerp(1.02, 1.25, tall) * (0.8 + 0.42 * c(2)),
                end: (lets_go + 250.0 + 270.0 * c(11)).min(585.0),
                front: side && c(12) > 0.45,
                late: c(16) < 0.55,
                swirl: 0.4 + c(15),
                sw: c(13) * TAU,
            });
        }
    }

    /// The clear bubbles that cross the panel's face: many small, never two big ones in a row, and only small ones over the
    /// default button.
    fn crossing(&mut self, seed: u32, [w, h]: [f64; 2], default: Option<Place>) {
        let tall = self.tall;
        let (mut gap, mut big, mut x) = (0.0, false, w - lerp(4.0, 20.0, chance(seed, 800, 1)));
        for s in 801..891 {
            if x <= 6.0 {
                break;
            }
            let c = |b| chance(seed, s, b);
            let on = default.is_some_and(|b| x > b.x - 12.0 && x < b.x + b.w + 12.0);
            big = !big && !on && c(1) < 0.42;
            let r = if big { lerp(8.0, 16.0, c(2).powf(1.3)) } else { 2.4 + 4.0 * c(2).powf(1.5) };
            let d = 28.0 * c(3);
            let far = if big { lerp(215.0, 280.0, c(6)) } else { lerp(130.0, 225.0, c(6)) };
            self.rings.push(Ring {
                seed: s,
                from: From::Below,
                crosses: Some(far * lerp(1.0, 1.6, tall)),
                x,
                y: h + 4.0,
                r,
                down: lerp(40.0, 22.0, tall) + 10.0 * c(4),
                b: 2.8,
                by: 2.8,
                lets_go: 80.0 + d * lerp(1.9, 1.6, tall),
                speed: lerp(1.1 + 0.1 * d / 28.0, 1.72, tall) + lerp(0.42, 0.62, tall) * c(5),
                front: true,
                sw: c(7) * TAU,
                ..Ring::default()
            });
            gap = apart(c(8), lerp(11.0, 26.0, tall), lerp(31.0, 72.0, tall), gap, BAND);
            x -= gap;
        }
    }

    /// Tongues thrown out of the sides, flat at the lower corner where there's room, steeper higher up; and single drops.
    fn splash(&mut self, seed: u32, [w, h]: [f64; 2], room: f64) {
        /// What of a drop isn't its own chance.
        struct Thrown {
            seed: u32,
            at: [f64; 2],
            angle: f64,
            reach: f64,
            lean: f64,
            r: f64,
            u: f64,
            opens: f64,
            thin: f64,
        }
        let drops = &mut self.drops;
        let mut throw = |Thrown { seed: s, at: [x, y], angle, reach, lean, r, u, opens, thin }: Thrown| {
            let c = |b| chance(seed, s, b);
            let ball = Ball {
                seed: s,
                r,
                opens,
                main: true,
                far: c(116) < 0.42,
                bursts: c(120) < 0.42,
                bubble: (r * 0.75).min(9.0),
                end: opens + 130.0 + 190.0 * c(121),
                dx: (c(66) - 0.5) * 34.0,
                sw: c(68) * TAU,
                ..Ball::default()
            };
            let (c, n, speed, lets_go) = (angle.cos(), angle.sin(), 0.55 + 0.4 * c(122), 120.0 + 30.0 * c(123));
            drops.push(Drop { ball, thin, x, y, c, n, reach, lean, u, speed, lets_go });
        };
        let flat = lerp(60.0, 14.0, ((room - 100.0) / 90.0).clamp(0.0, 1.0));
        let mut tongue = 0.0;
        for i in 0..6 {
            let (right, q) = (i < 4, 820 + i);
            let c = |b| chance(seed, q, b);
            let k = if right { f64::from(i) / 3.0 } else { f64::from(i - 4) };
            tongue = if right { apart(c(1), 86.0, 146.0, tongue, 0.12) } else { apart(c(1), 46.0, 84.0, 0.0, 0.12) };
            let (y, angle) = if right {
                (h * lerp(0.98, 0.1, k) - h * 0.09 * c(2), lerp(flat, 84.0, k) + 14.0 * (c(3) - 0.5))
            } else {
                (h * lerp(0.94, 0.4, k) - h * 0.12 * c(2), lerp(150.0, 126.0, k) + 16.0 * (c(3) - 0.5))
            };
            let x = if right { w - 10.0 - 8.0 * f64::from(i) - if i == 3 { 44.0 * c(4) } else { 0.0 } } else { 12.0 };
            let (angle, far) = (angle / DEGREES, if i == 3 { tongue * 0.68 } else { tongue });
            let thick = if right { lerp(28.0, 17.0, k) } else { 11.0 } * lerp(1.0, 0.74, self.tall) * lerp(0.88, 1.12, c(5));
            let lean = if right { lerp(8.0, 34.0, c(6)) } else { -lerp(4.0, 16.0, c(6)) };
            let (sin, cos) = angle.sin_cos();
            let (mut d, mut s) = (0.0, 40_000 + i * 100);
            while d < far * 0.46 {
                let u = d / far;
                let c = |b| chance(seed, s, b);
                let r = thick * (0.2 + 1.1 * (-2.6 * u).exp()) * if c(126) < 0.28 { 1.4 } else { 0.6 + 0.42 * c(118) };
                let r = r.min(20.0);
                let by = (c(125) - 0.5) * (r * 0.9 + thick * 1.7 * (1.0 - u));
                let (opens, thin) = (140.0 + 100.0 * c(127), if c(119) < 0.45 { 0.72 } else { 0.22 });
                throw(Thrown { seed: s, at: [x + sin * by, y + cos * by], angle, reach: d, lean: lean * u * u, r, u, opens, thin });
                d += (thick * 0.42).max(3.0);
                s += 1;
            }
            let many = if far > 110.0 { 3 } else { 2 };
            for clump in 0..many {
                let c = |b| chance(seed, 41_000 + i * 7 + clump, b);
                let u = 0.6 + 0.52 / f64::from(many) * f64::from(clump) + 0.16 * c(129);
                let r0 = thick * (0.62 - 0.13 * f64::from(clump)) * (0.75 + 0.5 * c(130));
                let off = (c(131) - 0.5) * thick * 1.5;
                for j in 0..3 + (3.0 * c(132)).round() as u32 {
                    let s = 40_000 + i * 100 + 40 + clump * 12 + j;
                    let c = |b| chance(seed, s, b);
                    let of = [1.0, 0.62, 0.4, 0.3, 0.2, 0.15][j as usize];
                    let r = r0 * if j > 0 { of * (0.7 + 0.6 * c(118)) } else { 1.0 };
                    let (t, round) = (c(125) * TAU, if j > 0 { r0 * (0.75 + 0.75 * c(128)) } else { 0.0 });
                    let by = off + t.cos() * round;
                    throw(Thrown {
                        seed: s,
                        at: [x + sin * by, y + cos * by],
                        angle: angle + (c(133) - 0.5) * 3.0,
                        reach: far * u + t.sin() * round * 1.25,
                        lean: lean * u * u,
                        r: r.max(1.3),
                        u,
                        opens: 132.0 + 100.0 * c(127),
                        thin: 0.3 + 0.3 * c(119),
                    });
                }
            }
        }
        for i in 0..28 {
            let (s, left) = (42_000 + i, i % 6 == 5);
            let c = |b| chance(seed, s, b);
            let x = if left { 4.0 } else { w - 10.0 - if i % 4 == 1 { w * 0.3 * c(129) } else { 0.0 } };
            throw(Thrown {
                seed: s,
                at: [x, h * (1.0 - 0.95 * c(130))],
                angle: if left { 112.0 + 62.0 * c(131) } else { 4.0 + 80.0 * c(131) } / DEGREES,
                reach: 54.0 + 96.0 * c(132).powf(1.3) * if left { 0.5 } else { 1.0 },
                lean: 0.0,
                r: 1.2 + 4.6 * c(133).powi(2),
                u: 0.5 + 0.6 * c(134),
                opens: 130.0 + 120.0 * c(127),
                thin: 0.3,
            });
        }
    }

    /// The clear bubbles that what hangs under the panel leaves behind it, slower than it.
    fn left_behind(&mut self, seed: u32, [w, h, sink]: [f64; 3], foot: &[Hangs], deepest: f64) {
        let deep = |x: f64| {
            foot.iter().fold(0.28, |most: f64, l| {
                let e = (x - l.c) / l.hw;
                most.max(if e.abs() < 1.0 { l.deep * (1.0 - 0.55 * e * e) } else { 0.28 })
            })
        };
        let from = chance(seed, 900, 1);
        for i in 0..((w / 10.8).round() as u32).min(64) {
            let s = 43_000 + i;
            let c = |b| chance(seed, s, b);
            let x = w * (-0.04 + 1.11 * ((f64::from(i) * 0.618_034 + from) % 1.0).powf(0.8));
            let born = 120.0 + 130.0 * c(140);
            self.trail.push(Left {
                seed: s,
                x,
                y: h + sink - 4.0 + deepest * deep(x) * (0.25 + 0.85 * c(141)),
                r: 1.5 + 10.5 * c(142).powf(2.4),
                born,
                speed: 0.4 + 0.5 * c(143),
                end: (born + 240.0 + 290.0 * c(144)).min(712.0),
                drift: (x / w - 0.5) * 46.0,
                sw: c(145) * TAU,
            });
        }
    }

    pub fn len(&self) -> usize {
        self.balls.len() + self.drops.len() + self.trail.len() + self.rings.len()
    }

    /// Past [`MOST`] the smallest balls behind the panel's sides and top go.
    fn no_more_than_most(&mut self) {
        let Some(extra) = self.len().checked_sub(MOST).filter(|n| *n > 0) else { return };
        let behind = |b: &Ball| !b.lump.front && b.lump.from != From::Below;
        let mut small: Vec<_> = self.balls.iter().enumerate().filter(|(_, b)| behind(b)).map(|(i, b)| (b.r, i)).collect();
        small.sort_by(|a, b| a.0.total_cmp(&b.0));
        small.truncate(extra);
        let mut goes = vec![false; self.balls.len()];
        small.iter().for_each(|&(_, i)| goes[i] = true);
        let mut goes = goes.into_iter();
        self.balls.retain(|_| !goes.next().unwrap_or_default());
    }

    /// Each lump comes apart into cells of about seven balls that drift from each other, and each cell opens at its own
    /// moment, so the foam stays foam for longer.
    fn lives_longer(&mut self, seed: u32) {
        let mut lumps: HashMap<(u32, bool), Vec<usize>> = HashMap::new();
        for (i, b) in self.balls.iter().enumerate() {
            lumps.entry((b.lump.sway, b.lump.from == From::Below)).or_default().push(i);
        }
        let readable: Vec<_> = self.room.words.iter().chain(&self.buttons).copied().collect();
        let mut balls = std::mem::take(&mut self.balls);
        for ((g, below), those) in lumps {
            // The mockup's own count: those at the sides and the top come after those below.
            let g = if below { g } else { g + 200 };
            self.cells(seed, g, &those, &mut balls);
            for i in those {
                if balls[i].lump.front {
                    self.off_what_is_read(&mut balls[i], &readable);
                }
            }
        }
        self.balls = balls;
    }

    fn cells(&self, seed: u32, g: u32, those: &[usize], balls: &mut [Ball]) {
        let (n, r) = (those.len(), |a, b| chance(seed, 70_000 + g * 32 + a, b));
        let first = &balls[those[0]].lump;
        let (front, below, side) = (first.front, first.from == From::Below, first.from.is_side());
        let mean = |of: &dyn Fn(&Ball) -> f64| those.iter().map(|&i| of(&balls[i])).sum::<f64>() / n as f64;
        let at = |b: &Ball| [b.lump.x + b.ox, b.lump.y + b.lump.down + b.oy];
        let (cx, cy) = (mean(&|b| at(b)[0]), mean(&|b| at(b)[1]));
        let many = (n as f64 / 7.0).round().max(1.0).min(if g == 40 { 24.0 } else { 7.0 }) as u32;
        let pick: Vec<_> = (0..many)
            .map(|i| {
                let i = (f64::from(i) + r(i, 1)) / f64::from(many) * n as f64;
                at(&balls[those[(i as usize).min(n - 1)]])
            })
            .collect();
        let (from, opens) = (r(0, 2), those.iter().map(|&i| balls[i].opens).fold(f64::MAX, f64::min));
        // Over the panel a lump keeps its speed until it's past the top; everywhere else it slows down once it's on its way.
        let lets_go = mean(&|b| b.lump.lets_go);
        let (top, under) = (!below && !side, below && !front);
        let sooner = if top { 45.0 } else { 80.0 * f64::from(u8::from(under)) * r(0, 7) };
        let mut slows = lets_go + SLOWS - sooner;
        if front && below && cx > 0.0 && cx < self.room.w && self.tall == 0.0 {
            slows = slows.max(mean(&|b| b.lump.lets_go + 56.0 + (b.lump.y + b.lump.down + 24.0) / b.lump.speed));
        }
        let cells: Vec<_> = (0..many)
            .zip(&pick)
            .map(|(i, p)| {
                let (dx, dy) = (p[0] - cx, p[1] - cy);
                let d = dx.hypot(dy);
                let (d, z) = (if d == 0.0 { 1.0 } else { d }, lerp(9.0, 20.0, r(i, 3)) * APART);
                let drift = [dx / d * z + 8.0 * (r(i, 4) - 0.5), dy / d * z * 0.8 + 10.0 * (r(i, 5) - 0.5)];
                ((f64::from(i) * 0.618_034 + from) % 1.0, drift, lerp(0.92, 1.08, r(i, 6)))
            })
            .collect();
        for &i in those {
            let b = &mut balls[i];
            let p = at(b);
            let far = |q: &[f64; 2]| (q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2);
            let near = (0..pick.len()).min_by(|&a, &b| far(&pick[a]).total_cmp(&far(&pick[b]))).unwrap_or_default();
            let (later, drift, quick) = cells[near];
            let lives = b.end - b.opens;
            b.cell = drift;
            b.drifts = opens - 10.0;
            b.slows = slows;
            b.keeps = (1.0 - (1.0 - KEEPS) * quick)
                * if top {
                    0.75
                } else if under {
                    0.82
                } else {
                    1.0
                };
            b.hold = OPENS * 0.35;
            b.at_first = [b.opens, b.end];
            b.opens += OPENS * later;
            b.end = (b.opens + lives).min(706.0 + LATER);
        }
    }

    /// A ball in front never stays longer over what's read than one that opens at once: it opens before it gets there, and
    /// once it has shrunk away there it's gone.
    fn off_what_is_read(&self, ball: &mut Ball, readable: &[Place]) {
        let Room { w, .. } = self.room;
        let still = Pose::default();
        let [opened, ended] = ball.at_first;
        let (until, from, air) = (ended - 28.0, opened - 20.0, 6.0 + ball.dx.abs() * 0.45);
        let mut t = from;
        while t < ball.end {
            let At { x, y, r, .. } = self.ball_at(ball, t, still, still);
            let on = |b: &Place| x > b.x - r - air && x < b.x + b.w + r + air + 2.0 && y > b.y - r - air && y < b.y + b.h + r + 4.0;
            let out = r < 0.9 || x < -r || x > w + r || y < -r;
            if !out && readable.iter().any(on) {
                if t < ball.opens + 80.0 {
                    ball.opens = opened.max(t - 80.0);
                }
                ball.end = ball.end.min(until.max(t));
                break;
            }
            t += 12.0;
        }
        let mut t = CLEAR_ROW[0];
        let last = ball.end.max(from + 1.0);
        while t < last {
            let At { x, y, .. } = self.ball_at(ball, t, still, still);
            let r = if t < ball.opens + 50.0 { ball.r } else { ball.bubble.max(3.0) };
            if x > -6.0 && x < w + 6.0 && self.cleared(t, x, y, r) < 0.93 {
                ball.cut = Some(t);
                break;
            }
            t += 6.0;
        }
    }

    /// What's left of the row of buttons', 1 to 0.
    fn row_gone(&self, t: f64, y: f64) -> f64 {
        1.0 - smooth((t - CLEAR_ROW[0]) / CLEAR_ROW[1]) * smooth((y - (self.room.h - 62.0)) / 22.0)
    }

    /// How near a button something is: a low panel's whole row is near.
    fn by_a_button(&self, x: f64, r: f64) -> f64 {
        if self.room.h < 240.0 {
            return 1.0;
        }
        let near = |b: &Place| smooth((b.w / 2.0 + r + 16.0 - (x - b.x - b.w / 2.0).abs()) / 10.0);
        self.buttons.iter().map(near).fold(0.0, f64::max)
    }

    fn read(&self, t: f64, x: f64, y: f64, r: f64) -> f64 {
        if t < READ[0] {
            return 0.0;
        }
        let near = |b: &Place| {
            let late = if b.y < 40.0 { 0.0 } else { 20.0 };
            smooth((t - READ[0] - late) / READ[1])
                * smooth((b.w / 2.0 + r + 14.0 - (x - b.x - b.w / 2.0).abs()) / 9.0)
                * smooth((b.h / 2.0 + r + 14.0 - (y - b.y - b.h / 2.0).abs()) / 9.0)
        };
        self.room.words.iter().map(near).fold(0.0, f64::max)
    }

    fn cleared(&self, t: f64, x: f64, y: f64, r: f64) -> f64 {
        (1.0 - (1.0 - self.row_gone(t, y)) * self.by_a_button(x, r)) * (1.0 - self.read(t, x, y, r))
    }

    /// Where `ball` is, with the panel at `pose`, and at `went` as the ball let go.
    pub fn ball_at(&self, ball: &Ball, t: f64, pose: Pose, went: Pose) -> At {
        let (l, Room { w, h, .. }) = (&ball.lump, &self.room);
        let (out, side, below) = (l.from.out(), l.from.is_side(), l.from == From::Below);
        let (e, d) = (burst(t), pulled(t));
        let up = l.speed * (run(t - l.lets_go, 56.0) - (1.0 - ball.keeps) * run(t - ball.slows, 90.0));
        let loose = smooth((t - l.lets_go) / 90.0);
        let parts = if below { l.parts } else { l.parts + ball.hold };
        let turned = if l.front && t > l.lets_go { went } else { pose };
        let mut x = l.x + out * l.b * e;
        let mut y = l.y + if below { l.b * 0.7 } else { l.by } * e;
        y += (x - w / 2.0) * (turned.tilt / DEGREES).sin() + l.down * d - up;
        x += l.px * smooth((t - parts) / if below { 130.0 } else { 170.0 });
        y += l.py * run(t - parts, 90.0) / 110.0;
        let q = smooth((t - ball.drifts) / 260.0);
        x += ball.cell[0] * q;
        y += ball.cell[1] * q;
        if side {
            x -= out * 9.0 * d * (1.0 - loose);
            let round = (up / (l.down + (l.y + 60.0).max(40.0))).min(1.0) * 0.82;
            x += out * if l.front { 6.0 } else { 20.0 } * l.swirl * (std::f64::consts::PI * round).sin();
            if l.front {
                x -= out * l.lap * smooth((t - l.lets_go + 30.0) / 140.0);
            }
        } else {
            x += (l.cx / w - 0.5) * if l.front { 20.0 } else { 50.0 } * (1.0 - (-up / 90.0).exp());
        }
        x += 2.5 * (t / 88.0 + f64::from(l.sway)).sin() * loose;
        let a = (t - ball.opens).max(0.0);
        let open = a / if l.front { 66.0 } else { 78.0 };
        let spread = 1.0 + 0.75 * smooth((t - parts) / 150.0);
        x += ball.ox * spread + ball.dx * (1.0 - (-a / 130.0).exp()) + 2.4 * (t / 64.0 + ball.sw).sin() * smooth(open);
        y += ball.oy * spread - ball.vb * run(a, 60.0);
        let shrinks = smooth((t - l.lets_go) / (ball.opens - l.lets_go).max(30.0));
        let mut r = ball.r * if t < 20.0 { 0.9 } else { 1.0 } * (1.0 - 0.13 * shrinks);
        r += (ball.bubble - r) * smooth(a / 105.0);
        if ball.bursts {
            r *= 1.0 - smooth((a - if l.front { 20.0 } else { 34.0 }) / 70.0);
        }
        r *= ends((t - ball.opens) / (ball.end - ball.opens), 0.5);
        if l.front {
            if let Some(cut) = ball.cut {
                r *= 1.0 - smooth((t - cut - 4.0) / 50.0);
            }
            if x > -6.0 && x < w + 6.0 {
                r *= self.cleared(t, x, y, r);
            }
            // What drifts toward the default button is held at its edge.
            if let Some(b) = self.room.default
                && r > 0.0
            {
                let near = smooth((y - b.y + 44.0) / 30.0);
                let left = l.x < b.x + b.w / 2.0;
                let (side, sign) = if left { (b.x + 2.0 - r, 1.0) } else { (b.x + b.w - 2.0 + r, -1.0) };
                if (x - side) * sign > 0.0 {
                    x += (side - x) * near;
                }
            }
        } else {
            r *= 1.0 - smooth((t - 350.0 - LOW) / 110.0) * smooth((y + l.speed * (t - 420.0 - LOW) - h - 12.0) / 50.0);
        }
        At { x, y, r: r * left(t, LATER), open: open.min(1.0) }
    }

    pub fn drop_at(&self, drop: &Drop, t: f64) -> At {
        let ball = &drop.ball;
        let e = 1.0 - (-(t + 26.0) / 46.0).exp();
        let a = (t - ball.opens).max(0.0);
        let (z, lean) = (smooth(a / 78.0), drop.lean * e * e);
        let x = drop.x
            + (drop.c * drop.reach + drop.n * lean) * e
            + ball.dx * 0.5 * (1.0 - (-a / 130.0).exp())
            + 2.4 * (t / 64.0 + ball.sw).sin() * z;
        let falls = 34.0 * smooth((t - 50.0) / 170.0) * (0.35 + 0.8 * drop.u);
        let y = drop.y - (drop.n * drop.reach - drop.c * lean) * e + falls - drop.speed * run(t - drop.lets_go, 60.0);
        let mut r = ball.r * (1.0 - drop.thin * smooth((t - 44.0) / 120.0));
        r += (ball.bubble - r) * smooth(a / 105.0) * if r > ball.bubble { 1.0 } else { 0.3 };
        if ball.bursts {
            r *= 1.0 - smooth((t - ball.opens + 30.0) / 80.0);
        }
        r *= ends((t - ball.opens) / (ball.end - ball.opens), 0.5);
        At { x, y, r: r * left(t, 0.0), open: (a / 78.0).min(1.0) }
    }

    pub fn left_at(&self, b: &Left, t: f64) -> At {
        let s = t - b.born;
        if s <= 0.0 || t >= b.end {
            return At { open: 1.0, ..At::default() };
        }
        let sinks = smooth((b.y - b.speed * run(420.0 - b.born, 70.0) - self.room.h - 8.0) / 45.0);
        let r = b.r * (1.0 - smooth((t - 330.0) / 110.0) * sinks) * smooth(s / 70.0) * ends(s / (b.end - b.born), 0.6);
        At {
            x: b.x + b.drift * (1.0 - (-s / 160.0).exp()) + (2.0 + b.r * 0.25) * (t / 66.0 + b.sw).sin(),
            y: b.y - b.speed * run(s, 70.0),
            r: r * left(t, 0.0),
            open: 1.0,
        }
    }

    pub fn ring_at(&self, b: &Ring, t: f64, pose: Pose) -> At {
        let w = self.room.w;
        let (out, side, e, d) = (b.from.out(), b.from.is_side(), burst(t), pulled(t));
        let s = (t - b.lets_go).max(0.0);
        let up = b.speed * run(s, if b.crosses.is_some() { 40.0 } else { 52.0 });
        let loose = smooth(s / 70.0);
        let mut x = b.x + out * b.b * e;
        let mut y = b.y + if b.crosses.is_some() { 0.7 * b.b } else { b.by } * e;
        y += (x - w / 2.0) * (pose.tilt / DEGREES).sin() + b.down * d - up;
        let mut r = b.r * if t < 20.0 { 0.9 } else { 1.0 };
        let round = up / (b.down + (b.y + 40.0).max(20.0));
        if side {
            x -= out * 9.0 * d * (1.0 - loose);
            x += out * lerp(31.0, 25.0, self.tall) * b.swirl * (std::f64::consts::PI * round.min(1.0) * 0.82).sin();
            if !b.front {
                x -= out * 46.0 * (round - 0.45).clamp(0.0, 1.25).powi(2);
            }
        } else {
            x += (b.x / w - 0.5) * if b.crosses.is_some() { 34.0 } else { 70.0 } * (1.0 - (-up / 90.0).exp());
        }
        let (wide, long) = if b.crosses.is_some() { (2.0 + r * 0.22, 62.0) } else { (3.0, 75.0) };
        x += wide * (t / long + b.sw).sin() * loose;
        if let Some(far) = b.crosses {
            let u = up / far;
            let goes = if u < 0.7 { 1.0 } else { (1.0 - (u - 0.7) / 0.3).max(0.0).powf(0.8) };
            let title = smooth((t - CLEAR_TITLE[0]) / CLEAR_TITLE[1]) * smooth((y + 16.0) / 16.0) * (1.0 - smooth((y - 96.0) / 40.0));
            r *= smooth((t - b.lets_go + 26.0) / 62.0) * goes * self.row_gone(t, y) * (1.0 - title);
        } else {
            r *= if b.late { smooth((t - b.lets_go + 10.0) / 75.0) } else { 0.75 + 0.25 * loose };
            r *= ends((t - b.lets_go) / (b.end - b.lets_go), 0.45);
            if b.front && y > -r * 1.5 {
                x = if out > 0.0 { x.max(w + r - 13.0) } else { x.min(13.0 - r) };
            }
        }
        At { x, y, r: r * left(t, 0.0), open: 1.0 }
    }
}

/// How far the water has burst out, and how far it's been pulled down.
fn burst(t: f64) -> f64 {
    1.0 - (1.0 - ((t + 34.0) / 95.0).min(1.0)).powi(2)
}

fn pulled(t: f64) -> f64 {
    1.0 - (1.0 - (t / 125.0).min(1.0)).powf(1.9)
}

/// What's left of a bubble's size `u` through its life: it shrinks from `from` on.
fn ends(u: f64, from: f64) -> f64 {
    if u > from { (1.0 - (u - from) / (1.0 - from)).max(0.0).powf(0.75) } else { 1.0 }
}

/// What's left of all of it.
fn left(t: f64, late: f64) -> f64 {
    1.0 - smooth((t - GONE[0] - late) / GONE[1])
}
#[cfg(test)]
mod tests {
    use super::*;

    fn place([x, y, w, h]: [f64; 4]) -> Place {
        Place { x, y, w, h }
    }

    /// The mockup's dialog that asks about a file already there, in a window of 960 by 600.
    fn clash() -> Room {
        Room {
            w: 520.0,
            h: 152.0,
            sink: 28.0,
            below: 224.0,
            side: 220.0,
            default: Some(place([410.3125, 108.0, 91.6875, 28.0])),
            others: [[20.0, 96.15625], [126.15625, 105.046875], [328.15625, 72.15625]].map(|[x, w]| place([x, 108.0, w, 28.0])).into(),
            words: [
                [20.0, 15.0, 328.0, 23.0],
                [20.0, 15.0, 346.0, 47.0],
                [41.0, 72.0, 315.0, 19.0],
                [486.0, 19.0, 16.0, 16.0],
                [20.0, 75.0, 15.0, 15.0],
                [486.0, 74.0, 16.0, 16.0],
            ]
            .map(place)
            .into(),
        }
    }

    /// A panel as high as the theme's settings, one as in the smallest window, and two between.
    fn rooms() -> Vec<Room> {
        let sized = |w: f64, h: f64, [below, side]: [f64; 2]| Room {
            w,
            h,
            sink: if h > 200.0 { 18.0 } else { 28.0 },
            below,
            side,
            default: Some(place([w - 78.0, h - 37.0, 62.0, 28.0])),
            others: vec![place([16.0, h - 37.0, 131.0, 28.0]), place([w - 160.0, h - 37.0, 72.0, 28.0])],
            words: vec![place([16.0, 10.0, 128.0, 23.0]), place([140.0, 77.0, 153.0, 28.0])],
        };
        vec![clash(), sized(760.0, 532.0, [20.0, 100.0]), sized(520.0, 367.0, [116.0, 220.0]), sized(608.0, 252.0, [20.0, 16.0])]
    }

    const TILTED: Pose = Pose { tilt: 1.0, dip: 5.0 };
    const WENT: Pose = Pose { tilt: 2.0, dip: 9.0 };

    fn all(foam: &Foam, t: f64) -> Vec<At> {
        let balls = foam.balls.iter().map(|b| foam.ball_at(b, t, TILTED, WENT));
        let drops = foam.drops.iter().map(|d| foam.drop_at(d, t));
        let trail = foam.trail.iter().map(|b| foam.left_at(b, t));
        let rings = foam.rings.iter().map(|b| foam.ring_at(b, t, TILTED));
        balls.chain(drops).chain(trail).chain(rings).filter(|at| at.r >= 0.9).collect()
    }

    /// The approved mockup's foam to the last ball: how many there are, and the sums of where they are, how large and how
    /// far open, from `foam.js` itself.
    #[test]
    fn it_is_the_mockups() {
        let foam = Foam::new(1, clash());
        assert_eq!([foam.balls.len(), foam.drops.len(), foam.trail.len(), foam.rings.len()], [648, 129, 48, 99]);
        for (t, seen, sums) in [
            (50.0, 809, [263_800.055, 106_458.958, 6640.617, 32.0]),
            (200.0, 859, [278_071.298, 110_314.18, 6356.135, 140.003]),
            (330.0, 747, [240_244.766, 35_425.983, 4502.029, 324.113]),
            (450.0, 488, [158_377.191, -13_120.546, 2654.53, 291.147]),
            (700.0, 118, [44_426.526, -21_397.709, 412.433, 117.972]),
        ] {
            let all = all(&foam, t);
            assert_eq!(all.len(), seen, "{t}");
            let sum = |of: fn(&At) -> f64| all.iter().map(of).sum::<f64>();
            for (is, was) in [sum(|a| a.x), sum(|a| a.y), sum(|a| a.r), sum(|a| a.open)].into_iter().zip(sums) {
                assert!((is - was).abs() < 0.01, "{t}: {is} for {was}");
            }
        }
    }

    #[test]
    fn another_seed_makes_other_foam_and_the_same_one_the_same() {
        let at = |seed| all(&Foam::new(seed, clash()), 60.0);
        assert_eq!(at(7), at(7));
        for seed in 8..20 {
            assert_ne!(at(7), at(seed));
        }
    }

    /// Whatever the seed and the size: by half a second into the opening nothing lies on a button, there's never more of it
    /// than the most there may be, and at its end nothing is left.
    #[test]
    fn it_leaves_the_buttons_in_time() {
        let still = Pose::default();
        for (room, seed) in rooms().into_iter().flat_map(|room| (0..60).map(move |seed| (room.clone(), seed * 7919 + 3))) {
            let buttons: Vec<_> = room.default.into_iter().chain(room.others.iter().copied()).collect();
            let (w, h) = (room.w, room.h);
            let foam = Foam::new(seed, room);
            assert!(foam.len() <= MOST, "{w}×{h}, {seed}: {}", foam.len());
            for t in (365..1070).step_by(15).map(f64::from) {
                let balls = foam.balls.iter().filter(|b| b.front()).map(|b| foam.ball_at(b, t, still, still));
                let rings = foam.rings.iter().filter(|b| b.front).map(|b| foam.ring_at(b, t, still));
                for at in balls.chain(rings).filter(|at| at.r >= 0.9) {
                    let on = |b: &Place| at.x > b.x && at.x < b.x + b.w && at.y > b.y && at.y < b.y + b.h;
                    assert!(!buttons.iter().any(on), "{w}×{h}, {seed}, at {t}: {at:?}");
                }
            }
            assert_eq!(all(&foam, OVER), [], "{w}×{h}, {seed}: gone");
        }
    }

    /// A panel may have no buttons, or nothing in it that's known.
    #[test]
    fn it_is_made_for_a_panel_with_nothing_in_it() {
        for (w, h) in [(520.0, 90.0), (120.0, 40.0), (0.0, 0.0), (900.0, 700.0)] {
            let foam = Foam::new(3, Room { w, h, sink: 28.0, ..Room::default() });
            assert!(all(&foam, 60.0).iter().all(|at| at.r.is_finite()), "{w}×{h}");
        }
    }
}
