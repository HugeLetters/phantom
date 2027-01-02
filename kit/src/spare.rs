//! How much of a frame's time is to spare in a window ([`Spare`]), as the frames before it came to the screen. What's drawn
//! asks for its share by what it is ([`Ui::spare`]) and draws less, or less often. So far only what never stops does
//! ([`Ui::turning`]).

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::Ui;

/// What gives way while there's little to spare. One that's to give way before or after another gets its own part of the same
/// number, in [`Spare::of`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gives {
    /// Motion that never stops, and only decorates: it's drawn less often.
    Endless,
}

/// How much is to spare in a window: all of it until a frame comes late, half as much with each that does, and twice as much
/// again after a while without one: [`SOON`], or up to [`LONG`] if they've been coming late for long. Clones share it: the
/// window's frames are told to one of them as they're drawn and shown, and its state follows another
/// ([`super::Locals::follow_spare`]). Where nothing says when a frame is shown, there's always all of it.
#[derive(Clone, Default)]
pub struct Spare(Rc<Frames>);

#[derive(Default)]
struct Frames {
    /// Those on their way to the screen.
    drawn: RefCell<VecDeque<Drawn>>,
    started: Cell<Option<Instant>>,
    /// How far behind its refresh a frame comes at best, in seconds: on some screens that's never 0.
    best: Cell<Option<f64>>,
    /// One came late since the window last looked.
    late: Cell<bool>,
    /// How many times it was halved, as of `since`; and the window's clock as it last looked.
    halved: Cell<i32>,
    since: Cell<f64>,
    /// When they began to come late, with no [`LONG`] between two.
    began: Cell<f64>,
    now: Cell<f64>,
}

struct Drawn {
    seq: u64,
    /// The refresh it's meant for.
    aims: Instant,
    /// Seconds since the frame before it began.
    after: f64,
    refresh: f64,
}

/// Seconds without a late frame until there's twice as much to spare: as many as frames have been coming late for, in these bounds.
/// An opening's slow first frame is soon over; in a long scroll a try too early would be late again.
const SOON: f64 = 0.3;
const LONG: f64 = 2.0;
/// A sixteenth is the least there's to spare.
const MOST_HALVED: i32 = 4;
/// A frame is late that comes this much of the time since the one before it later than the best do: three quarters of a refresh in
/// a movement, where it's missed. One drawn alone keeps nobody waiting, and has up to [`ALONE`].
const LATE: f64 = 0.75;
const ALONE: f64 = 1.0 / 30.0;
/// How much later the best may come after each second, in seconds: once all frames come a refresh later, none is missed, and that's
/// the best within a tenth of a second.
const FORGETS: f64 = 0.04;
/// More frames than are ever on their way: where nothing says when they're shown, the oldest go.
const ON_THEIR_WAY: usize = 8;

impl Spare {
    /// Frame `seq` was drawn, begun at `started` and meant for the refresh at `aims`, or else for the next one.
    pub fn drawn(&self, seq: u64, started: Instant, aims: Option<Instant>, refresh_hz: Option<f64>) {
        let refresh = 1.0 / refresh_hz.unwrap_or(60.0);
        let before = self.0.started.replace(Some(started));
        let after = before.map_or(ALONE, |before| started.saturating_duration_since(before).as_secs_f64());
        let aims = aims.unwrap_or_else(|| started + Duration::from_secs_f64(refresh));
        let mut drawn = self.0.drawn.borrow_mut();
        if drawn.len() == ON_THEIR_WAY {
            drawn.pop_front();
        }
        drawn.push_back(Drawn { seq, aims, after, refresh });
    }

    /// Frame `seq` was on the screen at `at`; none if it never was.
    pub fn shown(&self, seq: u64, at: Option<Instant>) {
        let mut drawn = self.0.drawn.borrow_mut();
        while drawn.front().is_some_and(|frame| frame.seq < seq) {
            drawn.pop_front();
        }
        let (Some(frame), Some(at)) = (drawn.pop_front_if(|frame| frame.seq == seq), at) else { return };
        let behind = at.saturating_duration_since(frame.aims).as_secs_f64();
        let best = self.0.best.get().map_or(behind, |best| behind.min(best + FORGETS * frame.after.min(1.0)));
        self.0.best.set(Some(best));
        if behind - best > LATE * frame.after.min(ALONE).max(frame.refresh) {
            self.0.late.set(true);
        }
    }

    /// The window looks at `now`, on its clock.
    pub(super) fn poll(&self, now: f64) {
        self.0.now.set(now);
        if self.0.late.take() {
            self.0.halved.set((self.halved() + 1).min(MOST_HALVED));
            if now - self.0.since.replace(now) > LONG {
                self.0.began.set(now);
            }
        }
    }

    fn halved(&self) -> i32 {
        let since = self.0.since.get();
        let quiet = ((self.0.now.get() - since) / (since - self.0.began.get()).clamp(SOON, LONG)) as i32;
        (self.0.halved.get() - quiet).max(0)
    }

    /// What `gives` has of it, 0 to 1.
    pub(super) fn of(&self, gives: Gives) -> f64 {
        match gives {
            Gives::Endless => 0.5_f64.powi(self.halved()),
        }
    }
}

impl Ui {
    /// How much of a frame's time is to spare for what `gives` way, 0 to 1: 1 while every frame comes in time. It's as of this
    /// frame, and asks for no other.
    pub fn spare(&self, gives: Gives) -> f64 {
        self.locals.spare().of(gives)
    }
}

/// Seconds from one picture to the next of what never stops, with `spare` of the time for it: a whole number of its own
/// `picture`s, so that all of them stay on one beat, and no more than [`LONGEST`] unless its own is.
pub(super) fn apart(picture: f64, spare: f64) -> f64 {
    const LONGEST: f64 = 0.4;
    picture * (1.0 / spare).min((LONGEST / picture + 1e-6).floor()).max(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window on a screen of `hz`, whose best frames come `best` seconds after the refresh they're meant for.
    struct Window {
        spare: Spare,
        start: Instant,
        now: f64,
        hz: f64,
        best: f64,
        seq: u64,
    }

    impl Window {
        fn new(hz: f64, best: f64) -> Window {
            Window { spare: Spare::default(), start: Instant::now(), now: 0.0, hz, best, seq: 0 }
        }

        /// `frames` of them `apart`, each `late` seconds later than the best; what's to spare then.
        fn frames(&mut self, frames: usize, apart: f64, late: f64) -> f64 {
            for _ in 0..frames {
                self.now += apart;
                let at = |seconds: f64| self.start + Duration::from_secs_f64(seconds);
                let aims = self.now + 1.0 / self.hz;
                self.spare.drawn(self.seq, at(self.now), Some(at(aims)), Some(self.hz));
                self.spare.shown(self.seq, Some(at(aims + self.best + late)));
                self.seq += 1;
                self.spare.poll(self.now);
            }
            self.spare.of(Gives::Endless)
        }
    }

    /// Of every screen, whether its frames come at the refresh they're meant for or always one later.
    #[test]
    fn there_is_less_to_spare_at_once_after_a_late_frame_and_more_again_soon_unless_it_lasts() {
        for hz in [60.0, 120.0] {
            let refresh = 1.0 / hz;
            let frames = |seconds: f64| (seconds * hz) as usize;
            for best in [0.0, refresh] {
                let mut window = Window::new(hz, best);
                let at = format!("{hz} Hz, {best}");
                assert_eq!(window.frames(frames(4.0), refresh, 0.0), 1.0, "{at}: every frame in time");
                assert_eq!(window.frames(1, refresh, refresh), 0.5, "{at}: one missed");
                assert_eq!(window.frames(frames(0.25), refresh, 0.0), 0.5, "{at}");
                assert_eq!(window.frames(frames(0.1), refresh, 0.0), 1.0, "{at}: one alone is soon over");

                window.frames(frames(3.0), refresh, 0.0);
                for _ in 0..12 {
                    window.frames(frames(0.25), refresh, 0.0);
                    window.frames(1, refresh, refresh);
                }
                assert_eq!(window.spare.of(Gives::Endless), 1.0 / 16.0, "{at}: the least");
                let quiet: Vec<f64> = (0..9).map(|_| window.frames(frames(1.0), refresh, 0.0)).collect();
                assert_eq!(quiet[0], 1.0 / 16.0, "{at}: they came late for long");
                assert!(quiet.windows(2).all(|two| two[1] == two[0] || two[1] == 2.0 * two[0]), "{at}: {quiet:?}");
                assert_eq!(quiet[8], 1.0, "{at}: {quiet:?}");
            }
        }
    }

    /// A background's pictures a refresh late are no sign of a busy machine: the graphics chip runs slowly at rest.
    #[test]
    fn a_frame_drawn_alone_is_late_only_if_it_comes_much_later() {
        let mut window = Window::new(60.0, 0.0);
        window.frames(20, 1.0 / 15.0, 0.0);
        assert_eq!(window.frames(1, 1.0 / 15.0, 1.0 / 60.0), 1.0);
        window.frames(20, 1.0 / 15.0, 0.0);
        assert_eq!(window.frames(1, 1.0 / 15.0, 2.0 / 60.0), 0.5, "another app holds the graphics chip");
    }

    /// After a movement's slow first frame the others may all come a refresh later, and none is missed. So they do on
    /// another screen the window is dragged to.
    #[test]
    fn frames_that_all_come_as_late_are_soon_in_time() {
        let mut window = Window::new(60.0, 0.0);
        window.frames(180, 1.0 / 60.0, 0.0);
        window.best = 1.0 / 60.0;
        assert!(window.frames(6, 1.0 / 60.0, 0.0) < 1.0);
        assert_eq!(window.frames(90, 1.0 / 60.0, 0.0), 1.0);
    }

    #[test]
    fn a_frame_that_nothing_says_was_shown_is_not_late() {
        let window = Window::new(60.0, 0.0);
        for seq in 0..100 {
            window.spare.drawn(seq, window.start, None, None);
        }
        assert_eq!(window.spare.0.drawn.borrow().len(), ON_THEIR_WAY);
        window.spare.shown(98, None);
        window.spare.shown(99, Some(window.start + Duration::from_millis(17)));
        window.spare.poll(1.0);
        assert_eq!(window.spare.of(Gives::Endless), 1.0);
        assert!(window.spare.0.drawn.borrow().is_empty());
    }

    #[test]
    fn pictures_stay_on_one_beat_and_two_and_a_half_a_second_is_the_least() {
        for hz in [30.0, 20.0, 15.0, 20.0 / 3.0] {
            let own = 1.0 / hz;
            assert_eq!(apart(own, 1.0), own, "never more often than its own rate");
            for halved in 1..=MOST_HALVED {
                let picture = apart(own, 0.5_f64.powi(halved));
                let steps = picture / own;
                assert!((steps - steps.round()).abs() < 1e-9 && steps >= 2.0 && picture < 0.4 + 1e-9, "{hz}: {picture}");
            }
        }
        assert_eq!(apart(1.0, 0.5), 1.0);
    }
}
