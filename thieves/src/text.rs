//! Phantom Thieves' texts ([SPEC: Type](../../design/persona5/SPEC.md#type)): a title, a heading and
//! a name in ransom letters ([`super::lettering`]); a status in slanted capitals; a figure slanted and
//! heavy with its unit small and upright; the rest plain in the rounded face. Everything reads in full
//! off-white but a text that's off, which is grey.

use std::rc::Rc;

use rune::{Color as Paint, El, Family, TextStyle, row, text};

use super::lettering::{self, Base};
use super::palette::Palette;
use super::shapes::{key_seed, loose};
use super::{backdrop, button, fonts, speed};
use kit::{Cut, Figures, Ground, Plain, Role, TextData, TextSize, TextSlot, Tint, Tone, Ui};

/// The block, whole.
pub fn block(pal: Palette, names: Names) -> TextSlot {
    TextSlot {
        draw: Rc::new(move |ui, d, shown| draw(pal, names, ui, d, shown)),
        measure: Rc::new(move |ui, d, shown, wrap| measure(names, ui, d, shown, wrap)),
        plain: Rc::new(move |ui, d| plain(pal, names, ui, d)),
    }
}

/// How a name is set ([`super::NAMES`]): a torrent's, an App icon's, the folder's in the folder browser, the
/// details pane's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Names {
    /// In ransom letters.
    Ransom,
    /// Plain, but for the one inverted letter ransom letters would have.
    Inverted,
    /// Plain.
    Plain,
}

impl Names {
    fn kind(self) -> Kind {
        match self {
            Names::Ransom => Kind::Ransom(Base::Rounded),
            Names::Inverted => Kind::Inverted(Base::Rounded),
            Names::Plain => Kind::Plain,
        }
    }
}

/// A text's look: its size, its line's height, and how it's set.
struct Set {
    size: f32,
    line: f32,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Ransom(Base),
    /// Plain but for one inverted letter.
    Inverted(Base),
    Plain,
    Capitals,
    Figures,
}

fn set(names: Names, ui: &Ui, d: &TextData) -> Set {
    let large = d.size == TextSize::Large;
    let (size, line, kind) = match d.role {
        // A panel's is a name.
        Role::Title if ui.ground() == Ground::Panel => (17.0, 22.0, names.kind()),
        Role::Title => (21.0, 26.0, Kind::Ransom(Base::Geometric)),
        Role::Message => (17.0, 22.0, Kind::Ransom(Base::Geometric)),
        Role::Heading | Role::Column => (13.5, 18.0, Kind::Ransom(Base::Geometric)),
        Role::Name => (14.0, 18.0, names.kind()),
        Role::State => (14.0, 18.0, Kind::Ransom(Base::Rounded)),
        Role::Text if large => (14.5, 19.0, Kind::Plain),
        Role::Text => (13.5, 18.0, Kind::Plain),
        Role::Detail if d.size == TextSize::Small => (12.0, 16.0, Kind::Plain),
        Role::Detail if large => (14.5, 19.0, Kind::Plain),
        Role::Detail => (13.0, 18.0, Kind::Plain),
        Role::Value => (14.0, 18.0, Kind::Figures),
        Role::Status => (14.0, 18.0, Kind::Capitals),
        Role::Key => unreachable!("a key is its chip"),
    };
    // What's typed over is plain, letter for letter.
    let kind = if d.plain { Kind::Plain } else { kind };
    Set { size, line: d.line.unwrap_or(line), kind }
}

/// The one face of a text that has one: the plain one, or the face a ransom text's letters are mostly in.
fn face(s: &Set) -> TextStyle {
    let font = match s.kind {
        Kind::Plain => TextStyle::new(s.size, 700.0).family(Family::Named(fonts::ROUNDED)),
        Kind::Ransom(base) | Kind::Inverted(base) => base.style(s.size),
        Kind::Capitals | Kind::Figures => figures(s.size),
    };
    font.lh(s.line)
}

/// Heavy and on the slant, as the game sets its counts.
pub(super) fn figures(size: f32) -> TextStyle {
    TextStyle::new(size, 800.0).family(Family::Named(fonts::GEOMETRIC)).italic().features("'tnum' 1")
}

/// A figure's unit: small and upright.
fn unit(size: f32) -> TextStyle {
    TextStyle::new(size * 0.82, 700.0).family(Family::Named(fonts::ROUNDED))
}

/// What a text is drawn in: off is grey, by its own tone or its row's, and nothing else is; what's wrong with
/// an off file is still red. A column's title is black, on its list's band. On the chosen row, the style's red, every
/// other text is white: the error's red sinks into it.
fn ink(pal: Palette, ui: &Ui, d: &TextData) -> Paint {
    let ground = ui.ground();
    let tone = if ui.is_off() && d.tone == Tone::Normal { Tone::Muted } else { d.tone };
    match tone {
        Tone::Muted => match ground {
            Ground::Chosen => pal.off_on_primary,
            Ground::Secondary => pal.off_text_on_surface,
            Ground::Slip => pal.slip_muted,
            _ => pal.off_text,
        },
        _ if d.role == Role::Column => pal.black,
        _ if ground == Ground::Chosen => pal.bright_on_primary,
        Tone::Normal if ground == Ground::Slip => pal.black,
        Tone::Normal => pal.paper,
        Tone::Error if ground == Ground::Secondary => pal.error_on_surface,
        Tone::Error if ground == Ground::Slip => pal.error_on_paper,
        Tone::Error => pal.error,
        tone => ui.tone_color(tone),
    }
}

/// What's behind a text, which the boxed letter is set in.
fn behind(pal: Palette, ui: &Ui, d: &TextData) -> Paint {
    match ui.ground() {
        _ if d.role == Role::Column => pal.paper,
        Ground::Chosen => pal.primary,
        Ground::Secondary => pal.surface,
        Ground::Slip => pal.paper,
        _ => pal.black,
    }
}

fn plain(pal: Palette, names: Names, ui: &Ui, d: &TextData) -> Plain {
    if d.role == Role::Key {
        return button::key_plain(pal, d.index);
    }
    Plain { font: face(&set(names, ui, d)), ink: ink(pal, ui, d) }
}

/// A value's parts: its figures and words, and the units after figures.
fn parts(value: &str) -> Vec<(String, bool)> {
    let mut parts: Vec<(String, bool)> = Vec::new();
    let mut counted = false;
    let mut add = |piece: &str, is_unit: bool| match parts.last_mut() {
        Some((text, was)) if *was == is_unit => text.push_str(piece),
        _ => parts.push((piece.to_owned(), is_unit)),
    };
    for word in value.split_inclusive(' ') {
        let body = word.trim_end();
        let number = body.starts_with(|c: char| c.is_ascii_digit());
        // A word after a figure is its unit, and so is set the dot between two; a sign (an arrow, a dash) isn't.
        let is_unit = body == "·" || (!number && counted && body.starts_with(char::is_alphabetic));
        counted |= number;
        match body.strip_suffix('%').filter(|_| number) {
            Some(figure) => {
                add(figure, false);
                add(&word[figure.len()..], true);
            }
            None => add(word, is_unit),
        }
    }
    parts
}

/// The space between two parts belongs to the unit's side, set small.
fn spaced(mut parts: Vec<(String, bool)>) -> Vec<(String, bool)> {
    for i in 1..parts.len() {
        if parts[i].1 && parts[i - 1].0.ends_with(' ') {
            let kept = parts[i - 1].0.trim_end().len();
            let space = parts[i - 1].0.split_off(kept);
            parts[i].0.insert_str(0, &space);
        }
    }
    parts
}

fn value(s: &Set, shown: &str) -> Vec<(String, TextStyle)> {
    let font = |is_unit: bool| if is_unit { unit(s.size) } else { figures(s.size) }.lh(s.line);
    spaced(parts(shown)).into_iter().map(|(text, is_unit)| (text, font(is_unit))).collect()
}

/// How wide a part of a value is, its signs drawn.
fn figure_width(part: &str, font: TextStyle) -> f32 {
    kit::signed_size(part, font, None).0
}

/// The tint it lies on a plate for ([`speed::plate`]): on the red band it's a figure like any other.
fn plated(ui: &Ui, d: &TextData) -> Option<Tint> {
    d.tint.filter(|_| ui.ground() != Ground::Chosen)
}

fn measure(names: Names, ui: &Ui, d: &TextData, shown: &str, wrap: Option<f32>) -> (f32, f32) {
    if d.role == Role::Key {
        return button::key_size(d.index, shown);
    }
    if plated(ui, d).is_some() {
        return speed::size(shown);
    }
    let pad = plate(ui, d).map_or([0.0; 2], |(pad, _)| pad);
    let (w, h) = measure_words(names, ui, d, shown, wrap.map(|w| w - 2.0 * pad[0]));
    (w + 2.0 * pad[0], h + 2.0 * pad[1])
}

fn measure_words(names: Names, ui: &Ui, d: &TextData, shown: &str, wrap: Option<f32>) -> (f32, f32) {
    let s = set(names, ui, d);
    match s.kind {
        Kind::Plain => rune::text::measure(shown, &[], face(&s), wrap),
        Kind::Capitals => rune::text::measure(&shown.to_uppercase(), &[], face(&s), wrap),
        Kind::Figures => (value(&s, shown).iter().map(|(t, font)| figure_width(t, *font)).sum(), s.line),
        Kind::Ransom(_) | Kind::Inverted(_) => {
            let glyphs = glyphs(d, shown, &s);
            match wrap {
                Some(room) => {
                    let lines = lettering::wrap(glyphs, room);
                    let width = lines.iter().map(|line| lettering::width(line)).fold(0.0, f32::max);
                    (width, lines.len() as f32 * s.line)
                }
                None => (lettering::width(&glyphs), s.line),
            }
        }
    }
}

/// A drawing for a box this large.
type Plate = fn(Palette, f32, f32) -> rune::Shape;

/// A heading or a message: what stands on a plate or a strip of its own.
fn heads(d: &TextData) -> bool {
    matches!(d.role, Role::Heading | Role::Message)
}

/// What's under a text, and the room round its words there: a heading straight on the window, a dialog or a sheet has
/// an off-white plate; a line straight on the window a black one, since the poster runs from off-white to black. No
/// other kind of text lies on the window.
fn plate(ui: &Ui, d: &TextData) -> Option<([f32; 2], Plate)> {
    match (d.role, ui.ground()) {
        (Role::Heading | Role::Message, Ground::Main) => Some(([14.0, 0.0], backdrop::tag)),
        (Role::Heading | Role::Message, Ground::Secondary) => Some(([14.0, backdrop::TAG_OVER], backdrop::tag_inside)),
        (Role::Detail, Ground::Main) => Some(([12.0, 6.0], backdrop::slip)),
        _ => None,
    }
}

/// Whether it's a panel's title, which lies on an off-white plate. One typed over lies on its field instead.
fn titles_a_panel(ui: &Ui, d: &TextData) -> bool {
    d.role == Role::Title && ui.ground() == Ground::Panel && !d.plain
}

/// How far that plate reaches past the title each side, and over and under its line. It's drawn there and
/// takes no room: the title stays where Rename's field, whose frame reaches as far, puts it.
const NAME_PLATE: [f32; 2] = [12.0, 3.0];

/// How far the strip under a heading on a float reaches past its place each side, and over and under its line: the
/// palette's, from the edge of its paper to the other.
const STRIP: [f32; 2] = [21.0, 2.5];

fn draw(pal: Palette, names: Names, ui: &Ui, d: &TextData, shown: &str) -> El {
    if d.role == Role::Key {
        return button::key_chip(pal, d.index, shown);
    }
    if let Some(tint) = plated(ui, d) {
        return speed::plate(pal, d, tint);
    }
    if heads(d) && ui.ground() == Ground::Raised {
        let ([x, y], seed) = (STRIP, key_seed(d.text));
        let strip = move |w: f32, h: f32| rune::Shape::new().fill(loose(w, h, 11.0, seed), pal.paper);
        let strip = backdrop::kept(pal, ui, &format!("{}\u{0}strip", d.text), strip).pin(Some(-x), Some(-y), Some(-x), Some(-y));
        return row().min_w(0.0).shrink().child(strip).child(words(names, ui, d, shown, pal.black, pal.paper).min_w(0.0));
    }
    if titles_a_panel(ui, d) {
        let [x, y] = NAME_PLATE;
        let tag = backdrop::kept(pal, ui, &format!("{}\u{0}plate", d.text), move |w, h| backdrop::tag(pal, w, h)).pin(
            Some(-x),
            Some(-y),
            Some(-x),
            Some(-y),
        );
        return row().min_w(0.0).shrink().child(tag).child(words(names, ui, d, shown, pal.black, pal.paper).min_w(0.0));
    }
    let (ink, behind) = (ink(pal, ui, d), behind(pal, ui, d));
    match plate(ui, d) {
        None => words(names, ui, d, shown, ink, behind),
        Some(([x, y], draws)) => {
            // By its words, as a text has no key.
            let kept = backdrop::kept(pal, ui, &format!("{}\u{0}{:?}", d.text, d.role), move |w, h| draws(pal, w, h));
            let (ink, behind) = if heads(d) { (pal.black, pal.paper) } else { (ink, behind) };
            let plate =
                row().self_start().min_w(0.0).shrink().px(x).py(y).child(kept).child(words(names, ui, d, shown, ink, behind).min_w(0.0));
            // A text that wraps fills its room, up to its words in one line: its plate has to as well.
            if d.cut == Cut::Wrap {
                plate.w_full().max_w((measure_words(names, ui, d, shown, None).0 + 2.0 * x + 0.5).ceil())
            } else {
                plate
            }
        }
    }
}

/// The words themselves, in `ink` on `ground`.
fn words(names: Names, ui: &Ui, d: &TextData, shown: &str, ink: Paint, ground: Paint) -> El {
    let s = set(names, ui, d);
    match s.kind {
        Kind::Plain => one_face(d, shown, d.text, face(&s), ink),
        Kind::Capitals => one_face(d, &shown.to_uppercase(), &d.text.to_uppercase(), face(&s), ink),
        Kind::Figures => {
            let parts = value(&s, shown);
            if let [(_, font)] = parts[..] {
                return one_face(d, shown, d.text, font, ink);
            }
            let widths: Vec<f32> = parts.iter().map(|(t, font)| figure_width(t, *font)).collect();
            let cut = d.cut != Cut::Never;
            let parts = parts.into_iter().zip(widths).map(|((t, font), w)| {
                let t = ui.signed(&t, font, ink).a11y_hidden();
                // A column dragged narrow cuts each part in its box.
                if cut { t.truncate().max_w(w.ceil()).min_w(0.0) } else { t.w(w) }
            });
            let row = row().items_baseline().h(s.line).min_w(0.0).children(parts.collect::<Vec<_>>());
            // In a column, the heavy figures may reach into the padding before them ("999.9 MiB/s").
            if d.figures == Figures::Column { row.ml(-ui.spacing().cell_pad) } else { row }
        }
        Kind::Ransom(_) | Kind::Inverted(_) => cut_out(d, shown, &s, ink, ground),
    }
}

/// A text in one face, cut as Rune cuts it.
fn one_face(d: &TextData, shown: &str, whole: &str, font: TextStyle, ink: Paint) -> El {
    let set = |t: &str| text(t.to_owned()).font(font).color(ink);
    match d.cut {
        Cut::Never => set(shown),
        Cut::Wrap => set(shown).wrap(),
        Cut::End => set(whole).truncate(),
        Cut::Middle | Cut::Path => set(shown).truncate_middle(),
    }
}

/// The letters of a text that has cut-out ones: all of them, or the inverted one alone.
fn glyphs(d: &TextData, shown: &str, s: &Set) -> Vec<lettering::Glyph> {
    match s.kind {
        Kind::Ransom(base) => lettering::glyphs(d.text, shown, base, s.size, s.line),
        Kind::Inverted(base) => lettering::inverted_glyphs(d.text, shown, base, s.size, s.line),
        Kind::Plain | Kind::Capitals | Kind::Figures => unreachable!("set in one face"),
    }
}

/// A text with cut-out letters: a line of them is cut where its box is narrower, and wrapped by its words
/// where the screen doesn't know its room.
fn cut_out(d: &TextData, shown: &str, s: &Set, ink: Paint, ground: Paint) -> El {
    let glyphs = glyphs(d, shown, s);
    let line = |glyphs: &[lettering::Glyph], cut: Cut| lettering::line(glyphs, ink, ground, s.line, cut);
    let lines = |lines: Vec<Vec<lettering::Glyph>>| lines.iter().map(|glyphs| line(glyphs, Cut::Never)).collect::<Vec<_>>();
    match (d.cut, d.room) {
        (Cut::Wrap, Some(room)) => rune::col().items_start().children(lines(lettering::wrap(glyphs, room))),
        (Cut::Wrap, None) => {
            // A hair over, so the words' widths don't add up to more than all of them.
            let whole = lettering::width(&glyphs) + 0.5;
            let words = lines(lettering::words(glyphs));
            row().flex_wrap().w_full().max_w(whole).min_w(0.0).shrink().children(words)
        }
        (cut, _) => line(&glyphs, cut),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_values_units_are_set_apart_from_its_figures() {
        let split = |v: &str| spaced(parts(v));
        let figure = |t: &str| (t.to_owned(), false);
        let unit = |t: &str| (t.to_owned(), true);
        assert_eq!(split("756.0 MiB"), [figure("756.0"), unit(" MiB")]);
        assert_eq!(split("12 items"), [figure("12"), unit(" items")]);
        assert_eq!(split("100%"), [figure("100"), unit("%")]);
        assert_eq!(split("Normal"), [figure("Normal")]);
        assert_eq!(split("1h 5m"), [figure("1h 5m")]);
        assert_eq!(split("–"), [figure("–")]);
        assert_eq!(split("1.7 GiB · 38.0 MiB Off"), [figure("1.7"), unit(" GiB · "), figure("38.0"), unit(" MiB Off")]);
        assert_eq!(split("· 38.0 MiB Off"), [unit("· "), figure("38.0"), unit(" MiB Off")]);
        assert_eq!(split("↓ 68.0 MiB/s · ↑ 1.5 MiB/s"), [figure("↓ 68.0"), unit(" MiB/s · "), figure("↑ 1.5"), unit(" MiB/s")]);
    }
}
