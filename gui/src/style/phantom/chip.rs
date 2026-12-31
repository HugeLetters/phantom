//! Phantom's chips (☀ ☾ ◐): the glyph over the look it stands for, in a hairline; in use, with a check in the look's accent.

use rune::{Color, El, el, icon};

use kit::{ButtonData, CHIP_REACH, Ground, HalfPicture, Icon, Ui, marked};

/// How big a chip's glyph is.
const GLYPH: f32 = 14.0;

/// How wide ◐'s ring is.
const DISC: f32 = 12.0;

/// How thick ◐'s outline is: the line weight of ☀ and ☾ (2 of their 24 units, at `GLYPH`).
const STROKE: f32 = GLYPH / 12.0;

/// How big the check's disc is.
const CHECK: f32 = 11.0;

/// The check of what's in use, or set by hand: a disc over the bottom right corner of what's `side` points square, as far
/// past it as the kit leaves room for. A ring means the keyboard's focus alone (#1503).
pub(super) fn check(ui: &Ui, side: f32, fill: Color, ink: Color) -> El {
    let at = side + CHIP_REACH - CHECK;
    let sign = marked(icon(ui.icon(Icon::Check), CHECK - 1.0).color(ink), Ground::Main);
    el().key("in-use").absolute(at, at).size(CHECK, CHECK).radius(CHECK / 2.0).fill(fill).center().child(sign)
}

pub fn chip(ui: &Ui, b: &ButtonData, picture: &HalfPicture) -> El {
    let k = ui.tokens();
    let c = &k.c;
    let side = picture.side;
    let glyph = |ink: Color, x: f32| icon(ui.icon(picture.glyph), GLYPH).color(ink).absolute(x, (side - GLYPH) / 2.0);
    let centre = (side - GLYPH) / 2.0;
    // ◐ is two looks split along the diagonal from bottom-left to top-right: the Light's top-left,
    // the Dark's bottom-right. Each half is a square turned 45° (so its clip is a half-plane)
    // holding its half of a ring centred on the chip, in its own text color.
    let half = |page: Color, ink: Color, light: bool| {
        let (size, turn) = (2.0 * side, std::f32::consts::FRAC_PI_4);
        // The square's centre is `size / 2` from the chip's centre, perpendicular to the seam.
        // The Light's reaches past the seam, under the Dark's: no hairline of the page behind shows on it.
        const UNDER: f32 = 1.0;
        let away = if light { UNDER - size / 2.0 } else { size / 2.0 } / std::f32::consts::SQRT_2;
        let (x, y) = (side / 2.0 + away - size / 2.0, side / 2.0 + away - size / 2.0);
        // The chip's centre in the square's own frame: the middle of the edge facing the seam.
        let on_seam = if light { size - UNDER - GLYPH / 2.0 } else { -GLYPH / 2.0 };
        let at = (size / 2.0 - DISC / 2.0, on_seam + GLYPH / 2.0 - DISC / 2.0);
        let ring = el().absolute(at.0, at.1).size(DISC, DISC).radius(DISC / 2.0);
        let mark = ring.key("ring").border(STROKE, ink);
        el().key(if light { "face-light" } else { "face-dark" })
            .absolute(x, y)
            .size(size, size)
            .fill(page)
            .clip_rounded(0.0)
            .rotate(-turn)
            .child(mark)
    };
    let face = match (picture.pages.as_slice(), picture.texts.as_slice()) {
        ([light, dark], [light_text, dark_text]) => el()
            .key("face")
            .absolute(0.0, 0.0)
            .size(side, side)
            .child(half(*light, *light_text, true))
            .child(half(*dark, *dark_text, false)),
        ([page], [text]) => el().key("face").absolute(0.0, 0.0).size(side, side).fill(*page).child(glyph(*text, centre)),
        _ => el().key("face"),
    };
    // On the look's own page, whatever the chip is on.
    let face = marked(face.radius(k.radius.sm).clip_rounded(k.radius.sm), Ground::Main);
    // A hairline over the look, so a chip the color of the window doesn't vanish.
    let edge = el().key("edge").absolute(0.0, 0.0).size(side, side).radius(k.radius.sm).border(1.0, c.border_base);
    let page = picture.pages.first().copied().unwrap_or(c.bg_base);
    let check = b.selected.then(|| check(ui, side, picture.accent, page));
    let chip = el().size(side, side).radius(k.radius.sm).child(face).child(edge).children(check).focus_ring(2.0, 1.0, c.border_focus);
    if b.selected { chip } else { chip.hover(c.hover).press(ui.colors().pressed_over_hover) }
}
