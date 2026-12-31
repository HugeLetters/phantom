//! The keyboard's focus on a button ([SPEC: Buttons](../../../../design/persona5/SPEC.md#buttons-1)): a comet runs round it in place of
//! its rim, its tail reaching all the way round behind it. It lays the ring as it comes, once round, and draws it in as it goes.
//! Under the pointer the button's face is laid over it, a gap of night between them: cyan and white wouldn't show on lemon.

use rune::{Color, Shape};

use kit::{ButtonData, Spring, Ui};

use super::shapes::{Outline, circle, inflate, wave};

const COMES: Spring = Spring { omega: 11.0, zeta: 1.0 };
const GOES: Spring = Spring { omega: 24.0, zeta: 1.0 };
/// How many times round a second.
const PACE: f64 = 0.5;
/// How wide its line is, as the rim it takes the place of.
const WIDE: f32 = 3.0;
/// How far apart the points of its ring are.
const STEP: f32 = 1.5;

/// The end of its tail, and its body.
const TAIL: u32 = 0x2391c4;
const COMET: u32 = 0x8ff4ff;
/// The end of its tail with no glass behind it.
const LIT_TAIL: u32 = 0x62d2f7;

/// The comet, as far as it has come.
#[derive(Clone, Copy)]
pub struct Comet {
    /// 0 gone to 1 there; the part of its ring that's laid.
    pub come: f32,
    going: bool,
    still: bool,
    unseen: bool,
}

pub fn comet(ui: &Ui, b: &ButtonData) -> Comet {
    on(ui, b.key, b.flags.focused && !b.flags.disabled)
}

/// The comet on what's keyed `key`, `focused` or not.
pub fn on(ui: &Ui, key: &str, focused: bool) -> Comet {
    // A window behind another shows no focus. One where nothing moves can't tell.
    let on = focused && (ui.runs() || ui.still());
    let to = f32::from(u8::from(on));
    let come = if ui.reduced_motion() { to } else { ui.spring(key, "focus", to, if on { COMES } else { GOES }) };
    Comet { come: come.clamp(0.0, 1.0), going: !on, still: ui.still(), unseen: false }
}

impl Comet {
    pub fn shows(self) -> bool {
        !self.unseen && self.come > 0.003
    }

    /// It has come, and isn't drawn.
    pub fn unseen(self) -> Comet {
        Comet { unseen: true, ..self }
    }

    /// Where its head is on a ring of `n` points, at `t` seconds: at the top right corner, where a ring begins, if it stands still.
    fn head(self, t: f64, n: usize) -> f32 {
        if self.still {
            return 0.0;
        }
        let ahead = if self.going { 0.0 } else { f64::from(1.0 - self.come) };
        ((t * PACE + 0.1 - ahead).rem_euclid(1.0) as f32) * n as f32
    }
}

/// A ring's points, evenly spaced and clockwise from its top right corner, and which way is out at each.
struct Ring {
    at: Outline,
    out: Outline,
}

impl Ring {
    fn along(track: &[[f32; 2]], n: usize) -> Ring {
        let first = (0..track.len()).max_by(|&i, &j| (track[i][0] - track[i][1]).total_cmp(&(track[j][0] - track[j][1]))).unwrap_or(0);
        let point = |i: usize| track[(first + i) % track.len()];
        let step = long(track) / n as f32;
        let (mut side, mut gone) = (0, 0.0);
        let at: Outline = (0..n)
            .map(|k| {
                let far = step * k as f32;
                loop {
                    let (a, b) = (point(side), point(side + 1));
                    let wide = (b[0] - a[0]).hypot(b[1] - a[1]);
                    if gone + wide >= far || side + 1 >= track.len() {
                        let u = ((far - gone) / wide.max(1e-3)).clamp(0.0, 1.0);
                        return [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u];
                    }
                    (side, gone) = (side + 1, gone + wide);
                }
            })
            .collect();
        let out = inflate(&at, 1.0).iter().zip(&at).map(|(o, p)| [o[0] - p[0], o[1] - p[1]]).collect();
        Ring { at, out }
    }

    /// This one `k` of the way to `other`, which has as many points.
    fn toward(&self, other: &Ring, k: f32) -> Ring {
        let mix = |a: &Outline, b: &Outline| a.iter().zip(b).map(|(a, b)| [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]).collect();
        Ring { at: mix(&self.at, &other.at), out: mix(&self.out, &other.out) }
    }

    fn point(&self, i: usize, off: f32) -> [f32; 2] {
        let (p, o) = (self.at[i % self.at.len()], self.out[i % self.at.len()]);
        [p[0] + o[0] * off, p[1] + o[1] * off]
    }

    fn head(&self, head: f32) -> [f32; 2] {
        let (i, u) = (head as usize, head.fract());
        let (a, b) = (self.point(i, 0.0), self.point(i + 1, 0.0));
        [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u]
    }

    /// The pieces of the comet's line: each point it's between, and how near the head its two ends are, 1 at it and 0 once round behind.
    fn laid(&self, c: Comet, head: f32) -> impl Iterator<Item = (usize, [f32; 2])> {
        let n = self.at.len();
        (0..n).filter_map(move |i| {
            let behind = (head - i as f32).rem_euclid(n as f32);
            let near = |behind: f32| 1.0 - behind.max(0.0) / n as f32;
            (behind <= c.come * n as f32).then(|| (i, [near(behind), near(behind - 1.0)]))
        })
    }

    /// The four corners of piece `i` of a line `wide` at its two ends.
    fn piece(&self, i: usize, wide: [f32; 2]) -> [[f32; 2]; 4] {
        [self.point(i, wide[0] / 2.0), self.point(i + 1, wide[1] / 2.0), self.point(i + 1, -wide[1] / 2.0), self.point(i, -wide[0] / 2.0)]
    }
}

fn long(track: &[[f32; 2]]) -> f32 {
    (0..track.len()).map(|i| (track[i], track[(i + 1) % track.len()])).map(|(a, b)| (b[0] - a[0]).hypot(b[1] - a[1])).sum()
}

/// How bright the line is that near its head: its last fifth is all tail.
fn bright(near: f32) -> f32 {
    ((near - 0.22) / 0.78).max(0.0)
}

/// Its color over the night; `lit` keeps its tail bright where no glass is behind it.
fn in_sky(near: f32, lit: f32) -> Color {
    let u = bright(near);
    Color::srgb(TAIL)
        .mix(Color::srgb(LIT_TAIL), lit)
        .mix(Color::srgb(COMET), (u * 1.5).min(1.0))
        .mix(Color::WHITE, ((u - 0.8) / 0.2).clamp(0.0, 1.0))
}

/// Its glow on the night, `strong` at the head and `within` of that inside the ring. Bands rather than a blur, which would need a sheet
/// of its own on every frame.
fn glow(shape: Shape, ring: &Ring, c: Comet, t: f64, [strong, within]: [f32; 2]) -> Shape {
    /// How many bands lie over each other, and how far the widest reaches out of the ring and into it, where a corner has no room for more.
    const BANDS: u8 = 11;
    const REACH: [f32; 2] = [9.0, -2.4];
    const HALO: f32 = 13.0;
    let head = c.head(t, ring.at.len());
    // Faint round a short ring, whose ends it would show as blocks.
    let strong = strong * c.come * c.come;
    let (mut points, mut colors) = (Vec::new(), Vec::new());
    for band in 1..=BANDS {
        let part = f32::from(band) / f32::from(BANDS);
        for (i, near) in ring.laid(c, head) {
            let u = bright(near[0]);
            if u > 0.06 {
                for (reach, strong) in REACH.into_iter().zip([strong, strong * within]) {
                    let [a, b, c, d] =
                        [ring.point(i, reach * part), ring.point(i + 1, reach * part), ring.point(i + 1, 0.0), ring.point(i, 0.0)];
                    points.extend([a, b, c, a, c, d]);
                    colors.extend([Color::srgb(COMET).alpha(0.075 * u * u * strong); 2]);
                }
            }
        }
    }
    let at = ring.head(head);
    (1..=BANDS).fold(shape.triangles(points, colors), |shape, band| {
        let r = HALO * f32::from(band) / f32::from(BANDS);
        shape.fill(circle(at[0], at[1], r * c.come), Color::srgb(COMET).alpha(0.055 * strong))
    })
}

/// `c` at `t` seconds, under a button's face: along its rim `rest`, and `over` of the way to `out`, where the face it has under the pointer
/// comes over it with a gap of night between them. `held` down, it's brighter.
pub fn run(shape: Shape, c: Comet, t: f64, [rest, out]: [&[[f32; 2]]; 2], over: f32, held: f32) -> Shape {
    if !c.shows() {
        return shape;
    }
    let n = ((long(rest) / STEP) as usize).clamp(48, 600);
    let ring = Ring::along(rest, n);
    let ring = if over > 0.003 { ring.toward(&Ring::along(out, n), over) } else { ring };
    let k = over.min(1.0);
    let shape = glow(shape, &ring, c, t, [1.0 + 0.4 * k + 0.5 * held, 1.0 - 0.8 * k]);
    line(shape, &ring, c, t, [WIDE + 0.3 * k, WIDE - k], 7.0 + 1.5 * k + 2.0 * held, |near| in_sky(near, k))
}

/// The comet: a line `wide` at its head and at its tail's end, and the star, `size` from its middle to a point.
fn line(shape: Shape, ring: &Ring, c: Comet, t: f64, wide: [f32; 2], size: f32, color: impl Fn(f32) -> Color) -> Shape {
    let head = c.head(t, ring.at.len());
    let (mut points, mut colors) = (Vec::new(), Vec::new());
    // It thins away with its last stretch, which would be a block beside the star.
    let whole = (6.0 * c.come).min(1.0);
    for (i, near) in ring.laid(c, head) {
        let [a, b, c, d] = ring.piece(i, near.map(|near| (wide[1] + (wide[0] - wide[1]) * near) * whole));
        points.extend([a, b, c, a, c, d]);
        colors.extend([color(near[0]); 2]);
    }
    let rays = star(ring.head(head), size * c.come * twinkle(c, t));
    rays.into_iter().fold(shape.triangles(points, colors), |shape, ray| shape.fill(ray, Color::WHITE))
}

fn twinkle(c: Comet, t: f64) -> f32 {
    if c.still { 1.0 } else { 1.0 + 0.1 * wave(t, 7.0, 0.0) }
}

/// A star of four points, in two pieces.
fn star([x, y]: [f32; 2], r: f32) -> [Outline; 2] {
    let thin = r * 0.22;
    [vec![[x - r, y], [x, y - thin], [x + r, y], [x, y + thin]], vec![[x, y - r], [x + thin, y], [x, y + r], [x - thin, y]]]
}
