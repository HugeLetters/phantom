//! A choice of a few values, side by side: they share a track of dark glass, and the chosen one lies on a lemon flag, the list's. Picking
//! another whips the flag over to it in about 0.4 s: its leading end leaps, the cloth stretches behind with a wave running through it,
//! and the swallowtail cracks as it catches up. It's on springs, so a press halfway turns it round from where it is. Under the pointer on
//! another word it leans toward it.
//!
//! Each word is dark on the lemon and cream off it, divided at its edge as it goes: the words are drawn in cream, the flag over them, and
//! over that the words again in ink, masked to the flag. No view is built for a frame of it: the flag and the mask are painted from the
//! window's clock.

use std::cell::Cell;

use rune::{BlendMode, Color, El, LineCap, Shape as Drawing, canvas_with, el, row, text};

use kit::wiring::Flags;
use kit::{FIELD_HEIGHT, Glide, HighlightData, HighlightWiring, Moves, SegmentsData, SegmentsWiring, Shape, Spring, Ui};

use super::backdrop::behind;
use super::button::amounts;
use super::fonts::face;
use super::palette::{CREAM, INK, LEMON, LEMON_GLOW, PALE_LEMON, SHEEN, SMOKE};
use super::shapes::{Outline, halo, moved, rounded};

const PAD: f32 = 13.0;
/// How far the flag's swallowtail is cut in, and its point stands out.
const NOTCH: f32 = 6.0;
const POINT: f32 = 5.0;
/// How far it reaches toward a word under the pointer.
const REACH: f32 = 6.0;

const LEAD: Spring = Spring { omega: 22.0, zeta: 0.66 };
const TRAIL: Spring = Spring { omega: 11.0, zeta: 0.58 };
const WAVE: Spring = Spring { omega: 18.0, zeta: 0.5 };
const CRACK: Spring = Spring { omega: 36.0, zeta: 0.45 };
const TURN: Spring = Spring { omega: 30.0, zeta: 0.9 };
const LEAN: Spring = Spring { omega: 22.0, zeta: 0.5 };

fn sizes(small: bool) -> (f32, f32) {
    if small { (FIELD_HEIGHT, 12.0) } else { (28.0, 13.5) }
}

pub fn width(words: &[&str], small: bool) -> f32 {
    let widest = words.iter().map(|w| rune::text::advance(w, face(sizes(small).1))).fold(0.0, f32::max).ceil();
    words.len() as f32 * (widest + 2.0 * PAD)
}

/// The flag on its way. Places are points from the track's left.
#[derive(Clone, Default)]
struct Flight {
    /// A segment's width and the track's height.
    w: f32,
    h: f32,
    still: bool,
    /// The chosen segment, and the one under the pointer.
    to: usize,
    over: Option<usize>,
    /// Where each end is, as if its segment's left.
    lead: Glide,
    trail: Glide,
    /// How hard the wave runs, the swallowtail's crack, and which way it flies.
    wave: Glide,
    crack: Glide,
    turn: Glide,
    /// How far it leans to the word under the pointer.
    lean: Glide,
    flying: bool,
    at: Pose,
}

/// What's painted now.
#[derive(Clone, Copy, Default)]
struct Pose {
    lead: f32,
    trail: f32,
    wave: f32,
    crack: f32,
    turn: f32,
    lean: f32,
    time: f32,
}

impl Flight {
    /// A new view: `to` is chosen and the pointer is over `over`.
    fn go(&mut self, to: usize, over: Option<usize>, now: f64) {
        let over = over.filter(|i| *i != to);
        let noticed = self.over != over && over.is_some() && self.to == to;
        (self.to, self.over) = (to, over);
        if noticed {
            // A ripple as it takes notice.
            self.wave = Glide::going(self.at.wave, 9.0, now);
        }
    }

    fn whip(&mut self, now: f64) {
        let goal = self.to as f32 * self.w;
        self.at.lead = go(&mut self.lead, goal, LEAD, now);
        self.at.trail = go(&mut self.trail, goal, TRAIL, now);
        let far = (goal - self.at.trail).abs() > 4.0;
        if std::mem::replace(&mut self.flying, far) && !far {
            self.crack = Glide::going(self.at.crack, 46.0, now);
        }
        let stretch = ((self.at.lead - self.at.trail).abs() / (0.4 * self.w)).min(1.0);
        self.at.wave = go(&mut self.wave, stretch, WAVE, now);
        self.at.crack = go(&mut self.crack, 0.0, CRACK, now);
        let way = if (goal - self.at.trail).abs() > 8.0 { (goal - self.at.trail).signum() } else { 0.0 };
        self.at.turn = go(&mut self.turn, way, TURN, now);
        // Toward the word under the pointer.
        let reach = self.over.map_or(0.0, |i| if i > self.to { REACH } else { -REACH });
        self.at.lean = go(&mut self.lean, reach, LEAN, now);
    }

    /// There at once, leaning nowhere.
    fn land(&mut self, now: f64) {
        let x = self.to as f32 * self.w;
        for glide in [&mut self.lead, &mut self.trail] {
            glide.land(x, now);
        }
        for glide in [&mut self.wave, &mut self.crack, &mut self.turn, &mut self.lean] {
            glide.land(0.0, now);
        }
        self.flying = false;
        self.at = Pose { lead: x, trail: x, ..Pose::default() };
    }

    fn rests(&self) -> bool {
        [&self.lead, &self.trail, &self.wave, &self.crack, &self.turn, &self.lean].iter().all(|g| g.rests())
    }

    /// The flag's outline.
    fn cloth(&self) -> Outline {
        let (p, w, h) = (self.at, self.w, self.h);
        let mid = h / 2.0;
        let toward = |end: f32| p.lean * if (p.lean > 0.0) == (end > 0.0) { 1.0 } else { 0.25 };
        let (from, to) = (p.lead.min(p.trail), p.lead.max(p.trail));
        let (left, right) = (from - 1.0 + toward(-1.0), to + w - 3.0 + toward(1.0));
        let back = (-p.turn).clamp(0.0, 1.0);
        let fore = p.turn.clamp(0.0, 1.0);
        // How deep each end is cut: flying, the one behind is a swallowtail and the one ahead a point.
        let ends = [
            NOTCH + 5.0 * fore - (NOTCH + POINT) * back + 9.0 * p.crack * (1.0 - back),
            POINT + 2.0 * fore - (POINT + NOTCH + 3.0) * back - 9.0 * p.crack * back,
        ];
        let amp = p.wave.abs().min(1.2);
        let rightward = p.turn >= 0.0;
        let wave = move |u: f32| {
            // It runs from the leading end to the other, and grows on its way.
            let behind = if rightward { 1.0 - u } else { u };
            let ripple = 4.4 * amp.min(1.0) * (0.3 + 0.7 * behind) * (behind * 7.6 - p.time * 26.0).sin();
            ripple - 3.4 * amp.min(1.0) * (u * std::f32::consts::PI).sin()
        };
        let flare = 4.0 * p.crack * if back > 0.5 { -1.0 } else { 1.0 };
        // Pulled, it's thinner where it's stretched most.
        let pinch = 0.16 * amp.min(1.0);
        let thin = move |[x, y]: [f32; 2]| {
            let u = ((x - left) / (right - left)).clamp(0.0, 1.0);
            [x, y + (mid - y) * pinch * (u * std::f32::consts::PI).sin()]
        };
        flag(left, right, h, ends, wave, flare).into_iter().map(thin).collect()
    }

    /// The flag's glow, the flag, and the streak of light it carries past its word.
    fn drawn(&self) -> Drawing {
        let cloth = self.cloth();
        let shape = halo(Drawing::new(), &cloth, 6.0, Color::srgb(LEMON_GLOW), 0.32).fill(cloth, Color::srgb(LEMON));
        let (p, h) = (self.at, self.h);
        let shows = 1.0 - p.wave.abs().min(1.0);
        if shows < 0.01 {
            return shape;
        }
        let x = p.lead.max(p.trail) + self.w - 3.0 + p.lean.max(0.0);
        let streak = vec![[x - 5.0, 1.5], [x, 1.5], [x - 3.5, h - 1.5], [x - 8.5, h - 1.5]];
        shape.fill(streak, Color::srgb(SHEEN).alpha(0.8 * shows))
    }
}

impl Moves for Flight {
    fn step(&mut self, now: f64) -> bool {
        if self.still {
            self.land(now);
        } else {
            self.whip(now);
            self.at.time = (now % 1000.0) as f32;
        }
        !self.rests()
    }
}

/// Goes on toward `to`; too close to it to be seen, and all but still, it's there, so a spring's long last crawl asks for no frames.
fn go(glide: &mut Glide, to: f32, spring: Spring, now: f64) -> f32 {
    let at = glide.toward(to, spring, now);
    if (at - to).abs() < 0.05 && glide.speed().abs() < 0.5 { glide.land(to, now) } else { at }
}

/// The flag from `left` to `right` over a track `h` tall, its ends cut in or out by `ends`, its cloth moved down by `wave` at each place
/// along it, and its corners flared by `flare`: the left end's if positive, the right's if negative.
fn flag(left: f32, right: f32, h: f32, [a, b]: [f32; 2], wave: impl Fn(f32) -> f32, flare: f32) -> Outline {
    const BENDS: usize = 24;
    let along = |i: usize| i as f32 / BENDS as f32;
    let [fl, fr] = [flare.max(0.0), (-flare).max(0.0)];
    let wide = |u: f32| fl * (1.0 - u * 6.0).max(0.0) + fr * (u * 6.0 - 5.0).max(0.0);
    let x = |u: f32| left + (right - left) * u;
    let droop = |u: f32| 0.7 * (u * std::f32::consts::TAU).sin();
    let top = (0..=BENDS).map(|i| [x(along(i)), -2.6 + droop(along(i)) + wave(along(i)) - wide(along(i))]);
    let foot = (0..=BENDS).rev().map(|i| [x(along(i)), h + 2.3 + droop(along(i)) + wave(along(i)) + wide(along(i))]);
    top.chain([[right + b, h * 0.5 + wave(1.0)]]).chain(foot).chain([[left + a, h * 0.5 + wave(0.0)]]).collect()
}

fn track(n: usize, [w, h]: [f32; 2]) -> Drawing {
    let frame = rounded(w * n as f32, h, 4.0);
    let shape = Drawing::new().fill(frame.clone(), Color::srgb(SMOKE).alpha(0.8));
    shape.stroke_with(frame, true, 1.3, LineCap::Round, Color::srgb(PALE_LEMON).alpha(0.6))
}

/// A layer over the whole choice that nothing is pressed or read on.
fn layer() -> El {
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).instant_changes().inert().a11y_hidden()
}

fn word(words: &str, font: f32, ink: Color, x: f32, [w, h]: [f32; 2]) -> El {
    let said = text(words.to_owned()).font(face(font)).color(ink).instant_changes();
    row().absolute(x, 0.0).size(w, h).center().instant_changes().child(said)
}

pub fn choice(ui: &Ui, s: &SegmentsData, wiring: &SegmentsWiring) -> El {
    let words: Vec<&str> = s.segments.iter().map(|s| s.label.as_str()).collect();
    let (n, (h, size)) = (words.len().max(1), sizes(s.small));
    let whole = width(&words, s.small);
    let each = whole / n as f32;
    let over = Cell::new(None);
    let segments: Vec<El> = (0..words.len())
        .map(|i| {
            let built = ui.highlight(format!("{}\u{0}{}", s.key, s.segments[i].key), Shape::Segment).index(i).selected(i == s.selected);
            let built = built.takes_focus().on_select(wiring.pick(i)).build(|ui| {
                if ui.within().hovered {
                    over.set(Some(i));
                }
                let unseen = text(words[i].to_owned()).font(face(size)).color(Color::TRANSPARENT).instant_changes();
                wiring.segment(i, row().w(each).h(h).center().radius(4.0).child(unseen).focus_ring(2.0, 3.0, ui.tokens().c.border_focus))
            });
            wiring.ordered(i, built)
        })
        .collect();
    let now = ui.clocks()[0];
    let flight = ui.moves::<Flight>(s.key, |f| {
        (f.w, f.h, f.still) = (each, h, ui.reduced_motion());
        f.go(s.selected, over.get(), now);
    });
    let said = |ink: &dyn Fn(usize) -> u32| -> Vec<El> {
        (0..words.len()).map(|i| word(words[i], size, Color::srgb(ink(i)), i as f32 * each, [each, h])).collect()
    };
    let cream = said(&|i| if over.get() == Some(i) && i != s.selected { LEMON } else { CREAM });
    let (painted, cut) = (flight.clone(), flight.clone());
    let lemon = ui.canvas_on_clock(|_| f64::INFINITY, move |_, _, _| painted.borrow().drawn());
    let mask = ui.canvas_on_clock(|_| f64::INFINITY, move |_, _, _| Drawing::new().fill(cut.borrow().cloth(), Color::WHITE));
    let mask = mask.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).blend_mode(BlendMode::DstIn);
    let art = layer()
        .paint_order(-1)
        .child(behind(canvas_with(move |_, _| track(n, [each, h]))))
        .children(cream)
        .child(layer().child(behind(lemon).paint_order(0)))
        .child(layer().layer_isolated(true).children(said(&|_| INK)).child(mask));
    let group = wiring.group(row().w(whole).h(h).child(art).children(segments));
    if s.small { group.key(s.key.to_owned()) } else { wiring.hand_over(group) }
}

/// One segment's own part, over what its choice draws: under the pointer a wash of lemon.
pub fn segment(ui: &Ui, d: &HighlightData, content: El, wiring: &HighlightWiring) -> El {
    let f = d.flags;
    let a = amounts(ui, d.key, Flags { hovered: f.hovered && !f.selected && !f.off, ..Flags::default() });
    let over = a.over.min(1.0);
    let wash = canvas_with(move |[w, h], _| {
        if over <= 0.003 {
            return Drawing::new();
        }
        let pane = moved(&rounded(w - 6.0, h - 6.0, 3.0), 3.0, 3.0);
        Drawing::new().fill(pane, Color::srgb(LEMON).alpha(0.16 * over))
    });
    wiring.attach(content.child(behind(wash)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f64 = 1.0 / 60.0;

    fn flight() -> (Flight, f64) {
        let mut f = Flight { w: 50.0, h: 28.0, ..Flight::default() };
        f.go(0, None, 1.0);
        f.step(1.0);
        (f, 1.0)
    }

    fn run(f: &mut Flight, now: &mut f64, seconds: f64) {
        for _ in 0..(seconds / FRAME).round() as u32 {
            *now += FRAME;
            f.step(*now);
        }
    }

    /// Where the lemon reaches from and to.
    fn lemon(f: &Flight) -> [f32; 2] {
        f.cloth().iter().fold([f32::MAX, f32::MIN], |[a, b], [x, _]| [a.min(*x), b.max(*x)])
    }

    /// Whether the lemon lies under the middle of segment `i`'s word.
    fn under(f: &Flight, i: usize) -> bool {
        let (x, [a, b]) = ((i as f32 + 0.5) * f.w, lemon(f));
        a < x - 10.0 && b > x + 10.0
    }

    /// The new word is on the lemon by 0.3 s, across three segments too, and there it rests, asking for no more frames.
    #[test]
    fn it_gets_there_and_rests() {
        for to in [1, 3] {
            let (mut f, mut now) = flight();
            f.go(to, None, now);
            run(&mut f, &mut now, 0.3);
            assert!(under(&f, to), "not there by 0.3 s: {to}");
            run(&mut f, &mut now, 1.2);
            assert!(!f.step(now + FRAME), "still going: {to}");
            assert!(under(&f, to) && !under(&f, 0), "not on {to}: {:?}", lemon(&f));
        }
    }

    /// Turned back halfway it goes on from where it is, with no jump.
    #[test]
    fn it_turns_back_from_where_it_is() {
        let (mut f, mut now) = flight();
        f.go(3, None, now);
        run(&mut f, &mut now, 0.1);
        let was = lemon(&f);
        f.go(0, None, now);
        run(&mut f, &mut now, FRAME);
        let is = lemon(&f);
        assert!((was[0] - is[0]).abs() < 30.0 && (was[1] - is[1]).abs() < 30.0, "{was:?} to {is:?}");
        run(&mut f, &mut now, 1.5);
        assert!(f.rests() && under(&f, 0));
    }

    /// Under the pointer on another word it leans that way; under Reduce Motion it's there at once and leans not at all.
    #[test]
    fn it_leans_toward_the_pointer() {
        let (mut f, mut now) = flight();
        f.go(0, Some(1), now);
        run(&mut f, &mut now, 0.6);
        assert!((f.at.lean - REACH).abs() < 0.1);
        f.still = true;
        f.go(2, Some(1), now);
        assert!(!f.step(now) && under(&f, 2) && f.at.lean == 0.0);
    }
}
