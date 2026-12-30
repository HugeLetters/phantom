//! Segments, tabs and a choice alike: one dark pill with their words in it, and a white part under the one chosen, which
//! slides to the next as it's picked, the words it passes turning dark in it. The one under the pointer comes up in a pill
//! of its own over the hover's copy; the one chosen doesn't. The keyboard's outline is round the whole pill.

use std::rc::Rc;

use rune::{Color, El, Shape as Drawing, el, row, text};

use super::capsule::{Body, Inks, SHADOW, face, outline};
use super::motion::{PAD, Timed, Window, drawn};
use super::palette::Palette;
use super::{fonts, motion};
use kit::{FIELD_HEIGHT, Ground, HighlightFlags, Moves, Segment, SegmentsData, SegmentsSlot, SegmentsWiring, Shape, Ui};

/// Tabs' height, their words' size and the room either side of each: on the window, and in a pane.
const ON_WINDOW: [f32; 3] = [28.0, 17.0, 15.0];
const IN_PANE: [f32; 3] = [22.0, 14.5, 12.0];
/// The size of a choice's words, and how much less than its round end the room either side of the widest is.
const IN_CHOICE: f32 = 17.0;
const ROUND_IN: f32 = 6.0;

/// What a segment's Highlight and the pill it's in tell each other.
#[derive(Default)]
struct InPill {
    /// It's in a pill, which draws it.
    drawn: bool,
    hovered: bool,
    focused: bool,
}

/// What the Highlight of the segment `of` in `s` is found by.
fn lit_key(s: &SegmentsData, of: &Segment) -> String {
    format!("{}\u{0}{}", s.key, of.key)
}

/// Whether the segment whose Highlight is keyed `key` is drawn by its pill, which hears from here whether the pointer is over
/// it and whether it has the keyboard focus.
pub fn in_pill(ui: &Ui, key: &str, f: HighlightFlags) -> bool {
    let segment = ui.local::<InPill>(key);
    let mut segment = segment.borrow_mut();
    (segment.hovered, segment.focused) = (f.hovered && !f.selected && !f.off, f.focused);
    segment.drawn
}

/// The slot, in `pal`.
pub fn slot(pal: &Rc<Palette>) -> SegmentsSlot {
    let pal = pal.clone();
    SegmentsSlot {
        draw: Rc::new(move |ui, s, lead, wiring| if s.tabs { tabs(ui, s, lead, wiring, &pal) } else { choice(ui, s, wiring, &pal) }),
        width: Rc::new(|ui, words, small| each(words, choice_height(ui, small)) * words.len() as f32),
    }
}

fn tabs(ui: &Ui, s: &SegmentsData, lead: Option<El>, wiring: &SegmentsWiring, pal: &Rc<Palette>) -> El {
    let whole = |row: El| wiring.group(row).key(s.key.to_owned());
    if s.segments.is_empty() {
        // A pane folded to its title.
        return whole(in_line(ui, lead));
    }
    let [h, size, side] = if ui.ground() == Ground::Main { ON_WINDOW } else { IN_PANE };
    let widths = s.segments.iter().map(|t| wide(&t.label, size, side)).collect();
    let pill = pill(ui, s, wiring, pal, [h, size], widths);
    if ui.ground() == Ground::Main {
        return row().center().children(lead).child(whole(pill));
    }
    whole(in_line(ui, lead).child(pill))
}

/// The same pill, its segments all as wide as the widest needs.
fn choice(ui: &Ui, s: &SegmentsData, wiring: &SegmentsWiring, pal: &Rc<Palette>) -> El {
    let words: Vec<&str> = s.segments.iter().map(|t| t.label.as_str()).collect();
    let h = choice_height(ui, s.small);
    let widths = vec![each(&words, h); words.len()];
    wiring.group(pill(ui, s, wiring, pal, [h, IN_CHOICE], widths)).key(s.key.to_owned())
}

/// As tall as the other controls in a row of settings, or as a field.
fn choice_height(ui: &Ui, small: bool) -> f32 {
    if small { FIELD_HEIGHT } else { ui.spacing().control }
}

/// How wide each segment of a choice of `words` is, `h` tall.
fn each(words: &[&str], h: f32) -> f32 {
    let side = h / 2.0 - ROUND_IN;
    words.iter().map(|w| wide(w, IN_CHOICE, side)).fold(0.0, f32::max)
}

/// How wide a segment of `word` is, with room `side` either side of it.
fn wide(word: &str, size: f32, side: f32) -> f32 {
    (rune::text::measure(word, &[], fonts::control(size), None).0 + 2.0 * side).ceil()
}

/// The pill, `h` tall, its words `size` big and its segments `widths` wide, each wired as a Highlight's.
fn pill(ui: &Ui, s: &SegmentsData, wiring: &SegmentsWiring, pal: &Rc<Palette>, [h, size]: [f32; 2], widths: Vec<f32>) -> El {
    let inks = Inks::of(ui, pal);
    let c = &pal.controls;
    let font = fonts::control(size).lh(h);
    let whole: f32 = widths.iter().sum();

    let shape = if s.tabs { Shape::Tab } else { Shape::Segment };
    let segments: Vec<El> = (0..s.segments.len())
        .map(|i| {
            let key = lit_key(s, &s.segments[i]);
            ui.local::<InPill>(&key).borrow_mut().drawn = true;
            let lit = ui
                .highlight(key, shape)
                .index(i)
                .selected(i == s.selected)
                .takes_focus()
                .on_select(wiring.pick(i))
                .build(|_| row().size(widths[i], h));
            wiring.ordered(i, wiring.segment(i, lit))
        })
        .collect();
    let told: Vec<_> = s.segments.iter().map(|t| ui.local::<InPill>(&lit_key(s, t))).collect();
    let over: Vec<bool> = told.iter().map(|t| t.borrow().hovered).collect();

    let still = ui.reduced_motion();
    let focused = told.iter().any(|t| t.borrow().focused);
    let slide = ui.moves::<Strip>(s.key, |strip| {
        let x = widths[..s.selected].iter().sum();
        strip.doing = Doing { part: [x, widths[s.selected]], over, focused, still };
        strip.widths = widths.clone();
    });
    let words = |ink: Color| {
        let word =
            |(tab, w): (&Segment, &f32)| row().size(*w, h).center().child(text(tab.label.clone()).font(font).color(ink).a11y_hidden());
        // Rune would fade the words where a pick changes the look; the pill is in its new colors at once.
        row().size(whole, h).children(s.segments.iter().zip(&widths).map(word).collect::<Vec<_>>()).inert().motion(rune::Spring::NONE)
    };
    let (body, chosen) = (Body::pill(&inks), c.chosen);
    let under = drawn(ui, &slide, move |s, size| s.under(size, &body, inks.edge));
    let white = drawn(ui, &slide, move |s, [_, h]| {
        let [x, w] = s.part;
        Drawing::new().rounded_rect([PAD + x, PAD, w, h], h / 2.0, chosen)
    });
    let over = slide.borrow().window.onto(words(c.on_chosen), [whole, h], h / 2.0);
    let strip = el().size(whole, h).child(under).child(words(c.muted).absolute(0.0, 0.0)).child(white).child(over);
    strip.child(row().absolute(0.0, 0.0).children(segments))
}

/// A pane's tabs with their `lead`, before them.
fn in_line(ui: &Ui, lead: Option<El>) -> El {
    row().px(ui.spacing().s5).gap(ui.spacing().tabs_gap).center_y().children(lead)
}

/// What the pill shows, as the view last saw it.
#[derive(Clone, Default)]
struct Doing {
    /// Where the one chosen starts and how wide it is.
    part: [f32; 2],
    /// Whether the pointer is over each.
    over: Vec<bool>,
    focused: bool,
    still: bool,
}

/// The pill on its way to it.
#[derive(Clone, Default)]
struct Strip {
    doing: Doing,
    widths: Vec<f32>,
    slides: [Timed; 2],
    hovers: Vec<Timed>,
    focus: Timed,
    part: [f32; 2],
    hovered: Vec<f32>,
    outlined: f32,
    window: Window,
}

impl Moves for Strip {
    fn step(&mut self, now: f64) -> bool {
        let d = &self.doing;
        let secs = if d.still { 0.0 } else { motion::SLIDE };
        self.part = [0, 1].map(|i| self.slides[i].toward(d.part[i], secs, now));
        self.hovers.resize_with(d.over.len(), Timed::default);
        self.hovered = self.hovers.iter_mut().zip(&d.over).map(|(t, on)| t.amount(*on, motion::SHADOW, d.still, now)).collect();
        self.outlined = self.focus.amount(d.focused, motion::OUTLINE, d.still, now);
        self.window.set(self.part, self.widths.iter().sum());
        !self.slides.iter().chain(&self.hovers).chain([&self.focus]).all(Timed::rests)
    }
}

impl Strip {
    /// The pill under its words, in a `w` × `h` box.
    fn under(&self, [w, h]: [f32; 2], body: &Body, edge: Color) -> Drawing {
        let &Body { fill: pill, shadow, .. } = body;
        let round = h / 2.0;
        let hovered = self.hovered.iter().fold(0.0_f32, |most, h| most.max(*h));
        let focus = self.outlined * (1.0 - hovered);
        let bar = [PAD, PAD, w, h];
        let starts: Vec<f32> = self.widths.iter().scan(PAD, |x, w| Some(std::mem::replace(x, *x + w))).collect();
        let mut d = Drawing::new();
        if focus > 0.0 {
            d = outline(d, bar, round, focus, body.outline, body.dark);
        }
        d = face(d, bar, round, pill, Some(edge.mix(pill, focus)));
        for ((x, w), much) in starts.iter().zip(&self.widths).zip(&self.hovered).filter(|(_, much)| **much > 0.0) {
            let by = SHADOW * much;
            d = d.rounded_rect([x + by, PAD - by, *w, h], round, shadow);
            d = face(d, [*x, PAD, *w, h], round, pill, Some(pill.mix(edge, *much)));
        }
        d
    }
}

const _: () = assert!(SHADOW < PAD);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_white_part_slides_to_the_tab_picked_over_several_frames() {
        let mut s = Strip { doing: Doing { part: [0.0, 40.0], ..Default::default() }, ..Default::default() };
        assert!(!s.step(0.0) && s.part == [0.0, 40.0], "it's at its first one at once");
        s.doing.part = [40.0, 60.0];
        let mut shown = Vec::new();
        for i in 0..30 {
            let further = s.step(1.0 + f64::from(i) / 60.0);
            shown.push(s.part);
            if !further {
                break;
            }
        }
        assert!(shown[0][0] > 0.0 && shown[0][0] < 10.0, "{shown:?}");
        assert!(shown.iter().filter(|p| p[0] > 0.0 && p[0] < 40.0).count() >= 7, "{shown:?}");
        assert_eq!(shown.last(), Some(&[40.0, 60.0]));
    }
}
