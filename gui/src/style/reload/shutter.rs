//! The shutter, the style's one effect on lettering (#12): letters turn from filled to outlined and back. Slanted stripes run
//! through them and leave them outlined, and one edge fills them again. The numbers come from a
//! text's size and width by one rule, the same in every place.
//!
//! What shutters stays the real text, or the real drawing: a shader on it finds the line inside its edge (`shutter.wgsl`). The
//! window is woken when a shutter begins and drawn again while one runs, with no view built. While what never stops
//! stands still ([`Ui::runs`]), and under a modal, letters stay filled; only a modal's first shutter is played while the look saves
//! power, as a part of its opening.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::LazyLock;

use rune::{El, ElementShader, Live, ShaderSpec, ShaderUniforms, Shape, canvas_with, row};

use kit::Ui;

static SHADER: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::new(include_str!("shutter.wgsl")));

/// How far the stripes and the edge lean, across for each point down: 35 degrees.
const LEAN: f32 = 0.700_207_5;
/// How long the stripes take, how long what they leave stands, and how long the edge takes, in seconds.
const STRIPES: f64 = 1.035;
const STANDS: f64 = 0.495;
const BACK: f64 = 0.27;
/// The window's clock is cut in slots, each long enough for one shutter.
const SLOT: f64 = 2.4;
/// How long letters that come have been there before they shutter, in a page and in a modal.
const FIRST: f64 = 0.5;
const FIRST_IN_MODAL: f64 = 1.0;
/// How tall Inter Tight's capitals are, of its size.
pub const CAPITALS: f32 = 0.7275;

/// The stripes, front to back, that have changed and that haven't yet, in the capitals' heights; what's before the last
/// four is as [`MORE`]. `shutter.wgsl` has the same.
const LAST: [[f32; 2]; 4] = [[0.69, 0.56], [0.65, 0.54], [0.58, 0.42], [0.38, 0.15]];
const MORE: [f32; 2] = [0.67, 0.55];

/// When something shutters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// In a page: in one slot of `every`, the one `at` slots past the first.
    Page { every: u32, at: u32 },
    /// In a modal: a second after it opened, then once in `every` slots.
    Modal { every: u32 },
}

/// A train of stripes: how many, and the capitals' height by which they're as long as they are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Train {
    pub stripes: u32,
    pub unit: f32,
}

impl Train {
    /// The stripes for a text `wide`: more the wider it is, and together exactly as long as it.
    pub fn through(wide: f32) -> Train {
        let stripes = (wide.max(0.0).sqrt() / 2.8).round().clamp(4.0, 8.0) as u32;
        Train { stripes, unit: wide / Train { stripes, unit: 1.0 }.long() }
    }

    fn long(self) -> f32 {
        let more = self.stripes.saturating_sub(LAST.len() as u32) as f32;
        self.unit * (more * (MORE[0] + MORE[1]) + LAST.iter().flatten().sum::<f32>())
    }
}

/// What a shutter goes through: from `left` to `right` along the line `top`, and how much `high` it is, in points; the
/// stripes, and how thick the outline is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub high: f32,
    pub train: Train,
    pub line: f32,
}

/// How thick the outline of letters is whose capitals are so tall, in points.
pub fn line(capitals: f32) -> f32 {
    0.8 + 0.006 * capitals
}

impl Place {
    /// Of one line of capitals of `size`, `wide`, in the middle of a line `high`.
    fn of_line(size: f32, wide: f32, high: f32) -> Place {
        let top = high / 2.0 - CAPITALS * size / 2.0;
        Place { left: 0.0, right: wide, top, high: 0.94 * size, train: Train::through(wide), line: line(CAPITALS * size) }
    }
}

/// How far a shutter is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Rests,
    /// The stripes, 0 to 1 of their way.
    Stripes(f32),
    Stands,
    /// The edge, 0 to 1 of its way.
    Back(f32),
}

/// A frame this much early is the one meant.
const EARLY: f64 = 1e-4;

/// The last shutter whose time has come, or the first one there is.
struct Turn {
    began: f64,
    /// Seconds from one to the next.
    round: f64,
    /// What began before this isn't played: the letters had only just come.
    no_sooner: f64,
}

impl Turn {
    /// Of what was first drawn at `shown`, at `now`.
    fn of(when: When, shown: f64, now: f64) -> Turn {
        let (from, every, no_sooner) = match when {
            When::Page { every, at } => (f64::from(at) * SLOT, every, shown + FIRST),
            When::Modal { every } => (shown + FIRST_IN_MODAL, every, shown),
        };
        let round = f64::from(every) * SLOT;
        Turn { began: from + ((now + EARLY - from) / round).floor().max(0.0) * round, round, no_sooner }
    }
}

/// How far the shutter of what was first drawn at `shown` is at `now`, and in how long that changes.
fn phase(when: When, shown: f64, now: f64) -> (Phase, f64) {
    let Turn { began, round, no_sooner } = Turn::of(when, shown, now);
    let sooner = began < no_sooner;
    let u = now + EARLY - began;
    if u < 0.0 || sooner {
        let behind = ((no_sooner - began) / round).ceil().max(0.0);
        return (Phase::Rests, (began + behind * round - now).max(0.0));
    }
    let of = |from: f64, long: f64| ((u - from) / long).clamp(0.0, 1.0) as f32;
    if u < STRIPES {
        (Phase::Stripes(of(0.0, STRIPES)), 0.0)
    } else if u < STRIPES + STANDS {
        (Phase::Stands, STRIPES + STANDS - u)
    } else if u < STRIPES + STANDS + BACK {
        (Phase::Back(of(STRIPES + STANDS, BACK)), 0.0)
    } else {
        (Phase::Rests, began + round - now)
    }
}

/// Shutters that aren't to begin: while what never stops stands still, and the rest of the one whose time came meanwhile. One
/// that has begun runs to its end, so nothing jumps as it's held or let go.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Held {
    /// Since when.
    since: Option<f64>,
    /// When the one began that was held as it was last let go.
    skips: Option<f64>,
}

impl Held {
    /// `holds` from `now` on, or no more, what shutters `when` and was first drawn at `shown`.
    fn told(&mut self, holds: bool, when: When, shown: f64, now: f64) {
        match self.since {
            None if holds => self.since = Some(now),
            Some(_) if !holds => {
                let began = Turn::of(when, shown, now).began;
                self.skips = self.keeps(when, shown, began).then_some(began);
                self.since = None;
            }
            _ => {}
        }
    }

    /// Whether the shutter that `began` then isn't played. A modal's first is a part of its opening, which a person set off: it
    /// always is.
    fn keeps(&self, when: When, shown: f64, began: f64) -> bool {
        !is_the_first(when, shown, began) && (self.since.is_some_and(|since| began >= since) || self.skips == Some(began))
    }

    /// [`phase`], but for what's held: that rests, and asks for no frame while it is.
    fn phase(&self, when: When, shown: f64, now: f64) -> (Phase, f64) {
        let turn = Turn::of(when, shown, now);
        if self.keeps(when, shown, turn.began) {
            return (Phase::Rests, if self.since.is_some() { f64::INFINITY } else { turn.began + turn.round - now });
        }
        let (phase, next) = phase(when, shown, now);
        let comes = is_the_first(when, shown, turn.began) && now + EARLY < turn.began;
        (phase, if phase == Phase::Rests && self.since.is_some() && !comes { f64::INFINITY } else { next })
    }
}

fn is_the_first(when: When, shown: f64, began: f64) -> bool {
    matches!(when, When::Modal { .. }) && began <= shown + FIRST_IN_MODAL
}
/// The game's train speeds up about four times on its way.
fn run(u: f32) -> f32 {
    0.4 * u + 0.6 * u * u
}

/// Where the train's front is, and past what edge it has all changed, `phase` of the way through `place`.
fn edges(phase: Phase, place: &Place) -> [f32; 2] {
    const FAR: f32 = 1e5;
    let (from, to) = (place.left, place.right + LEAN * place.high);
    match phase {
        Phase::Rests => [-FAR, -FAR],
        Phase::Stripes(u) => [from + (to - from + place.train.long()) * run(u), -FAR],
        Phase::Stands => [FAR, -FAR],
        Phase::Back(u) => [FAR, from + (to - from) * run(u)],
    }
}

/// Whether letters can be anything but filled. While the look saves power the shutter that has begun still ends ([`Held`]); under
/// Reduce Motion and behind another app they're filled at once.
fn shutters(ui: &Ui) -> bool {
    ui.runs() || (ui.still() && !ui.reduced_motion())
}

/// How many modals are over the page as the view was last built.
#[derive(Clone, Default)]
struct Over(Rc<Cell<u32>>);

fn over(ui: &Ui) -> Rc<Cell<u32>> {
    ui.local::<Over>("shutter\u{0}modals").borrow().0.clone()
}

/// A modal is drawn over what the view has so far, which stands still from now on; `leaves` once it's on its way out.
pub fn under_a_modal(ui: &Ui, leaves: bool) {
    let over = over(ui);
    over.set(over.get() + u32::from(!leaves));
}

/// What's kept of something that shutters: when it was first drawn, and what its shader is told.
#[derive(Clone)]
struct Told {
    shown: Rc<Cell<Option<f64>>>,
    held: Rc<Cell<Held>>,
    train: Live<[f32; 4]>,
    line: Live<[f32; 2]>,
}

impl Default for Told {
    fn default() -> Told {
        Told { shown: Rc::default(), held: Rc::default(), train: Live::new([-1e5, -1e5, 0.0, 0.0]), line: Live::new([0.0; 2]) }
    }
}

impl Told {
    fn tell(&self, phase: Phase, place: &Place) {
        let [front, edge] = edges(phase, place);
        self.train.set([front, edge, place.train.unit, place.train.stripes as f32]);
        self.line.set([place.top, place.line]);
    }

    fn shader(&self, hollow: bool) -> ElementShader {
        let told = ShaderUniforms::new().live_vec4(&self.train).live_vec2(&self.line).f32(f32::from(u8::from(hollow)));
        ElementShader::new(&*SHADER).uniforms(told)
    }

    /// What says how far the shutter is, each time it's painted: it draws nothing, and is as large as what it's put in.
    fn teller(&self, ui: &Ui, when: When, place: impl Fn([f32; 2]) -> Place + 'static) -> El {
        let whole = Some(0.0);
        let now = ui.clocks()[1];
        let mut held = self.held.get();
        held.told(!ui.runs(), when, self.shown.get().unwrap_or(now), now);
        self.held.set(held);
        let teller = if shutters(ui) {
            let over = over(ui);
            if let When::Page { .. } = when {
                over.set(0);
            }
            let (own, told) = (over.get(), self.clone());
            let shown = self.shown.clone();
            let still = move || over.get() != own;
            let stands = still.clone();
            let next = move |now| if stands() { f64::INFINITY } else { held.phase(when, shown.get().unwrap_or(now), now).1 };
            ui.canvas_on_clock(next, move |size, now, shape| {
                let shown = told.shown.get().unwrap_or(now);
                told.shown.set(Some(shown));
                told.tell(if still() { Phase::Rests } else { held.phase(when, shown, now).0 }, &place(size));
                shape
            })
        } else {
            let told = self.clone();
            canvas_with(move |size, _| {
                told.tell(Phase::Rests, &place(size));
                Shape::new()
            })
        };
        teller.pin(whole, whole, whole, whole).inert().a11y_hidden()
    }
}

/// `words`, one line of capitals `size` large and `wide` when none of it is cut, which shutter `when`; `key` is theirs.
pub fn letters(ui: &Ui, key: &str, when: When, words: El, size: f32, wide: f32) -> El {
    let told = ui.local::<Told>(key).borrow().clone();
    let teller = told.teller(ui, when, move |[w, h]| Place::of_line(size, wide.min(w), h));
    let words = words.min_w(0.0).shrink();
    row().min_w(0.0).shrink().child(teller).child(if shutters(ui) { words.shader(told.shader(false)) } else { words })
}

/// `mark`, a drawing in one ink as large as what it's put in, which rests as an outline and is filled as it shutters.
pub fn hollow(ui: &Ui, key: &str, when: When, mark: El, place: impl Fn([f32; 2]) -> Place + 'static) -> [El; 2] {
    let told = ui.local::<Told>(key).borrow().clone();
    [told.teller(ui, when, place), mark.shader(told.shader(true))]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_loop_in_the_shader_ends() {
        crate::style::tests::every_loop_ends(include_str!("shutter.wgsl"), 3, 16);
    }

    /// Four stripes for a short word, eight for a long name, as long as the text.
    #[test]
    fn a_wider_text_has_more_stripes_and_they_are_as_long_as_it() {
        for (wide, stripes) in [(60.0, 4), (126.0, 4), (165.0, 5), (375.0, 7), (430.0, 7), (560.0, 8), (2000.0, 8)] {
            let train = Train::through(wide);
            assert_eq!(train.stripes, stripes, "{wide}");
            assert!((train.long() - wide).abs() < 1e-2, "{wide}: {}", train.long());
        }
        assert!((line(20.0) - 0.92).abs() < 1e-6);
    }

    #[test]
    fn it_goes_through_the_stripes_stands_and_goes_back_then_sleeps_until_the_next() {
        let when = When::Page { every: 6, at: 0 };
        let start = 6.0 * SLOT;
        let at = |now: f64| phase(when, 0.0, now);
        assert_eq!(at(3.0).0, Phase::Rests);
        assert!((at(3.0).1 - (start - 3.0)).abs() < 1e-6);
        assert!(matches!(at(start), (Phase::Stripes(u), 0.0) if u < 0.01));
        assert!(matches!(at(start + 1.0), (Phase::Stripes(u), 0.0) if u > 0.9));
        assert_eq!(at(start + 1.2).0, Phase::Stands);
        assert!((at(start + 1.2).1 - 0.33).abs() < 1e-3, "it asks for no frame until the edge sets off");
        assert!(matches!(at(start + 1.65), (Phase::Back(_), 0.0)));
        assert_eq!(at(start + 1.81).0, Phase::Rests);
        assert!((at(start + 1.81).1 - (6.0 * SLOT - 1.81)).abs() < 1e-6);
        // Woken when it said, it has begun.
        assert!(matches!(at(3.0 + at(3.0).1).0, Phase::Stripes(_)));
    }

    /// Held in the middle of one, it goes to its end and no further; let go in the middle of the next, that one is left out.
    #[test]
    fn held_or_let_go_midway_nothing_jumps() {
        let when = When::Page { every: 3, at: 0 };
        let round = 3.0 * SLOT;
        for hold_at in [0.0, 0.3, 1.2, 1.7, 2.0].map(|u| 2.0 * round + u + 1e-3) {
            for let_go_at in [0.2, 0.5, 2.5, 7.0, 7.5, 8.0, 8.8, 9.0].map(|u| hold_at + u) {
                let mut held = Held::default();
                let began = |now: f64| Turn::of(when, 0.0, now).began;
                let mut was = Phase::Rests;
                let mut played = Vec::new();
                for i in 0..(5.0 * round * 60.0) as u32 {
                    let now = round + f64::from(i) / 60.0;
                    held.told((hold_at..let_go_at).contains(&now), when, 0.0, now);
                    let (is, next) = held.phase(when, 0.0, now);
                    let goes_on = match (was, is) {
                        (Phase::Rests, Phase::Rests) | (Phase::Stands, Phase::Stands) => true,
                        (Phase::Rests, Phase::Stripes(u)) => u < 0.05,
                        (Phase::Stripes(a), Phase::Stripes(b)) | (Phase::Back(a), Phase::Back(b)) => a < b,
                        (Phase::Stripes(_), Phase::Stands) | (Phase::Stands, Phase::Back(_)) | (Phase::Back(_), Phase::Rests) => true,
                        _ => false,
                    };
                    assert!(goes_on, "held {hold_at} to {let_go_at}, at {now}: {was:?} then {is:?}");
                    if was == Phase::Rests && is != Phase::Rests {
                        played.push(began(now));
                    }
                    assert!(is != Phase::Rests || held.since.is_none() || next == f64::INFINITY, "at rest it asks for nothing");
                    was = is;
                }
                assert!(played.iter().all(|began| !(hold_at..let_go_at).contains(began)), "{hold_at} to {let_go_at}: {played:?}");
                assert!(played.len() >= 3, "it goes on afterwards: {played:?}");
            }
        }
    }

    /// The first of a modal's is played though the others are held.
    #[test]
    fn a_modals_first_is_played_while_the_rest_are_held() {
        let when = When::Modal { every: 2 };
        let mut held = Held::default();
        held.told(true, when, 5.0, 5.0);
        assert!((held.phase(when, 5.0, 5.2).1 - 0.8).abs() < 1e-6, "it waits for it");
        assert!(matches!(held.phase(when, 5.0, 6.2).0, Phase::Stripes(_)));
        assert_eq!(held.phase(when, 5.0, 8.0), (Phase::Rests, f64::INFINITY));
        assert_eq!(held.phase(when, 5.0, 10.9), (Phase::Rests, f64::INFINITY));
    }
    /// Letters that come in the middle of their own slot are filled, and wait for the next.
    #[test]
    fn what_has_just_come_is_filled() {
        let when = When::Page { every: 3, at: 0 };
        for shown in [0.0, 0.6, 7.0, 7.2, 7.9] {
            let (first, wait) = phase(when, shown, shown);
            assert_eq!(first, Phase::Rests, "{shown}");
            assert!(wait >= FIRST - 1e-3, "{shown}: {wait}");
            assert!(matches!(phase(when, shown, shown + wait).0, Phase::Stripes(_)), "{shown}");
        }
        let modal = When::Modal { every: 2 };
        assert_eq!(phase(modal, 5.0, 5.5).0, Phase::Rests);
        assert!((phase(modal, 5.0, 5.5).1 - 0.5).abs() < 1e-6);
        for at in [6.0, 10.8, 15.6] {
            assert!(matches!(phase(modal, 5.0, at).0, Phase::Stripes(_)), "{at}");
        }
    }

    #[test]
    fn the_front_only_goes_on_and_covers_all_of_it() {
        let place = Place::of_line(28.0, 400.0, 22.0);
        let fronts: Vec<f32> = (0..=20).map(|i| edges(Phase::Stripes(i as f32 / 20.0), &place)[0]).collect();
        assert!(fronts.is_sorted(), "{fronts:?}");
        assert_eq!(fronts[0], 0.0);
        // The last stripe is past the far corner as they end.
        assert!(fronts[20] - place.train.long() >= 400.0, "{fronts:?}");
    }
}
