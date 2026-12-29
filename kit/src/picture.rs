//! The Picture, a kit part ([design/ui-kit.md](../../design/ui-kit.md) §2, part 16): a preview of an image. An App
//! icon's: one icon, a designed pair as one picture, or the two the Appearances show, side by side. Or a flat color, a
//! color setting's swatch. The slot gets which, and whether its row is active, and returns an element of its own size.
//! It takes no input, so no wiring: where a preview is pressed (a swatch), the kit puts the Button's wiring on it.
//!
//! In a list's row the element is as big as the row says ([`PictureData::side`]), and a style may draw a little past it;
//! beside a setting's value its size is the style's. The kit keys it, and hides it from screen readers: its row says it.

use std::rc::Rc;

use rune::{Color, ColorGamut, El, Image};

use super::Ui;
use super::sheet::ROW_PIC;

/// Draws a picture from its data ([`PictureData`]).
pub type Picture = Rc<dyn Fn(&Ui, &PictureData) -> El>;

/// An icon's drawing itself, without the form a system gives an icon: a full square, its colors to every edge. It's
/// rendered when a style asks, so one that shows icons as the system does costs nothing.
pub trait Drawing {
    /// Another drawing, or the same in other colors, has another.
    fn id(&self) -> u64;
    /// It, 256 pixels square, rendered off the main thread. Two that ask while either keeps it share one.
    fn image(&self) -> Image;
    /// What its pixels are in, whatever the image says.
    fn gamut(&self) -> ColorGamut;
}

/// One icon's image.
#[derive(Clone, Copy)]
pub struct Art<'a> {
    /// The icon as the system shows it, with its round corners and the margin round them, or a person's own file as it is.
    /// `None` while it isn't read or drawn yet.
    pub image: Option<&'a Image>,
    /// Which icon it is.
    pub id: &'a str,
    /// The drawing `image` is made from. `None`: a person's own file, of any shape, maybe see-through.
    pub drawing: Option<&'a dyn Drawing>,
}
/// A color that opens its picker, and what's being done to it. That the pointer is over it is
/// [`PictureData::active`].
#[derive(Clone, Copy)]
pub struct Swatch {
    pub color: Color,
    /// Set by hand, not the theme's or the icon's own.
    pub by_hand: bool,
    /// It's the Dark Appearance's alone; `false`: the Light one's, or both Appearances'.
    pub dark: bool,
    pub pressed: bool,
    pub focused: bool,
    /// Its picker is showing.
    pub open: bool,
}

/// What a picture shows.
#[derive(Clone, Copy)]
pub enum Pictured<'a> {
    One(Art<'a>),
    /// None yet: the place for one more, which adds it (a list's "Add image…").
    Vacant,
    /// Two icons as one picture, split along the diagonal from bottom left to top right: the light one top left.
    Pair {
        light: Art<'a>,
        dark: Art<'a>,
    },
    /// Two pictures side by side, each with its mark, ☀ or ☾. `faces` are the marks' colors in Phantom, each
    /// `(page, text)`, the light one's first.
    Sides {
        light: Art<'a>,
        dark: Art<'a>,
        faces: [(Color, Color); 2],
    },
    /// A color in place of an image, whole and exact. Its element takes the pointer and the focus, so the focus is the
    /// slot's to draw.
    Color(Swatch),
    /// The one an Appearance shows, by itself, under a heading that says which.
    Half {
        art: Art<'a>,
        dark: bool,
    },
}

/// What a style's slot draws from.
pub struct PictureData<'a> {
    /// The key of its local state ([`Ui::local`]): unique in the window.
    pub key: &'a str,
    pub shows: Pictured<'a>,
    /// How big the place a list's row or a sheet keeps for it is, square: the slot returns an element of that size.
    /// `None`: small, beside a setting's value, its size the style's. A color's is the size of its swatch, and the
    /// element it takes the pointer on may be larger.
    pub side: Option<f32>,
    /// Its row is under the pointer, has the keyboard or is chosen.
    pub active: bool,
}

impl Ui {
    /// An App icon's picture at the start of the list's row `row`, which is `active` or not.
    pub fn row_picture(&self, row: &str, shows: Pictured, active: bool) -> El {
        self.picture("picture", &PictureData { key: row, shows, side: Some(ROW_PIC), active })
    }

    /// An App icon's picture beside a setting's value, small.
    pub fn small_picture(&self, key: &str, shows: Pictured) -> El {
        self.picture(key, &PictureData { key, shows, side: None, active: false })
    }

    /// The App icon's picture `art` in the `dark` Appearance or the light one, `side` points large, where it's edited.
    pub fn half_picture(&self, key: &str, art: Art, dark: bool, side: f32) -> El {
        self.picture(key, &PictureData { key, shows: Pictured::Half { art, dark }, side: Some(side), active: false })
    }

    fn picture(&self, key: &str, data: &PictureData) -> El {
        (self.blocks.picture)(self, data).key(key.to_owned()).a11y_hidden()
    }
}
