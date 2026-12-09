//! A color setting's swatch, and the popup picker it opens beside it: an Okhsl square (hue across,
//! lightness down) and a bar of saturation beside it, each drawn as an image generated for what it
//! shows and kept until that changes, so a gradient never bands; under them a hex field and a
//! button, then lines of warnings.
//!
//! Okhsl is measured against the gamut the window's screen shows ([`Gamut`]): on a wide-color
//! screen Display P3's, with sRGB's edge drawn into the square as a hairline (white, shadowed like
//! the markers) and a tick across the bar where it leaves sRGB; on an sRGB screen sRGB's, as before
//! P3. Dragging in the square or the bar picks as it goes; arrows nudge
//! a focused one; a press outside or Escape closes it.

use std::cell::RefCell;

use rune::{Align, Drag, El, Key, KeyEvent, Phase, Side, Tx, col, el, row, text};
use rune_kit::{Placement, popover};

use super::{Tone, Ui};
use crate::theme::oklab::{Gamut, Okhsl, encode_extended, p3_fits_srgb};
use crate::theme::setting::Rgb;

/// How big a swatch is, and its ring's width and its gap off the swatch.
pub(super) const SWATCH: f32 = 22.0;
const RING: f32 = 1.5;
const RING_GAP: f32 = 2.0;

/// The square's size and the bar's width, and the room around and between them: a popup 360
/// wide.
const SQUARE: (f32, f32) = (304.0, 168.0);
const BAR: f32 = 16.0;
/// The picked mark's ring: white, with a dark shadow round it, so it shows on any color. A fixed
/// pair on purpose, not a theme's colors: the mark sits on the picked color, not on the look.
const MARK_RING: rune::Color = rune::Color::WHITE;
const MARK_RING_WIDTH: f32 = 2.0;
/// The shadow's black, as an alpha.
const MARK_SHADOW: f32 = 0.45;
const PAD: f32 = 12.0;
const GAP: f32 = 8.0;
/// How far the window keeps a popup from its edge.
const WINDOW_MARGIN: f32 = 8.0;
/// The popup's tallest, before it's been measured: the square, the field and two warnings.
const ESTIMATE: f32 = 290.0;
pub const POPUP_WIDTH: f32 = SQUARE.0 + 2.0 * GAP + BAR + 2.0 * PAD;

/// How tall the hex field is: a regular button's height, as its Follow or Reset beside it.
pub const FIELD_HEIGHT: f32 = 24.0;

/// How far an arrow nudges: hue and lightness in the square, saturation in the bar.
const NUDGE: f32 = 0.01;

/// What the picker hears: a color picked, as the pointer goes down, moves and comes up (a key's
/// nudge is a press and a release in one), or a drag called off, which puts back what was there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    Down(Okhsl),
    Move(Okhsl),
    Up(Okhsl),
    Cancelled,
}

/// The popup's parts that aren't the picker's own: what's under it.
pub struct PopupParts {
    /// The hex field.
    pub field: El,
    /// Follow <Base> or Reset.
    pub button: El,
    /// Lines under them, each in its tone, and its key: the warnings.
    pub lines: Vec<(String, Tone, String)>,
    /// The most lines there could be, each as long as it could be: where the popup goes is
    /// worked out for them, so it never moves whatever `lines` holds.
    pub most: Vec<String>,
}

impl Ui {
    /// A color setting's swatch, keyed `key`: `color`, pressed to open its picker. One set by hand
    /// carries a ring in the accent color, a small even gap off it. Screen readers hear `label`;
    /// the pointer resting on it shows `help`. Tab reaches it with Full Keyboard Access off.
    pub fn color_swatch<S: 'static>(
        &self,
        key: String,
        color: rune::Color,
        hand_set: bool,
        label: &str,
        help: String,
        on_press: impl Fn(&mut S) + 'static,
    ) -> El {
        let k = &self.k;
        let swatch = el()
            .key(key)
            .role("button")
            .label(label.to_owned())
            .description(help.clone())
            .help(help)
            .size(SWATCH, SWATCH)
            .radius(k.radius.sm)
            .fill(color)
            .border(1.0, k.c.border_strong)
            .focusable(true)
            .focus_ring(2.0, 1.0, k.c.border_focus)
            .on_press(on_press);
        let mut swatch = super::tab_stop(swatch);
        if hand_set {
            swatch = swatch.outline(RING, RING_GAP, k.c.bg_accent);
        }
        // Room for the ring, set or not, so a row doesn't move when one appears.
        row().size(SWATCH + 2.0 * (RING + RING_GAP), SWATCH + 2.0 * (RING + RING_GAP)).center().child(swatch)
    }

    /// The picker of `at`, measured against `gamut`, in a popup beside the element keyed `anchor`
    /// (its swatch), keyed `<key>-popup`; it goes into `layer`, modal. `on_pick` hears what's picked, `on_close` a press
    /// outside, `on_escape` Escape. The square is keyed `<key>-square`, the bar `<key>-bar`.
    #[allow(clippy::too_many_arguments)]
    pub fn color_popup<S: 'static>(
        &self,
        key: &str,
        anchor: &str,
        at: Okhsl,
        gamut: Gamut,
        parts: PopupParts,
        on_pick: impl Fn(&mut S, Pick) + Clone + 'static,
        on_close: impl Fn(&mut S) + 'static,
        on_escape: impl Fn(&mut S) + 'static,
        layer: &mut Vec<El>,
    ) {
        let k = &self.k;
        let (w, h) = SQUARE;
        let square_px = image("square", gamut, (w as u32, h as u32), (quantized(at.s), 0, 0), square_at(at.s));
        let bar_px = image("bar", gamut, (BAR as u32, h as u32), (quantized(at.h), quantized(at.l), 1), bar_at(at));
        let mark = |e: El| {
            e.border(MARK_RING_WIDTH, MARK_RING)
                .box_shadow(rune::Shadow { spread: 1.0, color: rune::Color::BLACK.alpha(MARK_SHADOW), ..Default::default() })
                .a11y_hidden()
                .inert()
        };
        let pick = on_pick.clone();
        let square = el()
            .key(format!("{key}-square"))
            .size(w, h)
            .radius(k.radius.sm)
            .clip_rounded(k.radius.sm)
            .pixels(&square_px)
            .role("slider")
            .label("Hue and lightness".to_owned())
            .description(format!("Hue {:.0}°, lightness {:.0}%", at.h * 360.0, at.l * 100.0))
            .focusable(true)
            .focus_ring(2.0, 1.0, k.c.border_focus)
            .cursor(rune::Cursor::Crosshair)
            .on_drag(move |s: &mut S, d: &mut Drag, _: &mut Tx| {
                let (x, y) = held(d);
                let picked = square_pick(at.s, (x, y), (d.w, d.h));
                pick(s, phase(d, picked));
            })
            .on_key({
                let pick = on_pick.clone();
                move |s: &mut S, ev: &KeyEvent, _: &mut Tx| {
                    let (dh, dl) = match ev.key {
                        Key::Left => (-NUDGE, 0.0),
                        Key::Right => (NUDGE, 0.0),
                        Key::Up => (0.0, NUDGE),
                        Key::Down => (0.0, -NUDGE),
                        _ => return false,
                    };
                    let picked = Okhsl { h: (at.h + dh).rem_euclid(1.0), s: at.s, l: (at.l + dl).clamp(0.0, 1.0) };
                    pick(s, Pick::Down(picked));
                    pick(s, Pick::Up(picked));
                    true
                }
            })
            .child(mark(el().absolute(at.h * w - 6.0, (1.0 - at.l) * h - 6.0).size(12.0, 12.0).radius(6.0)));
        let pick = on_pick.clone();
        let bar = el()
            .key(format!("{key}-bar"))
            .size(BAR, h)
            .radius(k.radius.sm)
            .clip_rounded(k.radius.sm)
            .pixels(&bar_px)
            .role("slider")
            .label("Saturation".to_owned())
            .description(format!("{:.0}%", at.s * 100.0))
            .focusable(true)
            .focus_ring(2.0, 1.0, k.c.border_focus)
            .on_drag(move |s: &mut S, d: &mut Drag, _: &mut Tx| {
                let picked = bar_pick(at, held(d).1, d.h);
                pick(s, phase(d, picked));
            })
            .on_key(move |s: &mut S, ev: &KeyEvent, _: &mut Tx| {
                let ds = match ev.key {
                    Key::Up => NUDGE,
                    Key::Down => -NUDGE,
                    _ => return false,
                };
                let picked = Okhsl { s: (at.s + ds).clamp(0.0, 1.0), ..at };
                on_pick(s, Pick::Down(picked));
                on_pick(s, Pick::Up(picked));
                true
            })
            .child(mark(el().absolute(2.0, (1.0 - at.s) * h - 3.0).size(BAR - 4.0, 6.0).radius(3.0)));
        let PopupParts { field, button, lines, most } = parts;
        let line = |line: String| text(line).font(k.ty.text_small).wrap();
        let mut body = col()
            .key(format!("{key}-content"))
            .w(POPUP_WIDTH)
            .padding(PAD)
            .gap(GAP + 2.0)
            .child(row().gap(GAP + GAP).child(square).child(bar))
            .child(row().gap(GAP).items_stretch().child(field).child(button));
        for (text, tone, line_key) in lines {
            body = body.child(line(text).key(line_key).color(self.tone_color(tone)));
        }
        let surface = popover::raised(k, body, k.radius.md)
            .border(1.0, self.colors.border_on_page)
            .key(format!("{key}-popup"))
            .role("dialog")
            .label("Color".to_owned());
        // The popup as tall as it could get, unseen: beside the swatch, top edges level if it
        // fits below, else bottom edges level. The popup takes the same place and keeps that
        // edge, so warnings coming and going grow and shrink it away from it, never moving it.
        let tallest = col()
            .w(POPUP_WIDTH)
            .padding(PAD)
            .gap(GAP + 2.0)
            .child(el().h(SQUARE.1))
            .child(el().h(FIELD_HEIGHT))
            .children(most.into_iter().map(|l| line(l).color(rune::Color::TRANSPARENT)))
            .border(1.0, rune::Color::TRANSPARENT);
        // Beside the swatch if the popup's width fits on either side of it; else, as the window is
        // too narrow for that, below it, or above if it doesn't fit below (shifted to stay inside
        // the window, never narrowed). In a window too short for either, it takes the window's
        // middle, over the swatch, its top edge kept. It depends on the window's size, the
        // swatch and the popup's tallest alone, so the choice never changes while it's open.
        let layer_key = format!("{key}-layer");
        let room_key = format!("{key}-room");
        let tall = rune::memo::layout_size(&room_key).map_or(ESTIMATE, |s| s[1]);
        let (a, w) = (rune::memo::window_layout(anchor), rune::memo::window_layout(&layer_key));
        let (over, middle) = match (a, w) {
            (Some(a), Some(w)) => {
                let need = POPUP_WIDTH + GAP + WINDOW_MARGIN;
                let over = a[0] + a[2] + need > w[0] + w[2] && a[0] - need < w[0];
                let below = a[1] + a[3] + GAP + tall + WINDOW_MARGIN <= w[1] + w[3];
                let above = a[1] - GAP - tall - WINDOW_MARGIN >= w[1];
                (over, over && !below && !above)
            }
            _ => (false, false),
        };
        let first = if over { (Side::Bottom, Align::Start) } else { (Side::Right, Align::Start) };
        // A side kept from before the probe said otherwise (the window was resized) isn't one.
        let (side, align) =
            rune::memo::anchor_placement(&room_key).filter(|(s, _)| over == matches!(s, Side::Top | Side::Bottom)).unwrap_or(first);
        let placement = match (side, align) {
            (Side::Left, Align::End) => Placement::LeftEnd,
            (Side::Left, _) => Placement::LeftStart,
            (Side::Top, Align::End) => Placement::TopEnd,
            (Side::Top, _) => Placement::TopStart,
            (Side::Bottom, Align::End) => Placement::BottomEnd,
            (Side::Bottom, _) => Placement::BottomStart,
            (_, Align::End) => Placement::RightEnd,
            _ => Placement::RightStart,
        };
        let room = tallest.key(room_key).anchored(anchor, first.0, first.1, GAP).a11y_hidden().inert();
        // Modal over the sheet, with its own scrim inside it: a press outside closes it as
        // `on_close` says, Escape as `on_escape` does.
        let scope = el()
            .key(format!("{key}-layer"))
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .child(rune_kit::scrim(format!("{key}-scrim"), on_close))
            .child(room)
            .child(match (middle, w) {
                (true, Some(w)) => {
                    surface.absolute(((w[2] - POPUP_WIDTH) / 2.0).max(WINDOW_MARGIN), ((w[3] - tall) / 2.0).max(WINDOW_MARGIN))
                }
                _ => popover::anchored(k, surface, anchor, placement, GAP),
            })
            .modal(false, on_escape);
        layer.push(scope);
    }
}

/// Where the pointer is in the element as the press found it: where it went down plus how far
/// it's travelled, so the pick never jumps should the popup move under it.
fn held(d: &Drag) -> (f32, f32) {
    (d.start_x + d.dx, d.start_y + d.dy)
}

/// What a drag's phase picks.
fn phase(d: &Drag, picked: Okhsl) -> Pick {
    match d.phase {
        Phase::Down => Pick::Down(picked),
        Phase::Move => Pick::Move(picked),
        Phase::Up if d.cancelled() => Pick::Cancelled,
        Phase::Up => Pick::Up(picked),
    }
}

/// What the square shows at fraction (x, y) from its top left, at saturation `s`.
fn square_at(s: f32) -> impl Fn(f32, f32) -> Okhsl {
    move |x, y| Okhsl { h: x, s, l: 1.0 - y }
}

/// What the bar shows at fraction (_, y) from its top, at `at`'s hue and lightness.
fn bar_at(at: Okhsl) -> impl Fn(f32, f32) -> Okhsl {
    move |_, y| Okhsl { h: at.h, s: 1.0 - y, l: at.l }
}

/// What a pointer at `(x, y)` in a square of `size` picks, at saturation `s`.
fn square_pick(s: f32, (x, y): (f32, f32), (w, h): (f32, f32)) -> Okhsl {
    Okhsl { h: (x / w).clamp(0.0, 0.999), s, l: (1.0 - y / h).clamp(0.0, 1.0) }
}

/// What a pointer `y` down a bar of height `h` picks, from `at`.
fn bar_pick(at: Okhsl, y: f32, h: f32) -> Okhsl {
    Okhsl { s: (1.0 - y / h).clamp(0.0, 1.0), ..at }
}

/// `x` to a thousandth, as an image's key holds it: finer than a pixel of the square.
fn quantized(x: f32) -> u32 {
    (x.clamp(0.0, 1.0) * 1000.0).round() as u32
}

/// The RGBA bytes of an image of `size` pixels whose pixel at fraction (x, y) from the top left is
/// `at(x, y)`: in sRGB, each the bytes `Rgb::of` makes of the color, as a pick's `#rrggbb` is; in
/// Display P3, its encoded P3 channels, with sRGB's edge drawn over them ([`hairline`]).
fn rgba(size: (u32, u32), gamut: Gamut, at: impl Fn(f32, f32) -> Okhsl) -> Vec<u8> {
    let (w, h) = size;
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    let mut in_srgb = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let okhsl = at((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            let [r, g, b] = match gamut {
                Gamut::Srgb => Rgb::of(okhsl.color()).srgb(),
                Gamut::P3 => {
                    let linear = okhsl.linear(Gamut::P3);
                    in_srgb.push(p3_fits_srgb(linear));
                    linear.map(|c| (encode_extended(c) * 255.0).round() as u8)
                }
            };
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }
    if gamut == Gamut::P3 {
        hairline(&mut rgba, size, &in_srgb);
    }
    rgba
}

/// sRGB's edge over the pixels of `rgba`, as `in_srgb` says where sRGB is: a line a pixel wide (a
/// point: the images are drawn a pixel per point) along the last pixels inside it, white, with a
/// shadow a pixel wide either side, black at the markers' .45.
fn hairline(rgba: &mut [u8], (w, h): (u32, u32), in_srgb: &[bool]) {
    let (w, h) = (w as i64, h as i64);
    let at = |x: i64, y: i64| (x >= 0 && y >= 0 && x < w && y < h).then(|| (y * w + x) as usize);
    let edge: Vec<bool> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| {
            let i = at(x, y).expect("inside");
            in_srgb[i] && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dy)| at(x + dx, y + dy).is_some_and(|j| !in_srgb[j]))
        })
        .collect();
    let shade = |c: u8| (f32::from(c) * 0.55).round() as u8;
    for y in 0..h {
        for x in 0..w {
            let i = at(x, y).expect("inside");
            let px = &mut rgba[i * 4..i * 4 + 3];
            if edge[i] {
                px.copy_from_slice(&[255; 3]);
            } else if (-1..=1).any(|dy| (-1..=1).any(|dx| at(x + dx, y + dy).is_some_and(|j| edge[j]))) {
                for c in px.iter_mut() {
                    *c = shade(*c);
                }
            }
        }
    }
}

/// An image of `size` pixels whose pixel at fraction (x, y) from the top left is `at(x, y)`,
/// measured against `gamut`, generated once for `inputs` and kept while they're the same: the
/// last few of each `what`.
fn image(what: &'static str, gamut: Gamut, size: (u32, u32), inputs: (u32, u32, u8), at: impl Fn(f32, f32) -> Okhsl) -> rune::Pixels {
    type Kept = Vec<((&'static str, Gamut, (u32, u32, u8)), rune::Pixels)>;
    thread_local! {
        static KEPT: RefCell<Kept> = const { RefCell::new(Vec::new()) };
    }
    let id = (what, gamut, inputs);
    if let Some(p) = KEPT.with(|k| k.borrow().iter().find(|(i, _)| *i == id).map(|(_, p)| p.clone())) {
        return p;
    }
    let (w, h) = size;
    let rgba = rgba(size, gamut, at);
    let pixels = rune::Pixels::new();
    match gamut {
        Gamut::Srgb => pixels.set(w, h, rgba),
        Gamut::P3 => pixels.set_gamut(w, h, rgba, rune::ColorGamut::DisplayP3),
    }
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        k.push((id, pixels.clone()));
        let mine = k.iter().filter(|(i, _)| i.0 == what).count();
        if mine > 3 {
            let first = k.iter().position(|(i, _)| i.0 == what).expect("one of its own");
            k.remove(first);
        }
    });
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pixel at (px, py) of `rgba`, as `#rrggbb`.
    fn pixel(rgba: &[u8], w: u32, (px, py): (u32, u32)) -> String {
        let i = ((py * w + px) * 4) as usize;
        Rgb::Srgb([rgba[i], rgba[i + 1], rgba[i + 2]]).hex()
    }

    /// The square and the bar, every pixel at 2x, as they were before P3 Okhsl (#470): one hash
    /// over the square at every twentieth of saturation and those [`SATURATIONS`] tries, and the bar at a grid of hues and
    /// lightnesses. Linux only: the math goes through the platform's `powf` and `cbrt`.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_pickers_pixels_are_as_they_were() {
        let fnv = |h: u64, bytes: &[u8]| bytes.iter().fold(h, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3));
        let mut h = 0xcbf2_9ce4_8422_2325;
        let size = ((SQUARE.0 * 2.0) as u32, (SQUARE.1 * 2.0) as u32);
        for s in (0..=20).map(|i| i as f32 / 20.0).chain(SATURATIONS) {
            h = fnv(h, &rgba(size, Gamut::Srgb, square_at(s)));
        }
        for hue in (0..24).map(|i| i as f32 / 24.0) {
            for l in (0..=10).map(|i| i as f32 / 10.0) {
                h = fnv(h, &rgba(((BAR * 2.0) as u32, size.1), Gamut::Srgb, bar_at(Okhsl { h: hue, s: 0.5, l })));
            }
        }
        assert_eq!(h, 2_744_965_027_777_189_292, "the picker's pixels");
    }

    /// The saturations tried, the eased band round pure blue among the hues.
    const SATURATIONS: [f32; 8] = [0.0, 0.1, 0.5, 0.79, 0.8, 0.95, 0.999, 1.0];

    #[test]
    fn the_square_shows_what_a_click_in_it_sets() {
        let (w, h) = SQUARE;
        let size = (w as u32, h as u32);
        for s in SATURATIONS {
            let rgba = rgba(size, Gamut::Srgb, square_at(s));
            // Every 3rd column and 2nd row, and every column of the band around pure blue
            // (hue about 0.73).
            for px in (0..size.0).filter(|px| px % 3 == 0 || (200..250).contains(px)) {
                for py in (0..size.1).filter(|py| py % 2 == 0) {
                    let at = (px as f32 + 0.5, py as f32 + 0.5);
                    let picked = square_pick(s, at, SQUARE);
                    assert_eq!(pixel(&rgba, size.0, (px, py)), Rgb::of(picked.color()).hex(), "square at ({px}, {py}), saturation {s}");
                }
            }
        }
    }

    /// On a wide-color screen the square shows, at each pixel off sRGB's edge, the P3 color a click
    /// there stores; the hairline runs along the last pixels inside sRGB, white, shadowed either
    /// side; and at a low saturation, all inside sRGB, there's none.
    #[test]
    fn the_p3_square_shows_what_a_click_sets_and_srgbs_edge() {
        let (w, h) = SQUARE;
        let size = (w as u32, h as u32);
        let inside = |p: Okhsl| crate::theme::oklab::p3_fits_srgb(p.linear(Gamut::P3));
        for s in [0.1, 0.5, 0.9, 1.0] {
            // P3 holds about a quarter more chroma than sRGB: up to half saturation, all of it is
            // in sRGB.
            let rgba = rgba(size, Gamut::P3, square_at(s));
            let mut white = 0;
            for px in (0..size.0).step_by(3) {
                for py in (0..size.1).step_by(2) {
                    let picked = square_pick(s, (px as f32 + 0.5, py as f32 + 0.5), SQUARE);
                    let near_edge = (-2i32..=2).any(|dx| {
                        (-2i32..=2).any(|dy| {
                            let (x, y) = (px as i32 + dx, py as i32 + dy);
                            let n = square_pick(s, (x as f32 + 0.5, y as f32 + 0.5), SQUARE);
                            (0..size.0 as i32).contains(&x) && (0..size.1 as i32).contains(&y) && inside(n) != inside(picked)
                        })
                    });
                    let i = ((py * size.0 + px) * 4) as usize;
                    let shown = [rgba[i], rgba[i + 1], rgba[i + 2]];
                    if near_edge {
                        white += usize::from(shown == [255; 3] && inside(picked));
                        continue;
                    }
                    let stored = picked.rgb(Gamut::P3);
                    let want = stored.linear_p3().map(|c| (encode_extended(c) * 255.0).round() as i32);
                    for (a, b) in shown.iter().zip(want) {
                        assert!(
                            (i32::from(*a) - b).abs() <= 1,
                            "square at ({px}, {py}), saturation {s}: {shown:?}, a click stores {stored:?}"
                        );
                    }
                }
            }
            if s <= 0.5 {
                assert_eq!(white, 0, "saturation {s}: all of it in sRGB, no edge");
            } else {
                assert!(white > 0, "saturation {s}: sRGB's edge is drawn");
            }
        }
    }

    /// On a wide-color screen the bar has a tick where it leaves sRGB: a white row, the rows either
    /// side shadowed; the bar of a gray (all of it in sRGB) has none.
    #[test]
    fn the_p3_bar_has_a_tick_where_it_leaves_srgb() {
        let size = (BAR as u32, SQUARE.1 as u32);
        let white_rows = |at: Okhsl| {
            let rgba = rgba(size, Gamut::P3, bar_at(at));
            (0..size.1).filter(|y| (0..size.0).all(|x| rgba[((y * size.0 + x) * 4) as usize..][..3] == [255; 3])).collect::<Vec<_>>()
        };
        let orange = Okhsl { h: 0.15, s: 0.5, l: 0.65 };
        let rows = white_rows(orange);
        assert_eq!(rows.len(), 1, "one tick: {rows:?}");
        let y = rows[0];
        let fits = |y: u32| crate::theme::oklab::p3_fits_srgb(bar_at(orange)(0.5, (y as f32 + 0.5) / SQUARE.1).linear(Gamut::P3));
        assert!(fits(y) && !fits(y - 1), "the tick is the last row in sRGB, under the first past it");
        assert!(white_rows(Okhsl { h: 0.15, s: 0.0, l: 0.0 }).is_empty(), "black's bar is black");
    }

    #[test]
    fn the_bar_shows_what_a_click_in_it_sets() {
        let size = (BAR as u32, SQUARE.1 as u32);
        for (h, l) in [(0.0, 0.5), (0.73, 0.45), (0.73, 0.3), (0.7, 0.6), (0.73, 0.9), (0.9, 0.1), (0.5, 1.0)] {
            let at = Okhsl { h, s: 0.5, l };
            let rgba = rgba(size, Gamut::Srgb, bar_at(at));
            for py in 0..size.1 {
                let picked = bar_pick(at, py as f32 + 0.5, SQUARE.1);
                for px in [0, size.0 - 1] {
                    assert_eq!(pixel(&rgba, size.0, (px, py)), Rgb::of(picked.color()).hex(), "bar at y {py}, hue {h}, lightness {l}");
                }
            }
        }
    }
}
