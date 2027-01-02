//! The texts: titles in Inter Tight Black Italic, the name over the details in it too, on a short white bar, dark by day; names in
//! the look's own color; numbers in Jost with their units small, in Sofia Sans Condensed; a status's word
//! in leaning letters; the rest as the parent sets it, in the face of what's read.
//!
//! The largest of them, and the app's own state, are drawn in capitals; all but the state shutter ([`shutter`]). What's stored,
//! copied and read out keeps its casing.

use std::rc::Rc;

use rune::{Color, El, Shape, TextCase, TextStyle, el, row, text};

use super::keys;
use super::palette::Palette;
use super::scenery::{behind, kept};
use super::shutter::{self, When};
use super::way::{self, Title};
use super::{On, fonts, on};
use kit::{Cut, Figures, Ground, Plain, Role, TextData, TextSize, TextSlot, Tone, Ui, signed_size, with_units};

/// How much closer than set the title face's letters are: a modal's title's, a heading's, and a file's name, which needs
/// the room.
const TIGHTER: f32 = 0.024;
const TIGHT: f32 = 0.015;
const LOOSER: f32 = 0.01;
/// The same of capitals: over a section, a window's biggest words, the name over the details, which has them further
/// apart, and the app's state, by a length.
const SECTION: f32 = 0.022;
const BIG: f32 = 0.02;
const APART: f32 = -0.015;
const STATE_APART: f32 = 0.22;

/// How large the app's state is, a heading in a sheet, one over a section, and the biggest words at most, with what's
/// kept free of the window at either side of those.
const STATE: f32 = 16.5;
/// How large a message is in a part of a window.
const ASIDE: f32 = 28.0;
const BAND: f32 = 16.0;
const OVER_SECTION: f32 = 40.0;
const BIGGEST: f32 = 60.0;
const CLEAR: f32 = 40.0;
/// The name over the details.
const NAME_SIZE: f32 = 28.0;
/// How far along a section's title the slab behind it reaches at its top and its foot, and how much of its line it takes.
const SLAB: [f32; 2] = [0.8, 28.0];
const SLAB_HIGH: f32 = 40.0;
/// How dark the scenery is made past the slab, under the title's end: it may be too bright for letters there.
const SHADE: f32 = 0.7;

/// How far the title bar's end, and its edge's, reach past the name.
pub const PAST: f32 = BAR + EDGE[0];
const BAR: f32 = 30.0;
/// How far from the window's side the name starts.
const NAME: f32 = 30.0;
/// How far its foot is under the name's line.
pub const FOOT: f32 = 8.0;
/// How far its top is over the name's line: a little over the pane's own.
const OVER: f32 = 12.0;
pub const EDGE: [f32; 2] = [7.0, 4.0];
/// How far left the bar's end is at its foot of where it is at its top, and how far down its top edge goes on its way there.
pub const SLANT: f32 = 26.6;
const FALLS: f32 = 4.0;

/// A number's size and weight, and its unit's size.
pub const NUMBER: (f32, f32) = (15.5, 350.0);
pub const UNIT: f32 = 13.0;
/// The room between the two, beside the unit's own space.
const UNIT_GAP: f32 = 1.0;
/// The room a count takes past its end on a float, where a button's ring follows it: its figures lean into it.
const LEANS: f32 = 2.5;
/// A line of either.
const LINE: f32 = 20.0;

/// What a name's element is keyed in the list, unless whoever builds it keys it.
pub const NAMED: &str = "named";

/// A status word's size.
const STATUS: f32 = 13.2;

/// How a text's plain form is set ([`TextSlot::plain`]).
type Sets = Rc<dyn Fn(&Ui, &TextData) -> Plain>;

/// The block in `pal`, on the `parents` faces and inks.
pub fn block(pal: &Rc<Palette>, parents: Sets) -> TextSlot {
    let [ours, drawn, measured] = [(); 3].map(|()| pal.clone());
    let set: Sets = Rc::new(move |ui, d| plain(ui, d, &ours, parents(ui, d)));
    let (set_too, plain) = (set.clone(), set.clone());
    let draw = move |ui: &Ui, d: &TextData, shown: &str| {
        if let Some(parts) = parts(ui, d, shown, &drawn, &set) {
            return ui.in_parts(d, parts, UNIT_GAP, d.line.unwrap_or(LINE)).pr(leans(ui, d));
        }
        let how = set(ui, d);
        let words = one_face(ui, d, shown, how);
        // A list's row finds its name by this, to light it ([`super::highlight`]). A dialog's names stand one under the
        // other, where they can't share a key.
        let listed = d.role == Role::Name && matches!(ui.ground(), Ground::Panel | Ground::Chosen);
        let words = if listed { words.key(NAMED) } else { words };
        if let Some(kind) = capitals(ui, d) {
            return lettering(ui, d, shown, kind, how, words, &drawn);
        }
        words
    };
    let measure = move |ui: &Ui, d: &TextData, shown: &str, wrap: Option<f32>| {
        if let Some(parts) = parts(ui, d, shown, &measured, &set_too) {
            let gaps = UNIT_GAP * (parts.len() - 1) as f32;
            let wide = parts.iter().map(|(t, font, _)| signed_size(t, *font, None).0).sum::<f32>() + gaps + leans(ui, d);
            return (wide, d.line.unwrap_or(LINE));
        }
        let font = set_too(ui, d).font;
        if let Some(kind) = capitals(ui, d) {
            return capitals_size(d, shown, kind, font, wrap);
        }
        one_face_size(d, shown, font, wrap)
    };
    keys::over(pal, TextSlot { draw: Rc::new(draw), measure: Rc::new(measure), plain })
}

/// What's drawn in capitals.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Capitals {
    /// The name over the details.
    Pane,
    /// The one thing an empty area has to say.
    Biggest,
    /// The same in a part of a window: the name over the details isn't to be outdone.
    Aside,
    /// Over a section, straight on the scenery.
    Section,
    /// Over a part of a sheet, which stands still.
    Band,
    /// The app's own state.
    State,
}

/// What of these `d` is, if it's one. A name typed over is as it's typed.
fn capitals(ui: &Ui, d: &TextData) -> Option<Capitals> {
    match (d.role, d.size, ui.ground()) {
        _ if d.plain => None,
        (Role::Title, _, Ground::Panel) => Some(Capitals::Pane),
        (Role::Message, TextSize::Large, _) => Some(Capitals::Biggest),
        (Role::Message, ..) => Some(Capitals::Aside),
        (Role::Heading, _, Ground::Main) => Some(Capitals::Section),
        (Role::Heading, TextSize::Regular, Ground::Panel | Ground::Secondary) => Some(Capitals::Band),
        (Role::State, ..) => Some(Capitals::State),
        _ => None,
    }
}

/// When it shutters, if it does.
fn shutters(kind: Capitals) -> Option<When> {
    match kind {
        Capitals::Pane | Capitals::Section | Capitals::Biggest => Some(When::Page { at: 0 }),
        Capitals::Band | Capitals::State => None,
        // A slot later: never while the name over it does.
        Capitals::Aside => Some(When::Page { at: 1 }),
    }
}

/// How large `shown` is in capitals. The name over the details takes whole points: what's beside it stays to the last fraction
/// where it is as a field that wide opens over it.
fn capitals_size(d: &TextData, shown: &str, kind: Capitals, font: TextStyle, wrap: Option<f32>) -> (f32, f32) {
    let (w, h) = one_face_size(d, &shown.to_uppercase(), font, wrap);
    if kind == Capitals::Pane { (w.ceil(), h) } else { (w, h) }
}

/// `words`, which are `d`'s `shown` in one face, in capitals and with what's behind them.
fn lettering(ui: &Ui, d: &TextData, shown: &str, kind: Capitals, how: Plain, words: El, pal: &Palette) -> El {
    let words = words.text_case(TextCase::Uppercase);
    let (w, h) = capitals_size(d, shown, kind, how.font, None);
    let words = match shutters(kind) {
        Some(when) => shutter::letters(ui, &format!("{}\u{0}{kind:?}\u{0}shutter", d.text), when, words, how.font.size, w),
        None => words,
    };
    match kind {
        Capitals::Pane => on_the_bar(ui, d, words, [w, h], pal),
        Capitals::Section => {
            let inks = [pal.skin.section, pal.skin.section_shade.alpha(SHADE)];
            let slab = kept(ui, &format!("{}\u{0}slab", d.text), inks, |[slab, dark], w, _| {
                let [along, back] = SLAB;
                let (end, past) = (w * along, w + back);
                Shape::new()
                    .fill([[end, 0.0], [past, 0.0], [past - back, SLAB_HIGH], [end - back, SLAB_HIGH]], dark)
                    .fill([[-60.0, 0.0], [end, 0.0], [end - back, SLAB_HIGH], [-60.0, SLAB_HIGH]], slab)
            });
            // As wide as its words, however wide its place.
            row().min_w(0.0).child(row().min_w(0.0).shrink().child(slab).child(words.min_w(0.0)))
        }
        Capitals::Biggest | Capitals::Aside | Capitals::Band | Capitals::State => words,
    }
}

/// The name over the details, `words`, which are `w` × `h` whole, on its white bar.
fn on_the_bar(ui: &Ui, d: &TextData, words: El, [w, h]: [f32; 2], pal: &Palette) -> El {
    let key = format!("{}\u{0}title bar", d.text);
    let [edge, bar] = [("edge", pal.skin.edge, EDGE), ("bar", pal.skin.bar, [0.0; 2])].map(|(part, color, by)| {
        kept(ui, &format!("{key} {part}"), [color], move |[ink], w, h| Shape::new().fill(title_bar(w, h, by), ink))
    });
    let title = Title::of(ui);
    title.reckon(NAME + w + BAR + EDGE[0], OVER + h + FOOT);
    // Where it is at rest, wherever what's in it is on its way.
    let place = behind(el()).children(way::pulled_bar(ui, edge, bar)).on_layout_any(move |[x, _, w, h], tx| {
        title.ends(x + w + BAR + EDGE[0], OVER + h + FOOT);
        tx.live_only();
    });
    row().w(w).min_w(0.0).shrink().child(place).child(way::pulled_name(ui, words.min_w(0.0)))
}

/// A text in one face and one ink.
fn one_face(ui: &Ui, d: &TextData, shown: &str, Plain { font, ink }: Plain) -> El {
    let set = |t: &str| match d.role {
        // A figure's words are the app's own, its signs drawn; a name's are the person's.
        Role::Value => ui.signed(t, font, ink),
        _ => text(t.to_owned()).font(font).color(ink),
    };
    match d.cut {
        Cut::Never => set(shown),
        Cut::Wrap => set(shown).wrap(),
        // Cut as it's laid out, so a column being dragged has no gap at its end.
        Cut::End => set(d.text).truncate(),
        Cut::Middle | Cut::Path => set(shown).truncate_middle(),
    }
}

fn one_face_size(d: &TextData, shown: &str, font: TextStyle, wrap: Option<f32>) -> (f32, f32) {
    match d.role {
        Role::Value => signed_size(shown, font, wrap),
        _ => rune::text::measure(shown, &[], font, wrap),
    }
}

/// [`with_units`], and the letters of a time ("28m10s"); those are set small too.
fn with_units_of_time(value: &str) -> Vec<(String, bool)> {
    time(value).unwrap_or_else(|| with_units(value))
}

/// A time's figures and letters, if that's all `value` is: a hash may begin as one.
fn time(value: &str) -> Option<Vec<(String, bool)>> {
    let mut parts = Vec::new();
    let mut rest = value;
    while !rest.is_empty() {
        let digits = rest.find(|c: char| !c.is_ascii_digit()).filter(|n| *n > 0)?;
        let (figure, after) = rest.split_at(digits);
        let letter = after.get(..1).filter(|l| ["d", "h", "m", "s"].contains(l))?;
        parts.extend([(figure.to_owned(), false), (letter.to_owned(), true)]);
        rest = &after[1..];
    }
    Some(parts)
}

/// A value's figures and units, each in its face and ink, if it has both.
fn parts(ui: &Ui, d: &TextData, shown: &str, pal: &Palette, set: &Sets) -> Option<Vec<(String, TextStyle, Color)>> {
    if d.role != Role::Value || d.plain {
        return None;
    }
    let parts = with_units_of_time(shown);
    let Plain { font, ink } = set(ui, d);
    let units = if d.tone == Tone::Normal && ui.ground() != Ground::Chosen { pal.skin.muted } else { ink };
    let small = fonts::unit(UNIT).lh(d.line.unwrap_or(LINE));
    (parts.len() > 1).then(|| parts.into_iter().map(|(t, unit)| if unit { (t, small, units) } else { (t, font, ink) }).collect())
}

/// [`LEANS`], where `d` is such a count.
fn leans(ui: &Ui, d: &TextData) -> f32 {
    if ui.ground() == Ground::Raised && d.figures == Figures::Equal { LEANS } else { 0.0 }
}

/// A status's word: in one quiet ink whatever goes on, but for what went wrong and what's short of space.
fn status_ink(ui: &Ui, d: &TextData, pal: &Palette) -> Option<Color> {
    let on = on(ui);
    if ui.is_off() && d.tone == Tone::Normal {
        return None;
    }
    Some(match (on, d.tone) {
        (On::Bar, _) => on.ink(pal),
        (_, Tone::Error) => pal.gauge.failing,
        (_, Tone::Warning) => pal.skin.warning,
        (On::Strip, _) => on.ink(pal),
        (On::Scenery, _) => pal.skin.muted,
    })
}

/// The white bar behind a name `w` × `h`, at rest: from the window's side to a little past the name, its end slanted
/// as the letters are; the edge of another behind it is the same, `right` and `up` of it. It takes no room of its own.
fn title_bar(w: f32, h: f32, [right, up]: [f32; 2]) -> [[f32; 2]; 4] {
    // Past the window's side, wherever the name starts.
    const LEFT: f32 = -60.0;
    let (top, foot) = (-OVER, h + FOOT);
    let bar = [[LEFT, top], [w + BAR, top + FALLS], [w + BAR - SLANT, foot], [LEFT, foot - FALLS / 2.0]];
    bar.map(|[x, y]| [x + right, y - up])
}

/// The face of what's in capitals.
fn capitals_face(ui: &Ui, d: &TextData, kind: Capitals) -> TextStyle {
    match kind {
        Capitals::Pane => fonts::title(NAME_SIZE, APART).lh(22.0),
        Capitals::Section => fonts::title(OVER_SECTION, SECTION).lh(42.0),
        Capitals::Band => fonts::title(BAND, LOOSER).lh(21.0),
        Capitals::State => fonts::title(STATE, 0.0).tracking(STATE_APART).lh(20.0),
        Capitals::Aside => fonts::title(ASIDE, BIG).lh(1.2 * ASIDE),
        Capitals::Biggest => {
            // One line: words with no room for that are set smaller.
            let set = |size: f32| fonts::title(size, BIG).lh(1.2 * size);
            let wide = rune::text::advance(&d.text.to_uppercase(), set(BIGGEST));
            let room = ui.window_size().map_or(wide, |(w, _)| w - 2.0 * CLEAR);
            set(BIGGEST * (room / wide.max(1.0)).min(1.0))
        }
    }
}

/// How it's set, where the parent sets it in `font` and `ink`.
fn plain(ui: &Ui, d: &TextData, pal: &Palette, Plain { font, ink }: Plain) -> Plain {
    let kind = capitals(ui, d);
    let set = match (d.role, d.size) {
        _ if let Some(kind) = kind => capitals_face(ui, d, kind),
        // The palette's headings are its parent's.
        (Role::Heading, _) if ui.ground() == Ground::Raised => font,
        // A group's name inside a section, too.
        (Role::Heading, TextSize::Small) => font,
        // The name over the details, also while it's typed over.
        (Role::Title, _) if ui.ground() == Ground::Panel => fonts::title(18.0, LOOSER).lh(22.0),
        (Role::Title, _) => fonts::title(19.0, TIGHTER).lh(24.0),
        (Role::Heading, _) => fonts::title(14.0, TIGHT).lh(20.0),
        (Role::Name, _) => fonts::name(16.5).lh(20.0),
        (Role::Column, _) => fonts::number(13.5, 400.0).lh(18.0),
        (Role::Value, _) => fonts::number(NUMBER.0, NUMBER.1).lh(LINE),
        (Role::Status, _) => fonts::status(STATUS).lh(18.0),
        _ => font,
    };
    let named = d.role == Role::Name && d.tone == Tone::Normal && !d.quiet && !ui.is_off();
    let skin = &pal.skin;
    let ink = match () {
        _ if kind == Some(Capitals::Pane) => skin.on_bar,
        _ if kind == Some(Capitals::State) && d.tone == Tone::Normal => skin.ink,
        _ if d.role == Role::Status => status_ink(ui, d, pal).unwrap_or(ink),
        // On the light under the pointer, and on the strip of what's in use in part.
        _ if named && (ui.within().hovered || ui.within().in_use) && ui.ground() != Ground::Chosen => skin.strip_ink,
        _ if named && ui.ground() != Ground::Chosen => skin.name,
        // An ETA is as clear as the other figures in its row.
        _ if d.figures == Figures::Column && d.tone == Tone::Normal && !ui.is_off() && ui.ground() != Ground::Chosen => skin.ink,
        _ => ink,
    };
    Plain { font: d.line.map_or(set, |line| set.lh(line)), ink }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_times_letters_are_set_apart_from_its_figures() {
        let split = with_units_of_time;
        let figure = |t: &str| (t.to_owned(), false);
        let unit = |t: &str| (t.to_owned(), true);
        assert_eq!(split("28m10s"), [figure("28"), unit("m"), figure("10"), unit("s")]);
        assert_eq!(split("44s"), [figure("44"), unit("s")]);
        assert_eq!(split("756.0 MiB"), [figure("756.0"), unit(" MiB")]);
        for whole in ["–", "6881", "9d1f2e44c0", "3m4"] {
            assert_eq!(split(whole), [figure(whole)]);
        }
    }
}
