//! Phantom Thieves' texts ([SPEC: Type](../../../../design/persona5/SPEC.md#type)): a title, a heading and
//! a name in ransom letters ([`super::lettering`]); a status in slanted capitals; a figure slanted and
//! heavy with its unit small and upright; the rest plain in the rounded face. Everything reads in full
//! off-white but a text that's off, which is grey.

use std::cell::Cell;
use std::rc::Rc;

use rune::{Color as Paint, El, Family, TextStyle, el, row, text};

use super::fonts;
use super::lettering::{self, Base};
use super::palette::{black, error, error_on_surface, off_on_red, off_text, off_text_on_surface, paper, red, surface, white};
use crate::ui::{Cut, Ground, Plain, Role, TextData, TextSize, TextSlot, Tone, Ui, shorten_end, shorten_middle, shorten_path};

/// The block, whole.
pub fn block() -> TextSlot {
    TextSlot { draw: Rc::new(draw), measure: Rc::new(measure), plain: Rc::new(plain) }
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
    Plain,
    Capitals,
    Figures,
}

fn set(d: &TextData) -> Set {
    let large = d.size == TextSize::Large;
    let (size, line, kind) = match d.role {
        Role::Title => (21.0, 26.0, Kind::Ransom(Base::Geometric)),
        Role::Heading if large => (17.0, 22.0, Kind::Ransom(Base::Geometric)),
        Role::Heading => (13.5, 18.0, Kind::Ransom(Base::Geometric)),
        Role::Name if large => (17.0, 22.0, Kind::Ransom(Base::Rounded)),
        Role::Name => (14.0, 18.0, Kind::Ransom(Base::Rounded)),
        Role::Text if large => (14.5, 19.0, Kind::Plain),
        Role::Text => (13.5, 18.0, Kind::Plain),
        Role::Detail => (13.0, 18.0, Kind::Plain),
        Role::Value => (14.0, 18.0, Kind::Figures),
        Role::Status => (14.0, 18.0, Kind::Capitals),
    };
    // What's typed over is plain, letter for letter.
    let kind = if d.plain { Kind::Plain } else { kind };
    Set { size, line: d.line.unwrap_or(line), kind }
}

/// The one face of a text that has one: the plain one, or the face a ransom text's letters are mostly in.
fn face(s: &Set) -> TextStyle {
    let font = match s.kind {
        Kind::Plain => TextStyle::new(s.size, 700.0).family(Family::Named(fonts::ROUNDED)),
        Kind::Ransom(base) => base.style(s.size),
        Kind::Capitals | Kind::Figures => figures(s.size),
    };
    font.lh(s.line)
}

/// Heavy and on the slant, as the game sets its counts.
fn figures(size: f32) -> TextStyle {
    TextStyle::new(size, 800.0).family(Family::Named(fonts::GEOMETRIC)).italic().features("'tnum' 1")
}

/// A figure's unit: small and upright.
fn unit(size: f32) -> TextStyle {
    TextStyle::new(size * 0.82, 700.0).family(Family::Named(fonts::ROUNDED))
}

/// What a text is drawn in: off is grey, and nothing else is. On the chosen row, the style's red, every
/// other text is white: the error's red sinks into it.
fn ink(ui: &Ui, d: &TextData) -> Paint {
    let ground = ui.ground();
    match d.tone {
        Tone::Muted => match ground {
            Ground::Chosen => off_on_red(),
            Ground::Secondary => off_text_on_surface(),
            _ => off_text(),
        },
        _ if ground == Ground::Chosen => white(),
        Tone::Normal => paper(),
        Tone::Error if ground == Ground::Secondary => error_on_surface(),
        Tone::Error => error(),
        tone => ui.tone_color(tone),
    }
}

/// What's behind a text on this ground, which the boxed letter is set in.
fn behind(ui: &Ui) -> Paint {
    match ui.ground() {
        Ground::Chosen => red(),
        Ground::Secondary => surface(),
        _ => black(),
    }
}

fn plain(ui: &Ui, d: &TextData) -> Plain {
    Plain { font: face(&set(d)), ink: ink(ui, d) }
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
        // A word after a figure is its unit, as is the dot between two; a sign (an arrow, a dash) isn't.
        let is_unit = !number && counted && (body == "·" || body.starts_with(char::is_alphabetic));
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

fn measure(_: &Ui, d: &TextData, shown: &str, wrap: Option<f32>) -> (f32, f32) {
    let s = set(d);
    match s.kind {
        Kind::Plain => rune::text::measure(shown, &[], face(&s), wrap),
        Kind::Capitals => rune::text::measure(&shown.to_uppercase(), &[], face(&s), wrap),
        Kind::Figures => (value(&s, shown).iter().map(|(t, font)| rune::text::advance(t, *font)).sum(), s.line),
        Kind::Ransom(base) => {
            let glyphs = lettering::glyphs(d.text, shown, base, s.size, s.line);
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

fn draw(ui: &Ui, d: &TextData, shown: &str) -> El {
    let s = set(d);
    let ink = ink(ui, d);
    match s.kind {
        Kind::Plain => one_face(d, shown, d.text, face(&s), ink),
        Kind::Capitals => one_face(d, &shown.to_uppercase(), &d.text.to_uppercase(), face(&s), ink),
        Kind::Figures => {
            let parts = value(&s, shown);
            if let [(_, font)] = parts[..] {
                return one_face(d, shown, d.text, font, ink);
            }
            let widths: Vec<f32> = parts.iter().map(|(t, font)| rune::text::advance(t, *font)).collect();
            let cut = d.cut != Cut::Never;
            let parts = parts.into_iter().zip(widths).map(|((t, font), w)| {
                let t = text(t).font(font).color(ink).a11y_hidden();
                // A column dragged narrow cuts each part in its box.
                if cut { t.truncate().max_w(w.ceil()).min_w(0.0) } else { t.w(w) }
            });
            let row = row().items_baseline().h(s.line).min_w(0.0).children(parts.collect::<Vec<_>>());
            // In a column, the heavy figures may reach into the padding before them ("1023.9 MiB/s").
            if cut { row.ml(-ui.spacing().cell_pad) } else { row }
        }
        Kind::Ransom(base) => ransom(ui, d, shown, &s, base, ink),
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

/// A text in ransom letters. Rune can't cut or wrap letters set one beside another, so where the screen
/// doesn't know its room, it's the room it was last laid out in.
fn ransom(ui: &Ui, d: &TextData, shown: &str, s: &Set, base: Base, ink: Paint) -> El {
    let ground = behind(ui);
    let lines = |shown: &str, room: Option<f32>| {
        let glyphs = lettering::glyphs(d.text, shown, base, s.size, s.line);
        match room.filter(|_| d.cut == Cut::Wrap) {
            Some(room) => lettering::wrap(glyphs, room),
            None => vec![glyphs],
        }
    };
    let stacked = |lines: Vec<Vec<lettering::Glyph>>| {
        let lines = lines.into_iter().map(|line| lettering::line(&line, ink, ground, s.line));
        rune::col().items_start().children(lines.collect::<Vec<_>>())
    };
    if d.cut == Cut::Never || d.room.is_some() {
        return el().child(stacked(lines(shown, d.room)));
    }
    let laid = ui.local::<Rc<Cell<f32>>>(&format!("thieves-text\0{:?}{:?}{}", d.role, d.size, d.text)).borrow().clone();
    let width = |t: &str| lettering::width(&lettering::glyphs(d.text, t, base, s.size, s.line));
    let room = laid.get();
    let shown = match d.cut {
        _ if room <= 0.0 => shown.to_owned(),
        Cut::Never | Cut::Wrap => shown.to_owned(),
        Cut::End => shorten_end(d.text, |t| width(t) <= room),
        Cut::Middle => shorten_middle(d.text, |t| width(t) <= room),
        Cut::Path => shorten_path(d.text, room, width),
    };
    let lines = lines(&shown, Some(room).filter(|&r| r > 0.0));
    let height = lines.len() as f32 * s.line;
    // As wide as the whole of it where there's room, whatever of it shows, so cutting it doesn't
    // narrow the room it's cut to.
    el().w_full().max_w(width(d.text).ceil()).min_w(0.0).shrink().h(height).child(stacked(lines)).on_layout_any(move |[_, _, w, _], tx| {
        if (laid.replace(w) - w).abs() < 0.5 {
            tx.live_only();
        }
    })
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
        assert_eq!(split("↓ 68.0 MiB/s · ↑ 1.5 MiB/s"), [figure("↓ 68.0"), unit(" MiB/s · "), figure("↑ 1.5"), unit(" MiB/s")]);
    }
}
