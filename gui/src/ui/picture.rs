//! The Picture, a kit part ([design/ui-kit.md](../../../design/ui-kit.md) §2, part 16): an App icon's picture. One icon,
//! a designed pair as one picture, or the two the Appearances show, side by side. The slot gets which, and whether its
//! row is active, and returns an element of its own size. It takes no input, so no wiring.
//!
//! In a list's row the element is [`ROW_PIC`] square, and a style may draw a little past it; beside a setting's value
//! its size is the style's.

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
    /// Beside a setting's value; else in a list's row.
    pub small: bool,
    /// Its row is under the pointer, has the keyboard or is chosen.
    pub active: bool,
}

impl Ui {
    /// An App icon's picture, as the look draws it.
    pub fn picture(&self, data: &PictureData) -> El {
        (self.blocks.picture)(self, data)
    }
}

/// How big a picture beside a setting's value is.
const PREVIEW: f32 = 24.0;

/// Phantom's: the icons as they are, a pair's split with nothing between.
pub fn phantom(ui: &Ui, d: &PictureData) -> El {
    match d.shows {
        Pictured::One(art) if d.small => previews(ui, &[(art.image, None)]),
        Pictured::One(art) => one(ui, art.image),
        Pictured::Pair { light, dark } => pair(ui, light.image, dark.image),
        Pictured::Sides { light, dark, faces: [on_light, on_dark] } => {
            previews(ui, &[(light.image, Some((false, on_light))), (dark.image, Some((true, on_dark)))])
        }
    }
}

fn pair(ui: &Ui, light: Option<&Image>, dark: Option<&Image>) -> El {
    let k = &ui.k;
    let side = ROW_PIC;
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
    el().key("picture")
        .size(side, side)
        .radius(super::icon_radius(side))
        .clip_rounded(super::icon_radius(side))
        .child(picture(light, k.c.layer_04).key("light").absolute(0.0, 0.0))
        .child(dark_half)
        .a11y_hidden()
}

/// One icon (a blank while its image isn't drawn yet), rounded as an app icon.
fn one(ui: &Ui, image: Option<&Image>) -> El {
    let picture = el().key("picture").size(ROW_PIC, ROW_PIC).radius(super::icon_radius(ROW_PIC));
    match image {
        Some(image) => picture.pixels(image.pixels()),
        None => picture.fill(ui.k.c.layer_04),
    }
    .a11y_hidden()
}

/// An image, and its mark if it has one: dark or not, and its page and text.
type Side<'a> = (Option<&'a Image>, Option<(bool, (Color, Color))>);

/// Small ones, each with its mark, keyed `mark`, its glyph `glyph`. Each keyed by [`preview_key`].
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
        el().key(preview_key(half.map(|(dark, _)| dark))).size(width, PREVIEW).child(tile).children(mark)
    });
    row().gap(ui.spacing.s2).center_y().a11y_hidden().children(drawings.collect::<Vec<_>>())
}

/// What a small picture is found by: the Dark one's, the Light one's, or the one of both.
pub fn preview_key(dark: Option<bool>) -> &'static str {
    match dark {
        None => "app-icon-preview-both",
        Some(true) => "app-icon-preview-dark",
        Some(false) => "app-icon-preview-light",
    }
}
