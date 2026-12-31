//! Tabs, a panel's (Files and Info) and a window's: words on the night, the one shown on a lemon flag. Two drawings, until the user picks
//! (#1324, round 7): the words stand on a cream line and the flag leans across it, the line black where they cross, as a dialog's title crosses
//! its rim; or the flag flies from a pole of its own. Under the pointer is the same flag, faint, as in the list. The keyboard's comet, the
//! buttons', runs round the flag. It's all one drawing, the first tab's, on springs. A choice of a few is [`super::choice`]'s.

use std::cell::Cell;
use std::rc::Rc;

use rune::{BlendMode, Color, El, LineCap, Shape as Drawing, el, row, text};

use kit::{Glide, Ground, Moves, SegmentsData, SegmentsSlot, SegmentsWiring, Shape, Spring, Ui};

use super::backdrop::behind;
use super::focus::{self, Comet};
use super::fonts::face;
use super::palette::{CREAM, INK, LEMON, LEMON_GLOW};
use super::shapes::{Outline, clipped, flat, halo, inflate};
use super::sway::swaying;
use super::text::edged;

/// The room either side of a tab's word, and how high the tab is.
const PAD: f32 = 16.0;
const HIGH: f32 = 30.0;
const SIZE: f32 = 14.0;

const LEAD: Spring = Spring { omega: 26.0, zeta: 0.8 };
const TRAIL: Spring = Spring { omega: 17.0, zeta: 0.8 };
const WAVE: Spring = Spring { omega: 20.0, zeta: 0.6 };
const OUT: Spring = Spring { omega: 19.0, zeta: 0.66 };
const IN: Spring = Spring { omega: 30.0, zeta: 1.0 };
const HOVER: Spring = Spring { omega: 22.0, zeta: 1.0 };
/// How strong the flag under the pointer is, a list row's.
const FAINT: f32 = 0.25;

/// Which drawing: 1 across the line, 2 on a pole.
fn which() -> u8 {
    static WHICH: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    *WHICH.get_or_init(|| std::env::var("JOSE_TABS").ok().and_then(|n| n.parse().ok()).unwrap_or(1))
}

pub fn slot() -> SegmentsSlot {
    SegmentsSlot {
        draw: Rc::new(|ui, s, lead, wiring| if s.tabs { tabs(ui, s, lead, wiring) } else { super::choice::choice(ui, s, wiring) }),
        width: Rc::new(|_, words, small| super::choice::width(words, small)),
    }
}

#[derive(Clone, Default)]
struct Tab {
    /// Its word's left and right.
    word: [f32; 2],
    out: Glide,
    lit: Glide,
    /// How far its flag is out, how quickly it goes there, and how much the pointer lights it.
    at: [f32; 3],
}

/// The flag on its way from tab to tab.
#[derive(Clone, Default)]
struct Flight {
    tabs: Vec<Tab>,
    to: usize,
    over: Option<usize>,
    still: bool,
    left: Glide,
    right: Glide,
    wave: Glide,
    /// Where the flag's word is, how hard its cloth waves, and when.
    at: [f32; 2],
    amp: f32,
    time: f32,
}

fn go(glide: &mut Glide, to: f32, spring: Spring, now: f64, still: bool) -> f32 {
    if still {
        return glide.land(to, now);
    }
    let at = glide.toward(to, spring, now);
    if (at - to).abs() < 0.004 && glide.speed().abs() < 0.04 { glide.land(to, now) } else { at }
}

impl Moves for Flight {
    fn step(&mut self, now: f64) -> bool {
        let Some(word) = self.tabs.get(self.to).map(|tab| tab.word) else { return false };
        let still = self.still;
        let rightward = word[0] >= self.at[0];
        let [l, r] = if rightward { [TRAIL, LEAD] } else { [LEAD, TRAIL] };
        self.at = [go(&mut self.left, word[0], l, now, still), go(&mut self.right, word[1], r, now, still)];
        let behind = if rightward { word[0] - self.at[0] } else { self.at[1] - word[1] };
        self.amp = go(&mut self.wave, (behind.abs() / 40.0).min(1.0), WAVE, now, still);
        self.time = (now % 1000.0) as f32;
        let mut rests = self.left.rests() && self.right.rests() && self.wave.rests();
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            let on = i == self.to;
            let out = go(&mut tab.out, f32::from(u8::from(on)), if on { OUT } else { IN }, now, still);
            let lit = go(&mut tab.lit, f32::from(u8::from(self.over == Some(i) && !on)), HOVER, now, still);
            tab.at = [out, tab.out.speed(), lit.clamp(0.0, 1.0)];
            rests &= tab.out.rests() && tab.lit.rests();
        }
        !rests
    }
}

const BENDS: usize = 16;

/// 1: a sheet that leans across the line the words stand on, its left end cut to a swallowtail.
fn across([l, r]: [f32; 2], amp: f32, time: f32) -> Outline {
    let (l, r, mid) = (l - 13.0, r + 11.0, HIGH / 2.0);
    let wave = |u: f32| 3.0 * amp.clamp(-1.0, 1.0) * (u * 6.5 - time * 26.0).sin() + 0.7 * (u * std::f32::consts::TAU).sin();
    // A long word's leans less, so that its foot stays under the line.
    let steep = (1.9 / ((r - l) / 2.0)).min(0.045);
    let lean = |x: f32| -steep * (x - (l + r) / 2.0);
    let edge = |from: f32, to: f32, y: f32| {
        (0..=BENDS).map(move |i| i as f32 / BENDS as f32).map(move |u| {
            let x = from + (to - from) * u;
            [x, y + lean(x) + wave(u)]
        })
    };
    let notch = [l + 7.0, mid + lean(l) + wave(0.0)];
    edge(l, r, mid - 11.5).chain(edge(l - 1.0, r + 5.0, mid + 14.0).rev()).chain([notch]).collect()
}

/// The line the tabs stand on.
const LINE: [f32; 2] = [24.0, 2.5];

/// 2: a flag flying from its pole at the left, `out` of it, its free end cut to a swallowtail.
const POLE: f32 = 11.0;
fn flown([l, r]: [f32; 2], [out, speed, _]: [f32; 3], time: f32) -> Outline {
    let pole = l - POLE;
    let long = (r + 13.0 - pole) * out.max(0.0);
    let amp = (speed.abs() / 9.0).min(1.0);
    // Held at the pole, the cloth moves the more the further out it is.
    let wave = |u: f32| u * (1.0 * (1.2 + u * 5.2).sin() + 4.0 * amp * (u * 6.0 - time * 24.0).sin());
    let edge = |y: f32| (0..=BENDS).map(move |i| i as f32 / BENDS as f32).map(move |u| [pole + leaned(y) + long * u, y + wave(u)]);
    let notch = [pole + leaned(13.5) + (long - 8.0).max(0.0), 13.5 + wave(1.0)];
    edge(1.5).chain([notch]).chain(edge(25.5).rev()).collect()
}

/// How far the pole and its flag lean at a height.
fn leaned(y: f32) -> f32 {
    0.12 * (HIGH / 2.0 - y)
}

impl Flight {
    /// The flags there are.
    fn flags(&self) -> Vec<Outline> {
        if which() == 1 {
            return vec![across(self.at, self.amp, self.time)];
        }
        self.tabs.iter().filter(|tab| tab.at[0] > 0.05).map(|tab| self.flag(tab, tab.at)).collect()
    }

    fn flag(&self, tab: &Tab, at: [f32; 3]) -> Outline {
        match which() {
            1 => across(tab.word, 0.0, 0.0),
            _ => flown(tab.word, at, self.time),
        }
    }

    fn drawn(&self, wide: f32, comet: f32) -> Drawing {
        let cream = Color::srgb(CREAM);
        let mut shape = Drawing::new();
        for tab in self.tabs.iter().filter(|tab| tab.at[2] > 0.003) {
            shape = shape.fill_gradient(self.flag(tab, [1.0, 0.0, 0.0]), flat(Color::srgb(LEMON).alpha(FAINT * tab.at[2])));
        }
        let flags = self.flags();
        let line = |from: f32, to: f32| vec![[from, LINE[0]], [to, LINE[0]], [to, LINE[0] + LINE[1]], [from, LINE[0] + LINE[1]]];
        if which() == 1 {
            // It gives way to the comet round the flag.
            let [l, r] = [self.at[0] - 6.0 - 15.0 * comet, self.at[1] + 9.0 + 15.0 * comet];
            for [from, to] in [[4.0, l], [r, wide - 4.0]] {
                if to > from {
                    shape = shape.fill_gradient(line(from, to), flat(cream));
                }
            }
        }
        for flag in &flags {
            shape = halo(shape, flag, 5.0, Color::srgb(LEMON_GLOW), 0.3).fill_gradient(flag.clone(), flat(Color::srgb(LEMON)));
        }
        match which() {
            1 => {
                let crossed = clipped(&flags[0], &inflate(&line(-9.0, wide + 9.0), 0.2));
                if crossed.len() >= 3 { shape.fill_gradient(crossed, flat(Color::srgb(INK))) } else { shape }
            }
            // Each pole is up before its flag is out.
            _ => self.tabs.iter().fold(shape, |shape, tab| {
                let up = (tab.at[0] / 0.05).clamp(0.0, 1.0).max(tab.at[2]);
                if up < 0.03 {
                    return shape;
                }
                let at = |y: f32| [tab.word[0] - POLE + leaned(y), y];
                shape.line(at(28.0), at(28.0 - 27.0 * up), 3.0, LineCap::Round, cream)
            }),
        }
    }

    /// The way of the keyboard's comet round the flag, clear of it.
    fn round(&self) -> Outline {
        let Some(tab) = self.tabs.get(self.to) else { return Outline::new() };
        if which() == 1 {
            // Past the swallowtail, not into it.
            let mut flag = across(self.at, self.amp, self.time);
            flag.pop();
            return inflate(&flag, CLEAR);
        }
        // Round the pole too.
        let [l, r] = [tab.word[0] - POLE - 1.5, tab.word[1] + 13.0];
        let corners = [[l, 1.0], [r, 1.0], [r, 28.0], [l, 28.0]].map(|[x, y]| [x + leaned(y), y]);
        inflate(&corners, CLEAR)
    }
}

/// How far from the flag the comet goes: its line is 3 wide.
const CLEAR: f32 = 3.2;

/// A layer over all the tabs that nothing is pressed or read on.
fn layer(wide: f32) -> El {
    el().absolute(0.0, 0.0).size(wide, HIGH).instant_changes().inert().a11y_hidden()
}

fn tabs(ui: &Ui, s: &SegmentsData, lead: Option<El>, wiring: &SegmentsWiring) -> El {
    let font = face(SIZE);
    let widths: Vec<f32> = s.segments.iter().map(|tab| rune::text::advance(&tab.label, font).ceil()).collect();
    let from = |i: usize| widths[..i].iter().map(|w| w + 2.0 * PAD).sum::<f32>() + PAD;
    let wide = from(widths.len()) - PAD;
    let over = Cell::new(None);
    let mut tabs: Vec<El> = (0..widths.len())
        .map(|i| {
            let tab = ui.highlight(s.segments[i].key.clone(), Shape::Tab).selected(i == s.selected).on_select(wiring.pick(i));
            let tab = tab.build(|ui| {
                if ui.within().hovered {
                    over.set(Some(i));
                }
                let unseen = text(s.segments[i].label.clone()).font(font).color(Color::TRANSPARENT).instant_changes();
                row().size(widths[i] + 2.0 * PAD, HIGH).center().child(unseen)
            });
            // Clear of the titles right under a pane's.
            let up = if ui.ground() == Ground::Panel { -1.5 } else { 0.0 };
            wiring.segment(i, tab.no_focus_ring().offset(0.0, up).instant_changes())
        })
        .collect();
    let flight = ui.moves::<Flight>(&format!("{}\u{0}flag", s.key), |f| {
        f.tabs.resize_with(widths.len(), Tab::default);
        for (i, tab) in f.tabs.iter_mut().enumerate() {
            tab.word = [from(i), from(i) + widths[i]];
        }
        (f.to, f.over, f.still) = (s.selected, over.get(), ui.reduced_motion());
    });
    let said = |ink: &dyn Fn(usize) -> Color, night: bool| -> Vec<El> {
        (0..widths.len())
            .map(|i| {
                let word = text(s.segments[i].label.clone()).font(font).color(ink(i)).instant_changes();
                let word = if night { edged(word) } else { word };
                row().absolute(from(i) - PAD, 0.0).size(widths[i] + 2.0 * PAD, HIGH).center().instant_changes().child(word)
            })
            .collect()
    };
    let cream = said(&|i| Color::srgb(if over.get() == Some(i) && i != s.selected { LEMON } else { CREAM }), true);
    let ink = said(&|_| Color::srgb(INK), false);
    let comet: Comet = focus::on(ui, &format!("{}\u{0}focus", s.key), wiring.focused().is_some());
    let (painted, cut, round) = (flight.clone(), flight.clone(), flight);
    let flags = ui.canvas_on_clock(|_| f64::INFINITY, move |_, _, _| painted.borrow().drawn(wide, comet.come));
    let mask = ui.canvas_on_clock(
        |_| f64::INFINITY,
        move |_, _, _| cut.borrow().flags().into_iter().fold(Drawing::new(), |shape, flag| shape.fill_gradient(flag, flat(Color::WHITE))),
    );
    let mask = mask.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).blend_mode(BlendMode::DstIn);
    let ring = comet.shows().then(|| {
        behind(swaying(
            ui,
            || true,
            move |_, t, shape| {
                let way = round.borrow().round();
                focus::run(shape, comet, t, [&way, &way], 0.0, 0.0)
            },
        ))
    });
    let art = layer(wide)
        .paint_order(-1)
        .children(cream)
        .child(layer(wide).child(behind(flags).paint_order(0)))
        .child(layer(wide).layer_isolated(true).children(ink).child(mask))
        .child(layer(wide).children(ring.map(|ring| ring.paint_order(0))));
    if let Some(first) = tabs.first_mut() {
        *first = std::mem::replace(first, el()).child(art);
    }
    let ends = ui.spacing().s5 + ui.spacing().pane_ends;
    wiring.group(row().center_y().px((ends - PAD).max(0.0)).children(lead).children(tabs).key(s.key.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f64 = 1.0 / 60.0;

    fn flight() -> Flight {
        let tab = |l: f32, r: f32| Tab { word: [l, r], ..Tab::default() };
        let mut f = Flight { tabs: vec![tab(16.0, 66.0), tab(98.0, 152.0), tab(184.0, 262.0)], still: true, ..Flight::default() };
        f.step(1.0);
        f.still = false;
        f
    }

    fn run(f: &mut Flight, now: &mut f64, seconds: f64) {
        for _ in 0..(seconds / FRAME).round() as u32 {
            *now += FRAME;
            f.step(*now);
        }
    }

    /// The flag is under the new word by 0.3 s, across a tab too, and rests there; turned back halfway it goes on from where it is.
    #[test]
    fn the_flag_gets_there_rests_and_turns_back_from_where_it_is() {
        let (mut f, mut now) = (flight(), 1.0);
        f.to = 2;
        run(&mut f, &mut now, 0.3);
        assert!((f.at[0] - 184.0).abs() < 8.0 && (f.at[1] - 262.0).abs() < 8.0 && f.tabs[2].at[0] > 0.9, "by 0.3 s at {:?}", f.at);
        run(&mut f, &mut now, 1.5);
        assert!(!f.step(now + FRAME) && f.at == [184.0, 262.0] && f.tabs[0].at[0] == 0.0, "at rest at {:?}", f.at);
        f.to = 0;
        run(&mut f, &mut now, 0.1);
        let was = f.at;
        f.to = 2;
        run(&mut f, &mut now, FRAME);
        assert!((was[0] - f.at[0]).abs() < 25.0 && (was[1] - f.at[1]).abs() < 25.0, "{was:?} to {:?}", f.at);
    }

    /// Under Reduce Motion it's there at once.
    #[test]
    fn under_reduce_motion_the_flag_is_there_at_once() {
        let mut f = flight();
        (f.still, f.to) = (true, 2);
        assert!(!f.step(1.0 + FRAME) && f.at == [184.0, 262.0] && f.tabs[2].at[0] == 1.0 && f.amp == 0.0);
    }
}
