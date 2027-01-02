//! The details pane's title bar and the strip along the pane's top, on their way in and out. The bar slides in from the
//! window's side with the edge behind it a little later, and the strip shoots out from under its end; as the pane closes
//! both pull back. `design/persona3/SPEC.md` has its times.
//!
//! No view is built for the way in: what moves is bound to this all along. The way out is the window's exit
//! ([`Ui::with_exit`]), whose pictures have these same bindings. With Reduce Motion the pane is there and gone at once.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::{El, Live};

use super::divider;
use super::motion::smooth;
use super::plunge::OVER;
use kit::{Amount, Moves, Moving, Ui};

/// When each sets off as the pane opens, and how long it takes, in seconds: the bar, the edge behind it, the name's place
/// and how clear it is, and the strip.
const BAR: [f64; 2] = [0.06, 0.26];
const EDGE: [f64; 2] = [0.13, 0.29];
const NAME: [f64; 2] = [0.10, 0.24];
const CLEARS: [f64; 2] = [0.13, 0.12];
const STRIP: [f64; 2] = [0.2, 0.22];
/// How far past the window's side the title bar goes, and how far left of its place its name comes from.
const PAST: f32 = 48.0;
const NAME_FROM: f32 = 22.0;
/// How far under the title bar the strip starts.
const UNDER: f32 = 30.0;
/// The room the name has on either side before the bar's end cuts it: its letters lean out of their box.
const LEAN: f32 = 12.0;

/// The local states of the title bar, of what's asked of the way, and of the way.
const TITLE: &str = "details\u{0}title bar";
const ASKED: &str = "details\u{0}asked";
const WAY: &str = "details\u{0}way";

/// Where the title bar ends, if there is one: across at its top, and down, in the pane's points.
pub type End = Option<[f32; 2]>;

/// Where the title bar ends at rest. As last laid out, and until the pane that opens has been, as reckoned from its name:
/// a layout is known only after its first frame is painted.
#[derive(Clone)]
pub struct Title {
    laid_out: Rc<Cell<End>>,
    reckoned: Rc<Cell<End>>,
    /// How wide the window is, and where the grip over the pane is, clear of this ([`divider::placed`]): how far right of
    /// its middle, and how much of its length it has.
    window: Rc<Cell<f32>>,
    grip: Live<[f32; 2]>,
    long: Live<f32>,
}

impl Default for Title {
    fn default() -> Title {
        Title { laid_out: Rc::default(), reckoned: Rc::default(), window: Rc::default(), grip: Live::new([0.0; 2]), long: Live::new(1.0) }
    }
}

impl Title {
    pub fn of(ui: &Ui) -> Title {
        ui.local::<Title>(TITLE).borrow().clone()
    }

    pub fn ends(&self, across: f32, down: f32) {
        self.laid_out.set(Some([across, down]));
        self.puts_grip();
    }

    pub fn reckon(&self, across: f32, down: f32) {
        self.reckoned.set(Some([across, down]));
        self.puts_grip();
    }

    /// The grip's place in a window this wide, which goes with the title bar.
    pub fn grip(&self, window: f32) -> (Live<[f32; 2]>, Live<f32>) {
        self.window.set(window);
        self.puts_grip();
        (self.grip.clone(), self.long.clone())
    }

    fn puts_grip(&self) {
        let end = self.end().map_or(0.0, |[across, _]| across);
        let [aside, long] = divider::placed(self.window.get(), end);
        self.grip.set([aside, 0.0]);
        self.long.set(long / divider::SIZE[0]);
    }

    pub fn end(&self) -> End {
        self.laid_out.get().or(self.reckoned.get())
    }
}

/// What the views ask of the way. [`Ui::moves`] goes a frame again for each that asks in it, so each says all of it.
#[derive(Clone, Default)]
struct Asked {
    title: Title,
    /// Which opening it is, counted from 1; 0 for a pane that was there from the start.
    opening: u32,
    /// How far gone the pane is, 0 to 1.
    gone: Rc<Cell<f32>>,
}

#[derive(Clone, Default)]
pub struct Way {
    asked: Asked,
    /// The opening it's in, the frame that was asked for in (it has its room from the next one), and when it began.
    opening: u32,
    first: Option<f64>,
    began: Option<f64>,
    /// How long ago that is, in seconds.
    since: f64,
    pulled: Pulled,
}

/// Where what's in the title bar is from its place.
#[derive(Clone)]
struct Pulled {
    bar: Live<[f32; 2]>,
    edge: Live<[f32; 2]>,
    name: Live<[f32; 2]>,
    shows: Live<f32>,
}

impl Default for Pulled {
    fn default() -> Pulled {
        let still = || Live::new([0.0; 2]);
        Pulled { bar: still(), edge: still(), name: still(), shows: Live::new(1.0) }
    }
}

/// Quick off the mark, and slowing all the way to its end.
fn eased(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

impl Way {
    /// How long the pane has been opening; for ever, for one that was there.
    pub fn since(&self) -> f64 {
        if self.opening == 0 { f64::INFINITY } else { self.since }
    }

    pub fn end(&self) -> End {
        self.asked.title.end()
    }

    fn across(&self) -> f32 {
        self.end().map_or(0.0, |[across, _]| across)
    }

    /// How far along something is that sets off `at` and `takes` so long.
    fn along(&self, [at, takes]: [f64; 2]) -> f32 {
        ((self.since() - at) / takes).clamp(0.0, 1.0) as f32
    }

    /// How far left of its place the bar is, and the edge behind it. Closed as it still came, it goes on from there.
    pub fn off(&self) -> [f32; 2] {
        let far = self.across() + PAST;
        [(BAR, 1.0), (EDGE, 1.3)].map(|(comes, ahead)| far * (1.0 - eased(self.along(comes))).max(eased(self.asked.gone.get() * ahead)))
    }

    /// From where to where the strip is, along the top of a pane `w` wide; `None` before it sets off. It comes back to
    /// where the title bar ended, and goes on after the bar.
    pub fn strip(&self, w: f32) -> Option<[f32; 2]> {
        let (out, gone, end) = (self.along(STRIP), self.asked.gone.get(), self.across().min(w));
        if out <= 0.0 {
            return None;
        }
        // Settled, it goes on under the title bar, for when a name typed over takes that away.
        let from = if out < 1.0 || gone > 0.0 { (end - UNDER - self.off()[0]).max(0.0) } else { 0.0 };
        let back = end + (w - end) * eased(out).min(1.0 - eased(gone * 2.2));
        let after = smooth((gone - 0.35) / 0.4);
        Some([from, (back - (back - from) * after).max(from)])
    }
}

impl Moves for Way {
    fn step(&mut self, now: f64) -> bool {
        if self.opening != self.asked.opening {
            (self.opening, self.first, self.began, self.since) = (self.asked.opening, None, None, 0.0);
        }
        let opens = self.opening > 0;
        if opens && now > *self.first.get_or_insert(now) {
            self.since = now - *self.began.get_or_insert(now);
        }
        let ([bar, edge], gone) = (self.off(), self.asked.gone.get());
        self.pulled.bar.set([-bar, 0.0]);
        self.pulled.edge.set([-edge, 0.0]);
        // The name all but stays, fading, and the bar's end cuts it.
        self.pulled.name.set([bar - NAME_FROM * (1.0 - eased(self.along(NAME))) - 60.0 * gone, 0.0]);
        self.pulled.shows.set(smooth(self.along(CLEARS)).min((1.0 - 3.0 * gone).max(0.0)));
        opens && self.since < OVER || gone > 0.0
    }
}

/// The way of the main window's pane, as it was last asked for.
pub fn of(ui: &Ui) -> Rc<RefCell<Moving<Way>>> {
    let asked = ui.local::<Asked>(ASKED).borrow().clone();
    ui.moves::<Way>(WAY, |way| way.asked = Asked { title: Title::of(ui), ..asked })
}

/// The pane opens: it all comes.
pub fn opens(ui: &Ui) {
    Title::of(ui).laid_out.set(None);
    let asked = ui.local::<Asked>(ASKED);
    let mut asked = asked.borrow_mut();
    (asked.opening, asked.gone) = (asked.opening + 1, Rc::default());
}

/// Everything is in its place at once.
pub fn is_there(ui: &Ui) {
    *ui.local::<Asked>(ASKED).borrow_mut() = Asked::default();
}

/// The pane is `gone` this far, 0 to 1, and all follows that.
pub fn is_gone(ui: &Ui, gone: &Amount) {
    let gone = {
        let asked = ui.local::<Asked>(ASKED);
        let asked = asked.borrow();
        let at = asked.gone.clone();
        gone.follow(move |gone| at.set(gone));
        asked.clone()
    };
    // The title's own state may be another pane's by now.
    ui.moves::<Way>(WAY, |way| way.asked = Asked { title: way.asked.title.clone(), ..gone });
}

/// The title bar's `edge` and `bar`, on their way.
pub fn pulled_bar(ui: &Ui, edge: El, bar: El) -> [El; 2] {
    let way = of(ui);
    let Pulled { bar: by, edge: later, .. } = &way.borrow().pulled;
    [(edge, later), (bar, by)].map(|(el, by)| el.live_offset(by).pixel_snap_offset(false))
}

/// The name on the title bar, seen as far as the bar goes.
pub fn pulled_name(ui: &Ui, name: El) -> El {
    let way = of(ui);
    let Pulled { bar, name: back, shows, .. } = &way.borrow().pulled;
    let name = rune::row().min_w(0.0).shrink().live_offset(back).pixel_snap_offset(false).live_opacity(shows).child(name);
    let seen = rune::row().min_w(0.0).shrink().px(LEAN).mx(-LEAN).clip_x();
    seen.live_offset(bar).pixel_snap_offset(false).child(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn way(opening: u32) -> Way {
        let title = Title::default();
        title.reckon(592.0, 36.0);
        Way { asked: Asked { title, opening, ..Default::default() }, ..Default::default() }
    }

    #[test]
    fn the_strip_goes_in_after_the_title_bar_and_only_ever_back() {
        let mut way = way(0);
        let mut last = [0.0, 960.0];
        for i in 0..=40 {
            way.asked.gone.set(i as f32 / 40.0);
            way.step(f64::from(i) / 120.0);
            let [from, to] = way.strip(960.0).expect("a strip");
            assert!(to <= last[1] + 0.01 && from <= to, "{i}: {from} to {to} after {last:?}");
            last = [from, to];
        }
        assert_eq!(last, [0.0, 0.0]);
    }

    #[test]
    fn the_bar_slides_in_then_the_strip_goes_out_and_both_rest() {
        let mut way = way(1);
        let (mut bar, mut strip) = (f32::MAX, 0.0);
        let mut frames = 0;
        while way.step(5.0 + f64::from(frames) / 60.0) {
            let off = way.off()[0];
            assert!(off <= bar, "{frames}: {off} after {bar}");
            bar = off;
            if let Some([_, to]) = way.strip(960.0) {
                assert!(to >= strip && off < 100.0, "{frames}: the strip to {to} after {strip}, the bar {off} off");
                strip = to;
            }
            frames += 1;
        }
        assert_eq!((way.off(), way.strip(960.0)), ([0.0; 2], Some([0.0, 960.0])));
        assert!((30..36).contains(&frames), "{frames}");
    }

    /// Closed midway in, nothing jumps: the bar goes on back from where it is, and the strip no further out.
    #[test]
    fn closed_as_it_comes_it_goes_back_from_there() {
        for frames in [2, 8, 14, 20] {
            let mut way = way(1);
            (0..frames).for_each(|i| assert!(way.step(f64::from(i) / 60.0)));
            let (mut off, mut strip) = (way.off()[0], way.strip(960.0).map_or(960.0, |[_, to]| to));
            for i in 1..=20 {
                way.asked.gone.set(i as f32 / 20.0);
                way.step(f64::from(frames + i) / 60.0);
                let now = way.off()[0];
                assert!(now > off - 260.0, "{frames}, {i}: from {off} to {now}");
                let to = way.strip(960.0).map_or(strip, |[_, to]| to);
                assert!(to <= strip.max(960.0), "{frames}, {i}");
                (off, strip) = (now, to);
            }
            assert_eq!(off, 592.0 + PAST, "{frames}: gone");
        }
    }
}
