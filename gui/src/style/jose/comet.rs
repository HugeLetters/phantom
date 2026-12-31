//! The comet: a lemon trail along a way, and the star at its end, which swells a little as it gets there, settles and rests.
//! A tooltip's flies under its words; the notices' popover's is the rim of its plate.

use rune::{Color, Shape};

use super::palette::LEMON_GLOW;
use super::shapes::{Outline, ease, glow, star};

/// How long the star takes to swell and settle.
const SETTLES: f32 = 0.2;
/// How much larger it is at its largest.
const SWELLS: f32 = 0.25;

/// How long a comet whose trail is out in `flight` seconds takes to come to rest. The trail eases into its end, so the star
/// begins to swell a hair before the flight is over.
pub fn lasts(flight: f32) -> f32 {
    0.9 * flight + SETTLES
}

/// How large the star is, of its size at rest, `secs` into such a flight: it grows as it flies, swells once and settles.
pub fn size(secs: f32, flight: f32) -> f32 {
    let settles = ((secs - 0.9 * flight) / SETTLES).clamp(0.0, 1.0);
    ease(0.0, flight, secs) * (1.0 + SWELLS * (std::f32::consts::PI * settles).sin())
}

/// The star, `r` in radius: lemon with a white middle and a glow of its own.
pub fn head(shape: Shape, at: [f32; 2], r: f32, turn: f32) -> Shape {
    if r < 0.6 {
        return shape;
    }
    let points = star(at, r, turn);
    let shape = glow(shape, &points, r * 0.7, Color::srgb(LEMON_GLOW), 0.42);
    shape.fill(points, Color::srgb(0xffec1f)).fill(star(at, r * 0.5, turn), Color::srgb(0xfffef0))
}

/// A trail along `points`, as wide at each as `wide` says for how far along it is, 0 to 1.
pub fn ribbon(points: &[[f32; 2]], wide: impl Fn(f32) -> f32) -> Outline {
    let n = points.len();
    if n < 2 {
        return Outline::new();
    }
    let side = |i: usize, way: f32| {
        let (a, b) = (points[i.saturating_sub(1)], points[(i + 1).min(n - 1)]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let half = way * wide(i as f32 / (n - 1) as f32) / 2.0 / dx.hypot(dy).max(1e-3);
        [points[i][0] - dy * half, points[i][1] + dx * half]
    };
    (0..n).map(|i| side(i, 1.0)).chain((0..n).rev().map(|i| side(i, -1.0))).collect()
}

fn far(a: [f32; 2], b: [f32; 2]) -> f32 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// The first `part` of `points`, by length.
pub fn part_of(points: &[[f32; 2]], part: f32) -> Vec<[f32; 2]> {
    let mut left = part.clamp(0.0, 1.0) * points.windows(2).map(|two| far(two[0], two[1])).sum::<f32>();
    let mut kept: Vec<[f32; 2]> = points.first().copied().into_iter().collect();
    for two in points.windows(2) {
        let long = far(two[0], two[1]);
        if left < long {
            let u = left / long.max(1e-3);
            kept.push([two[0][0] + (two[1][0] - two[0][0]) * u, two[0][1] + (two[1][1] - two[0][1]) * u]);
            break;
        }
        left -= long;
        kept.push(two[1]);
    }
    kept
}

/// A curve from `from` to `to`, bent toward `one` and `two`, in `steps`.
pub fn curve(from: [f32; 2], one: [f32; 2], two: [f32; 2], to: [f32; 2], steps: usize) -> impl Iterator<Item = [f32; 2]> {
    (1..=steps).map(move |k| {
        let u = k as f32 / steps as f32;
        let v = 1.0 - u;
        let share = [v * v * v, 3.0 * v * v * u, 3.0 * v * u * u, u * u * u];
        [0, 1].map(|i| share[0] * from[i] + share[1] * one[i] + share[2] * two[i] + share[3] * to[i])
    })
}
