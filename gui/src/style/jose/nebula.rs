//! The two pictures the sky is laid on, each worked out once: the nebulae, and the light round the small stars. Both are soft,
//! so they're small and drawn larger, and look the same at any scale.

use std::cell::RefCell;
use std::collections::VecDeque;

use rune::Pixels;

use super::shapes::{ease, noise};

/// Value noise at `(x, y)`: random values on a unit grid, smoothly between. 0 to 1.
fn vnoise(x: f32, y: f32, seed: u32) -> f32 {
    let (xi, yi) = (x.floor(), y.floor());
    let (fx, fy) = (x - xi, y - yi);
    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let at = |i: i32, j: i32| noise((i as u32).wrapping_mul(73_856_093) ^ (j as u32).wrapping_mul(19_349_663) ^ seed);
    let (i, j) = (xi as i32, yi as i32);
    let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1));
    a + (b - a) * ux + (c - a) * uy + (a - b - c + d) * ux * uy
}

/// `octaves` of value noise, each finer and half as strong, `shaped` first. 0 to 1.
fn octaves(x: f32, y: f32, octaves: u32, finer: f32, seeds: impl Fn(u32) -> u32, shaped: impl Fn(f32) -> f32) -> f32 {
    let (mut sum, mut amp, mut f, mut all) = (0.0, 0.5, 1.0, 0.0);
    for o in 0..octaves {
        sum += amp * shaped(vnoise(x * f, y * f, seeds(o)));
        all += amp;
        amp *= 0.5;
        f *= finer;
    }
    sum / all
}

fn fbm(x: f32, y: f32, count: u32, seed: u32) -> f32 {
    octaves(x, y, count, 2.03, |o| seed.wrapping_add(o * 1013), |n| n)
}

/// Bright where the noise crosses its middle, so it draws thin filaments.
fn ridged(x: f32, y: f32, count: u32, seed: u32) -> f32 {
    let shaped = |n: f32| {
        let n = 1.0 - (n * 2.0 - 1.0).abs();
        n * n
    };
    octaves(x, y, count, 2.1, |o| seed.wrapping_add(o * 7919), shaped)
}

/// The blues of the clouds, from the sky's deep navy up to a pale cyan core.
const RAMP: [(f32, [f32; 3]); 5] = [
    (0.0, [12.0, 52.0, 116.0]),
    (0.35, [47.0, 98.0, 176.0]),
    (0.65, [74.0, 127.0, 224.0]),
    (0.85, [127.0, 180.0, 255.0]),
    (1.0, [207.0, 230.0, 255.0]),
];

fn ramp(v: f32) -> [u8; 3] {
    let k = RAMP.iter().position(|r| r.0 >= v).unwrap_or(RAMP.len() - 1).max(1);
    let (a, b) = (RAMP[k - 1], RAMP[k]);
    let u = ((v - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
    std::array::from_fn(|i| (a.1[i] + (b.1[i] - a.1[i]) * u).round() as u8)
}

/// A nebula picture's size: 3 points to a pixel over the approved window. A larger window draws it larger.
const NEBULA: [u32; 2] = [360, 240];

/// The clouds of `seed`: noise bent through itself, so they billow at every size, with dark dust lanes and bright filaments,
/// in a broad band from the window's upper right down to its middle.
fn nebula(seed: u32) -> Vec<u8> {
    let [wide, high] = NEBULA;
    let mut out = vec![0u8; (wide * high * 4) as usize];
    for (n, pixel) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((n as u32 % wide) as f32 / wide as f32, (n as u32 / wide) as f32 / high as f32);
        let band = 1.0 - (y - (0.15 + (1.0 - x) * 0.55)).abs() * 2.2;
        let broad = fbm(x * 2.2, y * 2.2, 3, seed.wrapping_add(11));
        let mask = ease(0.55, 0.95, band * 0.6 + broad * 0.7 + x * 0.25 - 0.2);
        // Its color where it's clear too, or a clear pixel's black would darken its neighbor.
        pixel[..3].copy_from_slice(&ramp(0.0));
        if mask <= 0.001 {
            continue;
        }
        let (sx, sy) = (x * 3.75, y * 2.7);
        let (qx, qy) = (fbm(sx, sy, 3, seed.wrapping_add(21)), fbm(sx + 5.2, sy + 1.3, 3, seed.wrapping_add(22)));
        let bent = fbm(sx + 3.0 * qx, sy + 3.0 * qy, 4, seed.wrapping_add(23));
        let dust = ridged(sx * 0.9 + 2.0 * qy, sy * 0.9 + 2.0 * qx, 3, seed.wrapping_add(31));
        let v = ease(0.32, 0.78, bent) * mask * (1.0 - 0.85 * ease(0.62, 0.9, dust));
        let filament = ridged(sx * 1.6 + 1.5 * qx, sy * 1.6 + 1.5 * qy, 3, seed.wrapping_add(41));
        let glow = (v + 0.45 * ease(0.72, 0.95, filament) * mask * v.sqrt()).min(1.0);
        pixel[..3].copy_from_slice(&ramp(glow));
        pixel[3] = ((v * 1.1).min(0.92) * 255.0).round() as u8;
    }
    out
}

/// The night in the windows cut in a card ([`super::body`]): 512 by 256 points at 2 to a pixel. Clouds as the sky's, over all of it, and no brighter than
/// cream letters read on.
pub fn pane() -> Pixels {
    let [wide, high] = [256u32, 128u32];
    let base = [8.0, 25.0, 84.0];
    let mut out = Vec::with_capacity((wide * high * 4) as usize);
    for n in 0..wide * high {
        let (x, y) = ((n % wide) as f32 / 44.0, (n / wide) as f32 / 26.0);
        let (qx, qy) = (fbm(x, y, 3, 21), fbm(x + 5.2, y + 1.3, 3, 22));
        let bent = fbm(x + 3.0 * qx, y + 3.0 * qy, 4, 23);
        let dust = ridged(x * 0.9 + 2.0 * qy, y * 0.9 + 2.0 * qx, 3, 31);
        let v = ease(0.3, 0.74, bent) * (1.0 - 0.7 * ease(0.62, 0.9, dust));
        let cloud = [46.0, 94.0, 184.0];
        let deep = 1.0 - 0.5 * ease(0.55, 0.3, bent);
        out.extend((0..3).map(|i| ((base[i] * deep) + (cloud[i] - base[i]) * v * 0.82).round() as u8));
        out.push(255);
    }
    Pixels::from_rgba(wide, high, out)
}

/// Two nebulae in one picture, one giving way to the other in [`STEPS`]: each step is mixed once, and is too small to see.
pub struct Nebulae {
    both: [Vec<u8>; 2],
    /// The steps last asked for: each window may be at another.
    mixed: RefCell<VecDeque<(u32, Pixels)>>,
}

const STEPS: f32 = 96.0;
/// How much of them shows.
const SHOWN: f32 = 0.55;

impl Nebulae {
    pub fn new(seeds: [u32; 2]) -> Self {
        Self { both: seeds.map(nebula), mixed: RefCell::default() }
    }

    /// The picture with the first gone `turned` of the way, 0 to 1, to the second.
    pub fn at(&self, turned: f32) -> Pixels {
        let step = (turned * STEPS).round() as u32;
        let mut mixed = self.mixed.borrow_mut();
        if let Some((_, made)) = mixed.iter().find(|(of, _)| *of == step) {
            return made.clone();
        }
        let t = step as f32 / STEPS;
        let [first, second] = &self.both;
        let mut out = vec![0u8; first.len()];
        for ((out, a), b) in out.as_chunks_mut::<4>().0.iter_mut().zip(first.as_chunks::<4>().0).zip(second.as_chunks::<4>().0) {
            let [of_a, of_b] = [f32::from(a[3]) * (1.0 - t), f32::from(b[3]) * t];
            let all = of_a + of_b;
            let share = if all > 0.0 { of_b / all } else { t };
            (0..3).for_each(|i| out[i] = (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * share).round() as u8);
            out[3] = (all * SHOWN).round() as u8;
        }
        let made = Pixels::from_rgba(NEBULA[0], NEBULA[1], out);
        mixed.truncate(3);
        mixed.push_front((step, made.clone()));
        made
    }
}

/// The small stars lie one to a cell, two layers of cells over each other, and all of them again past [`FIELD`]. `sky.wgsl`
/// has the same.
const CELL: f32 = 20.0;
const CELLS: [u32; 2] = [96, 60];
/// How many points the picture of their light covers before it's drawn again beside itself.
pub const FIELD: [f32; 2] = [CELLS[0] as f32 * CELL, CELLS[1] as f32 * CELL];
/// How far the second layer's cells are off the first's.
const SECOND: f32 = 7.0;
/// Points to a pixel.
const COARSE: f32 = 3.0;

/// The light round each small star, soft enough that no edge shows. It stands still: only the stars twinkle.
pub fn light() -> Pixels {
    let [wide, high] = FIELD.map(|points| (points / COARSE) as usize);
    // How much of the cyan light and of the cream there is.
    let mut sums = vec![[0.0f32; 2]; wide * high];
    for n in 0..2 * CELLS[0] * CELLS[1] {
        let layer = n / (CELLS[0] * CELLS[1]);
        let within = n % (CELLS[0] * CELLS[1]);
        let cell = [within % CELLS[0], within / CELLS[0]];
        let at = [0, 1].map(|k| ((cell[k] as f32 + noise(n * 3 + 1 + k as u32)) * CELL + layer as f32 * SECOND) / COARSE);
        // As bright as it is on average as it twinkles.
        let bright = 0.65 * (0.3 + 0.7 * noise(n * 7 + 15).powi(3));
        let size = ((0.5 + 2.2 * noise(n * 7 + 11).powi(3)) * (0.6 + 0.4 * bright / 0.65)).max(0.9);
        let r = size * (1.5 + 2.5 * noise(n * 7 + 12)) * 0.93;
        let spread = 81.0 + 0.22 * r * r;
        let peak = 0.432 * (0.25 + 0.35 * noise(n * 7 + 14)) * bright * 1.394 * r * r / spread;
        if peak < 0.002 {
            continue;
        }
        let tint = usize::from(noise(n * 7 + 13) < 0.25);
        let narrow = COARSE * COARSE / (2.0 * spread);
        // It fades to a hundredth within 3 of its widths.
        let reach = (3.0 * spread.sqrt() / COARSE).ceil() as i32;
        let across: Vec<f32> = (-reach..=reach).map(|d| (-(d as f32 + 0.5 - at[0].fract()).powi(2) * narrow).exp()).collect();
        for dy in -reach..=reach {
            let row = (at[1] as i32 + dy).rem_euclid(high as i32) as usize * wide;
            let strong = peak * (-(dy as f32 + 0.5 - at[1].fract()).powi(2) * narrow).exp();
            for (dx, faint) in (-reach..=reach).zip(&across) {
                sums[row + (at[0] as i32 + dx).rem_euclid(wide as i32) as usize][tint] += strong * faint;
            }
        }
    }
    let [cyan, cream] = [[191.0, 246.0, 255.0], [255.0, 246.0, 200.0]];
    let pixel = |[a, b]: [f32; 2]| -> [u8; 4] {
        let share = if a + b > 0.0 { b / (a + b) } else { 0.0 };
        let strong = 1.0 - (-(a + b)).exp();
        std::array::from_fn(|i| if i == 3 { (strong * 255.0).round() as u8 } else { (cyan[i] + (cream[i] - cyan[i]) * share) as u8 })
    };
    Pixels::from_rgba(wide as u32, high as u32, sums.into_iter().flat_map(pixel).collect())
}
