//! The Text, a kit part ([design/ui-kit.md](../../../design/ui-kit.md) §2, part 13): a text says what it is
//! ([`Role`]), how large, how it's shortened and in what tone, never a font or a color:
//! `ui.text(Role::Title, name).cut(Cut::Middle).room(room).build()`.
//!
//! A style's block ([`TextSlot`]) sets it from that and the ground it's on ([`Ui::ground`]), and never
//! learns which screen it's in. It draws a text and measures one, and a screen that lays something out
//! by a text's size asks the same block ([`Text::width`]). What of a text there's room for is worked
//! out here, by the block's own measure, so every style shortens alike. [`phantom`] is Phantom's own.

use std::borrow::Cow;
use std::rc::Rc;

use rune::{Color, El, TextStyle, text};

use super::ground::Ground;
use super::{Tone, Ui};

/// What a text is. A text a kit part draws as part of itself (a button's, a tab's, a menu's, a field's)
/// is that part's, not one of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// What all of the dialog, the sheet or the panel it's on is about ([`Ui::ground`] says which it is).
    Title,
    /// Over a section, or for all an area has to say.
    Heading,
    /// A list's column's ([`Ui::table`]); quiet but for the one it's sorted by.
    Column,
    /// A torrent's, an App icon's, the folder shown in the folder browser, the app's state.
    Name,
    /// The plain text of a list or a form: a file, a folder, a setting's name, a tooltip's words.
    Text,
    /// What goes with something else: a path, an explanation, a note, a caption.
    Detail,
    /// A figure: a size, a speed, a count, a total, a priority, the zoom.
    Value,
    /// What a torrent or a file is doing, or what's wrong with it.
    Status,
}

/// How a [`Role::Value`]'s figures are set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Figures {
    /// As any other letters.
    Free,
    /// Of equal width, so a number that changes (a speed) doesn't make its text grow and shrink.
    Equal,
    /// In a table's column, one under another.
    Column,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextSize {
    /// Set smaller than its kind usually is: what goes with an item of a dense list (the command palette).
    Small,
    Regular,
    /// Set bigger than its kind usually is: a setting's name.
    Large,
}

/// How a text gives way where it's too long for its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cut {
    /// It doesn't: one line, whole.
    Never,
    /// Over as many lines as it takes.
    Wrap,
    /// One line, its end cut.
    End,
    /// One line, cut in its middle ([`shorten_middle`]).
    Middle,
    /// One line, a path cut by whole segments from the outside in ([`shorten_path`]).
    Path,
}

/// What a style's text block sets a text from.
pub struct TextData<'a> {
    pub role: Role,
    pub size: TextSize,
    /// [`Tone::Muted`] is a text that's off, and only that.
    pub tone: Tone,
    /// It's beside what matters, though not off (the zoom, an ETA). A kind that's always so (`Detail`)
    /// is so by its role, without this.
    pub quiet: bool,
    pub figures: Figures,
    pub cut: Cut,
    /// The text as the screen gave it, which is what a screen reader hears, whatever is drawn.
    pub text: &'a str,
    /// How wide its place is, where the screen knows before it's laid out.
    pub room: Option<f32>,
    /// How tall a line of it is, where the screen lays it out by one.
    pub line: Option<f32>,
    /// It's being typed over (Rename): set as [`TextSlot::plain`] says, letter for letter.
    pub plain: bool,
}

/// A text in one face and one ink.
#[derive(Clone, Copy)]
pub struct Plain {
    pub font: TextStyle,
    pub ink: Color,
}

/// The face and ink of a text's plain form: what a field opened over it types in, and the ink of a glyph
/// in its line (a drive's, before a path).
pub type PlainText = Rc<dyn Fn(&Ui, &TextData) -> Plain>;
/// How wide and tall [`DrawText`] draws `shown`, a form of the data's text: on one line, or wrapped at a
/// width.
pub type MeasureText = Rc<dyn Fn(&Ui, &TextData, &str, Option<f32>) -> (f32, f32)>;
/// Draws a text. `shown` is what of it there's room for, or all of it where the room isn't known: the slot
/// then lets Rune cut or wrap it in its box, as Phantom's does. A screen reader hears the text as the screen gave
/// it, which Phantom puts on what's returned; a style that sets letters in elements of their own hides
/// them (`a11y_hidden`).
pub type DrawText = Rc<dyn Fn(&Ui, &TextData, &str) -> El>;

/// A style's text block, whole: what it draws and what it measures belong together.
#[derive(Clone)]
pub struct TextSlot {
    pub draw: DrawText,
    pub measure: MeasureText,
    pub plain: PlainText,
    /// A column's title ([`Role::Column`]) is never cut for the sort mark beside it: its column is wide enough for both,
    /// and at a column's end it moves over the padding before it ([`Ui::column_width`]). Else it gives way to the mark.
    pub whole_titles: bool,
}

impl TextSlot {
    /// Phantom's.
    pub fn phantom() -> TextSlot {
        TextSlot { draw: Rc::new(phantom), measure: Rc::new(phantom_measure), plain: Rc::new(phantom_plain), whole_titles: false }
    }
}

/// A text to show or to measure: [`Ui::text`]'s builder.
pub struct Text<'a> {
    ui: &'a Ui,
    data: TextData<'a>,
    tip: Option<Cow<'a, str>>,
}

impl Ui {
    /// `text`, which is a `role`: one line, whole, of the usual size, until told otherwise.
    pub fn text<'a>(&'a self, role: Role, text: &'a str) -> Text<'a> {
        let data = TextData {
            role,
            size: TextSize::Regular,
            tone: Tone::Normal,
            quiet: false,
            figures: Figures::Free,
            cut: Cut::Never,
            text,
            room: None,
            line: None,
            plain: false,
        };
        Text { ui: self, data, tip: None }
    }
}

impl<'a> Text<'a> {
    pub fn small(mut self) -> Self {
        self.data.size = TextSize::Small;
        self
    }

    pub fn large(mut self) -> Self {
        self.data.size = TextSize::Large;
        self
    }

    /// An error, a warning, or off ([`Tone::Muted`]).
    pub fn tone(mut self, tone: Tone) -> Self {
        self.data.tone = tone;
        self
    }

    /// Beside what matters ([`TextData::quiet`]).
    pub fn quiet(mut self) -> Self {
        self.data.quiet = true;
        self
    }

    /// Figures of equal width ([`Figures::Equal`]).
    pub fn figures(mut self) -> Self {
        self.data.figures = Figures::Equal;
        self
    }

    /// A figure in a table's column ([`Figures::Column`]).
    pub fn column(mut self) -> Self {
        self.data.figures = Figures::Column;
        self
    }

    pub fn cut(mut self, cut: Cut) -> Self {
        self.data.cut = cut;
        self
    }

    /// How wide its place is, if that's known yet. Without it a text is cut where it's laid out.
    pub fn room(mut self, room: impl Into<Option<f32>>) -> Self {
        self.data.room = room.into();
        self
    }

    /// How tall a line of it is, in place of the look's.
    pub fn line(mut self, height: f32) -> Self {
        self.data.line = Some(height);
        self
    }

    /// It's being typed over.
    pub fn plain(mut self) -> Self {
        self.data.plain = true;
        self
    }

    /// All of it on hover, while it's cut.
    pub fn whole_on_hover(self) -> Self {
        let whole = self.data.text;
        self.tip(whole)
    }

    /// What it says on hover: words that only repeat it while it's cut, any others always (gui/GUIDELINES.md).
    pub fn tip(mut self, words: impl Into<Cow<'a, str>>) -> Self {
        self.tip = Some(words.into());
        self
    }

    /// The face of its plain form, for a field over it.
    pub fn font(&self) -> TextStyle {
        self.face().font
    }

    /// The ink of its plain form, for a glyph in its line.
    pub fn ink(&self) -> Color {
        self.face().ink
    }

    fn face(&self) -> Plain {
        (self.ui.blocks.text.plain)(self.ui, &self.data)
    }

    /// How wide it's drawn, on one line.
    pub fn width(&self) -> f32 {
        self.measured(&self.shown(), None).0
    }

    /// How tall it's drawn.
    pub fn height(&self) -> f32 {
        let wrap = self.data.room.filter(|_| self.data.cut == Cut::Wrap);
        self.measured(&self.shown(), wrap).1
    }

    /// Whether its room takes less than all of it.
    pub fn is_cut(&self) -> bool {
        self.shown() != self.data.text
    }

    fn measured(&self, shown: &str, wrap: Option<f32>) -> (f32, f32) {
        (self.ui.blocks.text.measure)(self.ui, &self.data, shown, wrap)
    }

    /// What of it there's room for.
    fn shown(&self) -> Cow<'a, str> {
        let whole = self.data.text;
        let Some(room) = self.data.room else { return whole.into() };
        let width = |t: &str| self.measured(t, None).0;
        match self.data.cut {
            Cut::Never | Cut::Wrap => whole.into(),
            Cut::End => shorten_end(whole, |t| width(t) <= room).into(),
            Cut::Middle => shorten_middle(whole, |t| width(t) <= room).into(),
            Cut::Path => shorten_path(whole, room, width).into(),
        }
    }

    pub fn build(self) -> El {
        let (shown, whole) = (self.shown(), self.data.text);
        let drawn = (self.ui.blocks.text.draw)(self.ui, &self.data, &shown).label(whole);
        match self.tip {
            None => drawn,
            // Where the room is a guess or unknown, its own box may still cut it.
            Some(words) if shown == whole => tip(drawn, whole, &words),
            Some(words) => drawn.help(words),
        }
    }
}

/// `el`, which shows `text`, with `words` as its tooltip. The rule for every tooltip (gui/GUIDELINES.md): words that
/// only repeat the text show while Rune cuts it, as it's laid out, and no other time; any others show always. A look
/// may set a text in elements of its own; the first of them that Rune cuts tells.
pub(super) fn tip(el: El, text: &str, words: &str) -> El {
    fn cuts(el: &El) -> Option<String> {
        el.children.iter().enumerate().find_map(|(i, child)| {
            // As Rune names an element's place in its parent.
            let at = child.key_ref().map_or_else(|| format!("#{i}"), str::to_owned);
            match &child.text {
                Some(text) => text.truncate.then_some(at),
                None => cuts(child).map(|below| format!("{at}/{below}")),
            }
        })
    }
    if words != text {
        return el.help(words);
    }
    match cuts(&el) {
        Some(at) => el.help_when_descendant_truncated(at, words, None),
        None => el.help_when_truncated(words),
    }
}

/// Phantom's text: one face, one ink.
fn phantom(ui: &Ui, d: &TextData, shown: &str) -> El {
    let Plain { font, ink } = phantom_plain(ui, d);
    let set = |t: &str| match d.role {
        // A figure's words are Phantom's own, its signs drawn; a name's are the person's.
        Role::Value => ui.signed(t, font, ink),
        _ => text(t.to_owned()).font(font).color(ink),
    };
    match d.cut {
        Cut::Never => set(shown),
        Cut::Wrap => set(shown).wrap(),
        // Cut as it's laid out, so a column being dragged has no gap at its end.
        Cut::End => set(d.text).truncate(),
        // Cut again only where its box is narrower than the room it was given.
        Cut::Middle | Cut::Path => set(shown).truncate_middle(),
    }
}

fn phantom_measure(ui: &Ui, d: &TextData, shown: &str, wrap: Option<f32>) -> (f32, f32) {
    let font = phantom_plain(ui, d).font;
    match d.role {
        Role::Value => super::signed_size(shown, font, wrap),
        _ => rune::text::measure(shown, &[], font, wrap),
    }
}

fn phantom_plain(ui: &Ui, d: &TextData) -> Plain {
    let ty = &ui.k.ty;
    // The palette's: a heading over a group, and a row's place and key.
    if (d.role, d.size) == (Role::Detail, TextSize::Small) || (d.role == Role::Heading && ui.ground() == Ground::Raised) {
        let font = ty.small_medium;
        return Plain { font: d.line.map_or(font, |line| font.lh(line)), ink: ui.k.c.text_faint };
    }
    let font = match (d.role, d.size) {
        (Role::Heading, TextSize::Large) => ty.body_medium,
        (Role::Title | Role::Heading, _) => ty.ui_medium,
        (Role::Text, TextSize::Large) => ty.ui,
        (Role::Column, _) => ui.table_style().header_font,
        (Role::Value, _) => match d.figures {
            Figures::Free => ty.text_small,
            Figures::Equal => ty.text_small.features("'tnum' 1"),
            Figures::Column => ui.table_style().mono,
        },
        (Role::Name | Role::Text | Role::Detail | Role::Status, _) => ty.text_small,
    };
    let ink = match d.tone {
        // Phantom's grey for quiet too. A `Detail` is quiet beside what it's the place of; the one a list is
        // asking about isn't.
        Tone::Normal if d.quiet || (d.role == Role::Detail && ui.ground() != Ground::Chosen) => ui.k.c.text_muted,
        tone => ui.tone_color(tone),
    };
    Plain { font: d.line.map_or(font, |line| font.lh(line)), ink }
}

/// `text` with its end cut until `fits` says it does.
pub(crate) fn shorten_end(text: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(text) {
        return text.to_owned();
    }
    let ends: Vec<usize> = letters(text).collect();
    let cut = |end: usize| format!("{}…", text[..end].trim_end());
    cut(ends[..ends.partition_point(|&end| fits(&cut(end)))].last().copied().unwrap_or(0))
}

/// `text`, which isn't a path (a name, a link), shortened in the middle until `fits` says it does: its end
/// from the last separator, if it has one, is kept whole while the start can give way, then the end gives
/// way too, from its middle. A path is shortened by [`shorten_path`].
pub fn shorten_middle(text: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(text) {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    // The last part, from its separator, kept whole while there's room for it.
    let tail_from = text.rfind(['/', '\\']).map_or(0, |i| text[..i].chars().count());
    let joined = |head: usize, tail: usize| -> String {
        chars[..head].iter().chain(['…'].iter()).chain(chars[chars.len() - tail..].iter()).collect()
    };
    let tail = chars.len() - tail_from;
    // As much of the start as fits before the whole end.
    if let Some(head) = (0..tail_from).rev().find(|&head| fits(&joined(head, tail))) {
        return joined(head, tail);
    }
    // Then the end too: its middle goes, as much of each side as fits.
    (0..chars.len()).rev().map(|n| joined(n / 2, n - n / 2)).find(|t| fits(t)).unwrap_or_else(|| "…".into())
}

/// The fewest letters worth showing of a name that's cut.
const READABLE: usize = 3;

/// A path as it reads in `room`, `width` measuring a text: whole if it fits, otherwise a start of it and an
/// end of it with one "…" for all that's cut: `~/Movies/…/Behind the Scenes`.
///
/// Segments are kept in pairs from the outside in (first and last, second and second to last, …), as many
/// whole pairs as fit. The next pair is cut from the inside: the left one keeps its start, the right one its
/// end. The right one has priority: the left one keeps [`READABLE`] letters (or all of it, if shorter), the
/// right one takes what it needs of the rest, and the left one what's then left over. A whole left one keeps
/// its separator beside the "…", a whole right one doesn't. The middle segment of an odd number is cut in
/// its own middle, equally. A cut name shows at least [`READABLE`] letters, or its pair is left out; with no
/// room for that of the first segment, "…" and the end of the path are shown.
////// `~`, a leading `/` and a drive (`C:\`) are part of the first segment, never one alone. Separators stay as they are.
pub fn shorten_path(path: &str, room: f32, width: impl Fn(&str) -> f32) -> String {
    let fits = |t: &str| width(t) <= room;
    if fits(path) {
        return path.to_owned();
    }
    let segments = segments(path);
    let n = segments.len();
    // `path` up to `head`, "…", and `path` from `tail`.
    let line = |head: usize, tail: usize| format!("{}…{}", &path[..head], &path[tail..]);
    // As many whole pairs as fit, and a segment or two still between them.
    let pairs = |k: usize| line(segments[k].start, segments[n - 1 - k].end);
    let whole = (1..).take_while(|&k| 2 * k < n && fits(&pairs(k))).last().unwrap_or(0);
    // The next pair, or the middle segment alone, cut.
    let (i, j) = (whole, n - 1 - whole);
    let (left, right) = (&segments[i], &segments[j]);
    if i < j {
        // Where `path` may be cut in each, the least shown first.
        let mut heads: Vec<usize> = cuts(path, left, Keep::Start).collect();
        heads.push(segments[i + 1].start);
        let mut tails: Vec<usize> = cuts(path, right, Keep::End).collect();
        tails.push(right.name);
        let least = heads[0];
        let fitting = tails.partition_point(|&tail| fits(&line(least, tail)));
        if fitting > 0 {
            let tail = tails[fitting - 1];
            return line(heads[heads.partition_point(|&head| fits(&line(head, tail))) - 1], tail);
        }
    } else {
        let letters = letters(&path[left.name..left.end]).count();
        // `kept` letters in all, half from each end.
        let cut = |kept: usize| Some(line(cut_at(path, left, Keep::Start, kept / 2)?, cut_at(path, left, Keep::End, kept - kept / 2)?));
        if let Some(cut) = (2 * READABLE..letters).rev().filter_map(cut).find(|t| fits(t)) {
            return cut;
        }
    }
    if whole > 0 {
        return pairs(whole);
    }
    // No room for the first segment: the last one with its separator, or the end of its name.
    let last = &segments[n - 1];
    let before = segments[..n - 1].last().map(|s| s.end);
    let ends = letters(&path[last.name..last.end]).skip(usize::from(n > 1)).map(|at| last.name + at);
    let found = before.into_iter().chain(ends).map(|tail| format!("…{}", path[tail..].trim_start())).find(|t| fits(t));
    found.unwrap_or_else(|| "…".into())
}

/// A segment of a path, in bytes: from `start` to `end`, its `name` after the root if it's the first
/// (`~/`, `/`, `C:\`). Separators are between one's `end` and the next's `start`.
struct Segment {
    start: usize,
    name: usize,
    end: usize,
}

fn segments(path: &str) -> Vec<Segment> {
    let separator = |c: char| c == '/' || c == '\\';
    let place = match path.as_bytes() {
        [b'~', b'/' | b'\\', ..] => 1,
        [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic() => 2,
        _ => 0,
    };
    let root = path.len() - path[place..].trim_start_matches(separator).len();
    // A separator at the very end stays with the last segment.
    let last = root.max(path.trim_end_matches(separator).len());
    let mut found = Vec::new();
    let (mut start, mut name) = (0, root);
    while let Some(i) = path[name..last].find(separator) {
        let end = name + i;
        found.push(Segment { start, name, end });
        start = last - path[end..last].trim_start_matches(separator).len();
        name = start;
    }
    found.push(Segment { start, name, end: path.len() });
    found
}

/// Which end of a cut name stays.
#[derive(Clone, Copy)]
enum Keep {
    Start,
    End,
}

/// Where `path` is cut to keep `kept` letters at one end of `segment`'s name, the spaces beside the cut
/// dropped: none if that leaves fewer than [`READABLE`].
fn cut_at(path: &str, segment: &Segment, keep: Keep, kept: usize) -> Option<usize> {
    let (from, to) = (segment.name, segment.end);
    let name = &path[from..to];
    let at = |letter: usize| letters(name).nth(letter).unwrap_or(name.len());
    let (cut, shown) = match keep {
        Keep::Start => {
            let cut = from + name[..at(kept)].trim_end().len();
            (cut, &path[from..cut])
        }
        Keep::End => {
            let cut = to - name[at(letters(name).count().saturating_sub(kept))..].trim_start().len();
            (cut, &path[cut..to])
        }
    };
    (letters(shown).count() >= READABLE).then_some(cut)
}

/// Every [`cut_at`] that drops a letter of `segment`'s name, the fewest kept first.
fn cuts<'a>(path: &'a str, segment: &'a Segment, keep: Keep) -> impl Iterator<Item = usize> + 'a {
    let letters = letters(&path[segment.name..segment.end]).count();
    (READABLE..letters).filter_map(move |kept| cut_at(path, segment, keep, kept))
}
/// Where each letter of `text` starts. An accent of its own (macOS writes "й" as two) is part of its letter.
fn letters(text: &str) -> impl Iterator<Item = usize> + '_ {
    text.char_indices().filter(|(_, c)| !('\u{300}'..='\u{36f}').contains(c)).map(|(i, _)| i)
}
#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{READABLE, shorten_middle, shorten_path};

    /// `path` in `room` letters, every letter as wide.
    fn cut(path: &str, room: usize) -> String {
        shorten_path(path, room as f32, |t| t.chars().count() as f32)
    }

    #[test]
    fn a_path_is_cut_once_from_the_middle_out() {
        for (path, shown) in [
            (
                "~/Movies/Archive of Films/Sintel (2010)/Extras and Bonus Features/Behind the Scenes/Making of the Dragon.mkv",
                [
                    "~/Movies/Archive of F…Behind the Scenes/Making of the Dragon.mkv",
                    "~/Movies/Arc…cenes/Making of the Dragon.mkv",
                    "~/Mov…ing of the Dragon.mkv",
                ],
            ),
            (
                "~/Movies/Archive of Films/Season One Complete/Extras and Bonus Features/Behind the Scenes",
                [
                    "~/Movies/Archive of…Extras and Bonus Features/Behind the Scenes",
                    "~/Movies/Arc…nus Features/Behind the Scenes",
                    "~/Movies/…Behind the Scenes",
                ],
            ),
            (
                "Archive/Films and series/Documentaries about the long and winding road/Season 01",
                [
                    "Archive/Fil…umentaries about the long and winding road/Season 01",
                    "Archive/Fil…long and winding road/Season 01",
                    "Archive/Film…road/Season 01",
                ],
            ),
            (
                "Extras and bonus material from the collector's edition box set/Interviews/The director on the opening sequence.mkv",
                [
                    "Extras and bonus materi…The director on the opening sequence.mkv",
                    "Ext…he director on the opening sequence.mkv",
                    "Ext…he opening sequence.mkv",
                ],
            ),
            (
                "~/Downloads/Big Buck Bunny (2008)/Big Buck Bunny (2008) 1080p.mkv",
                [
                    "~/Downloads/Big Buck…nny (2008)/Big Buck Bunny (2008) 1080p.mkv",
                    "~/Download…Big Buck Bunny (2008) 1080p.mkv",
                    "~/Dow…unny (2008) 1080p.mkv",
                ],
            ),
        ] {
            for (room, shown) in [64, 43, 27].into_iter().zip(shown) {
                assert_eq!(cut(path, room), shown, "{room}");
            }
        }
    }

    /// A Windows path keeps its `\` and its drive with the first folder (#1250).
    #[test]
    fn a_windows_path_is_cut_at_its_own_separators() {
        let path = r"C:\Users\me\Some very long folder name\Another long one\file.torrent";
        assert_eq!(cut(path, 24), r"C:\Users\…\file.torrent");
        assert_eq!(cut(path, 44), r"C:\Users\me\…\Another long one\file.torrent");
        assert_eq!(cut(r"~\Downloads\Films\Sintel\a.mkv", 20), r"~\Downloads\…\a.mkv");
    }

    #[test]
    fn a_name_alone_is_cut_in_its_middle_then_from_its_start() {
        assert_eq!(cut("Making of the Dragon.mkv", 10), "Maki…n.mkv");
        assert_eq!(cut("/Making of the Dragon.mkv", 11), "/Maki…n.mkv");
        assert_eq!(cut("~/A very long folder name", 12), "~/A ver…name");
        assert_eq!(cut("~/A very long folder name", 6), "…name");
        assert_eq!(cut("~/Movies/Sintel.mkv", 1), "…");
        // An accent stays with its letter.
        assert_eq!(cut("/a/Музе\u{438}\u{306}ные записи прошлого.mkv", 8), "/a/….mkv");
        assert_eq!(cut("Музе\u{438}\u{306}ные записи", 12), "Музе\u{438}\u{306}…аписи");
    }

    /// A path of up to 7 segments, each its own first letter, as each platform writes one.
    fn paths() -> impl Strategy<Value = (String, String, char, Vec<String>)> {
        let root = prop::sample::select(vec![("", '/'), ("~/", '/'), ("/", '/'), ("C:\\", '\\'), ("~\\", '\\')]);
        let name = "( ?[a-z0-9]\u{301}?){0,12}";
        (root, prop::collection::vec(name, 1..8)).prop_map(|((root, separator), names)| {
            let names: Vec<String> = names.iter().zip('A'..).map(|(name, first)| format!("{first}{name}")).collect();
            let path = format!("{root}{}", names.join(&separator.to_string()));
            (path, root.to_owned(), separator, names)
        })
    }

    proptest! {
        /// At every room: the whole path if it fits, else no wider than the room, a start and an end of it
        /// around one "…", as many whole segments from each, give or take one; the left of two cut names
        /// barely over its least; and more room never shows fewer whole segments at the end.
        #[test]
        fn a_path_is_shortened_in_pairs((path, root, separator, names) in paths()) {
            let whole = path.chars().count();
            let mut most = 0;
            for room in 1..=whole + 1 {
                let shown = cut(&path, room);
                if room >= whole {
                    prop_assert_eq!(&shown, &path);
                    continue;
                }
                let at = format!("{room}: {shown}");
                prop_assert!(shown.chars().count() <= room, "too wide: {}", at);
                prop_assert_eq!(shown.matches('…').count(), 1, "{}", at);
                prop_assert!(!shown.contains("~…"), "{}", at);
                let (left, right) = shown.split_once('…').unwrap();
                prop_assert!(path.starts_with(left) && path.ends_with(right), "not the path's ends: {}", at);
                prop_assert!(!left.ends_with(' ') && !right.starts_with(' '), "a space by the …: {}", at);
                if left.is_empty() {
                    continue;
                }
                prop_assert!(left.starts_with(&root), "its root with the first: {}", at);
                let heads: Vec<&str> = left[root.len()..].split(separator).collect();
                let tails: Vec<&str> = right.rsplit(separator).collect();
                let start = heads.iter().zip(&names).take_while(|(part, name)| *part == name).count();
                let end = tails.iter().zip(names.iter().rev()).take_while(|(part, name)| *part == name).count();
                prop_assert!(start.abs_diff(end) <= 1, "not in pairs: {}", at);
                let [head, tail] = [heads.get(start), tails.get(end)].map(|part| part.map_or("", |p| p));
                let count = |part: &str| part.chars().filter(|&c| c != '\u{301}').count();
                for part in [head, tail] {
                    prop_assert!(part.is_empty() || count(part) >= READABLE, "too short to read: {}", at);
                }
                // Two different names cut: the left one grows only by what the right one can't use.
                if !head.is_empty() && !tail.is_empty() && start + end + 1 < names.len() && !names[names.len() - 1 - end].ends_with(head) {
                    prop_assert!(!names[names.len() - 1 - end].ends_with(tail) || count(head) <= READABLE + 3, "the left one first: {}", at);
                }                prop_assert!(end >= most, "fewer whole at the end than with less room: {}", at);
                most = end;
            }
        }
        /// The text as it is when it fits; otherwise it fits, has one "…", and keeps its last part
        /// whole whenever "…" and that part alone fit.
        #[test]
        fn a_link_is_shortened_in_the_middle(parts in prop::collection::vec("[a-zA-Z ()0-9]{1,16}", 1..6), room in 1usize..80) {
            let link = format!("https://{}", parts.join("/"));
            let fits = |t: &str| t.chars().count() <= room;
            let shown = shorten_middle(&link, fits);
            if link.chars().count() <= room {
                prop_assert_eq!(shown, link);
            } else {
                prop_assert!(fits(&shown) || shown == "…");
                prop_assert_eq!(shown.matches('…').count(), 1);
                let last = &link[link.rfind('/').unwrap()..];
                if last.chars().count() < room {
                    prop_assert!(shown.ends_with(last), "{} keeps {}", shown, last);
                }
            }
        }
    }
}
