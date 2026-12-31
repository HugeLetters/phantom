//! A panel's tabs, Files and Info: a glowing lemon line under the one shown, a star at its end. Picking another slides the line there, stretched
//! as a comet is on its way, the star turning. The line is the shown tab's own, drawn from where it was, so it's right whatever
//! stands before the tabs. A window's tabs are the parent's, and a choice is
//! [`super::choice`]'s.

use std::rc::Rc;

use rune::{Color, El, LineCap, Shape as Drawing, canvas_with, el, row, text};

use kit::{Glide, Ground, Moves, SegmentsData, SegmentsSlot, SegmentsWiring, Shape, Spring, Ui};

use super::backdrop::behind;
use super::fonts::face;
use super::palette::{LEMON, LEMON_GLOW, PALE_LEMON, SHEEN};
use super::shapes::star;
use super::text::edged;

const SLIDE: Spring = Spring { omega: 15.0, zeta: 0.72 };
/// The room under a tab's word, where its line lies.
pub const UNDER: f32 = 7.0;
/// From the bar's foot up to the line's middle.
const UP: f32 = 2.5;

pub fn slot(parent: &SegmentsSlot) -> SegmentsSlot {
    let draw = parent.draw.clone();
    SegmentsSlot {
        draw: Rc::new(move |ui, s, lead, wiring| match s.tabs {
            false => super::choice::choice(ui, s, wiring),
            true if ui.ground() == Ground::Panel => tabs(ui, s, lead, wiring),
            true => draw(ui, s, lead, wiring),
        }),
        width: Rc::new(|_, words, small| super::choice::width(words, small)),
    }
}

/// The line's two ends, from the first tab's left.
#[derive(Clone, Default)]
struct Line {
    to: [f32; 2],
    still: bool,
    left: Glide,
    long: Glide,
    at: [f32; 2],
    speed: f32,
}

impl Moves for Line {
    fn step(&mut self, now: f64) -> bool {
        let go = |g: &mut Glide, to: f32| if self.still { g.land(to, now) } else { g.toward(to, SLIDE, now) };
        let [left, long] = self.to;
        self.at = [go(&mut self.left, left), go(&mut self.long, long)];
        self.speed = self.left.speed();
        !(self.left.rests() && self.long.rests())
    }
}

/// The line where it is now, in the box of the shown tab, `from` points from the first.
fn drawn(line: &Line, from: f32, h: f32, shape: Drawing) -> Drawing {
    let ([at, long], y) = (line.at, h - UP);
    let pull = (line.speed.abs() * 0.012).min(6.0);
    let (left, right) = (at - from - 3.0 - 0.4 * pull, at - from + long + 5.0 + 0.4 * pull);
    let shape = (1..=4).rev().fold(shape, |shape, k| {
        shape.line([left, y], [right, y], 3.0 + 2.4 * k as f32, LineCap::Round, Color::srgb(LEMON_GLOW).alpha(0.16))
    });
    let turn = at / 60.0 * std::f32::consts::TAU;
    shape.line([left, y], [right, y], 3.0, LineCap::Round, Color::srgb(LEMON)).fill(star([right, y], 6.0, turn), Color::srgb(SHEEN))
}

fn tabs(ui: &Ui, s: &SegmentsData, lead: Option<El>, wiring: &SegmentsWiring) -> El {
    let (font, gap) = (face(14.0), ui.spacing().tabs_gap);
    let widths: Vec<f32> = s.segments.iter().map(|tab| rune::text::measure(&tab.label, &[], font, None).0).collect();
    let from = |i: usize| widths[..i].iter().map(|w| w + gap).sum::<f32>();
    let line = widths.get(s.selected).map(|long| {
        let to = [from(s.selected), *long];
        let line = ui.moves::<Line>(&format!("{}\u{0}line", s.key), |line| (line.to, line.still) = (to, ui.reduced_motion()));
        let on_its_way = line.borrow().on_its_way();
        behind(if on_its_way {
            ui.canvas_on_clock(|_| f64::INFINITY, move |[_, h], _, shape| drawn(&line.borrow(), to[0], h, shape))
        } else {
            canvas_with(move |[_, h], _| drawn(&line.borrow(), to[0], h, Drawing::new()))
        })
    });
    let mut line = line;
    let tabs: Vec<El> = (0..s.segments.len())
        .map(|i| {
            let on = i == s.selected;
            let ink = if on { Color::srgb(LEMON) } else { ui.tokens().c.text_base };
            let word = edged(text(s.segments[i].label.clone()).font(font).color(ink)).group_color(Color::srgb(LEMON));
            let tab = ui.highlight(s.segments[i].key.clone(), Shape::Tab).selected(on).on_select(wiring.pick(i)).build(|_| word);
            let tab = tab.children(if on { line.take() } else { None });
            wiring.segment(i, tab.focus_ring(2.0, 1.0, ui.tokens().c.border_focus))
        })
        .collect();
    let rule = el().key("rule").pin(Some(0.0), None, Some(0.0), Some(0.0)).h(1.0).fill(Color::srgb(PALE_LEMON).alpha(0.22));
    wiring
        .group(row().px(ui.spacing().s5 + ui.spacing().pane_ends).gap(gap).child(rule).children(lead).children(tabs).key(s.key.to_owned()))
}
