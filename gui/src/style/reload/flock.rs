//! The feathers of one opening of a modal in Dark Hour: a flock that dives to the panel's middle, swings round it and flies
//! out again, and the opening it uncovers the panel through. A dialog opens from its middle, a sheet from its title's
//! corner. It draws in triangles ([`super::tris`]) and reads no clock: that's [`super::opening`]'s. The numbers
//! are those of the mockup it was approved as, whose own code chose [`CHOSEN`].
//!
//! Each feather is the one of a dozen tries that lies least over the others, so they never pile up into a black spot.
//! Finding it takes a third of a second, so what the mockup found is here as [`CHOSEN`], for five sizes of panel: a feather's
//! path follows from its number and the panel's size, and the nearest size's choice serves the others.
//!
//! It's new each time, from a seed of its own: mirrored or not, each path moved a little, and what flies it turned and shaped
//! anew ([`Feather::new`]). The hole is always the same.
//!
//! Lengths are points from the panel's top left corner, times are milliseconds from the start.

use std::f64::consts::PI;
use std::sync::LazyLock;

use rune::{Area, FillRule, Path};

use super::foam::smooth;
use super::tris::{self, Tris, noise};

/// The mockup's own round.
#[allow(clippy::approx_constant)]
const TAU: f64 = 6.28318;
/// The mockup's own half turn.
#[allow(clippy::approx_constant)]
const HALF: f64 = 3.14;
/// After this there's nothing left of it.
pub const OVER: f64 = 700.0;
/// How far a feather may be past the window's sides and still be drawn.
const PAST: f64 = 20.0;

/// A choice: whether it's for a sheet, for how high a panel, in a window under 400 high, and which of each feather's tries
/// it is, by its letter; `.` for none.
type Chosen = (bool, f64, bool, &'static str);

/// Written by the mockup's own code.
static CHOSEN: [Chosen; 5] = include!("flock_chosen.rs");

/// The directions they come from, how far out from, and which way round the middle they swing.
const STREAMS: [[f64; 3]; 8] = [
    [-2.72, 1.0, 1.0],
    [-2.05, 0.86, -1.0],
    [-1.08, 0.9, 1.0],
    [-0.36, 1.0, -1.0],
    [0.3, 0.94, 1.0],
    [0.98, 0.86, -1.0],
    [2.05, 0.82, 1.0],
    [2.8, 0.96, -1.0],
];

/// What an opening is made for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub w: f64,
    pub h: f64,
    pub sheet: bool,
    /// In a window under 400 high.
    pub low: bool,
}

/// How a feather flies, and what it looks like.
struct Feather {
    number: i64,
    speck: bool,
    long: f64,
    /// Its path, and how far along it each point is: near the middle a stretch counts for less, so it's quicker there.
    path: Vec<[f64; 3]>,
    pace: f64,
    from: f64,
    dies: f64,
    front: bool,
    sways: [f64; 2],
    appears: f64,
    leans: f64,
    rocks: [f64; 2],
    turns: [f64; 2],
    /// Which of the [`Cuts`] it is.
    cut: usize,
    open: f64,
}

/// Where a feather is, how fast it goes in points a millisecond, and how much of its size it has.
#[derive(Clone, Copy)]
struct At {
    x: f64,
    y: f64,
    v: [f64; 2],
    size: f64,
}

pub struct Flock {
    room: Room,
    /// This opening's own.
    seed: i64,
    feathers: Vec<Feather>,
    opening: Opening,
}

/// The mockup's chance, 0 to 1. Its products are past what JavaScript's numbers hold whole, and rounded as there.
fn chance(a: i64, b: i64) -> f64 {
    let (x, y) = ((a * 7919 + 13) as f64, (b * 104_729 + 7) as f64);
    let h = (x * 374_761_393.0 + y * 668_265_263.0) as i64 as i32;
    let h = (h ^ (h as u32 >> 13) as i32).wrapping_mul(1_274_126_177);
    f64::from(h as u32 ^ (h as u32 >> 16)) / f64::from(u32::MAX)
}

/// The same for this opening's own numbers, which are past what [`chance`] takes.
fn own(a: i64, b: i64) -> f64 {
    f64::from(tris::chance(a, b))
}

/// About -3 to 3, most near 0.
fn around(i: i64, k: i64) -> f64 {
    (chance(i, k) + chance(i, k + 1) + chance(i, k + 2) - 1.5) / 0.5
}

fn lumpy(x: f64, y: f64) -> f64 {
    f64::from(noise(x as f32, y as f32))
}

/// Feathers and flakes that are cut into triangles once, 1 in size: each that flies is one of them, moved, turned and
/// narrowed. Cut anew for every frame they'd take most of its time.
struct Cuts {
    /// Those bent least first, one way and then the other; each as detailed as its size shows ([`DETAIL`]).
    feathers: Vec<[Area; 4]>,
    flakes: Vec<Area>,
}

/// So many bends each way, and so many flakes.
const BENDS: usize = 24;
const FLAKES: usize = 16;
/// Up to which length, half of it in points, a feather has so many steps along each vane and so many gaps in it. Most are
/// small, and Rune goes over each triangle on every frame.
const DETAIL: [(f64, i32, usize); 4] = [(5.5, 3, 0), (10.0, 4, 1), (16.0, 5, 2), (f64::INFINITY, 8, 4)];

static CUTS: LazyLock<Cuts> = LazyLock::new(|| {
    let area = |outline: Vec<[f32; 2]>| {
        let (first, rest) = outline.split_first().expect("it has points");
        let start = Path::new().move_to(*first);
        Area::new(&rest.iter().fold(start, |path, p| path.line_to(*p)).close(), FillRule::NonZero)
    };
    let feather = |i: usize| {
        let bend = bent((i % BENDS) as f64 / BENDS as f64 + 0.5 / BENDS as f64) * if i < BENDS { 1.0 } else { -1.0 };
        // As much as at the middle of its rocking, when it's narrowed so.
        let (bend, seed) = (bend as f32 * 1.18, 300 + 7 * i as i64);
        DETAIL.map(|(_, steps, gaps)| area(tris::feather(bend, seed, steps, gaps)))
    };
    Cuts { feathers: (0..2 * BENDS).map(feather).collect(), flakes: (0..FLAKES).map(|i| area(tris::flake(i as i64 + 40))).collect() }
});

/// How much a feather is bent, `c` from 0 to 1 being its chance.
fn bent(c: f64) -> f64 {
    0.1 + 0.36 * c.powf(1.5)
}

/// `cut` so long and so broad, turned, at `(x, y)`.
fn placed(cut: &Area, [x, y]: [f64; 2], [long, broad]: [f64; 2], turn: f64) -> Area {
    let (sin, cos) = turn.sin_cos();
    cut.transformed([long * cos, long * sin, -broad * sin, broad * cos, x, y].map(|v| v as f32))
}
/// The hole the panel is seen through.
struct Opening {
    middle: [f64; 2],
    /// Half its width and height as it just covers the panel, about; how much it leans; and when it begins and is whole.
    half: [f64; 2],
    leans: f64,
    /// How uneven its edge is.
    wild: f64,
    eases: f64,
    most: f64,
    times: [f64; 2],
    teeth: i64,
    deep: f64,
}

impl Opening {
    fn new(Room { w, h, sheet, .. }: Room) -> Opening {
        let mut o = if sheet {
            Opening {
                middle: [w * 0.13, 20.0],
                half: [w * 0.95, h * 0.86],
                leans: 0.0,
                wild: 0.34,
                eases: 0.92,
                most: 0.0,
                times: [50.0, 206.0],
                teeth: 120,
                deep: 20.0,
            }
        } else {
            Opening {
                middle: [w / 2.0, h / 2.0],
                half: [w * 0.56, h * 0.62],
                leans: 0.36,
                wild: 0.7,
                eases: 0.86,
                most: 0.0,
                times: [78.0, 204.0],
                teeth: 76,
                deep: 15.0,
            }
        };
        let far = |x: f64, y: f64| {
            let b = (y - o.middle[1]) / o.half[1];
            let a = (x - o.middle[0]) / o.half[0] + o.leans * b;
            a.hypot(b) * o.wobble(b.atan2(a))
        };
        let sides = (0..=40).flat_map(|i| {
            let i = f64::from(i) / 40.0;
            [[w * i, 0.0], [w * i, h], [0.0, h * i], [w, h * i]]
        });
        o.most = sides.map(|[x, y]| far(x, y)).fold(0.0, f64::max) * 1.06;
        o
    }

    fn wobble(&self, a: f64) -> f64 {
        1.0 + self.wild * (lumpy(a * 2.1 + 9.0, 3.3) - 0.5)
    }

    fn at(&self, t: f64) -> f64 {
        let [from, to] = self.times;
        if t <= from { 0.0 } else { self.most * ((t - from) / (to - from)).min(1.5).powf(self.eases) }
    }

    fn edge(&self, a: f64, far: f64) -> [f64; 2] {
        let k = far / self.wobble(a);
        [self.middle[0] + (a.cos() - self.leans * a.sin()) * k * self.half[0], self.middle[1] + a.sin() * k * self.half[1]]
    }
}

impl Flock {
    pub fn new(room: Room, seed: u32) -> Flock {
        LazyLock::force(&CUTS);
        let of = |c: &&Chosen| (c.0 != room.sheet, c.2 != room.low, (c.1 - room.h).abs());
        let near = |a: &&Chosen, b: &&Chosen| {
            let (a, b) = (of(a), of(b));
            (a.0, a.1).cmp(&(b.0, b.1)).then(a.2.total_cmp(&b.2))
        };
        let (.., chosen) = CHOSEN.iter().min_by(near).expect("there are some");
        let seed = i64::from(seed);
        let (tries, round) = if room.sheet { (20, 2) } else { (12, 5) };
        let chosen = (0..).zip(chosen.bytes()).filter(|(_, c)| *c != b'.');
        let feathers = chosen.map(|(e, c)| {
            let nth = e + round * 2000;
            Feather::new(room, seed, 1000 + nth * tries + i64::from(c - b'a'), 20_000 + nth)
        });
        let mut flock = Flock { room, seed, feathers: feathers.collect(), opening: Opening::new(room) };
        for i in 0..flock.feathers.len() {
            flock.off_the_text(i);
        }
        flock
    }

    /// The text comes first: one that would still be over the panel after this passes behind it. A sheet takes too long to
    /// cross, so there two of three stay in front and thin out in flight instead.
    fn off_the_text(&mut self, i: usize) {
        let Room { w, h, sheet, .. } = self.room;
        let p = &self.feathers[i];
        if !p.front {
            return;
        }
        let past = 10.0 + p.long * 0.5;
        let over = |at: At| at.x > -past && at.x < w + past && at.y > -past && at.y < h + past;
        let mut t = if sheet { 232.0 } else { 222.0 };
        while t < 520.0 {
            if self.at(p, t).is_some_and(over) {
                let thins = sheet && chance(p.number, 47) < 0.67;
                let until = (p.passes(self.room) + 75.0).max(262.0 - 34.0 * chance(p.number, 48));
                let p = &mut self.feathers[i];
                if thins {
                    p.dies = p.dies.min(until);
                } else {
                    p.front = false;
                }
                return;
            }
            t += 8.0;
        }
    }

    fn at(&self, p: &Feather, t: f64) -> Option<At> {
        if t >= p.dies || t >= OVER {
            return None;
        }
        let seen = smooth((t + 30.0 - p.appears) / 40.0) * (1.0 - smooth((t - p.dies + 170.0) / 170.0));
        if seen < 0.03 {
            return None;
        }
        let ([x, y], _) = p.place(flown(self.room.sheet, t))?;
        // As whole as it is a moment later, as the mockup has it.
        let ([x2, y2], ends) = p.place(flown(self.room.sheet, t + 2.0))?;
        let size = seen * ends * (1.0 - 0.34 * near_the_middle(self.room, x, y));
        (size >= 0.03).then_some(At { x, y, v: [(x2 - x) / 2.0, (y2 - y) / 2.0], size })
    }

    /// The feathers in front of the panel, or behind it, that are in the window: from where to where that is, in the panel's
    /// points.
    pub fn feathers(&self, t: f64, front: bool, [left, top, right, foot]: [f64; 4]) -> Vec<Area> {
        let (mut all, cuts) = (Vec::new(), &*CUTS);
        for p in self.feathers.iter().filter(|p| p.front == front) {
            let Some(at) = self.at(p, t) else { continue };
            if at.x < left - PAST || at.x > right + PAST || at.y < top - PAST || at.y > foot + PAST {
                continue;
            }
            let stretch = 1.0 + 0.07 * at.v[0].hypot(at.v[1]).min(4.0);
            let turn = p.angle(&at, t);
            if p.speck {
                let r = p.long * (0.35 + 0.65 * at.size);
                all.push(placed(&cuts.flakes[p.cut], [at.x, at.y], [r * stretch, r], turn));
                continue;
            }
            let open = p.flat(self.room, &at, t);
            let long = p.long * at.size;
            let detail = DETAIL.iter().position(|(up_to, ..)| long < *up_to).unwrap_or(DETAIL.len() - 1);
            let cut = &cuts.feathers[p.cut][detail];
            all.push(placed(cut, [at.x, at.y], [long * stretch, long * open * p.open], turn));
        }
        all
    }

    /// Thin scribbled strands round the edge of a dialog's opening.
    pub fn strands(&self, t: f64) -> Tris {
        let mut all = Tris::default();
        if self.room.sheet {
            return all;
        }
        for i in 0..3_i64 {
            let nth = i as f64;
            let shows = smooth((t - 10.0 - nth * 14.0) / 50.0) * (1.0 - smooth((t - 110.0 - nth * 22.0) / 80.0));
            if shows <= 0.0 {
                continue;
            }
            let far = self.opening.at(t + 16.0).max(0.16) * (1.04 + 0.07 * nth);
            let from = own(self.seed + i, 6) * TAU + t / 95.0 * if i % 2 == 1 { 1.0 } else { -1.0 };
            let long = 2.2 + 2.0 * chance(i, 3);
            let point = |j: i32| {
                let j = f64::from(j);
                self.opening.edge(from + long * j / 44.0, far * (1.0 + 0.1 * (lumpy(j * 0.11 + nth * 5.0, nth) - 0.5)))
            };
            let points: Vec<_> = (0..=44).map(point).collect();
            let (wide, seed) = (0.85 * (0.6 + 0.8 * chance(i, 7)) * shows, nth + 2.0);
            let sides = (0..points.len()).map(|i| {
                let ([a, b], [e, f]) = (points[i.saturating_sub(1)], points[(i + 1).min(points.len() - 1)]);
                let long = (e - a).hypot(f - b).max(1e-6);
                let along = i as f64 / (points.len() - 1) as f64;
                let k = wide * (PI * (0.02 + 0.96 * along)).sin().powf(0.7) * (0.3 + 1.1 * lumpy(i as f64 * 0.35 + seed, seed));
                let (nx, ny, [x, y]) = (-(f - b) / long * k, (e - a) / long * k, points[i]);
                ([(x + nx) as f32, (y + ny) as f32], [(x - nx) as f32, (y - ny) as f32])
            });
            let (one, other): (Vec<_>, Vec<_>) = sides.unzip();
            all.between(&one, &other);
        }
        all
    }

    /// The hole the panel is seen through; `None` once all of it is.
    pub fn hole(&self, t: f64) -> Option<Tris> {
        let o = &self.opening;
        let far = o.at(t);
        let mut hole = Tris::default();
        if far <= 0.0 {
            return Some(hole);
        }
        if t > o.times[1] + 16.0 {
            return None;
        }
        // A comb of feathers' tips.
        let mut edge = Vec::with_capacity(o.teeth as usize * 5);
        for j in 0..o.teeth {
            let a = (j as f64 + 0.7 * (chance(j, 74) - 0.5)) / o.teeth as f64 * TAU - PI;
            let deep = o.deep * (0.12 + 2.1 * chance(j, 71).powf(2.2)) * (far / 0.5).min(1.0);
            let point = |a: f64, out: f64| {
                let [x, y] = o.edge(a, far);
                let long = (x - o.middle[0]).hypot(y - o.middle[1]);
                let k = (1.0 + out / if long == 0.0 { 1.0 } else { long }).max(0.15);
                [o.middle[0] + (x - o.middle[0]) * k, o.middle[1] + (y - o.middle[1]) * k]
            };
            let [from, bent, to] = [point(a + 0.07, deep * 0.7), point(a + 0.015, deep * 0.1), point(a + 0.02, -deep * 0.9)];
            for u in [0.0, 0.25, 0.5, 0.75, 1.0] {
                let one = 1.0 - u;
                edge.push([0, 1].map(|v: usize| (one * one * from[v] + 2.0 * one * u * bent[v] + u * u * to[v]) as f32));
            }
        }
        hole.fan(o.middle.map(|v| v as f32), &edge);
        Some(hole)
    }

    /// How bright the soft light behind a dialog is; there's none behind a sheet, where the scenery is bright.
    pub fn light(&self, t: f64) -> f64 {
        if self.room.sheet { 0.0 } else { smooth(t / 70.0) * (1.0 - smooth((t - 150.0) / 330.0)) }
    }
}

/// How far a feather has flown by then, all on one clock: it slows down but never stops.
fn flown(sheet: bool, t: f64) -> f64 {
    let [from, to] = if sheet { [4.8, 1.0] } else { [4.3, 0.95] };
    to * t + (from - to) * 150.0 * (1.0 - (-t / 150.0).exp())
}

fn near_the_middle(Room { w, h, sheet, .. }: Room, x: f64, y: f64) -> f64 {
    let [wide, high] = if sheet { [150.0, 120.0] } else { [105.0, 62.0] };
    (-(((x - w / 2.0) / wide).powi(2) + ((y - h / 2.0) / high).powi(2))).exp()
}

/// When a feather is at the middle.
fn passes(sheet: bool, number: i64) -> f64 {
    let [from, to] = if sheet { [40.0, 178.0] } else { [36.0, 180.0] };
    from + (to - from) * chance(number, 34).powf(0.6)
}

fn curved(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2], u: f64) -> [f64; 2] {
    let y = 1.0 - u;
    let f = [y * y * y, 3.0 * y * y * u, 3.0 * y * u * u, u * u * u];
    [0, 1].map(|i: usize| f[0] * a[i] + f[1] * b[i] + f[2] * c[i] + f[3] * d[i])
}

impl Feather {
    /// Feather `i`; its size, and how close to the middle it passes, come from `z`, the same for all its tries. This opening's
    /// `seed` has the whole flock mirrored or not, from side to side and from top to foot, moves each way a little, and has the
    /// feather's shape, how it's turned and a little of its size. More than that, and they'd pile up.
    fn new(room: Room, seed: i64, i: i64, z: i64) -> Feather {
        /// How many points there are on its way in, and as many on its way out.
        const STEPS: i32 = 36;
        let Room { w, h, sheet, low } = room;
        let (c, new) = (|k| chance(i, k), |k| own(seed + i, k));
        let size = if sheet {
            1.25
        } else if low {
            0.8
        } else {
            1.0
        };
        let large = (chance(z, 24) + 0.3 * (own(seed + z, 24) - 0.5)).clamp(0.0, 1.0);
        let (speck, wide) = (chance(z, 20) < 0.27, chance(z, 22) < 0.06);
        let long = if speck {
            1.3 + 3.7 * large.powf(1.8)
        } else if chance(z, 21) < 0.2 {
            (23.0 + 13.0 * large) * size
        } else {
            (6.5 + 20.0 * large.powf(1.5)) * size
        };
        let [toward, far, side] = STREAMS[(c(80) * 8.0) as usize % 8];
        let toward = toward + 0.16 * around(i, 27) * 0.5 + 0.24 * (new(27) - 0.5);
        let side = if c(81) < 0.78 { side } else { -side };
        let across = c(82) * 2.0 - 1.0;
        // It turns round a point on the panel's middle line, further from it the larger it is.
        let larger = if sheet { 1.7 } else { 1.0 };
        let round = if wide {
            h * 0.5 * (0.75 + 0.8 * c(83))
        } else {
            larger * (2.0 + 0.1 * h / larger * 0.5 * (0.35 * c(83) + 0.9 * long / (30.0 * size)))
        };
        let about = [w / 2.0 + across * w / 2.0 * if wide { 0.8 } else { 0.05 }, h / 2.0 + (c(84) - 0.5) * 0.04 * h];
        let far = far * if sheet { 0.66 } else { 1.0 } * (0.66 + 0.55 * c(45));
        let from = [w / 2.0 + toward.cos() * (w / 2.0 + 190.0 * far), h / 2.0 + toward.sin() * (h / 2.0 + 215.0 * far)];
        let comes = (from[0] - about[0]).hypot(from[1] - about[1]);
        let to_it = [(from[0] - about[0]) / comes, (from[1] - about[1]) / comes];
        // It leaves 30 to 115 degrees off the way it came.
        let (sin, cos) = (side * (0.55 + 1.45 * c(85))).sin_cos();
        let off = [-(to_it[0] * cos - to_it[1] * sin), -(to_it[0] * sin + to_it[1] * cos)];
        let unit = |v: [f64; 2]| {
            let long = v[0].hypot(v[1]);
            v.map(|x| x / if long == 0.0 { 1.0 } else { long })
        };
        let p = unit([-(to_it[0] + off[0]), -(to_it[1] + off[1])]);
        let turn = [about[0] + p[0] * round, about[1] + p[1] * round];
        let past = unit([off[0] - to_it[0], off[1] - to_it[1]]);
        let run = if sheet { 430.0 } else { 300.0 } + 170.0 * c(36);
        let end = [turn[0] + off[0] * run + 46.0 * new(50), turn[1] + off[1] * run * 0.95 - 40.0 * new(51)];
        let (in_by, out_by, bow) = (comes * 0.36, run * 0.34, (new(86) - 0.5) * 90.0);
        let mut path: Vec<[f64; 3]> = Vec::with_capacity(2 * STEPS as usize + 1);
        let mirrored = [90, 91].map(|k| own(seed, k) < 0.5);
        let mut put = |[x, y]: [f64; 2]| {
            let [x, y] = [if mirrored[0] { w - x } else { x }, if mirrored[1] { h - y } else { y }];
            let gone = path.last().map_or(0.0, |&[a, b, gone]| gone + (x - a).hypot(y - b) / (1.0 + 0.7 * near_the_middle(room, x, y)));
            path.push([x, y, gone]);
            gone
        };
        let first = [from[0] - to_it[0] * comes * 0.35 - to_it[1] * bow, from[1] - to_it[1] * comes * 0.35 + to_it[0] * bow];
        let second = [turn[0] - past[0] * in_by, turn[1] - past[1] * in_by];
        let mut middle = 0.0;
        for j in 0..=STEPS {
            middle = put(curved(from, first, second, turn, f64::from(j) / f64::from(STEPS)));
        }
        let first = [turn[0] + past[0] * out_by, turn[1] + past[1] * out_by];
        let second = [end[0] - off[0] * run * 0.4, end[1] - off[1] * run * 0.4];
        for j in 1..=STEPS {
            put(curved(turn, first, second, end, f64::from(j) / f64::from(STEPS)));
        }
        let (pace, passes, seed) = (0.86 + 0.28 * c(33), passes(sheet, i), seed + i * 7 + 300);
        let nth = |of: usize| (own(seed, 1) * of as f64) as usize % of;
        let cut = if speck { nth(FLAKES) } else { nth(BENDS) + if own(seed, 2) > 0.5 { 0 } else { BENDS } };
        Feather {
            number: i,
            speck,
            long,
            path,
            pace,
            from: middle - pace * flown(sheet, passes),
            dies: (passes + 190.0 + 330.0 * c(35).powf(1.1)).min(OVER),
            front: c(44) < 0.9,
            sways: [1.5 + 4.5 * new(43), 60.0 + 60.0 * new(41)],
            appears: 30.0 * c(50),
            leans: (new(42) - 0.5) * 2.1,
            rocks: [75.0 + 50.0 * new(40), new(39) * TAU],
            turns: [110.0 + 80.0 * new(45), new(46) * HALF],
            cut,
            open: 0.85 + 0.5 * own(seed, 6),
        }
    }

    fn passes(&self, room: Room) -> f64 {
        passes(room.sheet, self.number)
    }

    /// Where it is once the clock has flown so far, and how whole it is: it grows as it sets off and thins out at its end.
    fn place(&self, flown: f64) -> Option<([f64; 2], f64)> {
        let s = self.from + self.pace * flown;
        let last = self.path[self.path.len() - 1][2];
        if s <= 0.0 || s >= last {
            return None;
        }
        let b = self.path.partition_point(|p| p[2] < s).max(1);
        let ([ax, ay, a], [bx, by, b]) = (self.path[b - 1], self.path[b]);
        let (dx, dy) = (bx - ax, by - ay);
        let long = dx.hypot(dy);
        let long = if long == 0.0 { 1.0 } else { long };
        let u = (s - a) / if b == a { 1.0 } else { b - a };
        let sways = self.sways[0] * (s / self.sways[1] + self.number as f64).sin();
        let at = [ax + dx * u - dy / long * sways, ay + dy * u + dx / long * sways];
        Some((at, smooth(s / 34.0) * smooth((last - s) / 90.0)))
    }

    fn angle(&self, at: &At, t: f64) -> f64 {
        at.v[1].atan2(at.v[0]) + self.leans + 0.4 * (t / self.rocks[0] + self.rocks[1]).sin()
    }

    /// How much of its breadth shows: near the middle it banks.
    fn flat(&self, room: Room, at: &At, t: f64) -> f64 {
        (0.42 + 0.58 * (t / self.turns[0] + self.turns[1]).cos().abs()) * (1.0 - 0.45 * near_the_middle(room, at.x, at.y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIALOG: Room = Room { w: 520.0, h: 152.0, sheet: false, low: false };
    const SHEET: Room = Room { w: 760.0, h: 532.0, sheet: true, low: false };

    /// Any numbers, always the same.
    fn seeds(n: u32) -> impl Iterator<Item = u32> {
        (0..n).map(|i| i.wrapping_mul(2_654_435_761))
    }

    /// The first is where the mockup's own code has it, or its mirror's place, a little off; and they're as many.
    #[test]
    fn it_is_the_mockups_a_little_moved_and_new_each_time() {
        for (room, all, t, [x, y]) in
            [(DIALOG, 920, 60.0, [125.341, 178.117]), (DIALOG, 920, 120.0, [280.968, 72.848]), (SHEET, 505, 120.0, [337.792, 221.805])]
        {
            let first = |seed: u32| {
                let flock = Flock::new(room, seed);
                assert_eq!(flock.feathers.len(), all);
                let at = flock.at(&flock.feathers[0], t).expect("it flies");
                [at.x, at.y]
            };
            for seed in seeds(40) {
                let at = first(seed);
                let off = |v: f64, was: f64, of: f64| (v - was).abs().min((of - v - was).abs());
                let off = off(at[0], x, room.w).hypot(off(at[1], y, room.h));
                assert!(off < 45.0, "{room:?} at {t}, seed {seed}: {off} off");
                assert_eq!(at, first(seed));
                assert_ne!(at, first(seed + 1));
            }
        }
    }

    /// At any size, whichever the choice was made for: at no moment is there a black spot, a square of 80 points nearly all
    /// covered, and the feathers are off the panel in time, all of them by half a second.
    #[test]
    fn it_never_piles_up_and_leaves_the_text_in_time() {
        let sizes = [(520.0, 131.0), (520.0, 152.0), (520.0, 230.0), (520.0, 300.0), (520.0, 367.0)];
        let dialogs = sizes.map(|(w, h)| Room { w, h, ..DIALOG });
        let low = [131.0, 200.0, 288.0].map(|h| Room { h, low: true, ..DIALOG });
        let sheets = [(760.0, 532.0), (760.0, 420.0), (600.0, 532.0), (760.0, 207.0)].map(|(w, h)| Room { w, h, ..SHEET });
        let low_sheet = Room { w: 608.0, h: 252.0, sheet: true, low: true };
        let rooms = dialogs.into_iter().chain(low).chain(sheets).chain([low_sheet]);
        for (room, seed) in rooms.flat_map(|room| seeds(2).map(move |seed| (room, seed))) {
            let flock = Flock::new(room, seed);
            let window = [-220.0, -230.0, room.w + 220.0, room.h + 230.0];
            let covers = |t: f64, front: &[bool]| {
                let (wide, high) = (room.w as usize / 4, room.h as usize / 4);
                let mut covered = vec![false; wide * high];
                for tri in front.iter().flat_map(|front| flock.feathers(t, *front, window)).flat_map(cut) {
                    cover(&mut covered, [wide, high], &tri);
                }
                (covered, wide, high)
            };
            for t in (30..240).step_by(10).map(f64::from) {
                let (covered, wide, high) = covers(t, &[true, false]);
                let side = 20.min(high);
                for (x, y) in (0..=wide - 20).step_by(5).flat_map(|x| (0..=high - side).step_by(5).map(move |y| (x, y))) {
                    let on = (0..side).flat_map(|j| (0..20).map(move |i| (x + i, y + j))).filter(|(i, j)| covered[j * wide + i]).count();
                    let share = on as f64 / (20 * side) as f64;
                    assert!(share < 0.9, "{room:?}, seed {seed} at {t}: {share:.2} covered round {}, {}", x * 4 + 40, y * 4 + 40);
                }
            }
            let (covered, ..) = covers(if room.sheet { 330.0 } else { 260.0 }, &[true]);
            let share = covered.iter().filter(|c| **c).count() as f64 / covered.len() as f64;
            assert!(share < 0.03, "{room:?}, seed {seed}: {share:.3} of it covered still");
            assert!(flock.hole(230.0).is_none(), "{room:?}: it's whole");
        }
    }

    fn cut(area: Area) -> Vec<[[f32; 2]; 3]> {
        let (points, tris) = area.triangles();
        tris.iter().map(|(tri, _)| tri.map(|i| points[i])).collect()
    }

    /// Marks the squares of 4 points whose middle is in `tri`.
    fn cover(covered: &mut [bool], [wide, high]: [usize; 2], tri: &[[f32; 2]; 3]) {
        let side = |a: [f32; 2], b: [f32; 2], p: [f32; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        let least = |v: usize| tri.iter().map(|p| p[v]).fold(f32::MAX, f32::min).max(0.0) as usize / 4;
        let most = |v: usize, of: usize| ((tri.iter().map(|p| p[v]).fold(f32::MIN, f32::max).max(0.0) / 4.0) as usize + 1).min(of);
        for (x, y) in (least(0)..most(0, wide)).flat_map(|x| (least(1)..most(1, high)).map(move |y| (x, y))) {
            let p = [x as f32 * 4.0 + 2.0, y as f32 * 4.0 + 2.0];
            let [a, b, c] = [side(tri[0], tri[1], p), side(tri[1], tri[2], p), side(tri[2], tri[0], p)];
            covered[y * wide + x] |= a >= 0.0 && b >= 0.0 && c >= 0.0 || a <= 0.0 && b <= 0.0 && c <= 0.0;
        }
    }

    /// Every feather is cut whole: it covers what the mockup's does, about 0.69 of a square half as long as it is, less in one
    /// with few steps.
    #[test]
    fn every_feather_is_cut_whole() {
        for (i, cut) in CUTS.feathers.iter().flatten().enumerate() {
            let side = |a: [f32; 2], b: [f32; 2]| a[0] * b[1] - a[1] * b[0];
            let covers: f32 = self::cut(cut.clone()).iter().map(|[a, b, c]| (side(*a, *b) + side(*b, *c) + side(*c, *a)).abs() / 2.0).sum();
            assert!((0.5..0.8).contains(&covers), "{i}: {covers}");
        }
        assert!(CUTS.flakes.iter().all(|flake| !flake.is_empty()));
    }

    #[test]
    fn each_choice_is_of_as_many_tries_as_there_are() {
        for (sheet, h, _, chosen) in CHOSEN {
            let tries = if sheet { 20 } else { 12 };
            assert!(chosen.bytes().all(|c| c == b'.' || c - b'a' < tries), "{h}");
        }
    }
}
