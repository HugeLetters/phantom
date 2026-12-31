//! The shop's floating stars: plump five-pointed ones in the moons' lemons, with a soft glow and no sparkle rays. Each drifts
//! and bobs at its own pace. A dialog has them; so may whatever else floats.
//!
//! For a box of your own, draw [`round`] on a canvas over it that sways ([`super::sway::swaying`]); it paints past the box:
//!
//! ```ignore
//! let stars = swaying(ui, || true, |size, t, shape| stars::round(f32::MAX, size, t, shape));
//! panel.child(behind(stars).paint_order(1))
//! ```

use rune::{Color, Shape};

use super::palette::{LEMON, LEMON_GLOW};
use super::shapes::{glow, noise, star, wave};

/// The moon's lemon and a paler one.
pub const MOON: u32 = 0xffec1f;
pub const PALE: u32 = 0xfff27a;

/// All of them round a box `w` × `h`: a cluster over its top right and one heaped on its bottom right corner. `age` is how
/// many seconds they've been there, to pop in one after another ([`f32::MAX`]: all there), and `t` the time they drift by.
#[allow(dead_code, reason = "for what floats outside this file: the command palette (#1324)")]
pub fn round(age: f32, [w, h]: [f32; 2], t: f64, shape: Shape) -> Shape {
    foot(age, [w, h], t, over(age, [w - 60.0, -16.0], 1.0, t, shape))
}

/// Three about `at`, as large and as far from it as `k` says: a dialog's moon has them.
pub fn over(age: f32, [x, y]: [f32; 2], k: f32, t: f64, shape: Shape) -> Shape {
    let stars = [([12.0, -12.0], 15.0, 0.2, LEMON, 4.0), ([-92.0, 18.0], 9.0, -0.2, PALE, 5.5), ([66.0, -30.0], 6.5, 0.4, PALE, 5.0)];
    stars.into_iter().zip(0..).fold(shape, |shape, (([dx, dy], r, turned, color, reach), i)| {
        let ([bx, by], lean) = bob(t, 131 + i * 13, reach);
        let at = [x + dx * k + bx, y + dy * k + by];
        gold_star(shape, at, r * k * pop(age, 0.18 + 0.04 * i as f32, 0.36), turned + lean, color)
    })
}

/// Three heaped on the bottom right corner of a box `w` × `h`.
pub fn foot(age: f32, [w, h]: [f32; 2], t: f64, shape: Shape) -> Shape {
    let stars = [([1.0, -4.0], 23.0, 0.25, MOON, 5.0), ([-40.0, 9.0], 13.0, -0.3, PALE, 4.5), ([17.0, -48.0], 11.0, 0.6, LEMON, 5.5)];
    stars.into_iter().zip(0..).fold(shape, |shape, (([x, y], r, turn, color, reach), i)| {
        let ([dx, dy], lean) = bob(t, 201 + i * 7, reach);
        gold_star(shape, [w + x + dx, h + y + dy], r * pop(age, 0.2 + 0.06 * i as f32, 0.36), turn + lean, color)
    })
}

/// Where a star of its own `seed` has drifted to at `t` seconds, up to `reach` points from its place, and how far it has
/// turned.
pub fn bob(t: f64, seed: u32, reach: f32) -> ([f32; 2], f32) {
    let (speed, phase) = (1.0 + 0.8 * noise(seed), noise(seed + 1) * 6.0);
    let at = [wave(t, speed * 0.62, phase * 1.3 + 1.0) * reach * 0.7, wave(t, speed, phase) * reach];
    (at, wave(t, speed * 0.7, phase + 2.0) * 0.22)
}

/// One star `r` in radius with its glow; none smaller than a speck.
pub fn gold_star(shape: Shape, at: [f32; 2], r: f32, turn: f32, color: u32) -> Shape {
    if r < 0.6 {
        return shape;
    }
    let points = star(at, r, turn);
    glow(shape, &points, 3.0 + r * 0.35, Color::srgb(LEMON_GLOW), 0.5).fill(points, Color::srgb(color))
}

/// Eases out, past 1 and back.
pub fn snap(x: f32) -> f32 {
    let (x, past) = (x.clamp(0.0, 1.0) - 1.0, 1.9);
    1.0 + (past + 1.0) * x.powi(3) + past * x * x
}

/// How far in something is that starts `at` seconds after what it's on and takes `takes`.
pub fn pop(age: f32, at: f32, takes: f32) -> f32 {
    snap((age - at) / takes).max(0.0)
}
