//! The night behind the shop's windows ([SPEC: Ground](../../../../design/persona5/SPEC.md#ground-1)): deep blue bands lit by
//! nebulae, soft stars, comets, and a heap of lemon moons and stars drifting along the foot. All of it is drawn from one number,
//! how far through its loop it is. That number is the window's ([`Ui::turning`]): a picture builds no view, and a window that
//! isn't in front draws none.
//!
//! It's in three layers, so that only what moves is drawn again: the night with its stars (`sky.wgsl`), a few times a second and
//! kept in between; the comets; and the heap (`heap.wgsl`), in a strip as high as it is.
//!
//! Two parts of the night are pictures worked out once ([`super::nebula`]), which its shader is laid over as over any element's
//! content. Rune keeps no picture of a shader that's given a texture itself, and would shade it again on every frame.
//!
//! The approved sketch is 960 by 600. In another window its stars, moons and heap are as large and as dense, so a resize uncovers
//! more of them; the bands, the nebulae and the comets' arcs grow with it.
//!
//! Where nothing can run a shader (a machine without a graphics chip), the window is plain navy with the nebulae on it.

use std::cell::RefCell;
use std::f32::consts::TAU;
use std::rc::Rc;
use std::sync::LazyLock;

use rune::{Color, El, ElementShader, LineCap, Pixels, PixelsWrap, ShaderSpec, ShaderUniforms, Shape, ShapeGradient, canvas, el};

use super::backdrop::behind;
use super::nebula::{FIELD, Nebulae, light};
use super::palette::PALE_LEMON;
use super::shapes::noise;
use kit::Ui;

/// Seconds once through the loop: the heap goes four times round a strip of 3,660 points, at 21 points a second. `shared.wgsl`
/// has the same. Whatever moves goes round a whole number of times in it.
const LOOP: f64 = 4.0 * 3660.0 / 21.0;
/// Seconds from one picture to the next.
const PICTURE: f64 = 1.0 / 30.0;
/// How far through the loop a window's first picture is, and the still one: the picture that was approved.
const START: f32 = (1.5 / LOOP) as f32;
/// How far a nebula picture reaches past the window, to drift in.
const PAST: f32 = 60.0;
/// How often one nebula gives way to the other and comes back, in a loop: every 174 seconds.
const CHANGES: f32 = 4.0;

/// Seconds from one picture of the night to the next: it changes too slowly to need more.
const NIGHT: f64 = 1.0 / 5.0;
/// A comet's cyan; every other one is lemon.
const COMET: u32 = 0x8ff4ff;

static SKY: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::new(concat!(include_str!("shared.wgsl"), include_str!("sky.wgsl"))));
static HEAP: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::new(concat!(include_str!("shared.wgsl"), include_str!("heap.wgsl"))));

/// The pictures under the shader, one set for all windows.
struct Pictures {
    nebulae: Nebulae,
    light: Pixels,
}

/// They're worked out when the first window draws them. Each session has nebulae of its own; a debug build, which draws the
/// pictures for review, has the approved ones.
fn pictures() -> Rc<Pictures> {
    thread_local! {
        static MADE: RefCell<Option<Rc<Pictures>>> = const { RefCell::new(None) };
    }
    let make = || {
        use std::hash::BuildHasher;
        let seed = if cfg!(debug_assertions) { 0 } else { std::hash::RandomState::new().hash_one(0) as u32 };
        Rc::new(Pictures { nebulae: Nebulae::new([seed, seed.wrapping_add(977)]), light: light() })
    };
    MADE.with_borrow_mut(|made| made.get_or_insert_with(make).clone())
}

/// The sky of the window keyed `key`, as large as it and taking no pointer.
pub fn sky(ui: &Ui, key: &str) -> El {
    let (still, pictures) = (ui.reduced_motion(), pictures());
    let size: [f32; 2] = ui.window_size().map_or([960.0, 600.0], Into::into);
    behind(ui.turning(&format!("{key}\u{0}sky"), el(), [LOOP, PICTURE], move |at, _| {
        let at = if still { START } else { (START + at).fract() };
        drawn(at, size, &pictures)
    }))
}

/// How far round something is that turns `rate` radians a second, or as nearly as makes whole turns in a loop.
fn round_at(at: f32, rate: f32) -> f32 {
    (at * (rate * LOOP as f32 / TAU).round()).fract() * TAU
}

/// The clouds in a window of `size` points, `at` in the loop: five, each a ball with two smaller ones circling it, and each ball
/// as its middle and its size. `sky.wgsl` has their colors.
fn clouds(at: f32, [w, h]: [f32; 2]) -> [[f32; 3]; 15] {
    const CLOUDS: [(u32, [f32; 3]); 5] =
        [(0, [0.78, 0.2, 170.0]), (2, [0.9, 0.55, 140.0]), (4, [0.25, 0.3, 130.0]), (5, [0.68, 0.82, 120.0]), (6, [0.97, 0.3, 110.0])];
    let grown = (w * h / (960.0 * 600.0)).sqrt();
    std::array::from_fn(|n| {
        let (k, [x, y, r]) = CLOUDS[n / 3];
        let base = 0.748 * (0.6 + 0.8 * noise(k * 13 + 5)) * r * grown;
        let k = k as f32;
        let x = x * w + (round_at(at, 0.05) + k).sin() * 30.0 * grown;
        let y = y * h + (round_at(at, 0.04) + k * 2.0).cos() * 20.0 * grown;
        if n % 3 == 0 {
            return [x, y, 0.6 * base];
        }
        let j = (n % 3 - 1) as f32;
        let turn = round_at(at, 0.15 + 0.05 * j) + k * 1.9 + j * 3.1;
        let away = 0.75 * r * grown * (1.0 + 0.3 * (round_at(at, 0.3) + j).sin());
        [x + turn.cos() * away * 1.2, y + turn.sin() * away * 0.7, (0.22 + 0.06 * j) * 1.45 * base]
    })
}

/// The sky `at` in its loop, in a window of `size` points, from the back to the front: the night, comets, and the heap.
fn drawn(at: f32, size: [f32; 2], pictures: &Pictures) -> El {
    let steps = (LOOP / NIGHT) as f32;
    let night = night((at * steps).floor() / steps, size, pictures);
    let across = canvas(comets(at, size)).absolute(0.0, 0.0).size(size[0], size[1]).instant_changes();
    el().w_full().h_full().child(night).child(across).child(heap(at, size))
}

/// The night, which changes slowly: Rune keeps its picture between two of its own. It keeps one of so many pixels at most, so
/// in a large window the night is drawn [smaller](kept_at) and stretched: only its stars are sharp enough to show it.
fn night(at: f32, size: [f32; 2], pictures: &Pictures) -> El {
    let k = kept_at(size);
    let [w, h] = size.map(|side| side * k);
    let all = ShaderUniforms::new().f32(at).vec2(size);
    let all = clouds(at, size).into_iter().flatten().fold(all, ShaderUniforms::f32);
    let shaded = el()
        .size(w, h)
        .clip_rounded(0.0)
        .children(under(at, size, pictures).into_iter().map(|(picture, place)| {
            // No opacity on it, which would have it drawn on a sheet of its own, as large as the window. And cut to the
            // window: Rune keeps a picture as large as all that's in it.
            let place = place.map(|points| points * k);
            el().absolute(0.0, 0.0).size(w, h).pixels_wrap(&picture, place, PixelsWrap::Repeat)
        }))
        .shader(ElementShader::new(&*SKY).uniforms(all));
    let night = el().absolute(0.0, 0.0).size(w, h).origin(0.0, 0.0).instant_changes().child(shaded).cache();
    if k == 1.0 {
        return night;
    }
    // Scaled alike both ways it would be drawn as large as it shows, and not stretched. What's stretched isn't kept itself.
    el().absolute(0.0, 0.0).size(w, h).origin(0.0, 0.0).instant_changes().child(night).scale_xy(size[0] / w, size[1] / h * 1.0002)
}

/// The heap along the foot, and nothing above it: it moves the most, and costs as much as it's high.
fn heap(at: f32, [w, h]: [f32; 2]) -> El {
    // What's half in at a side is part of a pile that goes on rising there. `heap.wgsl` has the same numbers.
    let side = 1.0 + 170.0 / w;
    let high = (90.0 + (80.0 + 190.0 * side * side) * (h / 600.0).min(1.0)).ceil().min(h);
    let all = ShaderUniforms::new().f32(at).vec2([h - high, h]);
    let shaded = el().w_full().h_full().shader(ElementShader::new(&*HEAP).uniforms(all));
    let all = Some(0.0);
    let strip = el().pin(all, None, all, all).h(high).instant_changes().child(shaded);
    // Kept only beside all of the night: what Rune has room for is better spent on that.
    if keeps([w, h + high]) { strip.cache() } else { strip }
}

/// The comets in a window of `size` points: six arcs about one middle, below its foot. Each is drawn in short pieces: Rune
/// shades the whole box round a line, and a comet's would be half the window.
fn comets(at: f32, [w, h]: [f32; 2]) -> Shape {
    /// How long one is, in radians, and in how many pieces.
    const LONG: f32 = 0.55;
    const PIECES: u32 = 20;
    /// How far its glow reaches either side of it, and how far apart the spots are that make it.
    const GLOW: f32 = 18.0;
    const APART: f32 = 9.0;
    let grown = h / 600.0;
    let middle = [w * 0.1, h + 360.0 * grown];
    let mut shape = Shape::new();
    for k in 0..6u32 {
        let n = k * 7;
        let r = (470.0 + 105.0 * k as f32) * grown;
        let rounds = ((0.07 + 0.02 * noise(n + 1)) * LOOP as f32).round();
        let gone = (at * rounds + noise(n + 2)).fract();
        let head = -2.0 + 0.1 * k as f32 + 1.85 * gone;
        let color = Color::srgb(if k % 2 == 1 { PALE_LEMON } else { COMET });
        let on = |along: f32| {
            let angle = head - LONG * (1.0 - along);
            [middle[0] + r * angle.cos(), middle[1] + r * angle.sin()]
        };
        // The glow: spots that fade from their middles, near enough to each other to melt into one, soft at the head as well.
        let spots = (LONG * r / APART).ceil() as u32;
        for spot in 0..=spots {
            let along = spot as f32 / spots as f32;
            let [x, y] = on(along);
            let strong = 0.093 * along.powf(1.5);
            if strong > 0.002 && x > -GLOW && x < w + GLOW && y > -GLOW && y < h + GLOW {
                let fades = ShapeGradient::radial([x, y], GLOW, [(0.0, color.alpha(strong)), (1.0, color.alpha(0.0))]);
                shape = shape.rect_gradient([x - GLOW, y - GLOW, 2.0 * GLOW, 2.0 * GLOW], fades);
            }
        }
        for piece in 0..PIECES {
            let [from, to] = [piece, piece + 1].map(|p| p as f32 / PIECES as f32);
            // Each reaches a little into the next, so that no gap shows between them.
            let (a, b) = (on(from), on(to + 0.3 / (LONG * r)));
            let past = |i: usize, most: f32| a[i].max(b[i]) < -2.0 || a[i].min(b[i]) > most + 2.0;
            if past(0, w) || past(1, h) {
                continue;
            }
            let wide = (0.5 * (from + to)).powf(1.5);
            // Thinner than a point, it's fainter instead.
            let line = 2.4 * wide;
            shape = shape.segment(a, b, line.max(0.5), LineCap::Butt, color.alpha((line / 0.5).min(1.0)));
        }
    }
    shape
}

/// The pictures under the shader, each with where in the window it lies, over and over.
fn under(at: f32, [w, h]: [f32; 2], pictures: &Pictures) -> [(Pixels, [f32; 4]); 2] {
    let turned = 0.5 - 0.5 * ((at * CHANGES).fract() * TAU).cos();
    let x = round_at(at, 0.05).sin() * PAST * 0.8 - PAST;
    let y = round_at(at, 0.035).cos() * PAST * 0.5 - PAST;
    let cloud = [x, y, w + 2.0 * PAST, h + 2.0 * PAST];
    [(pictures.nebulae.at(turned), cloud), (pictures.light.clone(), [0.0, 0.0, FIELD[0], FIELD[1]])]
}

/// How many points Rune keeps a picture of, at most, on a screen with two pixels to one: 32 MiB of 8 bytes a pixel (its
/// `DEFAULT_CACHE_BUDGET`), in whole blocks of [`BLOCK`] points.
const KEPT: f32 = (32 * 1024 * 1024 / 8 / 4) as f32;
const BLOCK: f32 = 32.0;

/// Whether Rune keeps a picture `size` points large.
fn keeps(size: [f32; 2]) -> bool {
    size.into_iter().map(|points| (points / BLOCK).ceil() * BLOCK).product::<f32>() <= KEPT
}

/// How large the picture of a window `size` points large is, to be kept: 1 is as large as the window.
fn kept_at([w, h]: [f32; 2]) -> f32 {
    let steps = (1..=64).rev().map(|n| n as f32 / 64.0);
    steps.into_iter().find(|k| keeps([w * k, h * k])).unwrap_or(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_loop_in_the_shader_ends() {
        crate::style::tests::every_loop_ends(include_str!("sky.wgsl"), 5, 5);
        crate::style::tests::every_loop_ends(include_str!("heap.wgsl"), 2, 21);
    }

    /// The two know nothing of each other's numbers.
    #[test]
    fn the_shader_goes_round_as_long_as_the_window_does() {
        let line = include_str!("shared.wgsl").lines().find_map(|l| l.strip_prefix("const LOOP: f32 = ")).expect("its loop");
        assert_eq!(line.trim_end_matches(';').parse::<f32>().expect("a number"), LOOP as f32);
    }

    /// The end of the loop is its start: nothing jumps there.
    #[test]
    fn the_loop_has_no_seam() {
        let size = [960.0, 600.0];
        let (from, to) = (clouds(0.0, size), clouds(0.999_999_9, size));
        for (a, b) in from.into_iter().flatten().zip(to.into_iter().flatten()) {
            assert!((a - b).abs() < 0.1, "{a} and {b}");
        }
    }

    #[test]
    fn rune_keeps_the_whole_night_whatever_the_window() {
        for (size, sharp) in
            [([480.0, 300.0], 1.0), ([960.0, 600.0], 1.0), ([1440.0, 860.0], 0.8), ([1728.0, 1080.0], 0.7), ([2560.0, 1440.0], 0.5)]
        {
            let k = kept_at(size);
            assert!(keeps(size.map(|side| side * k)) && k >= sharp, "{size:?}: {k}");
        }
    }
}
