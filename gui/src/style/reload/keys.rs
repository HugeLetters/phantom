//! A shortcut ([`Role::Key`], and a button's hint): each key in a thin ring of its own with nothing inside, letters in
//! upright Alegreya Sans Bold, and signs of the style's own, which the face hasn't. Ring, letters and signs are one ink:
//! white on dark grounds, dark on white ones. An off item's row dims them with its words.

use std::rc::Rc;

use rune::{Color, El, LineCap, Path, Shape, TextStyle, canvas, canvas_with, row, text};

use super::fonts;
use super::palette::Palette;
use super::{On, on};
use kit::{Ground, Plain, Role, TextSlot, Ui, keys_of};

/// How big a key is: its ring's height, its letters' size, and a sign's size over its own.
#[derive(Clone, Copy, Debug)]
pub struct Size {
    pub ring: f32,
    letters: f32,
    sign: f32,
}

/// In menus, the palette and tooltips.
pub const LISTED: Size = Size { ring: 17.0, letters: 12.2, sign: 0.76 };
/// In a button.
pub const IN_BUTTON: Size = Size { ring: 16.0, letters: 12.0, sign: 0.749 };

/// The ring's line, and the signs' line.
const RING: f32 = 0.75;
const SIGN_LINE: f32 = 1.4;
/// Between two keys.
const APART: f32 = 2.0;
/// How much wider a ring is than what's in it: a sign's, a letter's, a word's.
const PADS: [f32; 3] = [6.8, 8.0, 12.0];
/// The least a word's ring is wider than its word, and the smallest ring, where a tooltip's room is tight.
const TIGHT: f32 = 6.0;
const LEAST: f32 = 12.0;
/// How far under a line's middle the letters' line lies, over their size, for capitals to be centered: the face's own
/// middle is 0.3 of the size over its baseline, a capital's 0.322.
const DOWN: f32 = 0.022;
/// How far a tooltip line's keys are from its words ([`kit`]'s), for [`tooltip_room`].
const AFTER_WORDS: f32 = 6.0;

/// A sign: its box in its own units, how wide that is in a menu at [`Size::sign`] 1, and the lines in it.
struct Sign {
    units: [f32; 2],
    wide: f32,
    lines: &'static str,
}

const fn sign(units: [f32; 2], wide: f32, lines: &'static str) -> Option<Sign> {
    Some(Sign { units, wide, lines })
}

/// The sign for `key`, if it's written as one.
fn sign_of(key: &str) -> Option<Sign> {
    const ARROW: [f32; 2] = [20.0, 20.0];
    match key {
        "⌘" => sign([20.0, 24.0], 11.0, "M13 6v12a3 3 0 1 0 3-3H4a3 3 0 1 0 3 3V6a3 3 0 1 0-3 3h12a3 3 0 1 0-3-3"),
        "⇧" => sign([20.0, 19.2], 11.2, "M10 1.6L1.8 9.9H6V17.6H14V9.9H18.2Z"),
        "⌫" => sign([24.0, 20.0], 13.4, "M8.6 2.6H22V17.4H8.6L1.6 10ZM12 6.9L17.6 13.1M17.6 6.9L12 13.1"),
        "⌦" => sign([24.0, 20.0], 13.4, "M15.4 2.6H2V17.4H15.4L22.4 10ZM12 6.9L6.4 13.1M6.4 6.9L12 13.1"),
        "⌥" => sign(ARROW, 11.0, "M2 4.5H7L13 15.5H18M12 4.5H18"),
        "⌃" => sign(ARROW, 11.0, "M4 11.5L10 5.5L16 11.5"),
        "↩" => sign(ARROW, 11.0, "M16.5 4V8a3.5 3.5 0 0 1-3.5 3.5H3.5M7.5 7.5L3.5 11.5L7.5 15.5"),
        "↑" => sign(ARROW, 11.0, "M10 17V3M4.5 8.5L10 3L15.5 8.5"),
        "↓" => sign(ARROW, 11.0, "M10 3V17M4.5 11.5L10 17L15.5 11.5"),
        "←" => sign(ARROW, 11.0, "M17 10H3M8.5 4.5L3 10L8.5 15.5"),
        "→" => sign(ARROW, 11.0, "M3 10H17M11.5 4.5L17 10L11.5 15.5"),
        _ => None,
    }
}

fn face(size: Size) -> TextStyle {
    fonts::name(size.letters).tracking(0.0).lh(size.ring)
}

/// One key as laid out: its ring's width, and its sign or its letters' width.
struct Key<'a> {
    written: &'a str,
    wide: f32,
    inside: f32,
}

/// The keys of `shortcut` at `size`, and the room between two.
struct Laid<'a> {
    size: Size,
    keys: Vec<Key<'a>>,
    apart: f32,
}

impl Laid<'_> {
    fn wide(&self) -> f32 {
        self.keys.iter().map(|k| k.wide).sum::<f32>() + self.apart * self.keys.len().saturating_sub(1) as f32
    }
}

/// Each key in a ring of its own, at `size`.
fn set(shortcut: &str, size: Size) -> Laid<'_> {
    let scale = size.ring / LISTED.ring;
    let keys = keys_of(shortcut).into_iter().map(|written| {
        let (inside, pad) = match sign_of(written) {
            Some(sign) => (sign.wide * size.sign, PADS[0]),
            None => (rune::text::advance(written, face(size)), PADS[1 + usize::from(is_word(written))]),
        };
        // Whole points, so a row of keys starts on a pixel wherever it ends at one.
        Key { written, wide: size.ring.max(inside + pad * scale.min(1.0)).ceil(), inside }
    });
    Laid { size, keys: keys.collect(), apart: APART }
}

fn is_word(key: &str) -> bool {
    sign_of(key).is_none() && key.chars().count() > 1
}

/// [`set`] in no more than `room`, as far as it goes: words' rings draw in, then the room between keys. Signs and letters
/// alone have no words to draw in, so they're set smaller. A line with a word isn't: a list's box is as wide as its
/// longest line needs, which leaves a short one ("Esc") more than it's told.
fn laid(shortcut: &str, size: Size, room: Option<f32>) -> Laid<'_> {
    let mut laid = set(shortcut, size);
    let Some(room) = room else { return laid };
    if laid.wide() <= room {
        return laid;
    }
    let words = laid.keys.iter().filter(|k| is_word(k.written)).count();
    let by = (laid.wide() - room) / words.max(1) as f32;
    for k in laid.keys.iter_mut().filter(|k| is_word(k.written)) {
        k.wide = (k.wide - by).max((k.inside + TIGHT).max(size.ring)).floor();
    }
    if laid.wide() > room {
        laid.apart = 1.0;
    }
    let mut ring = size.ring;
    while words == 0 && laid.wide() > room && ring > LEAST {
        ring -= 1.0;
        let by = ring / size.ring;
        laid = Laid { apart: 1.0, ..set(shortcut, Size { ring, letters: size.letters * by, sign: size.sign * by }) };
    }
    laid
}

/// What Rune's box surely leaves a tooltip line's keys. It sizes a list's box for them as words in the words' face, each at
/// least a line wide, a space apart and a space after the line's words; and a tooltip of one line as that sentence, "(⇧⌘A)"
/// after its words. A style isn't told which this is, so the less of the two.
fn tooltip_room(ui: &Ui, shortcut: &str) -> f32 {
    let font = ui.text(Role::Text, "").font();
    let (space, line) = rune::text::measure("\u{a0}", &[], font, None);
    let keys = keys_of(shortcut);
    let listed = keys.iter().map(|k| rune::text::advance(k, font).max(line)).sum::<f32>() + space * keys.len() as f32;
    let sentence = rune::text::advance(&format!(" ({shortcut})"), font);
    listed.min(sentence) - AFTER_WORDS
}

fn room(ui: &Ui, shortcut: &str) -> Option<f32> {
    (ui.ground() == Ground::Slip).then(|| tooltip_room(ui, shortcut))
}

/// How wide [`drawn`] is.
pub fn width(ui: &Ui, shortcut: &str, size: Size) -> f32 {
    laid(shortcut, size, room(ui, shortcut)).wide()
}

/// The line `t` wide round a `w` by `h` ring, inside it.
fn ring([w, h]: [f32; 2], t: f32, ink: Color) -> Shape {
    let (a, r) = (t / 2.0, (h - t) / 2.0);
    let (left, right, foot) = (a + r, w - a - r, h - a);
    let d = format!("M{left} {a}H{right}A{r} {r} 0 0 1 {right} {foot}H{left}A{r} {r} 0 0 1 {left} {a}Z");
    Shape::new().stroke_path(&Path::from_svg(&d), t, LineCap::Butt, ink)
}

/// `at` to the nearest half point, a whole pixel at 2x: a menu closing is drawn between pixels as it is at rest.
fn half(at: f32) -> f32 {
    (at * 2.0).round() / 2.0
}

/// `shortcut` in rings, in `ink`.
pub fn drawn(ui: &Ui, shortcut: &str, size: Size, ink: Color) -> El {
    let Laid { size, keys, apart } = laid(shortcut, size, room(ui, shortcut));
    let h = size.ring;
    let keys = keys.into_iter().map(|key| {
        let inside = match sign_of(key.written) {
            Some(sign) => {
                let k = sign.wide * size.sign / sign.units[0];
                let [w, tall] = sign.units.map(|u| half(u * k));
                let line = SIGN_LINE * (size.sign * 1.02).min(1.0);
                let lines = Shape::new().view_box(sign.units[0], sign.units[1]);
                let lines = lines.stroke_svg(sign.lines, line, LineCap::Round, ink);
                canvas(lines).size(w, tall).pin(Some(half((key.wide - w) / 2.0)), Some(half((h - tall) / 2.0)), None, None)
            }
            None => text(key.written.to_owned()).font(face(size)).color(ink).a11y_hidden().pin(
                Some(half((key.wide - key.inside) / 2.0)),
                Some(half(DOWN * size.letters)),
                None,
                None,
            ),
        };
        // At least a whole pixel, at any scale.
        let ring = canvas_with(move |at, scale| ring(at, RING.max(1.0 / scale), ink));
        row().size(key.wide, h).child(ring.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))).child(inside)
    });
    row().gap(apart).inert().children(keys.collect::<Vec<_>>())
}

/// The ink of a listed shortcut: dark on the white bar, light on everything else (in Tone Light the other way round, as
/// the bar is dark there).
pub fn ink(ui: &Ui, pal: &Palette) -> Color {
    match on(ui) {
        On::Bar => pal.controls.on_chosen,
        On::Scenery | On::Strip => pal.skin.ink,
    }
}

/// `slot`, with shortcuts drawn in rings.
pub fn over(pal: &Rc<Palette>, slot: TextSlot) -> TextSlot {
    let [inks, plains] = [(); 2].map(|()| pal.clone());
    let TextSlot { draw, measure, plain, .. } = slot;
    TextSlot {
        keys_apart: true,
        draw: Rc::new(move |ui, d, shown| match d.role {
            Role::Key => drawn(ui, shown, LISTED, ink(ui, &inks)),
            _ => draw(ui, d, shown),
        }),
        measure: Rc::new(move |ui, d, shown, wrap| match d.role {
            Role::Key => (width(ui, shown, LISTED), LISTED.ring),
            _ => measure(ui, d, shown, wrap),
        }),
        plain: Rc::new(move |ui, d| match d.role {
            Role::Key => Plain { font: face(LISTED), ink: ink(ui, &plains) },
            _ => plain(ui, d),
        }),
    }
}
#[cfg(test)]
mod tests {
    use super::super::{BOTH, DARK, LIGHT, TONE};
    use super::*;
    use crate::commands::Command;
    use crate::style::ThemeHalf;
    use kit::style::oklab::{contrast, over};
    use kit::style::setting::Value;
    use rune::KeyPlatform;

    #[test]
    fn every_key_the_app_shows_has_a_sign_or_is_written_in_letters() {
        for platform in [KeyPlatform::Mac, KeyPlatform::Linux, KeyPlatform::Windows] {
            for chord in Command::all().flat_map(|c| c.spec().keys) {
                let hint = chord.hint_on(platform);
                for key in keys_of(&hint) {
                    assert!(sign_of(key).is_some() || key.is_ascii(), "{hint}: {key:?} is in neither");
                }
            }
        }
    }

    /// 4.5:1 for the letters is over the ring's 3:1.
    #[test]
    fn the_ink_reads_on_all_a_shortcut_lies_on() {
        for style in BOTH {
            for tone in [DARK, LIGHT] {
                let mut half = ThemeHalf::defaults(style);
                assert!(half.settings.set(TONE, Value::Choice(tone)));
                let pal = Palette::from_settings(style.look, &half.settings);
                let (skin, modal) = (&pal.skin, &pal.modal);
                let grounds = [skin.panel, modal.slab, modal.slip].map(|ground| (skin.ink, over(ground, skin.deep)));
                for (ink, ground) in grounds.into_iter().chain([(pal.controls.on_chosen, skin.bar)]) {
                    let by = contrast(ink, ground);
                    assert!(by >= 4.5, "{style}, {tone}: {ink:?} on {ground:?} is {by}");
                }
            }
        }
    }
}
