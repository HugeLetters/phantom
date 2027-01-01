//! The night behind the shop's windows ([SPEC: Ground](../../../../design/persona5/SPEC.md#ground-1)): deep blue bands lit by
//! nebulae, soft stars, comets, and a heap of lemon moons and stars drifting along the foot. All of it is drawn from one number,
//! how far through its loop it is. That number is the window's ([`Ui::turning`]): a picture builds no view, and a window that
//! isn't in front draws none.
//!
//! A shader shades only what nothing cheaper draws, and as few pixels as it can:
//!
//! - **What's soft in the night** (`ground.wgsl`) is shaded [`COARSE`] times smaller and enlarged, a few times a second, and kept
//!   in between.
//! - **The stars, the comets and the glints** are shapes.
//! - **The heap's moons and stars** are two icons, which Rune turns and moves without a pass. Only the light round them is
//!   shaded, small and enlarged too (`glow.wgsl`).
//!
//! Two parts of the night are pictures worked out once ([`super::nebula`]), which its shader is laid over as over any element's
//! content. Rune keeps no picture of a shader that's given a texture itself, and would shade it again on every frame.
//!
//! The night, all but the heap, has [one size](FULL): a window shows its top right part, so a resize uncovers more of it and
//! stretches nothing. The heap lies along the window's own foot, as dense and as large in any.
//!
//! Where nothing can run a shader (a machine without a graphics chip, and a window's first pictures on Windows and
//! Linux), the window is plain navy with the nebulae and the heap on
//! it.

use std::cell::RefCell;
use std::f32::consts::TAU;
use std::rc::Rc;
use std::sync::LazyLock;

use rune::{
    Color, El, ElementShader, LineCap, OwnedIcon, Pixels, PixelsWrap, ShaderSpec, ShaderUniforms, Shape, ShapeGradient, Spring, canvas, el,
    icon,
};

use super::backdrop::behind;
use super::nebula::{CELL, CELLS, FIELD, Nebulae, SECOND, light};
use super::palette::PALE_LEMON;
use super::shapes::{self, noise};
use kit::{Shaders, Ui};

/// Seconds once through the loop: the heap goes four times round a strip of 3,660 points, at 21 points a second. `shared.wgsl`
/// has the same. Whatever moves goes round a whole number of times in it.
const LOOP: f64 = 4.0 * 3660.0 / 21.0;
/// Seconds from one picture to the next.
const PICTURE: f64 = 1.0 / 30.0;
/// How far through the loop a window's first picture is, and the still one: the picture that was approved.
const START: f32 = (1.5 / LOOP) as f32;
/// How large the night is, in points: a full-screen window's size (the user, 2026-12-31).
const FULL: [f32; 2] = [1440.0, 904.0];
/// How far a nebula picture reaches past the night, to drift in.
const PAST: f32 = 60.0;
/// How often one nebula gives way to the other and comes back, in a loop: every 174 seconds.
const CHANGES: f32 = 4.0;

/// Seconds from one picture of the night to the next: it changes too slowly to need more.
const NIGHT: f64 = 1.0 / 5.0;
/// How many times smaller what's soft is shaded than it shows.
const COARSE: f32 = 3.0;
/// A comet's cyan; every other one is lemon.
const COMET: u32 = 0x8ff4ff;

pub(super) static GROUND: LazyLock<ShaderSpec> =
    LazyLock::new(|| ShaderSpec::new(concat!(include_str!("shared.wgsl"), include_str!("ground.wgsl"))));
static GLOW: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::new(concat!(include_str!("shared.wgsl"), include_str!("glow.wgsl"))));

/// What's worked out once, one set for all windows.
struct Pictures {
    nebulae: Nebulae,
    light: Pixels,
    moon: OwnedIcon,
    star: OwnedIcon,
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
        Rc::new(Pictures { nebulae: Nebulae::new([seed, seed.wrapping_add(977)]), light: light(), moon: moon(), star: star() })
    };
    MADE.with_borrow_mut(|made| made.get_or_insert_with(make).clone())
}

/// The sky of the window keyed `key`, as large as it and taking no pointer.
pub fn sky(ui: &Ui, key: &str) -> El {
    let (still, shaders, pictures) = (ui.reduced_motion(), ui.shaders(), pictures());
    let size: [f32; 2] = ui.window_size().map_or([960.0, 600.0], Into::into);
    let stars_then = RefCell::new((-1.0, Shape::new()));
    behind(ui.turning(&format!("{key}\u{0}sky"), el(), [LOOP, PICTURE], move |at, _| {
        // Its shapes and the heap's things are others in each picture, so it's built for each.
        let at = if still { START } else { (START + at.get()).fract() };
        // The night is as it was at the last of its own pictures.
        let steps = (LOOP / NIGHT) as f32;
        let then = (at * steps).floor() / steps;
        let mut stars_then = stars_then.borrow_mut();
        if stars_then.0 != then {
            *stars_then = (then, stars(then, size));
        }
        let whole = |shape: Shape| canvas(shape).absolute(0.0, 0.0).size(size[0], size[1]).instant_changes().pixel_snap(false);
        el().w_full()
            .h_full()
            .child(ground(then, size, &pictures, shaders))
            .child(whole(stars_then.1.clone()))
            .child(whole(comets(at, size)))
            .child(glow(at, size, shaders))
            .children(things(at, size).into_iter().map(|thing| drawn(thing, &pictures)))
            .child(whole(glints(at, size)))
    }))
}

/// How far round something is that turns `rate` radians a second, or as nearly as makes whole turns in a loop.
fn round_at(at: f32, rate: f32) -> f32 {
    (at * (rate * LOOP as f32 / TAU).round()).fract() * TAU
}

/// How many times larger than it is a window of `size` points shows the night, both ways alike, and how far from the window's left
/// the night begins. Its top right corner is the window's: that's where the nebulae are. A window it doesn't cover shows it larger.
fn shown([w, h]: [f32; 2]) -> (f32, f32) {
    let larger = (w / FULL[0]).max(h / FULL[1]).max(1.0);
    (larger, w - FULL[0] * larger)
}

/// The clouds, `at` in the loop: five, each a ball with two smaller ones circling it, and each ball as its middle and its size.
/// `ground.wgsl` has their colors.
fn clouds(at: f32) -> [[f32; 3]; 15] {
    const CLOUDS: [(u32, [f32; 3]); 5] =
        [(0, [0.78, 0.2, 170.0]), (2, [0.9, 0.55, 140.0]), (4, [0.25, 0.3, 130.0]), (5, [0.68, 0.82, 120.0]), (6, [0.97, 0.3, 110.0])];
    let [w, h] = FULL;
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

/// What `shader` makes of what's in `held`, in a box of `size` points, [`COARSE`] times smaller and before it's enlarged. It's
/// shaded a pixel past every side (`place` in `shared.wgsl`): enlarged, a picture's own edge fades out.
fn soft(shaders: Shaders, held: El, shader: ElementShader, size: [f32; 2]) -> El {
    let [w, h] = size.map(|side| (side / COARSE).ceil() + 2.0);
    let shaded = shaders.on(held.size(w, h), shader);
    el().absolute(0.0, 0.0).size(w, h).origin(0.0, 0.0).instant_changes().child(shaded)
}

/// What [`soft`] gave, as large as it's to show or `larger` still, from `left`.
fn enlarged(soft: El, larger: f32, left: f32) -> El {
    let by = COARSE * larger;
    // Scaled alike both ways it would be drawn as large as it shows, and not enlarged.
    el().absolute(left - by, -by).origin(0.0, 0.0).instant_changes().child(soft).scale_xy(by, by * 1.0002)
}

/// What's soft in the night, in a window of `size` points. Rune keeps its picture for as long as nothing in it changes: it's
/// one for a window of any size.
fn ground(at: f32, size: [f32; 2], pictures: &Pictures, shaders: Shaders) -> El {
    let all = ShaderUniforms::new().f32(at).f32(COARSE).vec2(FULL);
    let all = clouds(at).into_iter().flatten().fold(all, ShaderUniforms::f32);
    let under = under(at, pictures).map(|(picture, [x, y, w, h])| {
        // No opacity on it, which would have it drawn on a sheet of its own.
        let place = [x / COARSE + 1.0, y / COARSE + 1.0, w / COARSE, h / COARSE];
        el().absolute(0.0, 0.0).w_full().h_full().pixels_wrap(&picture, place, PixelsWrap::Repeat)
    });
    let (larger, left) = shown(size);
    let ground = soft(shaders, el().clip_rounded(0.0).children(under), ElementShader::new(&*GROUND).uniforms(all), FULL);
    enlarged(shaders.keep(ground), larger, left)
}

/// A disc `r` points in radius.
fn disc(shape: Shape, [x, y]: [f32; 2], r: f32, color: Color) -> Shape {
    // A line so short that only its round ends show.
    shape.segment([x - 0.005, y], [x + 0.005, y], 2.0 * r, LineCap::Round, color)
}

/// Light that fades to nothing `reach` points out, as strong on the way there as `stops` say: from where, and how strong. Rune
/// draws as many things as there are stops.
fn fading(shape: Shape, [x, y]: [f32; 2], reach: f32, stops: &[(f32, f32)]) -> Shape {
    let stops: Vec<_> = stops.iter().chain(&[(1.0, 0.0)]).map(|&(at, strong)| (at, Color::WHITE.alpha(strong))).collect();
    shape.rect_gradient([x - reach, y - reach, 2.0 * reach, 2.0 * reach], ShapeGradient::radial([x, y], reach, stops))
}

/// A star `r` points in radius, shown `larger`: a softened disc with a sharp point in it.
fn star_with_point(shape: Shape, place: [f32; 2], larger: f32, r: f32, [soft, sharp]: [f32; 2]) -> Shape {
    /// How far the disc is blurred, twice squared.
    const BLUR: f32 = 2.0 * 1.5 * 1.5;
    let strong = soft * (1.0 - (-r * r / BLUR).exp());
    let shape = fading(shape, place, 1.9 * (BLUR + 0.5 * r * r).sqrt() * larger, &[(0.0, strong), (0.5, 0.42 * strong)]);
    disc(shape, place, r * 0.45 * larger, Color::WHITE.alpha(sharp))
}

/// A star too small for its point and the light round it to be told apart: as bright in its middle as the two, and as much light in all.
fn small_star(shape: Shape, place: [f32; 2], larger: f32, r: f32, strong: f32) -> Shape {
    let halo = 1.5625 * r * r;
    let soft = 0.25 * strong * (1.0 - (-halo / 1.28).exp());
    let light = strong * (0.78 * r).powi(2) + soft * (1.28 + 0.5 * halo);
    let most = (strong + soft).min(1.0);
    fading(shape, place, (3.0 * light / most).sqrt() * larger, &[(0.0, most)])
}

/// The night's stars, `at` in the loop: two layers of small ones over each other, one to a cell (`nebula.rs` has the light round
/// them), and the few bright ones, whose halos `ground.wgsl` has.
fn stars(at: f32, size: [f32; 2]) -> Shape {
    /// The bright ones' cells.
    const BRIGHT: f32 = 110.0;
    /// How far a star reaches.
    const REACH: f32 = 4.0;
    let twinkling = |n: u32| {
        let bright = 0.3 + 0.7 * noise(n * 7 + 15).powi(3);
        (bright, (0.65 + 0.35 * (round_at(at, 0.3 + 0.7 * noise(n * 3 + 3)) + (n % 1000) as f32 * 1.7).sin()) * bright)
    };
    // The part of the night that shows.
    let (larger, left) = shown(size);
    let first = -left / larger;
    let [w, h] = size.map(|side| side / larger);
    let cells = |cell: f32| {
        let across = move |from: f32, to: f32| (from / cell).floor() as i32 - 1..=(to / cell).ceil() as i32;
        across(0.0, h).flat_map(move |y| across(first, first + w).map(move |x| [x, y]))
    };
    // Where a star is in the window, if it shows.
    let placed = |[x, y]: [f32; 2]| {
        let x = x - first;
        (x > -REACH && y > -REACH && x < w + REACH && y < h + REACH).then_some([x * larger, y * larger])
    };
    let mut shape = Shape::new();
    let [wide, high] = CELLS.map(|n| n as i32);
    for layer in 0..2 {
        for [x, y] in cells(CELL) {
            let n = (layer * wide * high + y.rem_euclid(high) * wide + x.rem_euclid(wide)) as u32;
            let past = layer as f32 * SECOND;
            let Some(place) = placed([(x as f32 + noise(n * 3 + 1)) * CELL + past, (y as f32 + noise(n * 3 + 2)) * CELL + past]) else {
                continue;
            };
            let (bright, twinkle) = twinkling(n);
            let size = ((0.5 + 2.2 * noise(n * 7 + 11).powi(3)) * (0.6 + 0.4 * bright)).max(0.9);
            let strong = 0.25 + 0.75 * twinkle;
            let r = size * (0.6 + 0.25 * twinkle);
            shape = if r > 1.2 {
                star_with_point(shape, place, larger, r, [0.8 * strong, strong])
            } else {
                small_star(shape, place, larger, r, strong)
            };
        }
    }
    for [x, y] in cells(BRIGHT) {
        let n = (y + 64) as u32 * 977 + (x + 64) as u32 + 50000;
        if let Some(place) = placed([(x as f32 + noise(n * 3 + 1)) * BRIGHT, (y as f32 + noise(n * 3 + 2)) * BRIGHT]) {
            shape = star_with_point(shape, place, larger, 2.0 + 0.4 * twinkling(n).1, [1.0, 1.0]);
        }
    }
    shape
}

/// The light round the heap and the glints, in a strip along the foot as high as they reach.
fn glow(at: f32, [w, h]: [f32; 2], shaders: Shaders) -> El {
    // What's half in at a side is part of a pile that goes on rising there. `glow.wgsl` has the same numbers.
    let side = 1.0 + 170.0 / w;
    let high = (90.0 + (80.0 + 190.0 * side * side) * (h / 600.0).min(1.0)).ceil().min(h);
    let all = ShaderUniforms::new().f32(at).f32(COARSE).vec2([w, h]).f32(h - high);
    let light = enlarged(soft(shaders, el(), ElementShader::new(&*GLOW).uniforms(all), [w, high]), 1.0, 0.0);
    el().absolute(0.0, h - high).size(w, high).instant_changes().child(light)
}

/// How high the pile is at `x` in a window of `size` points, `least` in its middle and `more` higher at its sides: lower in a low
/// window.
fn pile(x: f32, [w, h]: [f32; 2], least: f32, more: f32) -> f32 {
    let side = 2.0 * (x / w - 0.5);
    (least + more * side * side) * (h / 600.0).min(1.0)
}

/// How far the drawing of a thing reaches, in its radii: a little past it, for its soft edge.
const ROOM: f32 = 1.04;

/// An icon of `path`, a thing 100 in radius round (0, 0).
fn drawing(name: &str, path: &str) -> OwnedIcon {
    let half = 100.0 * ROOM;
    OwnedIcon::from_parts(name, 2.0 * half, format!("<g transform=\"translate({half} {half})\"><path d=\"{path}\"/></g>"))
}

/// A crescent: one circle less another, 0.8 as large and 0.4 to the right.
fn moon() -> OwnedIcon {
    drawing("jose-moon", "M65 -76 A100 100 0 1 0 65 76 A80 80 0 1 1 65 -76Z")
}

fn star() -> OwnedIcon {
    let points = shapes::star([0.0, 0.0], 100.0, 0.0);
    let path: Vec<String> = points.iter().map(|[x, y]| format!("{x:.2} {y:.2}")).collect();
    drawing("jose-star", &format!("M{}Z", path.join("L")))
}

/// A moon or a star of the heap.
struct Thing {
    /// How far back it lies, 0 to 1.
    depth: f32,
    at: [f32; 2],
    r: f32,
    turn: f32,
    color: Color,
    is_moon: bool,
    /// Which of the slots along the heap it lies in.
    slot: i32,
}

fn drawn(thing: Thing, pictures: &Pictures) -> El {
    let half = thing.r * ROOM;
    // Without a key, one that comes in would turn those after it into each other. And Rune has an icon's turn spring, with changes
    // that are instant too: twice as many frames.
    icon(if thing.is_moon { &pictures.moon } else { &pictures.star }, 2.0 * half)
        .color(thing.color)
        .key(thing.slot.to_string())
        .motion(Spring::NONE)
        .icon_rotation(thing.turn)
        .absolute(thing.at[0] - half, thing.at[1] - half)
        .pixel_snap(false)
        .instant_changes()
}

/// `from` gone `by` of the way to `to`.
fn mixed(from: u32, to: u32, by: f32) -> Color {
    let [r, g, b] = [16, 8, 0].map(|shift| {
        let [a, b] = [from, to].map(|color| ((color >> shift) & 255) as f32);
        (a + (b - a) * by).round() as u8
    });
    Color::srgb_u8(r, g, b)
}

/// The heap: 144 things in a lane 1,220 points long, one to a slot, three lanes one after the other. Those in a window of `size`
/// points, from the back to the front. `glow.wgsl` counts them out alike.
fn things(at: f32, size: [f32; 2]) -> Vec<Thing> {
    const LANE: f32 = 1220.0;
    const SLOTS: i32 = 144;
    const SLOT: f32 = LANE / SLOTS as f32;
    const HEAP: i32 = 3 * SLOTS;
    /// As far off either side as the largest reaches.
    const OFF: f32 = 80.0;
    let [w, h] = size;
    let past = 130.0 - (at * 4.0).fract() * 3.0 * LANE;
    let sway = round_at(at, 0.08).sin();
    let slots = ((past - OFF) / SLOT).floor() as i32..=((past + w + OFF) / SLOT).ceil() as i32;
    let mut things: Vec<Thing> = slots
        .filter_map(|k| {
            let known = k.rem_euclid(HEAP);
            let slot = known % SLOTS;
            // The sketch's number for what's in this slot: every one lies about a golden section further than the last.
            let i = (slot * 89) % SLOTS;
            let is_moon = i % 3 == 0;
            let n = (i + known - slot) as u32 * 5;
            let x = k as f32 * SLOT + (noise(n + 1) - 0.5) * 2.0 * LANE / 140.0 + 31.5 * (noise(n + 4) - 0.5) * sway - past;
            let kind = noise(n + 3);
            let r = if is_moon { 20.0 + 30.0 * kind } else { 8.0 + 16.0 * kind };
            let depth = noise(n + 2);
            let y = h - 8.0 - depth * pile(x, size, 80.0, 190.0) - x / w * 20.0;
            let half = r * ROOM;
            if x < -half || x > w + half || y > h + half {
                return None;
            }
            // Its own shade of lemon, lighter the nearer it is.
            let shade = (noise(n + 9) - 0.5 + (0.5 - depth) * 0.6) * 0.35;
            let color = if shade > 0.0 { mixed(0xffec1f, 0xfffef0, shade) } else { mixed(0xffec1f, 0xffc21a, -shade) };
            let turn = round_at(at, 0.35 * (kind - 0.5)) + noise(n + 6) * 6.0;
            Some(Thing { depth, at: [x, y], r, turn, color, is_moon, slot: k })
        })
        .collect();
    things.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    things
}

/// The glints: white points twinkling among the heap, which now and then flash a sparkle.
fn glints(at: f32, size: [f32; 2]) -> Shape {
    const GLINT: f32 = 1220.0 / 90.0;
    const GLINTS: i32 = 243;
    let [w, h] = size;
    let past = 130.0 - (at * 4.0).fract() * GLINTS as f32 * GLINT;
    let slots = ((past - 20.0) / GLINT).floor() as i32 - 1..=((past + w + 20.0) / GLINT).ceil() as i32;
    slots.fold(Shape::new(), |shape, k| {
        let n = k.rem_euclid(GLINTS) as u32 * 11;
        let x = (k as f32 + noise(n + 1)) * GLINT - past;
        let y = h - 6.0 - noise(n + 2) * pile(x, size, 90.0, 200.0) - x / w * 20.0;
        let twinkle = 0.5 + 0.5 * (round_at(at, 2.0 + 3.0 * noise(n + 3)) + n as f32 * 0.118).sin();
        let shape = disc(shape, [x, y], 1.0 + 1.4 * twinkle, Color::WHITE.alpha(0.5 + 0.5 * twinkle));
        // Every 6 to 10 seconds it flashes a sparkle of four points, for 0.8.
        let times = (LOOP as f32 / (6.0 + 4.0 * noise(n + 5))).round();
        let since = (at * times + noise(n + 6)).fract() * LOOP as f32 / times;
        if since >= 0.8 {
            return shape;
        }
        let flash = (TAU * 0.5 * since / 0.8).sin();
        let long = (5.0 + 6.0 * twinkle) * flash.max(0.4);
        [[long, 0.9], [0.9, long]]
            .into_iter()
            .fold(shape, |shape, [a, b]| shape.fill(vec![[x - a, y], [x, y - b], [x + a, y], [x, y + b]], Color::WHITE.alpha(0.9 * flash)))
    })
}

/// The comets in a window of `size` points: six arcs about one middle, below the night's foot. Each is drawn in short pieces: Rune
/// shades the whole box round a line, and a comet's would be half the window.
fn comets(at: f32, [w, h]: [f32; 2]) -> Shape {
    /// How long one is, in radians, and in how many pieces.
    const LONG: f32 = 0.55;
    const PIECES: u32 = 20;
    /// How far its glow reaches either side of it, and how far apart the spots are that make it.
    const GLOW: f32 = 18.0;
    const APART: f32 = 9.0;
    let (larger, left) = shown([w, h]);
    let [full_w, full_h] = FULL.map(|side| side * larger);
    let (grown, glow) = (full_h / 600.0, GLOW * larger);
    let middle = [left + full_w * 0.1, full_h + 360.0 * grown];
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
            if strong > 0.002 && x > -glow && x < w + glow && y > -glow && y < h + glow {
                let fades = ShapeGradient::radial([x, y], glow, [(0.0, color.alpha(strong)), (1.0, color.alpha(0.0))]);
                shape = shape.rect_gradient([x - glow, y - glow, 2.0 * glow, 2.0 * glow], fades);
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
            let line = 2.4 * wide * larger;
            shape = shape.segment(a, b, line.max(0.5), LineCap::Butt, color.alpha((line / 0.5).min(1.0)));
        }
    }
    shape
}

/// The pictures under the shader, each with where in the window it lies, over and over.
fn under(at: f32, pictures: &Pictures) -> [(Pixels, [f32; 4]); 2] {
    let [w, h] = FULL;
    let turned = 0.5 - 0.5 * ((at * CHANGES).fract() * TAU).cos();
    let x = round_at(at, 0.05).sin() * PAST * 0.8 - PAST;
    let y = round_at(at, 0.035).cos() * PAST * 0.5 - PAST;
    let cloud = [x, y, w + 2.0 * PAST, h + 2.0 * PAST];
    [(pictures.nebulae.at(turned), cloud), (pictures.light.clone(), [0.0, 0.0, FIELD[0], FIELD[1]])]
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHADERS: [(&str, &str, usize, u32); 2] =
        [(include_str!("shared.wgsl"), include_str!("ground.wgsl"), 4, 5), (include_str!("shared.wgsl"), include_str!("glow.wgsl"), 2, 21)];

    #[test]
    fn every_loop_in_the_shaders_ends_and_no_name_is_given_twice() {
        for (shared, own, loops, most) in SHADERS {
            crate::style::tests::every_loop_ends(own, loops, most);
            crate::style::tests::no_name_is_given_twice(&format!("{shared}{own}"));
        }
    }

    #[test]
    fn rune_takes_the_shaders() {
        crate::style::tests::rune_takes(GROUND.source());
        crate::style::tests::rune_takes(GLOW.source());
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
        let (from, to) = (clouds(0.0), clouds(0.999_999_9));
        for (a, b) in from.into_iter().flatten().zip(to.into_iter().flatten()) {
            assert!((a - b).abs() < 0.1, "{a} and {b}");
        }
    }

    /// It never stretches: one number makes it larger both ways, and only in a window larger than it.
    #[test]
    fn the_night_is_one_size_and_covers_every_window_from_its_top_right() {
        for size in
            [[640.0, 320.0], [620.0, 900.0], [960.0, 600.0], [1440.0, 500.0], FULL, [1728.0, 1080.0], [3000.0, 700.0], [700.0, 2000.0]]
        {
            let (larger, left) = shown(size);
            let night = FULL.map(|side| side * larger);
            assert!(left <= 0.0 && night[1] >= size[1] - 0.01, "{size:?}: {night:?} from {left}");
            assert!((left + night[0] - size[0]).abs() < 0.01, "{size:?}");
            assert_eq!(larger > 1.0, size[0] > FULL[0] || size[1] > FULL[1], "{size:?}");
        }
    }
}
