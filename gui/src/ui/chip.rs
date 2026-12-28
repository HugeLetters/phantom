//! The chips of a theme's half and of an appearance (☀ ☾ ◐): the Button whose content is a picture ([`HalfPicture`]),
//! `selected` while what it stands for is in use. Beside the current theme and each saved one ([`Ui::half_chip`]), and
//! under each App icon ([`Ui::icon_chip`]).

use rune::{Color, El};

use super::sheet::OnSheet;
use super::{Icon, Ui};

/// How big a chip is, square.
pub const CHIP: f32 = 22.0;

/// How far past its square a chip in use may draw (an outline).
pub const CHIP_REACH: f32 = 3.0;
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
