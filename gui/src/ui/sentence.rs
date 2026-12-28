//! A sentence on the screen: [`Ui::sentence`] and [`Ui::sentence_line`] draw a [`Sentence`]'s pieces,
//! its words as text and each path as an element of its own among them (#1345).

use rune::{Color, El, InlineAlign, InlineBox, TextStyle, text};

use client::display::{Piece, Sentence};

use super::Ui;
use super::path::with_tilde;

/// How wide a path gets in a small note (a field's, a greyed command's): the note's own text's width.
const NOTE_ROOM: f32 = 300.0;
/// How wide a path gets in a tooltip, which is as wide as the window leaves.
const HELP_ROOM: f32 = 370.0;
/// What's left of a line's room, so rounding never pushes its end off it.
const SLACK: f32 = 1.0;

impl Ui {
    /// `sentence` as wrapping text in `font` and `ink`, in lines `room` points wide. Each path in it is
    /// one element that never breaks over lines: `~` for home, cut as [`Ui::path`] cuts one
    /// when it's longer than a whole line, and then with the whole path on its own hover. Screen
    /// readers read the sentence whole.
    pub fn sentence(&self, sentence: &Sentence, font: TextStyle, ink: Color, room: f32) -> El {
        Shown::wrapped(sentence, font, room).draw(self, sentence, font, ink).wrap()
    }

    /// [`sentence`](Self::sentence) on one line of `room` points: its paths and its torrents' names give
    /// way, cut, and Phantom's words stay. A cut name's whole sentence is on the line's hover.
    pub fn sentence_line(&self, sentence: &Sentence, font: TextStyle, ink: Color, room: f32) -> El {
        let shown = Shown::on_a_line(sentence, font, room);
        let line = shown.draw(self, sentence, font, ink).truncate().min_w(0.0).shrink();
        match shown.name_cut() {
            true => line.help(sentence.as_str()),
            false => line,
        }
    }

    /// [`sentence`](Self::sentence) as a caption: small and muted.
    pub fn muted_sentence(&self, sentence: &Sentence, room: f32) -> El {
        self.sentence(sentence, self.k.ty.text_small, self.k.c.text_muted, room)
    }

    /// How wide [`sentence_line`](Self::sentence_line) draws `sentence` in `room` points; with
    /// `f32::INFINITY`, uncut.
    pub fn sentence_width(&self, sentence: &Sentence, font: TextStyle, room: f32) -> f32 {
        width(&Shown::on_a_line(sentence, font, room).text(), font)
    }

    /// `el`, which shows `sentence` cut as `shown`, read whole by screen readers.
    pub fn heard(&self, el: El, shown: &str, sentence: &Sentence) -> El {
        if shown == sentence.as_str() { el } else { el.description(sentence.as_str()) }
    }

    /// `el` with `sentence` as its tooltip. Nothing in a tooltip can be hovered, so its paths are cut
    /// and that's all; screen readers hear them whole.
    pub fn helped(&self, el: El, sentence: &Sentence) -> El {
        let shown = Shown::wrapped(sentence, self.k.ty.text_small, HELP_ROOM).text();
        let text = el.label_ref().unwrap_or_default().to_owned();
        super::text::tip(el, &text, &shown).description(sentence.as_str())
    }
}

/// `sentence` as a small note says it, which can't be hovered: its paths with `~` and cut, in
/// the note's width. Measured in Phantom's own text, since the menu bar words its tips with no look at
/// hand; a note wraps, so another font only moves the cut.
pub fn note_words(sentence: &Sentence) -> String {
    Shown::wrapped(sentence, TextStyle::new(13.0, 400.0), NOTE_ROOM).text()
}

fn width(text: &str, font: TextStyle) -> f32 {
    super::signed_size(text, font, None).0
}

/// A piece of a sentence and what's drawn of it, `cut` if that's short of the whole.
struct Part<'a> {
    piece: Piece<'a>,
    shown: String,
    cut: bool,
}

/// The pieces of a sentence as they're drawn.
struct Shown<'a>(Vec<Part<'a>>);

impl<'a> Shown<'a> {
    /// Uncut: words and names as they are, a path with `~` for home.
    fn uncut(sentence: &'a Sentence) -> Self {
        let home = crate::platform::tilde_home();
        let shown = |piece: &Piece| match piece {
            Piece::Text(t) | Piece::Name(t) => (*t).to_owned(),
            Piece::Path(path) => with_tilde(path, home.as_deref()),
        };
        Self(sentence.pieces().into_iter().map(|piece| Part { piece, shown: shown(&piece), cut: false }).collect())
    }

    /// Its paths cut to a line of `room`, with the punctuation that stays on their line.
    fn wrapped(sentence: &'a Sentence, font: TextStyle, room: f32) -> Self {
        let mut shown = Self::uncut(sentence);
        for i in 0..shown.0.len() {
            if !matches!(shown.0[i].piece, Piece::Path(_)) {
                continue; // a name wraps with the words
            }
            let tail = width(shown.tail(i), font);
            shown.cut(i, font, room - SLACK - tail);
        }
        shown
    }

    /// Its paths and names cut so that all of it fits in `room`.
    fn on_a_line(sentence: &'a Sentence, font: TextStyle, room: f32) -> Self {
        let mut shown = Self::uncut(sentence);
        if width(&shown.text(), font) <= room {
            return shown;
        }
        let widths: Vec<f32> = shown.0.iter().map(|part| width(&part.shown, font)).collect();
        let (mut gives, words): (Vec<usize>, Vec<usize>) = (0..shown.0.len()).partition(|&i| !matches!(shown.0[i].piece, Piece::Text(_)));
        let mut left = room - SLACK - words.iter().map(|&i| widths[i]).sum::<f32>();
        // The shortest first: what it doesn't need of its share goes to the longer ones.
        gives.sort_by(|&a, &b| widths[a].total_cmp(&widths[b]));
        for (n, &i) in gives.iter().enumerate() {
            let share = left / (gives.len() - n) as f32;
            shown.cut(i, font, share);
            left -= width(&shown.0[i].shown, font);
        }
        shown
    }

    /// Cuts the `i`th piece to `room`, if it's a path or a name.
    fn cut(&mut self, i: usize, font: TextStyle, room: f32) {
        let Part { piece, shown, cut } = &mut self.0[i];
        let short = match piece {
            Piece::Text(_) => return,
            Piece::Name(_) => super::shorten_middle(shown, |t| width(t, font) <= room),
            Piece::Path(_) => super::text::shorten_path(shown, room, |t| width(t, font)),
        };
        *cut = short != *shown;
        *shown = short;
    }

    /// What follows the `i`th piece with no space between: a comma, a bracket, a colon.
    fn tail(&self, i: usize) -> &str {
        match self.0.get(i + 1) {
            Some(Part { piece: Piece::Text(t), .. }) => &t[..t.find(char::is_whitespace).unwrap_or(t.len())],
            _ => "",
        }
    }

    fn name_cut(&self) -> bool {
        self.0.iter().any(|part| part.cut && matches!(part.piece, Piece::Name(_)))
    }

    /// All of it, as drawn.
    fn text(&self) -> String {
        self.0.iter().map(|part| part.shown.as_str()).collect()
    }

    /// The text, with each path in its place as an element keyed `sentence-path-<n>`. What follows a
    /// path with no space is drawn with it, so no line starts with a comma. Signs are icons ([`Ui::signed`]).
    fn draw(&self, ui: &Ui, whole: &Sentence, font: TextStyle, ink: Color) -> El {
        let mut words = String::new();
        // The paths and the signs among the words, each at its place there.
        let mut among: Vec<(usize, InlineBox, El)> = Vec::new();
        let mut paths = 0;
        let mut drawn = 0;
        for (i, Part { piece, shown, cut }) in self.0.iter().enumerate() {
            let Piece::Path(path) = piece else {
                let (said, rooms, icons) = super::signs::apart(&shown[drawn..], font);
                among.extend(rooms.into_iter().zip(icons).map(|((at, room), icon)| (words.len() + at, room, ui.mark_of(icon, font, ink))));
                words.push_str(&said);
                drawn = 0;
                continue;
            };
            let tail = self.tail(i);
            drawn = tail.len();
            let line = format!("{shown}{tail}");
            let (w, h) = rune::text::measure(&line, &[], font, None);
            let el = text(line).font(font).color(ink).key(format!("sentence-path-{paths}")).a11y_hidden();
            let el = if *cut { el.help(path.display().to_string()) } else { el };
            paths += 1;
            among.push((words.len(), InlineBox::new(w.ceil(), h).align(InlineAlign::TextCenter), el));
        }
        let read_whole = !among.is_empty() || self.name_cut();
        let el = among.into_iter().fold(text(words).font(font).color(ink), |el, (at, slot, piece)| el.inline(at, slot, piece));
        if read_whole { el.label(whole.as_str()) } else { el }
    }
}
