//! The small round buttons of Settings: ☀, ☾ and ◐, and a color's swatch. Each is a pill as wide as it's tall
//! ([`super::capsule`]), and moves as every control does:
//! - **in use**, or a color set by hand: white, dark by day. What has colors of its own in its middle, a saved theme's or
//!   the swatch's, keeps them, and only the frame round them is white;
//! - **with the keyboard:** a tight ring right outside it, which leaves all under it as it was;
//! - **a swatch whose picker is open:** as one set by hand, as an open dropdown is.
//!
//! The mark at the corner of an App icon beside its setting is one too, but takes no press.

use std::rc::Rc;

use rune::{Color, El, Shape, canvas_with, el, icon, row};

use super::button::pressable;
use super::capsule::{Body, Inks, SHADOW_SMALL};
use super::motion::{Doing, Motion, drawn};
use super::palette::Palette;
use super::{On, on};
use kit::picture::Picture;
use kit::style::oklab::contrast;
use kit::wiring::Attach;
use kit::{ButtonData, ButtonWiring};
use kit::{Ground, HalfPicture, Icon, InAppearance, PictureData, PictureOf, Pictured, Swatch, Ui, marked};

/// How large a sign is on the button itself, and on a saved theme's page in its middle.
const SIGN: f32 = 13.5;
const SIGN_ON_PAGE: f32 = 12.0;
/// How wide the frame round a theme's page is, and round a color.
const ROUND_PAGE: f32 = 2.7;
const ROUND_COLOR: f32 = 3.0;
/// The dark line that parts a color from a white frame.
const PARTS: f32 = 1.2;
/// ◐'s outer radius and its hollow half's inner one, of its size.
const BOTH: [f32; 2] = [10.0 / 24.0, 7.3 / 24.0];
/// From how much contrast between its two pages on a theme has a light half and a dark one.
const APART: f32 = 3.0;

/// How large an App icon beside its setting is, and the mark at its corner: its place, its box and its sign.
const PREVIEW: f32 = 24.0;
const MARK: [f32; 3] = [16.0, 14.0, 9.5];

/// The body of one, `white` or not.
fn body(ui: &Ui, pal: &Rc<Palette>, white: bool) -> Body {
    let c = &pal.controls;
    let pill = Body { out: SHADOW_SMALL, tight: Some(c.pill), ..Body::pill(&Inks::of(ui, pal)) };
    if white { Body { fill: c.chosen, pressed: c.chosen_pressed, edge: None, ..pill } } else { pill }
}

/// ☀, ☾ or ◐, the button `b` whose content is `picture`.
pub fn chip(ui: &Ui, b: &ButtonData, picture: &HalfPicture, wiring: &ButtonWiring, pal: &Rc<Palette>) -> El {
    let c = &pal.controls;
    let side = picture.side;
    let body = body(ui, pal, b.selected);
    let (body, content) = match picture.of {
        PictureOf::Theme => (body, page(ui, picture)),
        PictureOf::Appearance => {
            // White on the white bar of the row the keyboard is on wouldn't show.
            let on_bar = b.selected && on(ui) == On::Bar;
            let (body, ink) = match b.selected {
                true if on_bar => (Body { fill: c.on_chosen, ..body }, c.chosen),
                true => (body, c.on_chosen),
                false => (body, c.label),
            };
            (body, icon(ui.icon(picture.glyph), SIGN).color(ink).a11y_hidden())
        }
    };
    pressable(ui, b, wiring, body, side / 2.0, Attach::ALL, move |motion| {
        let whole = Some(0.0);
        let moving = motion.carried(row().pin(whole, whole, whole, whole).center());
        row().size(side, side).child(moving.child(content).inert())
    })
}

/// A theme's own page in the middle of its button, and its sign on that: one half's, or both's side by side.
fn page(ui: &Ui, picture: &HalfPicture) -> El {
    let across = picture.side - 2.0 * ROUND_PAGE;
    let middle = row().size(across, across).center();
    let page = match (picture.pages.as_slice(), picture.texts.as_slice()) {
        (&[light, dark], &[on_light, on_dark]) => {
            middle.child(canvas_with(move |[w, _], _| halves(w / 2.0, [light, dark], [on_light, on_dark])).size(across, across))
        }
        (&[page, ..], &[ink, ..]) => middle.radius(across / 2.0).fill(page).child(icon(ui.icon(picture.glyph), SIGN_ON_PAGE).color(ink)),
        _ => middle,
    };
    // On the look's own page, whatever the button is on.
    marked(page.a11y_hidden(), Ground::Main)
}

/// Both halves of a theme in a disc `r` in radius, parted down its middle, where ◐ is parted too: its solid half on the
/// Light's page and its hollow one on the Dark's. Where one page is light and the other dark, both are solid, each in its
/// own half's ink: a hollow one's middle would run into the solid half beside it.
fn halves(r: f32, [light, dark]: [Color; 2], [on_light, on_dark]: [Color; 2]) -> Shape {
    let half = |d: Shape, by: f32, right: bool, color: Color| {
        let side = if right { by } else { -by };
        // `k`: how far a quarter circle's handles are along its square's sides.
        let (x, k) = (r + side, 0.552_284_8);
        let quarters = rune::Path::new()
            .move_to([r, r - by])
            .cubic_to([r + side * k, r - by], [x, r - by * k], [x, r])
            .cubic_to([x, r + by * k], [r + side * k, r + by], [r, r + by])
            .close();
        d.fill_path(&quarters, color)
    };
    let [outer, inner] = BOTH.map(|of| of * SIGN_ON_PAGE);
    let d = half(half(Shape::new(), r, false, light), r, true, dark);
    let d = half(half(d, outer, false, on_light), outer, true, on_dark);
    if contrast(light, dark) >= APART { d } else { half(d, inner, true, dark) }
}

/// The Picture's slot, in `pal`: a swatch, and an App icon that's one Appearance's beside its setting; the `parents` draws
/// the rest.
pub fn picture(ui: &Ui, d: &PictureData, pal: &Rc<Palette>, parents: &Picture) -> El {
    match (d.shows, d.side) {
        (Pictured::Color(color), _) => swatch(ui, d, color, pal),
        (Pictured::One(art, Some(of)), None) => {
            let icon = parents(ui, &PictureData { shows: Pictured::One(art, None), ..*d });
            let [at, ..] = MARK;
            el().size(PREVIEW + 6.0, PREVIEW).child(icon.absolute(0.0, 0.0)).child(corner(ui, of, pal).absolute(at, at))
        }
        _ => parents(ui, d),
    }
}

/// The mark at an icon's corner: ☀ or ☾.
fn corner(ui: &Ui, of: InAppearance, pal: &Palette) -> El {
    let c = &pal.controls;
    let [_, side, size] = MARK;
    let glyph = icon(ui.icon(if of.dark { Icon::Dark } else { Icon::Light }), size).key("glyph").color(c.label);
    el().key("mark").size(side, side).radius(side / 2.0).fill(c.pill).border(1.0, c.edge).center().child(glyph)
}

/// A color's swatch: the color, whole and exact, in the middle of a round button. It shows no press, as its picker opens
/// on it.
fn swatch(ui: &Ui, d: &PictureData, Swatch { color, by_hand, .. }: Swatch, pal: &Rc<Palette>) -> El {
    let side = d.side.unwrap_or(PREVIEW);
    let white = by_hand || d.open;
    let body = body(ui, pal, white);
    let doing = Doing { hovered: d.active && !d.open, focused: d.focused, onto: body.out, ..Default::default() };
    let motion = Motion::of(ui, d.key, doing);
    let line = white.then_some(pal.controls.pill);
    let colored = canvas_with(move |[w, _], _| {
        let disc = |s: Shape, r: f32, color: Color| s.rounded_rect([w / 2.0 - r, w / 2.0 - r, 2.0 * r, 2.0 * r], r, color);
        let r = w / 2.0 - ROUND_COLOR;
        disc(line.into_iter().fold(Shape::new(), |s, line| disc(s, r + PARTS, line)), r, color)
    });
    let whole = Some(0.0);
    let colored = colored.pin(whole, whole, whole, whole).instant_changes().inert().a11y_hidden();
    let behind = drawn(ui, &motion, move |m, size| body.draw(m.at, size));
    el().size(side, side).radius(side / 2.0).no_focus_ring().child(behind).child(colored)
}
