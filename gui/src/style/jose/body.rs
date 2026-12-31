//! What a board is made of where it lies on something dark: a card, a dialog, what floats. The glass it has over the sky wouldn't show there.
//! Three drawings, until the user picks (#1324, round 4).

use rune::{Color, El, LineCap, Path, Pixels, PixelsWrap, Shape, ShapeGradient, el};

use super::backdrop::behind;
use super::nebula::pane;
use super::palette::{CREAM, LEMON, PALE_LEMON, SMOKE, TAPE};
use super::shapes::{Outline, circle, moved, noise, rounded, soft, star};

/// How far in from its box a board's edge is.
const IN: f32 = 2.0;
/// The board of cut paper.
const PAPER: u32 = 0x07123f;

/// The board's outline in its box.
pub fn frame([w, h]: [f32; 2]) -> Outline {
    moved(&rounded(w - 2.0 * IN, h - 2.0 * IN, 2.5), IN, IN)
}

/// The night seen through a window cut in the card: one picture for all of them, each showing another part of it, so it's no more to draw than
/// an icon. `gone`, 0 to 1, as the lemon sheet comes in.
pub fn night(which: u8, seed: u32, gone: f32) -> Option<El> {
    if which != 1 || gone > 0.997 {
        return None;
    }
    thread_local! {
        static PANE: Pixels = pane();
    }
    // Far enough from the picture's own end for the widest button.
    let at = [-noise(seed ^ 0x77) * 210.0, -noise(seed ^ 0x1d) * 150.0];
    let all = Some(IN);
    let picture = PANE.with(|pane| el().radius(2.5).pixels_wrap(pane, [at[0], at[1], 512.0, 256.0], PixelsWrap::Repeat));
    // At rest with no opacity, which would have it drawn on a sheet of its own.
    let picture = if gone > 0.003 { picture.opacity(1.0 - gone) } else { picture };
    // Under the board's drawing, wherever it stands: it goes after the word, which would be a new one as this leaves.
    Some(behind(picture).pin(all, all, all, all).paint_order(-2))
}

/// The board itself, `shown` as strong; `word` is how wide what's on it is, which no star lies under.
pub fn body(which: u8, shape: Shape, size: [f32; 2], word: f32, seed: u32, shown: f32) -> Shape {
    if shown <= 0.003 {
        return shape;
    }
    match which {
        1 => window(shape, size, word, seed, shown),
        2 => paper(shape, size, word, seed, shown),
        // The main window's own.
        4 => shape.fill(frame(size), Color::srgb(SMOKE).alpha(0.58 * shown)),
        _ => tape(shape, size, word, seed, shown),
    }
}

/// The stars on it, and none behind the word but the faintest. `many` is how many points each has.
fn stars(mut shape: Shape, [w, h]: [f32; 2], word: f32, seed: u32, shown: f32, many: f32) -> Shape {
    let (l, t, r, b) = (IN, IN, w - IN, h - IN);
    for i in 0..((w * h / many) as u32).clamp(3, 16) {
        let q = seed.wrapping_add(i * 11);
        let (x, y) = (l + 4.0 + noise(q) * (r - l - 8.0), t + 4.0 + noise(q + 1) * (b - t - 7.0));
        let beside = (x - w / 2.0).abs() > word / 2.0 + 3.0;
        let big = noise(q + 2).powi(3);
        let (size, strong) = if beside { (0.45 + 0.6 * big, 0.5 + 0.5 * big) } else { (0.4, 0.22) };
        let color = Color::srgb(if noise(q + 3) < 0.25 { PALE_LEMON } else { 0xe6f7ff });
        if beside && big > 0.4 {
            // Two faint discs, not one, whose edge would show.
            shape =
                shape.fill(circle(x, y, size * 3.2), color.alpha(0.07 * shown)).fill(circle(x, y, size * 2.0), color.alpha(0.13 * shown));
        }
        shape = shape.fill(circle(x, y, size), color.alpha(strong * shown));
    }
    shape
}

/// Over the night: its stars, the card's thickness in shadow along the top and the left, and light on the lower edge.
fn window(shape: Shape, [w, h]: [f32; 2], word: f32, seed: u32, shown: f32) -> Shape {
    let (l, t, r, b) = (IN, IN, w - IN, h - IN);
    let mut shape = stars(shape, [w, h], word, seed, shown, 260.0);
    let dark = Color::srgb(SMOKE);
    let fades = |strong: f32| [dark.alpha(strong * shown), dark.alpha(0.0)];
    let [from, to] = fades(0.85);
    shape = shape.rect_gradient([l, t, r - l, 6.0], ShapeGradient::vertical(from, to));
    let [from, to] = fades(0.6);
    shape = shape.rect_gradient([l, t, 5.0, b - t], ShapeGradient::linear([l, t], [l + 5.0, t], [(0.0, from), (1.0, to)]));
    let light = Color::srgb(CREAM);
    shape = shape.line([l + 1.5, b], [r - 0.6, b], 1.1, LineCap::Butt, light.alpha(0.6 * shown));
    shape.line([r, t + 2.0], [r, b + 0.5], 1.1, LineCap::Butt, light.alpha(0.32 * shown))
}

/// A board cut from paper as dark as the night, over a sheet of cream, which shows past its foot and its right side: thicker toward the corner, as
/// if cut by hand.
fn paper(shape: Shape, [w, h]: [f32; 2], word: f32, seed: u32, shown: f32) -> Shape {
    let (l, t, r, b) = (IN, IN - 0.5, w - IN - 1.0, h - IN - 1.5);
    let under = vec![[l + 3.0, t + 6.0], [r + 1.4, t + 1.8], [r + 2.8, b + 3.0], [l + 1.4, b + 1.3]];
    let board = vec![[l, t + 0.6], [r + 0.2, t], [r - 0.2, b], [l + 0.6, b]];
    let shape = shape.fill(soft(&under, 1.4), Color::srgb(CREAM).alpha(0.92 * shown));
    stars(shape.fill(soft(&board, 1.8), Color::srgb(PAPER).alpha(shown)), [w - 3.0, h - 2.0], word, seed, 0.8 * shown, 420.0)
}

/// A strip of smoky tape with a star printed at each end, torn there to the pale paper.
fn tape(shape: Shape, [w, h]: [f32; 2], word: f32, seed: u32, shown: f32) -> Shape {
    const TEARS: u32 = 4;
    let (t, b) = (1.5, h - 1.5);
    // Each end's tears, from the top down, within its box.
    let torn = |at: f32, way: f32, k: u32| -> Outline {
        (0..=TEARS)
            .map(|i| {
                let deep = if i % 2 == 0 { 0.6 } else { 2.6 + 1.6 * noise(seed.wrapping_add(k + i)) };
                [at + way * deep, t + (b - t) * i as f32 / TEARS as f32]
            })
            .collect()
    };
    let (left, right) = (torn(0.5, 1.0, 0), torn(w - 0.5, -1.0, 40));
    let strip = Path::new().polygon(right.iter().copied().chain(left.iter().rev().copied()).collect::<Outline>());
    let paper = Color::srgb(TAPE);
    let mut shape = shape.fill_path(&strip, paper.alpha(0.17 * shown));
    for end in [left, right] {
        shape = shape.stroke_with(end, false, 1.3, LineCap::Round, paper.alpha(0.72 * shown));
    }
    let free = (w - word) / 2.0 - 7.0;
    if free < 9.0 {
        return shape;
    }
    [-1.0, 1.0].into_iter().zip(0..).fold(shape, |shape, (side, k)| {
        let at = [w / 2.0 + side * (word / 2.0 + 2.0 + free / 2.0), h / 2.0 + (noise(seed + k) - 0.5) * 6.0];
        shape.fill(star(at, 3.2, noise(seed + k + 1)), Color::srgb(LEMON).alpha(0.5 * shown))
    })
}

/// The dark a board that leads has inside its rim: the same as the others', or plain glass where they're tape.
pub fn led(which: u8, shape: Shape, size: [f32; 2], word: f32, seed: u32, shown: f32) -> Shape {
    match which {
        1 => window(shape, size, word, seed, shown),
        4 => shape.fill(frame(size), Color::srgb(SMOKE).alpha(0.58 * shown)),
        _ => stars(shape.fill(frame(size), Color::srgb(SMOKE).alpha(0.75 * shown)), size, word, seed, 0.8 * shown, 420.0),
    }
}
