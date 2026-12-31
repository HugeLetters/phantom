//! The shop's letters ([SPEC: Type](../../../../design/persona5/SPEC.md#type-1)): the rounded face for all of a window's texts,
//! statuses in capitals, a column's title set by hand, a speed on a counter's plate ([`super::plate`]). What floats keeps its
//! parent's until its own design is in.

use std::rc::Rc;

use rune::{Color, El, Shape, TextStyle, canvas_with, row, text};

use kit::{Cut, Figures, Ground, Plain, Role, TextData, TextSize, TextSlot, Tone, Ui, signed_size};

use super::fonts::{face, figures};
use super::menu;
use super::palette::{BLOOD, INK, LEMON, NAVY, SMOKE, UNKNOWN};
use super::plate;
use super::shapes::{noise, seed_of};
use super::title;

/// The sketch's list is set a twentieth smaller than its numbers say.
const LIST: f32 = 0.95;
/// How far a title's letter is knocked up or down at most, and turned.
const KNOCKED: f32 = 1.2;
const TURNED: f32 = 0.09;

pub fn block(parent: &TextSlot) -> TextSlot {
    let [draws, measures, sets] = [parent.clone(), parent.clone(), parent.clone()];
    TextSlot {
        draw: Rc::new(move |ui, d, shown| match () {
            () if on_menu(ui, d) => menu::keys(shown),
            () if title::titles_a_panel(ui, d) => title::title(draw(ui, d, shown, &draws)),
            () if ours(ui, d) => draw(ui, d, shown, &draws),
            () => (draws.draw)(ui, d, shown),
        }),
        measure: Rc::new(move |ui, d, shown, wrap| match () {
            () if on_menu(ui, d) => menu::keys_size(shown),
            () if ours(ui, d) => measure(ui, d, shown, wrap, &measures),
            () => (measures.measure)(ui, d, shown, wrap),
        }),
        plain: Rc::new(move |ui, d| if ours(ui, d) { plain(ui, d, &sets) } else { (sets.plain)(ui, d) }),
    }
}

/// Whether it's a menu item's shortcut: of the keys on what floats, only a menu's is given a line's height.
fn on_menu(ui: &Ui, d: &TextData) -> bool {
    d.role == Role::Key && d.line.is_some() && matches!(ui.ground(), Ground::Raised | Ground::Chosen)
}

/// Whether what `ui` draws is on a chosen row's lemon flag ([`super::flag`]): its ink says so.
pub fn on_flag(ui: &Ui) -> bool {
    ui.ground() == Ground::Chosen && ui.tokens().c.text_base == Color::srgb(INK)
}

/// Whether it's over the night, whose moons shine through what's under it, and not on the flag or the tape.
fn over_night(ui: &Ui) -> bool {
    matches!(ui.ground(), Ground::Main | Ground::Panel) && ui.tokens().c.text_base != Color::srgb(NAVY)
}

fn ours(ui: &Ui, d: &TextData) -> bool {
    // A tile that's chosen has its ground's ink still, and its name is set as the others'.
    let named = d.role == Role::Name && ui.ground() == Ground::Chosen;
    d.role != Role::Key && (matches!(ui.ground(), Ground::Main | Ground::Panel | Ground::Secondary) || on_flag(ui) || named)
}

/// A section's title over its card, straight on the night: set by hand, as a column's is.
fn heads_section(ui: &Ui, d: &TextData) -> bool {
    d.role == Role::Heading && ui.ground() == Ground::Main && d.size == TextSize::Regular
}

fn font(ui: &Ui, d: &TextData, parent: &TextSlot) -> TextStyle {
    let was = (parent.plain)(ui, d).font;
    let font = match d.role {
        Role::Title if ui.ground() == Ground::Panel => face(17.5),
        Role::Name => face(14.0 * LIST),
        Role::Status | Role::Column => face(12.5 * LIST),
        Role::Value if d.figures == Figures::Column => figures(13.0 * LIST),
        Role::Value => figures(13.0),
        Role::State => face(13.5),
        Role::Heading => face(if d.size == TextSize::Small { 13.0 } else { 15.5 }),
        Role::Detail if d.size == TextSize::Regular => face(12.5),
        // A setting's name, over what's said of it.
        Role::Text if d.size == TextSize::Large => face(14.5),
        _ => face(was.size),
    };
    font.lh(was.line_height)
}

fn ink(ui: &Ui, d: &TextData) -> Color {
    let c = &ui.tokens().c;
    let off = ui.is_off() && d.tone == Tone::Normal;
    if title::titles_a_panel(ui, d) {
        return title::ink();
    }
    if on_flag(ui) {
        return match d.tone {
            Tone::Error => Color::srgb(BLOOD),
            Tone::Warning => Color::srgb(NAVY),
            _ if off || d.tone == Tone::Muted => c.text_base.alpha(0.6),
            _ => c.text_base,
        };
    }
    match d.tone {
        _ if d.role == Role::Column => Color::srgb(NAVY),
        Tone::Normal if d.role == Role::Heading => Color::srgb(LEMON),
        _ if off || (d.tone == Tone::Muted && over_night(ui)) => Color::srgb(UNKNOWN),
        Tone::Warning if over_night(ui) => Color::srgb(LEMON),
        // Figures lie back a little in a list, as a quiet text does.
        Tone::Normal if d.quiet || d.figures == Figures::Column || d.role == Role::Detail => c.text_muted,
        tone => ui.tone_color(tone),
    }
}

fn plain(ui: &Ui, d: &TextData, parent: &TextSlot) -> Plain {
    Plain { font: font(ui, d, parent), ink: ink(ui, d) }
}

/// `words` as they're set: a status and a column's title in capitals.
fn cased(d: &TextData, words: &str) -> String {
    if !d.plain && matches!(d.role, Role::Status | Role::Column) { words.to_uppercase() } else { words.to_owned() }
}

fn measure(ui: &Ui, d: &TextData, shown: &str, wrap: Option<f32>, parent: &TextSlot) -> (f32, f32) {
    let (font, words) = (font(ui, d, parent), cased(d, shown));
    match d.role {
        _ if d.tint.is_some() => plate::size(shown),
        _ if d.role == Role::Column || heads_section(ui, d) => {
            (words.chars().map(|c| rune::text::advance(&c.to_string(), font)).sum(), font.line_height)
        }
        Role::Value => signed_size(&words, font, wrap),
        _ => rune::text::measure(&words, &[], font, wrap),
    }
}

fn draw(ui: &Ui, d: &TextData, shown: &str, parent: &TextSlot) -> El {
    let Plain { font, ink } = plain(ui, d, parent);
    if let Some(way) = d.tint {
        return plate::plate(ui, d, way);
    }
    if d.role == Role::Column {
        return by_hand(&cased(d, d.text), font, ink, false);
    }
    if heads_section(ui, d) {
        // In a row of its own, so the strip is only as wide as the words.
        let strip = super::backdrop::behind(canvas_with(|size, _| strip(size)));
        return row().child(by_hand(d.text, font, ink, true).child(strip));
    }
    let night = over_night(ui) && !title::titles_a_panel(ui, d);
    let set = |t: &str| {
        let words = cased(d, t);
        let words = if d.role == Role::Value { ui.signed(&words, font, ink) } else { text(words).font(font).color(ink) };
        if night { edged(words) } else { words }
    };
    match d.cut {
        Cut::Never => set(shown),
        Cut::Wrap => set(shown).wrap(),
        Cut::End => set(d.text).truncate(),
        Cut::Middle | Cut::Path => set(shown).truncate_middle(),
    }
}

/// Letters in a dark edge that the bright moons under them stop at: a close one that keeps their outline, and a soft one round it.
pub fn edged(words: El) -> El {
    let smoke = Color::srgb(SMOKE);
    words.text_shadow(0.0, 0.0, 2.0, smoke).text_shadow(0.0, 0.5, 6.0, smoke.alpha(0.85))
}

/// `words` letter by letter, each knocked up or down and turned a little, its own way.
/// `night`: over the night, so each in its dark edge.
pub fn by_hand(words: &str, font: TextStyle, ink: Color, night: bool) -> El {
    let seed = seed_of(words);
    row().center_y().children(words.chars().enumerate().map(|(i, letter)| {
        let n = seed.wrapping_mul(31).wrapping_add(i as u32 * 7);
        let off = |n: u32| 2.0 * noise(n) - 1.0;
        let letter = text(letter.to_string()).font(font).color(ink);
        let letter = if night { edged(letter) } else { letter };
        letter.offset(0.0, off(n) * KNOCKED).rotate(off(n + 1) * TURNED).instant_changes()
    }))
}

/// The strip of night a section's title lies on, a swallowtail at its left, so a moon under it never meets its letters.
fn strip([w, h]: [f32; 2]) -> Shape {
    let (left, right, mid) = (-10.0, w + 12.0, h / 2.0);
    let points = vec![[left, -2.0], [right - 5.0, -3.5], [right, mid], [right - 6.0, h + 2.5], [left, h + 3.5], [left + 6.0, mid]];
    Shape::new().fill(points, Color::srgb(SMOKE).alpha(0.82))
}
