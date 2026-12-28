//! The Picture, a kit part ([design/ui-kit.md](../../../design/ui-kit.md) §2, part 16): an App icon's picture. One icon,
//! a designed pair as one picture, or the two the Appearances show, side by side. The slot gets which, and whether its
//! row is active, and returns an element of its own size. It takes no input, so no wiring.
//!
//! In a list's row the element is as big as the row says ([`PictureData::side`]), and a style may draw a little past it;
//! beside a setting's value its size is the style's. The kit keys it, and hides it from screen readers: its row says it.

use std::rc::Rc;

use rune::{Color, El, Image, el, icon, row};

use super::ground::{Ground, marked};
use super::sheet::ROW_PIC;
use super::{Icon, Ui};

/// Draws a picture from its data ([`PictureData`]).
pub type Picture = Rc<dyn Fn(&Ui, &PictureData) -> El>;

/// One icon's image.
#[derive(Clone, Copy)]
pub struct Art<'a> {
    /// `None` while it isn't read or drawn yet.
    pub image: Option<&'a Image>,
    /// Which icon it is.
    pub id: &'a str,
    /// A person's own file: any shape, maybe see-through, with no icon's round corners.
    pub added: bool,
}

/// What a picture shows.
#[derive(Clone, Copy)]
pub enum Pictured<'a> {
    One(Art<'a>),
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
}

/// What a style's slot draws from.
pub struct PictureData<'a> {
    /// The key of its local state ([`Ui::local`]): unique in the window.
    pub key: &'a str,
    pub shows: Pictured<'a>,
    /// How big the place a list's row keeps for it is, square: the slot returns an element of that size. `None`: small,
    /// beside a setting's value, its size the style's.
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

    fn picture(&self, key: &str, data: &PictureData) -> El {
        (self.blocks.picture)(self, data).key(key.to_owned()).a11y_hidden()
    }
}

/// How big a picture beside a setting's value is.
const PREVIEW: f32 = 24.0;

/// Phantom's: the icons as they are, a pair's split with nothing between.
pub fn phantom(ui: &Ui, d: &PictureData) -> El {
    match d.shows {
        Pictured::One(art) => match d.side {
            Some(side) => one(ui, art.image, side),
            None => previews(ui, &[(art.image, None)]),
        },
        Pictured::Pair { light, dark } => pair(ui, light.image, dark.image, d.side.unwrap_or(PREVIEW)),
        Pictured::Sides { light, dark, faces: [on_light, on_dark] } => {
            previews(ui, &[(light.image, Some((false, on_light))), (dark.image, Some((true, on_dark)))])
        }
    }
}

fn pair(ui: &Ui, light: Option<&Image>, dark: Option<&Image>, side: f32) -> El {
    let k = &ui.k;
    let picture = |image: Option<&Image>, blank: Color| {
        let tile = el().size(side, side);
        match image {
            Some(image) => tile.pixels(image.pixels()),
            None => tile.fill(blank),
        }
    };
    // The dark icon in a square turned 45°, whose clip is the half-plane past the diagonal: the
    // icon turned back, its centre on the middle of the square's edge along the seam.
    let size = 2.0 * side;
    let away = size / 2.0 / std::f32::consts::SQRT_2;
    let at = side / 2.0 + away - size / 2.0;
    let dark_half = el()
        .key("dark")
        .absolute(at, at)
        .size(size, size)
        .clip_rounded(0.0)
        .rotate(-std::f32::consts::FRAC_PI_4)
        .child(picture(dark, k.c.layer_03).absolute(size / 2.0 - side / 2.0, -side / 2.0).rotate(std::f32::consts::FRAC_PI_4));
    el().size(side, side)
        .radius(super::icon_radius(side))
        .clip_rounded(super::icon_radius(side))
        .child(picture(light, k.c.layer_04).key("light").absolute(0.0, 0.0))
        .child(dark_half)
}

/// One icon (a blank while its image isn't drawn yet), rounded as an app icon.
fn one(ui: &Ui, image: Option<&Image>, side: f32) -> El {
    let picture = el().size(side, side).radius(super::icon_radius(side));
    match image {
        Some(image) => picture.pixels(image.pixels()),
        None => picture.fill(ui.k.c.layer_04),
    }
}

/// An image, and its mark if it has one: dark or not, and its page and text.
type Side<'a> = (Option<&'a Image>, Option<(bool, (Color, Color))>);

/// Small ones, each with its mark, keyed `mark`, its glyph `glyph`. Each keyed `one`, `light` or `dark`.
fn previews(ui: &Ui, sides: &[Side]) -> El {
    let k = &ui.k;
    let drawings = sides.iter().map(|(image, half)| {
        let tile = el().key("icon").absolute(0.0, 0.0).size(PREVIEW, PREVIEW).radius(super::icon_radius(PREVIEW));
        let tile = match image {
            Some(image) => tile.pixels(image.pixels()),
            None => tile.fill(k.c.layer_04),
        };
        // The mark overlaps the icon's bottom-right corner, so the preview is as tall as the icon.
        let mark = half.map(|(dark, (page, ink))| {
            let glyph = icon(ui.icon(if dark { Icon::Dark } else { Icon::Light }), 9.0).key("glyph").color(ink);
            el().key("mark")
                .absolute(PREVIEW - 8.0, PREVIEW - 8.0)
                .size(14.0, 14.0)
                .radius(k.radius.sm)
                .fill(page)
                .border(1.0, k.c.border_base)
                .center()
                .child(marked(glyph, Ground::Main))
        });
        let width = if half.is_some() { PREVIEW + 6.0 } else { PREVIEW };
        let name = half.map_or("one", |(dark, _)| if dark { "dark" } else { "light" });
        el().key(name).size(width, PREVIEW).child(tile).children(mark)
    });
    row().gap(ui.spacing.s2).center_y().children(drawings.collect::<Vec<_>>())
}
