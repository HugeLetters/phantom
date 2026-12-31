//! The destructive button ([SPEC: Buttons](../../../../design/persona5/SPEC.md#buttons-1)), the falling star: a board with a small
//! red comet burning under its word. Pointed at, the button is the comet, on fire; held down, its fire is orange. The word keeps
//! its place, and the flames stay within the room a button has beside its neighbors. A button that asks first is the plain
//! board until it's pressed, and then catches fire. With the keyboard's focus a blue line, the hottest flame's color, follows the
//! fire's outline, at rest too.

use rune::{Color, El, LineCap, Shape, el, row, text};

use kit::{ButtonData, Spring, Ui};

use super::button::{self, amounts, word_width};
use super::focus;
use super::fonts::face;
use super::palette::{CREAM, ERROR, INK, SMOKE};
use super::shapes::{Outline, circle, ease, glow, moved, noise, rounded, soft, star};
use super::sway::swaying;

/// How it catches fire where it was a plain board a moment ago.
const CATCH: Spring = Spring { omega: 11.0, zeta: 0.6 };
/// The fire pointed at, and held down; its heart and its sparks.
const FLAME: u32 = 0xe8203f;
const HELD: u32 = 0xff3347;
const ORANGE: u32 = 0xffb53d;
const HEART: u32 = 0xffd23a;
const WHITE_HOT: u32 = 0xfffef0;
const FUSE: u32 = 0xfff0b8;

/// The keyboard's focus: the hottest flame's blue, and the middle of its line.
const BLUE: u32 = 0x3f9dff;
const BLUE_HOT: u32 = 0xc4efff;

/// What its drawing goes by.
#[derive(Clone, Copy)]
struct Look {
    /// How far it has caught, 0 to a touch past 1.
    hot: f32,
    held: f32,
    /// It's still catching: this lemon board, of a button that asks first, is under it, and burns.
    board: Option<button::Look>,
    /// How far the keyboard's focus has come.
    lit: f32,
    dialog: bool,
    seed: u32,
}

/// Keeps what a button that asks first catches fire from: nothing yet, while it's the plain board.
pub fn unlit(ui: &Ui, key: &str) {
    if !ui.reduced_motion() {
        ui.spring(key, "caught", 0.0, CATCH);
    }
}

/// The destructive button, `h` high with `pad` either side of its word.
pub fn falling_star(ui: &Ui, b: &ButtonData, [h, pad, size]: [f32; 3], dialog: bool, seed: u32) -> El {
    let a = amounts(ui, b.key, b.flags);
    // One that has just asked catches from the fuse, under the pointer that pressed it.
    let caught = if b.asks.is_some() && !ui.reduced_motion() { ui.spring(b.key, "caught", 1.0, CATCH) } else { 1.0 };
    let catching = caught < 0.97 && a.over > 0.003;
    let board = catching.then(|| button::look(ui, b, a, false));
    let look = Look { hot: a.over * caught, held: a.held, board, lit: focus::comet(ui, b).come, dialog, seed };
    let k = look.hot.min(1.0);
    let drawing = swaying(ui, || true, move |size, t, shape| drawn(look, t, size, shape));
    let board = board.map(|board| {
        let left = swaying(
            ui,
            || true,
            move |[w, h], t, shape| {
                // Up to where the tongues are rooted.
                let burnt = -0.14 * h + (w - 9.0 + 0.14 * h) * look.hot;
                button::drawn(board.left(burnt), t, [w, h], shape)
            },
        );
        super::backdrop::behind(left).opacity(1.0 - ease(0.8, 0.97, caught))
    });
    // It changes only past halfway, so it's never close to the ground it leaves or comes to. On the lemon board it's black already.
    let ink = Color::srgb(CREAM).mix(Color::srgb(INK), ((a.over.min(1.0) - 0.35) / 0.3).clamp(0.0, 1.0));
    // Raised off the comet under it. One that asks first was the plain board a moment ago: its word stays where it was.
    let (under, before) = if b.asks.is_some() { (0.0, 0.0) } else { (size * 0.16, 2.0) };
    let word = text(b.label.to_owned()).font(face(size)).color(ink).mb(under).ml(before);
    let width = word_width(b, size) + 2.0 * pad;
    let content = row().h(h).center().children(board).child(super::backdrop::behind(drawing)).child(word);
    let content = if b.fill { content.w_full() } else { content.w(width) };
    let (scale, lift) = (1.0 + 0.04 * a.over, -a.over);
    let (scale, lift) = (scale + (0.95 - scale) * a.held, lift + (1.0 - lift) * a.held);
    let content = content.offset(0.0, lift).scale(scale).rotate(-0.018 * k).opacity(1.0 - 0.55 * a.off).instant_changes();
    let button = el().radius(4.0).no_focus_ring().child(content);
    if b.fill { button.w_full() } else { button }
}

/// The board, `w` × `h`, at `t` seconds.
fn drawn(b: Look, t: f64, [w, h]: [f32; 2], mut shape: Shape) -> Shape {
    let k = b.hot.min(1.0);
    if b.board.is_some() {
        return comet(shape, b, t, [w, h]);
    }
    let frame = moved(&rounded(w - 4.0, h - 4.0, 2.5), 2.0, 2.0);
    let glass = if b.dialog { Color::srgb(0x1d3f96).alpha(0.8) } else { Color::srgb(SMOKE).alpha(0.58) };
    shape = shape.fill(frame, glass.alpha(glass.a * (1.0 - k) * (1.0 - b.lit)));
    if k > 0.003 || b.lit > 0.003 {
        return comet(shape, b, t, [w, h]);
    }
    fuse(shape, t, [w, h], 1.0)
}

/// At rest: a small red comet along the board's foot, its star at the left.
fn fuse(mut shape: Shape, t: f64, [w, h]: [f32; 2], shown: f32) -> Shape {
    const BENDS: usize = 20;
    let red = Color::srgb(ERROR);
    let low = h / 30.0;
    let (x0, x1) = (10.0, w - 7.0);
    let along = |u: f32| h - (5.6 - 2.6 * u) * low;
    let at = |j: usize, side: f32| {
        let u = j as f32 / BENDS as f32;
        [x0 + (x1 - x0) * u, along(u) + side * 1.7 * low * (1.0 - u).powf(0.8)]
    };
    let tail: Outline = (0..=BENDS).map(|j| at(j, -1.0)).chain((0..=BENDS).rev().map(|j| at(j, 1.0))).collect();
    for wide in [6.0, 3.5] {
        let to = x0 + (x1 - x0) * 0.6;
        shape = shape.line([x0, along(0.0)], [to, along(0.6)], wide, LineCap::Round, red.alpha(0.22 * shown));
    }
    let r = (3.6 + 0.4 * super::shapes::wave(t, 6.0, 0.0)) * low;
    let turn = (t * 1.2 % std::f64::consts::TAU) as f32;
    shape
        .fill(tail, red.alpha(shown))
        .fill(star([x0, along(0.0)], r + 1.3, turn), red.alpha(shown))
        .fill(star([x0, along(0.0)], r - 0.7, turn), Color::srgb(FUSE).alpha(shown))
}

/// The focus: a blue line `wide` along `track`, brightest in its middle, over a glow `strong`, and the board within it filled with
/// `glass`.
fn rim(shape: Shape, track: Outline, wide: f32, glass: Color, strong: f32) -> Shape {
    let blue = Color::srgb(BLUE);
    let shape = glow(shape, &track, 7.0, blue, 0.55 * strong).fill(track.clone(), glass);
    shape.stroke_with(track.clone(), true, wide, LineCap::Round, blue).stroke_with(track, true, 1.3, LineCap::Round, Color::srgb(BLUE_HOT))
}

/// The outline of the fire: `d` bigger than the board, its tongues as far as `reach` past its end, `spread` of the way along it.
fn flames(b: Look, t: f64, [w, h]: [f32; 2], [d, reach, spread]: [f32; 3]) -> Outline {
    let lick = |i: u32, amp: f32| super::shapes::wave(t, 7.0 + 3.0 * noise(b.seed + i), noise(b.seed + i + 9) * 6.0) * amp;
    let head = [h * 0.40, h * 0.5];
    let r = h * 0.54 + d;
    let mut p: Outline = (0..=16)
        .map(|j| -std::f32::consts::FRAC_PI_2 - std::f32::consts::PI * j as f32 / 16.0)
        .map(|a| [head[0] + a.cos() * r, head[1] + a.sin() * r])
        .collect();
    p.extend([
        [w * 0.40, h + d + lick(1, 0.6)],
        [w * 0.60, h + 2.6 + d + lick(2, 1.0)],
        [w * 0.72, h + d * 0.8],
        [w - 2.0 + reach * 0.6 + lick(3, 1.2), h + 3.0 + d * 0.5 + lick(4, 0.8)],
        [w - 7.0 + d, h * 0.82 + d * 0.3],
        [w + reach * 0.8 + lick(5, 1.6), h * 0.72 + lick(6, 1.0)],
        [w - 5.0 + d + lick(7, 1.0), h * 0.58],
        [w + reach + lick(8, 2.0), h * 0.40 + lick(9, 1.2)],
        [w - 6.0 + d + lick(10, 1.0), h * 0.26 - d * 0.3],
        [w + reach * 0.6 + lick(11, 1.5), -1.0 - d * 0.5 + lick(12, 1.0)],
        [w * 0.82, 1.0 - d * 0.8],
        [w * 0.66 + lick(13, 1.5), -2.6 - d * 0.7 + lick(14, 1.0)],
        [w * 0.44, -0.6 - d + lick(15, 0.5)],
    ]);
    let p: Outline = p.into_iter().map(|q| [head[0] - r + (q[0] - head[0] + r) * spread, q[1]]).collect();
    soft(&p, 4.0)
}

/// The whole button on fire: round at its head, at the left, in tongues at its tail.
fn comet(mut shape: Shape, b: Look, t: f64, [w, h]: [f32; 2]) -> Shape {
    let hot = b.hot.clamp(0.0, 1.08);
    // On the lemon it spreads as bright as it is.
    let k = if b.board.is_some() { 4.0 * hot } else { hot }.min(1.0);
    let lit = b.lit;
    let fire = |d: f32, reach: f32| flames(b, t, [w, h], [d, reach, hot]);
    let red = Color::srgb(FLAME).mix(Color::srgb(HELD), b.held);
    let body = Color::srgb(ERROR).mix(Color::srgb(0xff7f4d), 0.35).mix(Color::srgb(ORANGE), b.held);
    // The rim's own glow takes the place of the fire's.
    if lit < 0.997 {
        let flicker = 0.55 + 0.15 * super::shapes::wave(t, 5.0, 0.0) * b.held;
        shape = glow(shape, &fire(1.0, 5.0), 5.0, red, flicker * k * (1.0 - lit));
    }
    if lit > 0.003 {
        let glass = Color::srgb(if b.dialog { 0x17348a } else { 0x0a1a4a }).alpha(if b.board.is_some() { 0.0 } else { lit });
        // Not over the lemon board, which it would turn green.
        let strong = if b.board.is_some() { hot.min(1.0).powi(4) } else { 1.0 };
        shape = rim(shape, flames(b, t, [w, h], [2.9, 8.8, lit * hot.max(1.0)]), 4.8 + 0.8 * b.held, glass, strong);
    }
    if b.board.is_none() && k < 0.99 {
        shape = fuse(shape, t, [w, h], 1.0 - k);
    }
    shape =
        shape.fill(fire(1.5, 7.0), red.alpha(k)).fill(fire(-0.6, 4.0), body.mix(red, 0.45).alpha(k)).fill(fire(-2.5, 1.0), body.alpha(k));
    // Its heart, left of the word.
    let r = ((5.4 + 0.5 * super::shapes::wave(t, 8.0, 0.0)) * k + 2.0 * b.held) * h / 30.0;
    let turn = (t * 1.4 % std::f64::consts::TAU) as f32;
    shape = shape
        .fill(star([4.0, h * 0.5], r + 1.0, turn), Color::srgb(HEART).alpha(k))
        .fill(star([4.0, h * 0.5], r * 0.62, turn), Color::srgb(WHITE_HOT).alpha(k));
    // Sparks it loses, more of them held down.
    for i in 0..9 {
        let q = b.seed + i;
        let u = (t * f64::from(0.9 + 0.5 * noise(q + 30)) + f64::from(noise(q + 40))).fract() as f32;
        let x = w * (0.55 + 0.46 * u);
        let y = if i % 2 == 0 { -1.0 - 5.0 * u * noise(q) } else { h + 1.0 + 5.0 * u * noise(q) };
        shape = shape.fill(circle(x, y, (1.5 - u) * (0.9 + 0.7 * b.held)), Color::srgb(HEART).alpha((1.0 - u) * k));
    }
    shape
}
