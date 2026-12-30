//! How the controls move, all of it: how long each change takes, how it eases, and the amounts a control is drawn
//! from. They're stepped by the window's poll ([`Ui::moves`]) and drawn as they're painted, so a hover or a press
//! builds the view once, not for each of its frames.

use std::cell::RefCell;
use std::rc::Rc;

use rune::{Color, El, Live, Shape, canvas_with};

use kit::{Moves, Moving, Ui};

/// How long each takes to come and to go, in seconds: the shadow under the pointer, the press onto it, and the
/// keyboard's outline.
pub const SHADOW: [f64; 2] = [0.12, 0.15];
const PRESS: [f64; 2] = [0.10, 0.15];
pub const OUTLINE: [f64; 2] = [0.10, 0.10];
/// How long the white part takes from one place to another.
pub const SLIDE: f64 = 0.16;
/// The handles of the curve every change goes along, as CSS's `cubic-bezier` has them.
const CURVE: [[f32; 2]; 2] = [[0.39, 0.575], [0.565, 1.0]];
/// How far into its time a change is on the first frame it's drawn, so that frame shows it already.
pub const FIRST: f64 = 1.0 / 120.0;

/// How far along [`CURVE`] a change is once `x` of its time has gone: quick off the mark, and slowing all the way to
/// its end.
fn eased(x: f32) -> f32 {
    let [a, b] = CURVE;
    let at = |i: usize, s: f32| 3.0 * (1.0 - s).powi(2) * s * a[i] + 3.0 * (1.0 - s) * s * s * b[i] + s.powi(3);
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..16 {
        let middle = (low + high) / 2.0;
        if at(0, middle) < x { low = middle } else { high = middle }
    }
    at(1, (low + high) / 2.0)
}

/// 0 up to 0 and 1 from 1, eased at both ends.
pub fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// How far a control is moved, across and down, once it's `press`ed that much of the way onto a shadow that's `onto` up
/// and to the right. Rune puts text on whole pixels up and down but not across, so it goes up a Retina screen's pixel
/// at a time: its letters stay where they are on it.
pub fn moved(onto: f32, press: f32) -> [f32; 2] {
    let by = onto * press;
    [by, if press < 1.0 { -(by * 2.0).round() / 2.0 } else { -by }]
}

/// A value on its way to another in a set time. Turned back midway, it goes from where it is.
#[derive(Clone, Copy, Default)]
pub struct Timed {
    at: f32,
    from: f32,
    /// Where to; `None` before its first, which it has at once.
    to: Option<f32>,
    began: f64,
}

impl Timed {
    /// Goes on toward `to`, there in `secs` from when it was first asked; where it is at `now`.
    pub fn toward(&mut self, to: f32, secs: f64, now: f64) -> f32 {
        if self.to.is_none() || secs <= 0.0 {
            *self = Timed { at: to, from: to, to: Some(to), began: now };
            return to;
        }
        if self.to != Some(to) {
            *self = Timed { at: self.at, from: self.at, to: Some(to), began: now - FIRST };
        }
        let x = ((now - self.began) / secs).clamp(0.0, 1.0) as f32;
        self.at = if x < 1.0 { self.from + (to - self.from) * eased(x) } else { to };
        self.at
    }

    /// Goes on toward 1 if it's `on` and 0 if not, in the time it takes to come or to go; at once while things are `still`.
    pub fn amount(&mut self, on: bool, [come, leave]: [f64; 2], still: bool, now: f64) -> f32 {
        let secs = if still {
            0.0
        } else if on {
            come
        } else {
            leave
        };
        self.toward(f32::from(u8::from(on)), secs, now)
    }

    pub fn rests(&self) -> bool {
        self.to.is_none_or(|to| to == self.at)
    }
}

/// What a control is doing, as the view last saw it.
#[derive(Clone, Copy, Default)]
pub struct Doing {
    pub hovered: bool,
    pub pressed: bool,
    /// How many times it was pressed ([`super::capsule::counted`]): a click over between two frames counts.
    pub presses: u32,
    pub focused: bool,
    pub on: bool,
    /// How far up and to the right a press moves it.
    pub onto: f32,
    /// Where its white part starts while it's off and while it's on, how wide it is, and how wide the whole is.
    pub part: [f32; 4],
    /// What a sign with no body of its own ([`Motion::sign`]) is drawn in, at rest and lit.
    pub inks: Option<[Color; 2]>,
    /// Everything is there at once.
    pub still: bool,
}

/// How much of each shows, 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Amounts {
    pub hover: f32,
    pub press: f32,
    pub focus: f32,
    pub on: f32,
}

/// A control's amounts, on their way to what it's doing.
#[derive(Clone)]
pub struct Motion {
    doing: Doing,
    /// A press shows whole however short it was: this one hasn't yet.
    owed: bool,
    counted: u32,
    hover: Timed,
    press: Timed,
    focus: Timed,
    on: Timed,
    pub at: Amounts,
    /// Where its letters are from their place, and its white part's window onto the letters on it.
    letters: Live<[f32; 2]>,
    /// A sign's ink, and where its copy is and whether it shows.
    ink: Live<Color>,
    copy: Live<[f32; 2]>,
    copied: Live<f32>,
    pub window: Window,
}

impl Default for Motion {
    fn default() -> Motion {
        let t = Timed::default;
        Motion {
            doing: Doing::default(),
            owed: false,
            counted: 0,
            hover: t(),
            press: t(),
            focus: t(),
            on: t(),
            at: Amounts::default(),
            letters: Live::new([0.0; 2]),
            ink: Live::new(Color::TRANSPARENT),
            copy: Live::new([0.0; 2]),
            copied: Live::new(0.0),
            window: Window::default(),
        }
    }
}

impl Moves for Motion {
    fn step(&mut self, now: f64) -> bool {
        let d = self.doing;
        self.owed |= d.pressed || self.counted != d.presses;
        self.counted = d.presses;
        let go = |t: &mut Timed, on: bool, secs: [f64; 2]| t.amount(on, secs, d.still, now);
        self.at = Amounts {
            hover: go(&mut self.hover, d.hovered, SHADOW),
            press: go(&mut self.press, d.pressed || self.owed, PRESS),
            focus: go(&mut self.focus, d.focused, OUTLINE),
            on: go(&mut self.on, d.on, [SLIDE; 2]),
        };
        self.owed &= self.at.press < 1.0;
        self.letters.set(moved(d.onto, self.at.press));
        let (lit, onto) = (self.at.hover.max(self.at.press), self.at.press);
        self.copy.set([d.onto * lit, -d.onto * lit]);
        self.copied.set(f32::from(u8::from(self.at.hover > 0.0 && lit > onto)));
        if let Some([rest, bright]) = d.inks {
            self.ink.set(rest.mix(bright, lit));
        }
        let [off, on, wide, whole] = d.part;
        self.window.set([off + (on - off) * self.at.on, wide], whole);
        let there = [&self.hover, &self.press, &self.focus, &self.on].iter().all(|t| t.rests());
        // Shown whole, it has yet to go back.
        !there || (self.at.press > 0.0 && !d.pressed && !self.owed)
    }
}

impl Motion {
    /// `el`, which holds the control's letters or icon, moving with a press.
    pub fn carried(&self, el: El) -> El {
        el.instant_changes().live_offset(&self.letters).pixel_snap_offset(false)
    }

    /// The sign `mark` draws in an ink, by itself, with no body to come out from under: under the pointer it's lit
    /// ([`Doing::inks`]) and a flat copy of it in `shadow` comes out as a body's does, and pressed it goes onto that.
    pub fn sign(&self, mark: impl Fn(Color) -> El, shadow: Color) -> [El; 2] {
        let still = |el: El| el.instant_changes().pixel_snap_offset(false).inert();
        let copy = still(rune::el().absolute(0.0, 0.0).child(mark(shadow)).live_offset(&self.copy).live_opacity(&self.copied));
        let mut sign = mark(self.ink.get());
        sign.children = std::mem::take(&mut sign.children).into_iter().map(|drawn| drawn.live_text_color(&self.ink)).collect();
        [copy, self.carried(sign)]
    }

    /// The motion of the control keyed `key`, which is now `doing`.
    pub fn of(ui: &Ui, key: &str, doing: Doing) -> Rc<RefCell<Moving<Motion>>> {
        let doing = Doing { still: ui.reduced_motion(), ..doing };
        ui.moves::<Motion>(key, |m| m.doing = doing)
    }
}

/// A moving window onto letters that stay where they are: what's under the white part in its own ink. Rune moves a
/// clip but doesn't resize one as it's painted, so it's two as wide as the letters' box: one starts where the window
/// does, and one in it ends where it does.
#[derive(Clone)]
pub struct Window([Live<[f32; 2]>; 3]);

impl Default for Window {
    fn default() -> Window {
        Window(std::array::from_fn(|_| Live::new([0.0; 2])))
    }
}

impl Window {
    /// Opens it from `x`, `w` wide, in a box `whole` wide.
    pub fn set(&self, [x, w]: [f32; 2], whole: f32) {
        for (offset, by) in self.0.iter().zip([x, w - whole, whole - w - x]) {
            offset.set([by, 0.0]);
        }
    }

    /// `letters`, laid out over the whole of a `w` × `h` box, seen only through the window, its ends `round`.
    pub fn onto(&self, letters: El, [w, h]: [f32; 2], round: f32) -> El {
        let [starts, ends, still] = &self.0;
        let layer = |offset, child| {
            rune::el().absolute(0.0, 0.0).size(w, h).instant_changes().live_offset(offset).pixel_snap_offset(false).child(child)
        };
        layer(starts, layer(ends, layer(still, letters)).clip_rounded(round)).clip_rounded(round).inert()
    }
}

/// How far past a control's box its drawing may reach.
pub const PAD: f32 = 12.0;

/// What `draw` makes of `moving` in the box it's put in, drawn again by itself while it's on its way. It's given the
/// box's size, and draws from its top left corner; it may reach [`PAD`] past it, and takes no pointer.
pub fn drawn<T: Moves>(ui: &Ui, moving: &Rc<RefCell<Moving<T>>>, draw: impl Fn(&T, [f32; 2]) -> Shape + 'static) -> El {
    let from = moving.clone();
    let draw = move |[w, h]: [f32; 2]| draw(&from.borrow(), [w - 2.0 * PAD, h - 2.0 * PAD]);
    let further = moving.borrow().on_its_way();
    let drawing = if further {
        let moving = moving.clone();
        let next = move |_| if moving.borrow().on_its_way() { 0.0 } else { f64::INFINITY };
        ui.canvas_on_clock(next, move |size, _, _| draw(size))
    } else {
        canvas_with(move |size, _| draw(size))
    };
    let out = Some(-PAD);
    drawing.pin(out, out, out, out).instant_changes().inert().a11y_hidden()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f64 = 1.0 / 60.0;

    /// The press of each frame from now on, until it rests, as `doing` says for each.
    fn frames(m: &mut Motion, from: f64, doing: impl Fn(usize) -> Doing) -> Vec<f32> {
        let mut shown = Vec::new();
        for i in 0..60 {
            m.doing = doing(i);
            let further = m.step(from + i as f64 * FRAME);
            shown.push(m.at.press);
            // Each lets go by the fourth frame.
            if !further && i > 3 {
                return shown;
            }
        }
        panic!("it never rests: {shown:?}");
    }

    #[test]
    fn a_change_shows_on_its_first_frame_and_on_several_before_its_there() {
        let mut t = Timed::default();
        t.toward(0.0, 0.1, 0.0);
        let shown: Vec<f32> = (0..8).map(|i| t.toward(1.0, 0.1, 5.0 + f64::from(i) * FRAME)).collect();
        assert!(shown[0] > 0.0 && shown[0] < 0.3, "{shown:?}");
        assert!(shown.iter().filter(|x| **x < 1.0).count() >= 5, "{shown:?}");
        assert_eq!(shown.last(), Some(&1.0));
    }

    #[test]
    fn turned_back_midway_it_goes_from_where_it_is() {
        let mut t = Timed::default();
        t.toward(0.0, 0.1, 0.0);
        t.toward(1.0, 0.1, 1.0);
        let midway = t.toward(1.0, 0.1, 1.03);
        let back = t.toward(0.0, 0.16, 1.03 + FRAME);
        assert!(back < midway && midway - back < 0.2, "{midway} then {back}");
    }

    #[test]
    fn a_click_over_between_two_frames_shows_whole_and_goes_back() {
        let mut m = Motion::default();
        m.step(0.0);
        let shown = frames(&mut m, 1.0, |_| Doing { presses: 1, ..Default::default() });
        assert!(shown.contains(&1.0), "{shown:?}");
        assert!(shown.iter().filter(|x| **x > 0.0 && **x < 1.0).count() >= 8, "it comes and goes over frames: {shown:?}");
        assert_eq!(shown.last(), Some(&0.0));
    }

    #[test]
    fn a_press_let_go_early_still_comes_whole() {
        let mut m = Motion::default();
        m.step(0.0);
        let shown = frames(&mut m, 1.0, |i| Doing { pressed: i < 2, presses: u32::from(i >= 2), ..Default::default() });
        assert!(shown.contains(&1.0), "{shown:?}");
        assert_eq!(shown.last(), Some(&0.0));
    }

    #[test]
    fn under_reduce_motion_a_press_is_there_and_gone_at_once() {
        let mut m = Motion::default();
        m.step(0.0);
        let shown = frames(&mut m, 1.0, |i| Doing { pressed: i < 3, still: true, ..Default::default() });
        assert!(shown.iter().all(|x| *x == 0.0 || *x == 1.0), "{shown:?}");
        assert_eq!(shown.last(), Some(&0.0));
    }
}
