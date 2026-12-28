//! Phantom's App icon pictures: the icons as they are, a pair's split with nothing between.

use rune::{Color, El, Image, el, icon, row, text};

use kit::{Ground, Icon, PictureData, Pictured, Swatch, Ui, icon_radius, marked};

/// How big a picture beside a setting's value is.
const PREVIEW: f32 = 24.0;

pub fn picture(ui: &Ui, d: &PictureData) -> El {
    match d.shows {
        Pictured::One(art) => match d.side {
            Some(side) => one(ui, art.image, side),
            None => previews(ui, &[(art.image, None)]),
        },
        Pictured::Color(swatch) => color(ui, swatch, d.side.unwrap_or(PREVIEW)),
        Pictured::Vacant => vacant(ui, d.side.unwrap_or(PREVIEW)),
        // As large as it's drawn here, an icon has round corners of its own.
        Pictured::Half { art, .. } => {
            let side = d.side.unwrap_or(PREVIEW);
            let tile = el().size(side, side);
            match art.image {
                Some(image) => tile.pixels(image.pixels()),
                None => tile.radius(icon_radius(side)).fill(ui.tokens().c.layer_02),
            }
        }
        Pictured::Pair { light, dark } => pair(ui, light.image, dark.image, d.side.unwrap_or(PREVIEW)),
        Pictured::Sides { light, dark, faces: [on_light, on_dark] } => {
            previews(ui, &[(light.image, Some((false, on_light))), (dark.image, Some((true, on_dark)))])
        }
    }
}

/// A color's swatch, in the look's corners; one set by hand carries a ring in the accent color, a small even gap off it.
fn color(ui: &Ui, c: Swatch, side: f32) -> El {
    let k = ui.tokens();
    let swatch = el().size(side, side).radius(k.radius.sm).fill(c.color).border(1.0, k.c.border_strong);
    let swatch = swatch.focus_ring(2.0, 1.0, k.c.border_focus);
    if c.by_hand { swatch.outline(1.5, 2.0, k.c.bg_accent) } else { swatch }
}

/// The place for one more: a thin outline round a plus.
fn vacant(ui: &Ui, side: f32) -> El {
    let k = ui.tokens();
    let plus = text("+".to_owned()).font(k.ty.ui_medium.lh(24.0)).color(k.c.text_muted).a11y_hidden();
    el().size(side, side).radius(icon_radius(side)).border(1.0, k.c.border_strong).center().child(plus)
}

fn pair(ui: &Ui, light: Option<&Image>, dark: Option<&Image>, side: f32) -> El {
    let k = ui.tokens();
    let shown = |image: Option<&Image>, blank: Color| {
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
        .child(shown(dark, k.c.layer_03).absolute(size / 2.0 - side / 2.0, -side / 2.0).rotate(std::f32::consts::FRAC_PI_4));
    el().size(side, side)
        .radius(icon_radius(side))
        .clip_rounded(icon_radius(side))
        .child(shown(light, k.c.layer_04).key("light").absolute(0.0, 0.0))
        .child(dark_half)
}

/// One icon (a blank while its image isn't drawn yet), rounded as an app icon.
fn one(ui: &Ui, image: Option<&Image>, side: f32) -> El {
    let picture = el().size(side, side).radius(icon_radius(side));
    match image {
        Some(image) => picture.pixels(image.pixels()),
        None => picture.fill(ui.tokens().c.layer_04),
    }
}

/// An image, and its mark if it has one: dark or not, and its page and text.
type Side<'a> = (Option<&'a Image>, Option<(bool, (Color, Color))>);

/// Small ones, each with its mark, keyed `mark`, its glyph `glyph`. Each keyed `one`, `light` or `dark`.
fn previews(ui: &Ui, sides: &[Side]) -> El {
    let k = ui.tokens();
    let drawings = sides.iter().map(|(image, half)| {
        let tile = el().key("icon").absolute(0.0, 0.0).size(PREVIEW, PREVIEW).radius(icon_radius(PREVIEW));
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
    row().gap(ui.spacing().s2).center_y().children(drawings.collect::<Vec<_>>())
}
