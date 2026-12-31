//! The Phantom Thieves' chips (☀ ☾ ◐; [SPEC: Chips](../../design/persona5/SPEC.md#chips)): the Button whose
//! content is a picture, drawn as a small paper card with a fixed tilt of its own, over a black shadow.
//! - **at rest:** a theme's is in that theme's page and ink, so a chip tells what it applies; an appearance's
//!   ([`PictureOf::Appearance`]) is paper for ☀ and ◐, black for ☾. An off-white rim round either;
//! - **hovered:** the button's cyan and red copies slide out from behind it, and it swells and tilts;
//! - **pressed:** the button's red wipe, and it shrinks;
//! - **focused:** a cyan copy in place of the shadow. Under the pointer too, that's the near copy;
//! - **in use** ([`ButtonData::selected`]): a red card, its sign white, in a second frame, so it's larger. A press does
//!   nothing then, and shows nothing.
//!
//! On the style's red the second frame is black, and so is the red copy.

use rune::{Color, El, Shape, el, icon};

use super::button::{self, Amounts, layer};
use super::palette::Palette;
use super::shapes::{Leaned, inflate, key_seed, moved, noise, turned};
use super::sprung::Springs;
use kit::style::oklab::contrast;
use kit::wiring::Flags;
use kit::{ButtonData, ButtonWiring, Ground, HalfPicture, Icon, PictureOf, Spring, Ui};

/// The sketch's card against the app's chips, which stand closer: three in use side by side keep clear of each other.
const K: f32 = 0.92;
/// The off-white round a card.
const RIM: f32 = 1.3;
/// How far a card in use reaches past itself, its frames from the outside in: off-white, black, off-white.
const FRAMES: [f32; 3] = [4.0, 2.7, 1.4];
/// The same on the style's red: black, off-white.
const FRAMES_ON_RED: [f32; 2] = [4.0, 2.3];
/// How big the sign is: the icon's box.
const SIGN: f32 = 15.0;
/// The radius of ◐'s filled half inside its ring, of the icon's 24.
const HALF: f32 = 7.06 / 24.0;
/// How much it swells under the pointer: more than a button, being smaller, but little in use, when it's larger already.
const SWELL: [f32; 2] = [0.1, 0.02];
/// How far its copies go, of a button's, and the focus's copy to the right, likewise: Edit… stands close after a ☾.
const COPIES: [f32; 2] = [0.58, 0.32];
const FOCUS: [f32; 2] = [3.2, 2.4];
/// The frame snaps out a little too far and back; it goes with no bounce.
const TAKEN: Spring = Spring { omega: 20.0, zeta: 0.55 };
const LEFT: Spring = Spring { omega: 30.0, zeta: 1.0 };

/// The card keyed `key`, in its chip's box `s` wide: every one is cut and turned a little its own way.
fn card(key: &str, s: f32) -> Vec<[f32; 2]> {
    let seed = key_seed(key);
    let r = |n: u32| noise(seed.wrapping_mul(37).wrapping_add(n));
    let cut = [[-10.5 + r(1), -9.0 - r(2)], [10.8, -10.0 + 2.0 * r(3)], [9.3 + 0.7 * r(4), 9.0 + r(5)], [-11.0, 10.0 - 1.5 * r(6)]];
    let turn = (r(9) - 0.5) * 0.22;
    turned(&cut, turn, 0.0, 0.0).into_iter().map(|p| p.map(|v| s / 2.0 + v * K)).collect()
}

/// What takes the pointer: the chip's box, `s` wide, and the card where it reaches past it.
fn area(card: &[[f32; 2]], s: f32) -> Leaned {
    let (mut from, mut to) = ([0.0f32; 2], [s; 2]);
    for p in inflate(card, RIM) {
        for i in 0..2 {
            (from[i], to[i]) = (from[i].min(p[i]), to[i].max(p[i]));
        }
    }
    Leaned { x: from[0], y: from[1], w: to[0] - from[0], h: to[1] - from[1], angle: 0.0 }
}

/// A card's colors at rest.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Face {
    page: Color,
    ink: Color,
    /// ◐'s filled half, where it isn't in the ink.
    half: Option<Color>,
}

impl Face {
    fn of(pal: Palette, picture: &HalfPicture) -> Face {
        let (light, dark) = (Face { page: pal.paper, ink: pal.black, half: None }, Face { page: pal.black, ink: pal.paper, half: None });
        match (picture.of, picture.pages.as_slice(), picture.texts.as_slice()) {
            // ◐ lies on the Light half's page. Its filled half is the Dark half's page, where that can be told from it.
            (PictureOf::Theme, [page, rest @ ..], [ink, ..]) => {
                Face { page: *page, ink: *ink, half: rest.first().copied().filter(|dark| contrast(*dark, *page) >= 3.0) }
            }
            _ if picture.glyph == Icon::Dark => dark,
            _ => light,
        }
    }
}

/// The button's slot for a button whose content is `picture`.
pub(super) fn draw(pal: Palette, ui: &Ui, b: &ButtonData, wiring: &ButtonWiring, picture: &HalfPicture) -> El {
    let s = picture.side;
    // In use a press does nothing, so none shows.
    let flags = Flags { pressed: b.flags.pressed && !b.selected, ..b.flags };
    let hit = area(&card(b.key, s), s);
    let drawn = move |s: &Springs, b: &ButtonData, a, _| pictured(pal, s, b, b.picture.expect("a chip's picture"), a);
    let part = button::posed(ui, &ButtonData { flags, ..*b }, wiring, [hit, hit], [s, s], SWELL[usize::from(b.selected)], drawn);
    el().size(s, s).child(part.pin(Some(hit.x), Some(hit.y), None, None))
}

/// The card, and how much it swells under the pointer.
fn pictured(pal: Palette, springs: &Springs, b: &ButtonData, picture: &HalfPicture, amounts: Amounts) -> (El, f32) {
    let (ui, s) = (springs.ui, picture.side);
    let Amounts { hov, prs, foc, at_once, .. } = amounts;
    let (e, foc) = (hov.clamp(0.0, 1.0), foc.clamp(0.0, 1.0));
    let taken = f32::from(u8::from(b.selected));
    let on = if at_once { taken } else { springs.spring("in use", taken, if b.selected { TAKEN } else { LEFT }).max(0.0) };
    let between = |[free, taken]: [f32; 2]| free + (taken - free) * on.min(1.0);
    let red_ground = ui.ground() == Ground::Chosen;

    let card = card(b.key, s);
    let frames: &[(f32, Color)] = if red_ground {
        &[(FRAMES_ON_RED[0], pal.black), (FRAMES_ON_RED[1], pal.paper)]
    } else {
        &[(FRAMES[0], pal.paper), (FRAMES[1], pal.black), (FRAMES[2], pal.paper)]
    };
    let out = |to: f32| inflate(&card, RIM + (to - RIM) * on);
    let edge = out(frames[0].0);

    // The hover's copies; the near one is the focus's while it has it.
    let near = if red_ground { pal.mark_on_primary } else { pal.primary };
    let (outline, far) = (edge.clone(), between(COPIES));
    let copies =
        button::drifting_layer(ui, amounts, s, s, move |t| button::copies(&outline, far, amounts, t, (pal.cyan, near.mix(pal.cyan, foc))));
    let mut back = Shape::new();
    let focus = foc * (1.0 - e);
    if focus > 0.001 {
        back = back.fill(moved(&edge, between(FOCUS), 3.0), pal.cyan.alpha(focus));
    }
    let shadow = (1.0 - e) * (1.0 - foc) * (1.0 - on.min(1.0));
    if shadow > 0.001 {
        back = back.fill(moved(&edge, 2.2, 2.2), pal.black.alpha(shadow));
    }
    if on > 0.001 {
        for (to, color) in &frames[..frames.len() - 1] {
            back = back.fill(out(*to), *color);
        }
    }
    let face = Face::of(pal, picture);
    let (page, ink) = (face.page.mix(pal.primary, on.min(1.0)), face.ink.mix(pal.bright_on_primary, on.min(1.0)));
    let rim = out(frames[frames.len() - 1].0);
    let faced = button::wiped(&rim, &card, [s, s], prs, [page, pal.paper.mix(pal.black, prs)], [pal.primary, pal.black]);

    let sign = |ink: Color, half: Option<Color>| {
        let mark = el().size(s, s).center().child(icon(ui.icon(picture.glyph), SIGN).color(ink));
        mark.children(half.map(|color| layer(half_disc(color, s), s, s)))
    };
    let rest = sign(ink, face.half.map(|half| half.mix(pal.bright_on_primary, on.min(1.0))));
    let signs = if prs > 0.001 {
        // On either side of the wipe, as a button's letters.
        let cut = button::wipe(&rim, s, prs).0.clamp(0.0, s);
        let side = |x: f32, w: f32, sign: El| {
            el().size(w, s).pin(Some(x), Some(0.0), None, None).clip_rounded(0.0).child(sign.pin(Some(-x), Some(0.0), None, None))
        };
        el().size(s, s).child(side(0.0, cut, rest)).child(side(cut, s - cut, sign(pal.on_primary, None)))
    } else {
        rest
    };
    let drawn = el()
        .size(s, s)
        .child(copies)
        .child(layer(back, s, s))
        .child(layer(faced, s, s))
        .child(signs.pin(Some(0.0), Some(0.0), None, None).instant_changes().inert());
    (drawn, between(SWELL))
}

/// ◐'s filled half inside its ring, in `color`, in a chip `s` wide.
fn half_disc(color: Color, s: f32) -> Shape {
    let quarter = std::f32::consts::FRAC_PI_2;
    let at = |i: u8| quarter + 2.0 * quarter * f32::from(i) / 12.0;
    let points = (0..=12).map(at).map(|a| [s / 2.0 + a.cos() * HALF * SIGN, s / 2.0 + a.sin() * HALF * SIGN]);
    Shape::new().fill(points.collect::<Vec<_>>(), color)
}

#[cfg(test)]
mod tests {
    use super::super::built;
    use super::*;
    use kit::{CHIP, CHIPS_APART, Tokens};

    /// A theme's two halves' colors, the Light one's first.
    type Halves = [rune_kit::Palette; 2];
    const LIGHT: usize = 0;
    const DARK: usize = 1;

    /// A theme that's light in Light and dark in Dark, and this look's, dark in both.
    fn themes() -> [Halves; 2] {
        [[false, true].map(|dark| Tokens::neutral(dark).kit.c), [(); 2].map(|_| built().tokens.c)]
    }

    fn picture(theme: &Halves, half: Option<usize>) -> HalfPicture {
        let pal = Palette::default();
        let glyph = match half {
            None => Icon::Both,
            Some(LIGHT) => Icon::Light,
            Some(_) => Icon::Dark,
        };
        let colors = half.map_or(theme.iter().collect(), |h| vec![&theme[h]]);
        let (pages, texts) = colors.into_iter().map(|c| (c.page, c.text_base)).unzip();
        HalfPicture { side: CHIP, glyph, of: PictureOf::Theme, pages, texts, accent: pal.primary }
    }

    /// Whether a card is a light one.
    fn light(face: Face) -> bool {
        let pal = Palette::default();
        contrast(face.page, pal.black) > contrast(face.page, pal.paper)
    }

    #[test]
    fn a_themes_chip_says_whether_each_half_is_light_or_dark() {
        let [fresh, night] = themes();
        for (theme, light_half) in [(&fresh, true), (&night, false)] {
            let [both, sun, moon] = [None, Some(LIGHT), Some(DARK)].map(|h| Face::of(Palette::default(), &picture(theme, h)));
            assert_eq!([light(both), light(sun), light(moon)], [light_half, light_half, false]);
            // ◐'s filled half is the Dark half's own page, unless that would be lost on the card.
            assert_eq!(both.half, light_half.then_some(moon.page));
            for face in [both, sun, moon] {
                assert!(contrast(face.ink, face.page) >= 4.5, "the sign reads: {face:?}");
            }
        }
    }

    #[test]
    fn an_appearances_chip_is_light_for_light_and_dark_for_dark_whatever_the_theme() {
        let [_, night] = themes();
        let face = |half| Face::of(Palette::default(), &HalfPicture { of: PictureOf::Appearance, ..picture(&night, half) });
        assert_eq!([None, Some(LIGHT), Some(DARK)].map(|h| light(face(h))), [true, true, false]);
    }

    /// Where `shape` crosses the height `y`, from and to.
    fn span(shape: &[[f32; 2]], y: f32) -> Option<(f32, f32)> {
        let sides = (0..shape.len()).map(|i| (shape[i], shape[(i + 1) % shape.len()]));
        let xs = sides.filter(|(a, b)| (a[1] <= y) != (b[1] <= y)).map(|(a, b)| a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]));
        xs.fold(None, |span, x| Some(span.map_or((x, x), |(lo, hi): (f32, f32)| (lo.min(x), hi.max(x)))))
    }

    /// The outline of the copy that reaches furthest right from the card keyed `key`, in use or not, with the hover's or the
    /// focus's pose, turned either way: a click turns it anew.
    fn posed(key: &str, taken: bool, hovered: bool) -> Vec<Vec<[f32; 2]>> {
        let i = usize::from(taken);
        let edge = inflate(&card(key, CHIP), if taken { FRAMES[0] } else { RIM });
        let (scale, right, down) = if hovered { (1.0 + SWELL[i], COPIES[i] * 6.0, COPIES[i] * 5.0) } else { (1.03, FOCUS[i], 3.0) };
        let m = CHIP / 2.0;
        let turns: &[f32] = if hovered { &[-0.088, 0.088] } else { &[0.0] };
        let shapes = turns.iter().flat_map(|a| [edge.clone(), moved(&edge, right, down)].map(|s| turned(&s, *a, m, m)));
        shapes.map(|s| s.into_iter().map(|p| p.map(|v| m + (v - m) * scale)).collect()).collect()
    }

    /// Edit… stands right after the ☾ of a theme's row: the look's gap, then the room round a button's slab.
    #[test]
    fn a_card_never_reaches_the_button_beside_it() {
        let gap = built().spacing.s3;
        let mut nearest = (f32::MAX, String::new());
        for i in 0..200 {
            let slab = inflate(&button::idle(&format!("preset-{i}-edit"), 60.0, 26.0).0, button::RIM);
            let slab = moved(&slab, CHIP + gap + button::PAD, (CHIP - 26.0) / 2.0);
            for (taken, hovered) in [(false, false), (false, true), (true, false), (true, true)] {
                for shape in posed(&format!("preset-{i}-dark"), taken, hovered) {
                    for y in (-20..=80).map(|y| y as f32 / 2.0) {
                        if let (Some(a), Some(b)) = (span(&shape, y), span(&slab, y))
                            && b.0 - a.1 < nearest.0
                        {
                            nearest = (b.0 - a.1, format!("row {i} at {y}, in use {taken}, hovered {hovered}"));
                        }
                    }
                }
            }
        }
        assert!(nearest.0 > 0.0, "{nearest:?}");
    }
    #[test]
    fn neighbouring_cards_keep_clear_of_each_other_and_a_card_takes_the_pointer_all_over() {
        let pitch = CHIP + CHIPS_APART;
        let ends = |key: &str| {
            let xs = inflate(&card(key, CHIP), FRAMES[0]).into_iter().map(|p| p[0]);
            xs.fold((f32::MAX, f32::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)))
        };
        for i in 0..200 {
            for (a, b) in [("both", "light"), ("light", "dark")] {
                let (left, right) = (ends(&format!("preset-{i}-{a}")), ends(&format!("preset-{i}-{b}")));
                assert!(pitch + right.0 - left.1 > 0.0, "row {i}: {a} and {b} in use meet: {left:?}, {right:?}");
            }
            let card = card(&format!("preset-{i}-light"), CHIP);
            let Leaned { x, y, w, h, .. } = area(&card, CHIP);
            assert!(x <= 0.0 && y <= 0.0 && x + w >= CHIP && y + h >= CHIP, "all of the chip's box");
            assert!(w < pitch, "and none of the next chip's");
            for p in inflate(&card, RIM) {
                assert!((x..=x + w + 0.001).contains(&p[0]) && (y..=y + h + 0.001).contains(&p[1]), "{p:?}");
            }
        }
    }
}
