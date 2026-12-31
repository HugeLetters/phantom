//! The Phantom Thieves' text field: the sketch's paste field ([design/persona5]'s `themes::field`),
//! a paper slab cut on the slant with a fat black rim over a black shadow, its placeholder grey,
//! its text black, 12 points into the slab from either end, as the sketch sets it ([`TEXT`], this
//! style's `field_text`). The spec draws it at rest only; its other looks are this style's own, in the
//! button's language, from amounts that spring toward what the field is doing ([ADR 0010]):
//! - **focused:** a cyan copy takes the shadow's place, as the button's focus does;
//! - **refused:** a red copy slides out at its upper left, and the whole field (the frame, the
//!   text, the caret and the selection, as one) gives a short sideways shake; the screen's note says
//!   why. While the window reduces motion the copy is there at once and nothing shakes;
//! - **off:** a pale, plain slab with a thin near-black rim over its shadow, greyed as a button's
//!   that's off is, the text and placeholder grey, and one thin deep red strike over them on a slight
//!   slant, a little past the slab's ends. Its greys are the ones every part that's off takes
//!   ([`super::palette::grey`]), so the slab is as light as a button's beside it.
//!
//! The text, the caret and the selection are Phantom's editor's, where Phantom puts them: 12
//! points in, in the middle of the height. A field opened over a text (Rename) starts 12 points
//! left of it, so the text stays where it was. The sketch tilts the whole field a little; here
//! only the frame tilts, for the same reason, and never more than [`TILT`] at its ends. All it
//! draws past its box, the shake too, stays within [`MARGIN`], this style's `field_margin`, so a
//! screen that keeps that clear (Rename, in the pane's header) has the whole frame show.
//!
//! In a list's row, over a file's name, all of it is smaller and level ([`IN_ROW`]), so it stays inside
//! the row and the red band shows round it. The file's folder stands in the slab before the name, in the
//! placeholder's grey (the user, desk `c1e6ce34`).
//!
//! On an off-white slip ([`Ground::Slip`], the palette's search bar) the slip is its slab: it draws no frame, and its
//! text is larger ([`ON_SLIP`]).
//!
//! [design/persona5]: ../../design/persona5/SPEC.md
//! [ADR 0010]: ../../docs/adr/0010-component-state-as-eased-amounts.md

use rune::{Color, El, Family, Shape, TextStyle, canvas_with, el, row, text};

use kit::style::Sides;

use super::fonts;
use super::palette::Palette;
use super::shapes::{inflate, loose, moved};
use super::sprung::sprung;
use kit::{Editor, FieldData, FieldWiring, Ground, Spring, Ui};

/// The springs: focus comes as the button's hover does; the refusal snaps in, as the press does;
/// off fades as the button's does.
const FOCUS: Spring = Spring { omega: 17.0, zeta: 0.62 };
const REFUSE: Spring = Spring { omega: 24.0, zeta: 1.0 };
const OFF: Spring = Spring { omega: 13.0, zeta: 1.0 };

/// The sketch's toolbar field: 28 points of slab in a 34-point bar.
const HEIGHT: f32 = 28.0;
/// Where the text starts in the slab, as in the sketch: the style's `field_text`.
pub const TEXT: f32 = 12.0;
/// The room the canvas takes around the box for the rim, the shadow, the copies and the shake:
/// more than [`MARGIN`] on every side.
const ROOM: f32 = 12.0;
/// The sketch's tilt, in radians, the right end up; on a long field, as much as puts its ends
/// [`TILT`] points off level.
const ANGLE: f32 = 0.006;
const TILT: f32 = 2.0;
/// The rim around the slab, off.
const RIM_OFF: f32 = 2.0;
/// The off strike: how far past the slab's ends it runs, and half its thickness.
const STRIKE_PAST: f32 = 6.0;
const STRIKE_HALF: f32 = 1.3;
/// How far the frame reaches past the field's box on each side, at most: its rim and its cut's
/// corners, the shadow (or the focus's cyan) at the lower right, the refused copy at the upper
/// left, the off strike, the tilt, and the shake either way. A test measures it.
pub const MARGIN: Sides = Sides { left: 10.0, top: 8.0, right: 11.0, bottom: 9.0 };
/// The frame's measures, by where the field is.
struct Frame {
    /// The slab's place in the field's box: in from its left end, and from its top and its foot.
    inset: (f32, f32),
    /// The most its corners are cut on the slant.
    slant: f32,
    rim: f32,
    /// The most its ends are tilted off level ([`ANGLE`]).
    tilt: f32,
    /// The shadow's offset, and the refused copy's.
    shadow: (f32, f32),
    refused: (f32, f32),
    /// How far a refusal's shake swings the field either way at first.
    shake: f32,
}
const OPEN: Frame = Frame { inset: (0.0, 0.0), slant: 7.0, rim: 2.5, tilt: TILT, shadow: (6.0, 5.0), refused: (-5.0, -4.0), shake: 3.5 };
/// In a row: the slab starts 6 points before the text, clear of the band's point.
const IN_ROW: Frame = Frame { inset: (6.0, 2.0), slant: 6.0, rim: 1.8, tilt: 0.0, shadow: (4.0, 3.0), refused: (-1.6, -2.0), shake: 1.3 };
/// How long the shake lasts, and one swing's period, in seconds.
const SHAKE_FOR: f64 = 0.36;
const SHAKE_PERIOD: f64 = 0.09;

/// The text's size on a slip, where it's in the lists' own face, and how far after the caret its placeholder starts.
const ON_SLIP: f32 = 15.5;
const AFTER: f32 = 3.0;

/// The text's face: the sketch's, Avenir Next, demi bold; elsewhere DejaVu Sans, a stand-in, as the
/// button's letters fall back to.
pub fn face(size: f32) -> TextStyle {
    TextStyle::new(size, 600.0).family(Family::Named("Avenir Next, DejaVu Sans"))
}

/// The field's slot ([`kit::blocks::Field`]).
pub fn slab(pal: Palette, ui: &Ui, d: &FieldData, editor: Editor, _: &FieldWiring) -> El {
    let f = d.flags;
    let of = if ui.ground() == Ground::Chosen { &IN_ROW } else { &OPEN };
    let h = d.height.unwrap_or(HEIGHT);
    let off = ui.spring(d.key, "disabled", f32::from(u8::from(f.disabled)), OFF).clamp(0.0, 1.0);
    let frame = sprung(ui, d.key, el().pin(Some(-ROOM), Some(-ROOM), Some(-ROOM), Some(-ROOM)), move |s| {
        let foc = s.spring("focused", f32::from(u8::from(f.focused && !f.disabled)), FOCUS).clamp(0.0, 1.0);
        // The red copy slides, so under Reduce Motion it's there or gone at once. Focus and off only fade colors.
        let refused = f32::from(u8::from(f.refused));
        let refd = if s.ui.reduced_motion() { refused } else { s.spring("refused", refused, REFUSE).clamp(0.0, 1.0) };
        let framed = canvas_with(move |[cw, ch], _| {
            let (w, h) = (cw - 2.0 * ROOM, ch - 2.0 * ROOM);
            let parts = frame(pal, of, w, h, refd, foc, off);
            parts.into_iter().fold(Shape::new(), |s, (pts, color)| s.fill(moved(&pts, ROOM, ROOM), color))
        });
        framed.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
    });
    let on_slip = ui.ground() == Ground::Slip;
    let font = if on_slip { TextStyle::new(ON_SLIP, 700.0).family(Family::Named(fonts::ROUNDED)) } else { face(12.5) };
    // Off, the text takes the grey of a button's red letters, and the placeholder one a quarter of
    // the way from it to the slab's.
    let ink_off = pal.grey(pal.primary_on_paper);
    let hint_off = ink_off.mix(pal.grey(pal.paper), 0.25);
    let editor = editor.font(font).ink(pal.black.mix(ink_off, off)).selection(pal.cyan).plain_after(
        ui,
        d.prefix,
        pal.placeholder.mix(hint_off, off),
    );
    // It stops as far in from the slab's right end as it starts, clear of its lean.
    let editor = row().w_full().h(h).child(editor.h(h));
    let mut field = el().w_full().h(h).children((!on_slip).then_some(frame)).child(editor);
    if f.empty && !d.placeholder.is_empty() {
        let hint = text(d.placeholder.to_owned()).font(font).color(pal.placeholder.mix(hint_off, off)).truncate();
        let inset = ui.spacing().field_text;
        let after = if on_slip { AFTER } else { 0.0 };
        field = field.child(row().pin(Some(inset + after), Some(0.0), Some(inset), Some(0.0)).center_y().child(hint));
    }
    // The off strike runs over the text and the placeholder.
    if off > 0.001 {
        let over = canvas_with(move |[cw, ch], _| {
            let (w, h) = (cw - 2.0 * ROOM, ch - 2.0 * ROOM);
            Shape::new().fill(moved(&strike(w, h), ROOM, ROOM), pal.off_strike.alpha(off))
        })
        .pin(Some(-ROOM), Some(-ROOM), Some(-ROOM), Some(-ROOM))
        .inert();
        field = field.child(over);
    }
    // The whole field shakes: the text, the caret and the selection move with the frame.
    let dx = of.shake * shake(ui, d.key, f.refused);
    #[cfg(any(test, feature = "harness"))]
    SHAKEN.with(|s| s.borrow_mut().push(dx));
    if dx == 0.0 { field } else { field.transform_matrix([1.0, 0.0, 0.0, 1.0, dx, 0.0]) }
}

/// The frame's shapes in a `w` × `h` box, its origin the box's, bottom first, each with its color:
/// refused, focused and off as far as their amounts, and tilted about the box's middle.
fn frame(pal: Palette, of: &Frame, w: f32, h: f32, refd: f32, foc: f32, off: f32) -> Vec<(Vec<[f32; 2]>, Color)> {
    let (x, y) = of.inset;
    let slab = moved(&loose(w - x, h - 2.0 * y, of.slant, 41), x, y);
    let mut parts = Vec::new();
    if refd > 0.001 {
        parts.push((moved(&slab, of.refused.0 * refd, of.refused.1 * refd), pal.wrong.alpha(refd)));
    }
    // Off, the shadow stays where it was, and it and the rim take the grey of an off button's.
    let shadow = pal.black.mix(pal.cyan, foc).mix(pal.grey(pal.black), off);
    parts.push((moved(&slab, of.shadow.0, of.shadow.1), shadow));
    parts.push((inflate(&slab, of.rim + (RIM_OFF - of.rim) * off), pal.black.mix(pal.grey(pal.black), off)));
    parts.push((slab, pal.paper.mix(pal.grey(pal.paper), off)));
    parts.into_iter().map(|(pts, c)| (tilted(&pts, w, h, of.tilt), c)).collect()
}

/// The off strike across a `w` × `h` box, on a slight slant up to the right, tilted as the frame is.
fn strike(w: f32, h: f32) -> Vec<[f32; 2]> {
    let (x0, x1) = (-STRIKE_PAST, w + STRIKE_PAST);
    let (y0, y1, t) = (h * 0.60, h * 0.44, STRIKE_HALF);
    tilted(&[[x0, y0 - t], [x1, y1 - t], [x1, y1 + t], [x0, y0 + t]], w, h, TILT)
}

/// `pts` turned by the field's tilt, its ends `most` points off level at most, about the middle of its `w` × `h` box.
fn tilted(pts: &[[f32; 2]], w: f32, h: f32, most: f32) -> Vec<[f32; 2]> {
    let angle = -ANGLE.min(most / (w / 2.0).max(1.0));
    let (sin, cos) = angle.sin_cos();
    let (cx, cy) = (w / 2.0, h / 2.0);
    let tilt = |p: &[f32; 2]| {
        let (x, y) = (p[0] - cx, p[1] - cy);
        [cx + x * cos - y * sin, cy + x * sin + y * cos]
    };
    pts.iter().map(tilt).collect()
}

/// Whether the field was refused when last drawn, and when its shake began.
#[derive(Default)]
struct Shaking {
    drawn: bool,
    refused: bool,
    since: Option<f64>,
}

/// How far the refusal's shake puts the field sideways now, of its first swing: a swing either way, dying out over
/// [`SHAKE_FOR`], from the moment the field is refused (not when it's first drawn refused). None
/// while the window reduces motion.
fn shake(ui: &Ui, key: &str, refused: bool) -> f32 {
    let memory = ui.local::<Shaking>(key);
    let mut m = memory.borrow_mut();
    if refused && !m.refused && m.drawn && !ui.reduced_motion() {
        m.since = Some(ui.clock());
    }
    m.drawn = true;
    m.refused = refused;
    let Some(since) = m.since else { return 0.0 };
    let t = ui.clock() - since;
    if t >= SHAKE_FOR || ui.reduced_motion() {
        m.since = None;
        return 0.0;
    }
    let fade = (1.0 - t / SHAKE_FOR).powi(2);
    (fade * (std::f64::consts::TAU * t / SHAKE_PERIOD).sin()) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything the field draws past its text stays within [`MARGIN`] of the field's place, refused and with the
    /// whole field shaken either way, focused, off, short and long.
    #[test]
    fn the_frame_stays_in_its_margin() {
        let pal = Palette::default();
        const SHAKE: f32 = OPEN.shake;
        for w in [40.0, 120.0, 300.0, 560.0, 1200.0, 2400.0] {
            for h in [22.0, 26.0, 28.0, 40.0] {
                for (refd, dx) in [(0.0, 0.0), (1.0, SHAKE), (1.0, -SHAKE), (0.5, SHAKE)] {
                    for (foc, off) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)] {
                        let struck = (off > 0.0).then(|| strike(w, h));
                        for pts in frame(pal, &OPEN, w, h, refd, foc, off).into_iter().map(|(pts, _)| pts).chain(struck) {
                            for [x, y] in moved(&pts, dx, 0.0) {
                                let at = format!("{w}×{h}, refused {refd}, shaken {dx}: ({x}, {y})");
                                assert!(x >= -MARGIN.left && x <= w + MARGIN.right, "{at}");
                                assert!(y >= -MARGIN.top && y <= h + MARGIN.bottom, "{at}");
                            }
                        }
                    }
                }
            }
        }
        let most = [MARGIN.left, MARGIN.top, MARGIN.right, MARGIN.bottom].into_iter().fold(0.0, f32::max);
        assert!(most < ROOM, "the canvas holds it all");
    }

    /// In a row the frame stays inside it: 2 points over and under a field 24 tall, and a cell's padding (10) past
    /// the text at one end and past the field at the other.
    #[test]
    fn in_a_row_the_frame_stays_in_the_row() {
        let pal = Palette::default();
        let h = 24.0;
        for w in [150.0, 300.0, 560.0, 1200.0] {
            for (refd, dx) in [(0.0, 0.0), (1.0, IN_ROW.shake), (1.0, -IN_ROW.shake)] {
                for (pts, _) in frame(pal, &IN_ROW, w, h, refd, 1.0, 0.0) {
                    for [x, y] in moved(&pts, dx, 0.0) {
                        let at = format!("{w}×{h}, refused {refd}, shaken {dx}: ({x}, {y})");
                        assert!(x >= TEXT - 10.0 && x <= w + 10.0 && y >= -2.0 && y <= h + 2.0, "{at}");
                    }
                }
            }
        }
    }
}

#[cfg(any(test, feature = "harness"))]
thread_local! {
    /// How far each field drawn was shaken sideways, in the order drawn.
    pub static SHAKEN: std::cell::RefCell<Vec<f32>> = const { std::cell::RefCell::new(Vec::new()) };
}
