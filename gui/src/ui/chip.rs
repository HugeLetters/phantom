//! The chips of a theme's half and of an appearance (☀ ☾ ◐): the Button whose content is a picture ([`HalfPicture`]),
//! `selected` while what it stands for is in use. Beside the current theme and each saved one ([`Ui::half_chip`]), and
//! under each App icon ([`Ui::icon_chip`]). [`phantom`] is Phantom's own drawing of one.

use rune::{Color, El, el, icon};

use super::ground::{Ground, marked};
use super::sheet::OnSheet;
use super::{ButtonData, Icon, Ui};

/// How big a chip is, square.
pub const CHIP: f32 = 22.0;

/// How big a chip's glyph is.
const GLYPH: f32 = 14.0;

/// How wide ◐'s ring is.
const DISC: f32 = 12.0;

/// How thick ◐'s outline is: the line weight of ☀ and ☾ (2 of their 24 units, at `GLYPH`).
const STROKE: f32 = GLYPH / 12.0;

/// How wide an in-use chip's outline is, and how far out from the chip.
const IN_USE: f32 = 2.0;
const IN_USE_GAP: f32 = 1.0;
/// How far an in-use outline reaches beyond its chip.
pub const CHIP_REACH: f32 = IN_USE + IN_USE_GAP;
/// The gap between neighbouring chips: their outlines (a chip's, with all three in use) leave 4 pt
/// between them, never touching.
pub const CHIPS_APART: f32 = 2.0 * CHIP_REACH + 4.0;

/// What a button shows whose content is a picture ([`ButtonData::picture`]): the Light half, the Dark one, or both.
pub struct HalfPicture {
    /// How big what the slot returns is, square: the chips stand close.
    pub side: f32,
    /// ☀, ☾ or ◐.
    pub glyph: Icon,
    pub of: PictureOf,
    /// The page of each half it stands for: one, or the Light's then the Dark's.
    pub pages: Vec<Color>,
    /// The text of each half it stands for, in the same order: its glyph's color on that page.
    pub texts: Vec<Color>,
    /// The accent of the look it stands for.
    pub accent: Color,
}

/// Whose halves a [`HalfPicture`] is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureOf {
    /// A theme's: its pages and texts are that theme's own, which a press applies or edits, so the picture says what
    /// that is.
    Theme,
    /// The two appearances alone: a press picks something for Light, for Dark or for both. Its pages and texts are the
    /// current theme's; a style with signs of its own for the two needn't use them.
    Appearance,
}

/// A chip of a theme's half, or of both ([`Ui::half_chip`]): the look itself, no style name.
pub struct HalfChip {
    /// ☀, ☾ or ◐.
    pub glyph: Icon,
    /// The page of each half it stands for: one, or the Light's then the Dark's, split diagonally.
    pub pages: Vec<Color>,
    /// The text of each half it stands for, in the same order: its glyph's color on that page.
    pub texts: Vec<Color>,
    /// The accent that outlines it while it's in use.
    pub accent: Color,
    /// It's the current theme's half (◐: both), value for value.
    pub in_use: bool,
    /// What it's named, for a screen reader and the hover: what a press does, or, in use, why it
    /// does nothing.
    pub help: String,
}

impl Ui {
    /// A chip of a theme's half (or both): its glyph over its look, 22 pt square, keyed `key`. A press calls
    /// `on_apply`; in use it's marked so and a press does nothing. Its hover reads `help`. `first_focus`: first in the
    /// Tab order.
    pub fn half_chip<S: 'static>(&self, key: String, chip: HalfChip, first_focus: bool, on_apply: OnSheet<S>) -> El {
        self.chip(key, chip, PictureOf::Theme, first_focus, on_apply)
    }

    /// A chip under an App icon's tile: ◐ both halves (`half` `None`), ☀ Light, ☾ Dark (`Some(true)`),
    /// drawn as the themes' chips are, ☀ on `faces`' Light page and ☾ on its Dark one (each
    /// `(page, text)`), ◐ split between them; outlined while it's in use, when a press does
    /// nothing.
    pub fn icon_chip<S: 'static>(
        &self,
        key: String,
        half: Option<bool>,
        faces: [(Color, Color); 2],
        in_use: bool,
        help: String,
        on_press: impl Fn(&mut S) + 'static,
    ) -> El {
        let [(light_page, light_text), (dark_page, dark_text)] = faces;
        let (glyph, pages, texts) = match half {
            None => (Icon::Both, vec![light_page, dark_page], vec![light_text, dark_text]),
            Some(true) => (Icon::Dark, vec![dark_page], vec![dark_text]),
            Some(false) => (Icon::Light, vec![light_page], vec![light_text]),
        };
        let chip = HalfChip { glyph, pages, texts, accent: self.k.c.border_focus, in_use, help };
        self.chip(key, chip, PictureOf::Appearance, false, Box::new(on_press))
    }

    fn chip<S: 'static>(&self, key: String, chip: HalfChip, of: PictureOf, first_focus: bool, on_press: OnSheet<S>) -> El {
        let HalfChip { glyph, pages, texts, accent, in_use, help } = chip;
        let button = self
            .button(key, "")
            .picture(HalfPicture { side: CHIP, glyph, of, pages, texts, accent })
            .selected(in_use)
            .accessible(&help)
            .first_focus(first_focus)
            .on_part(move |part| part.help(help));
        if in_use { button.build() } else { button.on_press(move |s: &mut S| on_press(s)).build() }
    }
}

/// Phantom's: the glyph over the look it stands for, in a hairline; in use, outlined in the look's accent.
pub(super) fn phantom(ui: &Ui, b: &ButtonData, picture: &HalfPicture) -> El {
    let k = &ui.k;
    let c = &k.c;
    let side = picture.side;
    let glyph = |ink: Color, x: f32| icon(ui.icon(picture.glyph), GLYPH).color(ink).absolute(x, (side - GLYPH) / 2.0).a11y_hidden();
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
        let ring = el().absolute(at.0, at.1).size(DISC, DISC).radius(DISC / 2.0).a11y_hidden();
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
    // A hairline over the look, so a chip the color of the window doesn't vanish; in use, an
    // outline 2 pt wide in the half's accent, 1 pt out from the chip.
    let edge = el().key("edge").absolute(0.0, 0.0).size(side, side).radius(k.radius.sm).border(1.0, c.border_base).a11y_hidden();
    let ring = b.selected.then(|| {
        el().key("in-use").absolute(0.0, 0.0).size(side, side).radius(k.radius.sm).outline(IN_USE, IN_USE_GAP, picture.accent).a11y_hidden()
    });
    let chip = el().size(side, side).radius(k.radius.sm).child(face).child(edge).children(ring).focus_ring(2.0, 1.0, c.border_focus);
    if b.selected { chip } else { chip.hover(c.hover).press(ui.colors.pressed_over_hover) }
}
