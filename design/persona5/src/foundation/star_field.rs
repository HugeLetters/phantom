//! The stars on the torn poster's black shard (#1012, rounds 2 and 3), after the game's menu: each a small
//! solid star inside nested outlines, laid over its neighbours so their lines end at its edge. Every
//! star is round 1's: the same five points and the same line to gap.
//!
//! The field is endless and fixed: a star's place, size, turn, brightness and direction come from its
//! cell's number alone, counted from the window's top right corner. So it keeps to that corner as the
//! window is resized, with nothing jumping and no seam.
//!
//! **Moving** (round 3), the outlines of each star travel out from its middle, or in to it, for ever.
//! `P5_STARS=game` or `slow` picks the speed; without it, and with Reduced Motion, they stand as B's do.
//! [`Star::draw`] draws a frame from paths and `star_field.wgsl` in a shader (`P5_STARS_BY=paths`); the two
//! must agree.

use std::cell::{Cell, RefCell};

use super::grounds::shard_white;
use super::*;
use rune::{ElementShader, FillRule, Live, Path, ShaderSpec, ShaderUniforms};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stars {
    /// Round 1's one big star, which `Dir::window` draws.
    One,
    /// A: scattered, off-white on black, some with mid grey for the black.
    Game,
    /// B: A's layout in round 1's dark colours.
    Quiet,
    /// C: one star over and over, in B's colours.
    Repeat,
    /// V1: B with some of its stars a touch brighter.
    Slight,
    /// V2: the same, a little more.
    More,
}

/// Round 1's star, by the distance between its outlines: the solid star's points and an outline's width.
const CORE: f32 = 26.0 / 34.0;
const LINE: f32 = 13.0 / 34.0;
/// How much of a star's own black always parts its moving lines from its neighbours.
const RIM: f32 = 0.25;
/// The part of a cycle in which the solid star opens into an outline.
const OPEN: f32 = 0.45;

/// Seconds for a star's outlines to travel as far as from one to the next, in the game: 178 of its frames,
/// the same for every star. A frame less than 3 s, so that a clip at 60 fps loops.
pub const GAME_CYCLE: f64 = 178.0 / 60.0;
/// The same for a window that's looked at all day.
pub const SLOW_CYCLE: f64 = 3.0 * GAME_CYCLE;

/// Each cell's brightness times two, plus one where the outlines travel in: made by
/// `tools/star-spread.py`, and repeated every twelve cells.
const N: i32 = 12;
const SPREAD: [&[u8; 12]; 12] = [
    b"121530704725",
    b"646074372512",
    b"531430605126",
    b"063075372413",
    b"525652604726",
    b"712061471412",
    b"025753614275",
    b"502061431407",
    b"437535616372",
    b"742063434041",
    b"421751616373",
    b"752063430506",
];
fn spread(i: i32, j: i32) -> u8 {
    SPREAD[j.rem_euclid(N) as usize][i.rem_euclid(N) as usize] - b'0'
}

#[derive(Clone, Copy)]
struct Star {
    at: [f32; 2],
    /// From one outline to the next, along a point.
    pitch: f32,
    /// Outlines round the solid star.
    rings: u32,
    turn: f32,
    grey: bool,
    /// Which lies over which: the higher over the lower.
    over: f32,
    /// Which of the pattern's brightnesses, from the darkest.
    level: usize,
    inward: bool,
    /// Where in the cycle it starts.
    phase: f32,
}

impl Star {
    /// To the points' ends, with the gap that parts it from its neighbours.
    fn reach(&self) -> f32 {
        self.pitch * (CORE + self.rings as f32 + 1.0 - LINE)
    }
    fn outline(&self, r: f32) -> Vec<[f32; 2]> {
        (0..10)
            .map(|i| {
                let a = self.turn + i as f32 * std::f32::consts::TAU / 10.0;
                let k = if i % 2 == 0 { r } else { r * 0.56 };
                [self.at[0] + a.cos() * k, self.at[1] + a.sin() * k]
            })
            .collect()
    }
    /// Where this star is in its cycle at `cycles`, 0 to 1: at 0 it's B's star.
    fn cycle(&self, cycles: f32) -> f32 {
        let at = (cycles + self.phase).rem_euclid(1.0);
        if self.inward { (1.0 - at).rem_euclid(1.0) } else { at }
    }
    /// All its lines as one shape, over the star's own ground where it has one to cover what's under it.
    /// `at` is where in the cycle it is.
    fn draw(&self, sh: Shape, ground: Option<Color>, line: Color, at: f32) -> Shape {
        let mut path = Path::new();
        let mut add = |r: f32| {
            let mut p = std::mem::take(&mut path);
            for (i, q) in self.outline(r).into_iter().enumerate() {
                p = if i == 0 { p.move_to(q) } else { p.line_to(q) };
            }
            path = p.close();
        };
        // The next solid star grows inside the one that's opening.
        let next = at - (1.0 - CORE);
        if next > 0.0 {
            add(self.pitch * next);
        }
        let far = self.rings as f32 + CORE + 1.0 - LINE - RIM;
        for k in 0..=self.rings {
            let out = CORE + k as f32 + at;
            let inn = if k == 0 { opening(at) } else { out - LINE };
            if inn < far {
                if inn > 0.0 {
                    add(self.pitch * inn);
                }
                add(self.pitch * out.min(far));
            }
        }
        let sh = if let Some(c) = ground { sh.fill(self.outline(self.reach()), c) } else { sh };
        sh.fill_path_with(&path, FillRule::EvenOdd, line)
    }
}

/// How wide the hole in the solid star is, `at` through the cycle: from nothing at 0 it opens fast, then
/// follows the outline at a line's distance.
fn opening(at: f32) -> f32 {
    if at >= OPEN {
        return CORE - LINE + at;
    }
    let (e, end) = (at / OPEN, CORE - LINE + OPEN);
    e * (2.0 * end - OPEN) + e * e * (OPEN - end)
}

/// How far `p` is outside the convex `room`; 0 within.
fn outside(p: [f32; 2], room: &[[f32; 2]]) -> f32 {
    let n = room.len();
    // Clockwise on the screen, as every room here is.
    (0..n)
        .map(|i| {
            let (a, b) = (room[i], room[(i + 1) % n]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            (dy * (p[0] - a[0]) - dx * (p[1] - a[1])) / dx.hypot(dy)
        })
        .fold(0.0, f32::max)
}

/// The cells whose stars may show in `w` × `h`, with their middles: a lattice of `step` whose every other
/// row is half a step along, tilted, with its first cell `off` from the window's top right corner. The tilt
/// lets a level strip between two panes cross several rows, so some stars show whole at any height.
fn lattice((w, h): (f32, f32), step: [f32; 2], off: [f32; 2]) -> Vec<(i32, i32, [f32; 2])> {
    let far = ((w.hypot(h) + 200.0) / step[0].min(step[1])).ceil() as i32;
    let (sin, cos) = TILT.sin_cos();
    let mut all = vec![];
    for j in -far..=far {
        for i in -far..=far {
            let x = (i as f32 + if j.rem_euclid(2) == 1 { 0.5 } else { 0.0 }) * step[0] + off[0];
            let y = j as f32 * step[1] + off[1];
            let p = [w + x * cos - y * sin, x * sin + y * cos];
            if p[0] > -200.0 && p[0] < w + 200.0 && p[1] > -200.0 && p[1] < h + 200.0 {
                all.push((i, j, p));
            }
        }
    }
    all
}
const TILT: f32 = -0.16;

/// Every star but C's: small ones over a few big ones, over a layer of the biggest that leaves no bare
/// ground and stays at the darkest brightness.
fn scattered(size: (f32, f32)) -> Vec<Star> {
    // The scatter, of some hundreds tried, that shows the most whole stars in the windows' strips.
    const SEED: u32 = 41;
    let random = |i: i32, j: i32, n: u32| noise((i + 4096) as u32 * 8209 + (j + 4096) as u32 * 131 + n * 7919 + SEED * 104729);
    let turned = |k: f32| k * std::f32::consts::TAU / 5.0;
    let under = lattice(size, [105.0, 90.0], [0.0, 0.0]).into_iter().map(|(i, j, at)| {
        let r = |n: u32| random(i, j, n + 20);
        Star {
            at,
            pitch: 14.0 + 2.0 * r(1),
            rings: 6,
            turn: turned(r(4)),
            grey: r(5) < 0.16,
            over: r(6) - 20.0,
            level: 0,
            inward: spread(i + 5, j + 2) % 2 == 1,
            phase: r(7),
        }
    });
    let mut all: Vec<Star> = lattice(size, [44.0, 38.0], [0.0, 0.0])
        .into_iter()
        .map(|(i, j, p)| {
            let r = |n: u32| random(i, j, n);
            let (pitch, rings) = match r(0) {
                k if k < 0.50 => (8.0 + 1.5 * r(1), 2),
                k if k < 0.82 => (10.0 + 2.0 * r(1), 3),
                _ => (14.0 + 2.0 * r(1), 5),
            };
            Star {
                at: [p[0] + (r(2) - 0.5) * 14.0, p[1] + (r(3) - 0.5) * 12.0],
                pitch,
                rings,
                turn: turned(r(4)),
                grey: r(5) < 0.16,
                over: r(6) - rings as f32,
                level: usize::from(spread(i, j) / 2),
                inward: spread(i, j) % 2 == 1,
                phase: r(7),
            }
        })
        .chain(under)
        .collect();
    all.sort_by(|a, b| a.over.total_cmp(&b.over));
    all
}

/// C's stars, side by side: none covers another.
fn repeated(size: (f32, f32)) -> Vec<Star> {
    lattice(size, [47.0, 39.0], [0.0, 68.0])
        .into_iter()
        .map(|(_, _, at)| Star {
            at,
            pitch: 8.0,
            rings: 2,
            turn: TILT - std::f32::consts::FRAC_PI_2,
            grey: false,
            over: 0.0,
            level: 0,
            inward: false,
            phase: 0.0,
        })
        .collect()
}

thread_local! {
    /// Seconds the stars have moved, set by the sketch's `poll`.
    static CLOCK: Cell<f64> = const { Cell::new(0.0) };
    /// The cycles for the shader when nothing else redraws (the benchmark).
    static LIVE: RefCell<Option<Live<f32>>> = const { RefCell::new(None) };
}
pub fn set_clock(t: f64) {
    CLOCK.set(t);
}
pub fn drive(live: &Live<f32>) {
    LIVE.set(Some(live.clone()));
}

/// Seconds for one cycle of the stars, or nothing where they stand still.
fn speed(reduced: bool) -> Option<f64> {
    match env("P5_STARS").as_deref() {
        _ if reduced => None,
        None => None,
        Some("game") => Some(GAME_CYCLE),
        Some("slow") => Some(SLOW_CYCLE),
        Some(s) => panic!("P5_STARS: game or slow, not {s}"),
    }
}

impl Stars {
    /// The brightnesses its lines come in, the darkest first: B's own.
    fn lines(self) -> [&'static str; 4] {
        match self {
            Stars::Slight => ["#33302f", "#383534", "#3e3b39", "#44403f"],
            Stars::More => ["#33302f", "#3d3a38", "#484443", "#534f4d"],
            _ => ["#33302f"; 4],
        }
    }

    /// The stars that show in the convex `room` of a `size` window. They run out past its edges.
    pub fn draw(self, sh: Shape, size: (f32, f32), room: &[[f32; 2]], reduced: bool) -> Shape {
        let all = if self == Stars::Repeat { repeated(size) } else { scattered(size) };
        let grey = hex("#828180");
        let lines = self.lines().map(hex);
        // The spread's proof: brightnesses, or directions, in colours nobody can mix up.
        let shown_as = env("P5_STARS_SHOW");
        let proof = |s: &Star| match shown_as.as_deref() {
            Some("brightness") => Some(hex(["#2b4c7e", "#2fa39a", "#f2c14e", "#e4572e"][s.level])),
            Some("direction") => Some(hex(if s.inward { "#e4572e" } else { "#3f8efc" })),
            _ => None,
        };
        let cycles = speed(reduced).map(|p| (CLOCK.get() / p).fract() as f32);
        let shown = all.iter().filter(|s| outside(s.at, room) < s.reach());
        let before = sh.ops.len();
        let sh = shown.fold(sh, |sh, s| {
            let at = cycles.map_or(0.0, |c| s.cycle(c));
            match self {
                Stars::Game => s.draw(sh, Some(if s.grey { grey } else { black() }), shard_white(), at),
                Stars::Repeat => s.draw(sh, None, lines[0], at),
                _ => s.draw(sh, Some(black()), proof(s).unwrap_or(lines[s.level]), at),
            }
        });
        if env("P5_COUNT").is_some() {
            println!("{self:?} {size:?}: {} shapes for the stars", sh.ops.len() - before);
        }
        sh
    }

    /// The moving stars as one element for the window's top right corner, drawn by the GPU, where they
    /// move and this version has a shader. `edge` is the x of the off-white shard's right edge at the top
    /// and at the bottom, `hidden` the boxes (left, top, right, bottom) nothing shows through.
    pub fn shaded(self, (w, h): (f32, f32), edge: [f32; 2], hidden: &[[f32; 4]], reduced: bool) -> Option<El> {
        static SPEC: std::sync::LazyLock<ShaderSpec> = std::sync::LazyLock::new(|| ShaderSpec::new(include_str!("star_field.wgsl")));
        let by_paths = env("P5_STARS_BY").as_deref() == Some("paths");
        let period = speed(reduced).filter(|_| !by_paths && matches!(self, Stars::Quiet | Stars::Slight | Stars::More))?;
        let live = LIVE.with_borrow(Clone::clone);
        let all = ShaderUniforms::new();
        let mut all = match &live {
            Some(l) => all.live_f32(l),
            None => all.f32((CLOCK.get() / period).fract() as f32),
        };
        all = all.vec2([edge[0] - w, (edge[1] - edge[0]) / h]).f32(hidden.len().min(4) as f32);
        for c in self.lines() {
            let c = u32::from_str_radix(&c[1..], 16).unwrap();
            for v in [c >> 16, c >> 8 & 255, c & 255] {
                all = all.f32(v as f32 / 255.0);
            }
        }
        let cells: Vec<u32> = (0..N * N).map(|c| u32::from(spread(c % N, c / N))).collect();
        for eight in cells.chunks(8) {
            all = all.f32(eight.iter().rev().fold(0, |v, c| v << 3 | c) as f32);
        }
        for b in hidden.iter().take(4) {
            all = all.vec4([b[0] - w, b[1], b[2] - w, b[3]]);
        }
        let wide = (w - edge[0].min(edge[1])).ceil();
        if env("P5_STARS_BY").as_deref() == Some("slot") {
            // Only the benchmark asks: nothing here paints it.
            return Some(rune::effect(1).size(wide, h).pin(Some(w - wide), Some(0.0), None, None).inert());
        }
        let e = el().size(wide, h).fill(black()).shader(ElementShader::new(&*SPEC).uniforms(all));
        Some(e.pin(Some(w - wide), Some(0.0), None, None).inert())
    }
}
