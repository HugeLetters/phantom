//! What the app tells ([SPEC: Notices](../../../../../design/persona5/SPEC.md#notices)): the status bar's newest notice, and the note under a field whose
//! text is refused. Three prototypes, each in a file of its own:
//!
//! 1. [`comet`]: a comet cuts the tape open; the night shows through, and its trail stays under the words;
//! 2. [`ribbon`]: the tape turns over, and the notice is on its night-blue back;
//! 3. [`stars`]: the tape falls apart into stars, which gather under the words and round the count.
//!
//! In each the notice isn't laid on the tape: the tape makes room for it. Here is what they share: how a notice comes, gives way
//! to a newer one and goes ([`Bar`]), the tape round it, and the signs. The whole status bar is drawn from its backdrop, which finds
//! the notice among what's in the bar.

mod comet;
mod ribbon;
mod stars;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::{Color, El, LineCap, Live, Shape, canvas_with, el, icon, row, text};

use kit::{After, BackdropData, ButtonData, Emphasis, Glide, Ground, Icon, Moves, Moving, Spring, Ui, natural_width};

use super::backdrop::behind;
use super::fonts::{face, figures};
use super::palette::{CREAM, ERROR, INK, LEMON, LEMON_GLOW, SMOKE, TAPE};
use super::shapes::{Outline, circle, ease, flat, glow, noise, soft, star, wave};
use super::sway::swaying;

/// Which prototype is drawn.
pub fn idea() -> u8 {
    static IDEA: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    *IDEA.get_or_init(|| std::env::var("JOSE_NOTICE").ok().and_then(|which| which.parse().ok()).unwrap_or(1))
}

/// How many seconds a notice takes to come, to give way to a newer one, and to go.
const COMES: f32 = 0.95;
const TURNS: f32 = 0.7;
const GOES: f32 = 0.42;
/// How long a refused note takes to come, and to go ([`kit::Backdrop::exit`]).
const NOTE: f32 = 0.7;

const WIDENS: Spring = Spring { omega: 17.0, zeta: 0.86 };
const HOVER: Spring = Spring { omega: 20.0, zeta: 0.62 };

/// The tape's height, and how far in from the window's sides it is.
const TAPE_H: f32 = 26.0;
const TAPE_IN: f32 = 13.0;
/// How far past the bar's words the drawing reaches, up and down, and to the window's sides.
const OVER: f32 = 26.0;
const SIDES: f32 = 30.0;
/// The room before a notice for the tape's end: the connection's words are close.
const BEFORE: f32 = 8.0;
/// The words' padding in the notice, from the kit's row.
const PAD: f32 = 6.0;

/// Night-blue glass.
const GLASS: u32 = 0x0a1c5e;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum Kind {
    #[default]
    Receipt,
    Info,
    Warning,
    Error,
}

/// What the notice's own parts leave for the bar's backdrop: its sign and its button are drawn before it.
#[derive(Default)]
struct Told {
    kind: Kind,
    /// An error is among the notices.
    bad: bool,
    count: String,
    /// How far the pointer's effect has come, and a press's.
    over: f32,
    held: f32,
}

/// The notice shown.
#[derive(Clone, Default, PartialEq)]
struct Seen {
    says: String,
    count: String,
    kind: Kind,
    bad: bool,
    /// Where it starts and ends, from the window's left side.
    span: [f32; 2],
}

/// What's bound to the notice's words.
#[derive(Clone)]
struct Lives {
    words: Live<f32>,
    ghost: Live<f32>,
    /// Where the end of the notice is, from where it's going to.
    slide: Live<[f32; 2]>,
    /// The count and ›, by the star they're on.
    count: Live<f32>,
}

impl Default for Lives {
    fn default() -> Lives {
        Lives { words: Live::new(1.0), ghost: Live::new(0.001), slide: Live::new([0.0; 2]), count: Live::new(1.0) }
    }
}

/// The bar's notice: there or not, and since when.
#[derive(Clone, Default)]
struct Bar {
    is_shown: bool,
    seen: Seen,
    /// When it came to an empty bar, when the newest came, and when the last one went.
    opened: f64,
    newest: f64,
    went: Option<f64>,
    ever: bool,
    is_still: bool,
    end: Glide,
    now: f64,
    at_end: f32,
    lives: Lives,
}

impl Bar {
    fn show(&mut self, seen: Option<Seen>, now: f64) {
        match seen {
            Some(seen) => {
                if !self.is_shown {
                    (self.is_shown, self.opened, self.newest, self.went, self.ever) = (true, now, now, None, true);
                    self.end = Glide::default();
                } else if seen.says != self.seen.says || seen.count != self.seen.count {
                    self.newest = now;
                }
                self.seen = seen;
            }
            None if self.is_shown => (self.is_shown, self.went) = (false, Some(now)),
            None => {}
        }
    }

    fn since(&self, then: f64) -> f32 {
        if self.is_still { 99.0 } else { (self.now - then) as f32 }
    }

    /// How far gone it is: 1 once the tape is whole.
    fn gone(&self) -> f32 {
        match self.went {
            _ if !self.ever => 1.0,
            Some(went) => (self.since(went) / GOES).clamp(0.0, 1.0),
            None => 0.0,
        }
    }
}

impl Moves for Bar {
    fn step(&mut self, now: f64) -> bool {
        self.now = now;
        let to = self.seen.span[1];
        self.at_end = if self.is_still { self.end.land(to, now) } else { self.end.toward(to, WIDENS, now) };
        let [open, newest, gone] = [self.since(self.opened), self.since(self.newest), self.gone()];
        let turned = self.newest > self.opened;
        let words = match idea() {
            _ if turned => ease(0.08, 0.26, newest),
            3 => ease(0.2, 0.42, open) * (1.0 - ease(0.0, 0.3, gone)),
            // Not before the tape has opened: they'd show through it.
            2 => ease(0.02, 0.12, open) * (1.0 - ease(0.15, 0.6, gone)),
            _ => ease(0.14, 0.24, open) * (1.0 - ease(0.15, 0.6, gone)),
        };
        let count = match idea() {
            1 if !turned => ease(comet::LANDS - 0.03, comet::LANDS + 0.05, open),
            2 if !turned => ease(0.3, 0.42, open),
            3 if !turned => ease(0.42, 0.56, open),
            _ => 1.0,
        };
        let there = if gone >= 1.0 { 0.0 } else { 1.0 };
        // Never quite 0: Rune takes what's at 0 as hidden, and the focus would miss it.
        self.lives.words.set((words * there).clamp(0.001, 1.0));
        self.lives.count.set((count * there * (1.0 - ease(0.0, 0.25, gone))).clamp(0.001, 1.0));
        self.lives.ghost.set((1.0 - ease(0.0, 0.1, newest)).clamp(0.001, 1.0));
        self.lives.slide.set([self.at_end - to, 0.0]);
        let going = self.is_shown && (open < COMES || newest < TURNS);
        !self.is_still && (going || (self.ever && gone < 1.0) || !self.end.rests())
    }
}

/// The words of the last notice, and of the one it took the place of.
#[derive(Default)]
struct Kept {
    says: String,
    words: Option<[Option<El>; 2]>,
    from: f32,
    before: Option<([Option<El>; 2], f32)>,
    whole: Option<El>,
}

/// The tape's own time, whichever draws it: the drawing of the bare tape, or the one with a notice in it. Each goes on from where the
/// other left it, so that the tape never leaps.
#[derive(Default)]
struct Sway {
    last: Cell<f64>,
    noticed: Cell<bool>,
    off: Cell<f64>,
}

impl Sway {
    fn on(&self, noticed: bool, own: f64) -> f64 {
        if self.noticed.replace(noticed) != noticed {
            self.off.set(self.last.get() - own);
        }
        self.last.set(own + self.off.get());
        self.last.get()
    }
}

/// The tape with nothing in it. It sways alone, with what else never stops in the window.
fn bare(ui: &Ui, sway: Rc<RefCell<Sway>>) -> El {
    /// Seconds once through its loop, a whole number of its waves, and from one picture to the next, the sky's.
    const LOOP: f64 = 40.0 * std::f64::consts::TAU / 1.3;
    const PICTURE: f64 = 1.0 / 30.0;
    ui.turning("foot-flag", el(), [LOOP, PICTURE], move |at, _| {
        // The tape is another in each picture.
        let t = sway.borrow().on(false, f64::from(at.get()) * LOOP);
        canvas_with(move |[w, h], _| taped(Shape::new(), Stage::empty(w, h, t).whole())).w_full().h_full()
    })
}

const BAR: &str = "jose-notice";

/// The status bar: the tape, and the notice in it.
pub fn bar(ui: &Ui, mut panel: El) -> El {
    let told = std::mem::take(&mut *ui.local::<Told>(BAR).borrow_mut());
    let Some(line) = find_mut(&mut panel, "status") else { return panel };
    let gap = ui.spacing().s4;
    let at = line.children.iter().position(|child| child.key_ref() == Some("notices-trigger"));
    let from = SIDES + line.children.iter().take(at.unwrap_or(0)).map(|child| natural_width(child) + gap).sum::<f32>();
    let kept = ui.local::<Kept>(BAR);
    let mut kept = kept.borrow_mut();
    let seen = at.map(|at| {
        let notice = &line.children[at];
        let says = find(notice, "notice-text").and_then(El::label_ref).unwrap_or_default().to_owned();
        let kind = told.kind;
        Seen { says, count: told.count, kind, bad: told.bad, span: [from + BEFORE, from + BEFORE + natural_width(notice)] }
    });
    let now = ui.clocks()[0];
    let moving = ui.moves::<Bar>(BAR, |bar| {
        bar.is_still = ui.reduced_motion();
        bar.show(seen.clone(), now);
    });
    let lives = moving.borrow().lives.clone();
    let mut ghosts: Vec<El> = Vec::new();
    match (at, &seen) {
        (Some(at), Some(seen)) => {
            let notice = std::mem::replace(&mut line.children[at], el());
            let words = [sign_of(&notice), find(&notice, "notice-text").cloned()];
            if kept.says != seen.says {
                let was = kept.words.take().filter(|_| kept.whole.is_some());
                kept.before = was.map(|was| (was, kept.from));
            }
            (kept.says, kept.from) = (seen.says.clone(), from);
            kept.words = Some(words);
            let notice = lit(notice, &lives).ml(BEFORE);
            kept.whole = Some(notice.clone());
            line.children[at] = notice;
            if let Some(([sign, words], from)) = kept.before.clone().filter(|_| moving.borrow().on_its_way()) {
                let ghost = row().gap(ui.spacing().s3).center_y().h(20.0).children(sign).children(words.map(cream));
                ghosts.push(ghost.key("jose-was").live_opacity(&lives.ghost).pin(Some(from + BEFORE + PAD - SIDES), Some(0.0), None, None));
            }
        }
        _ => {
            // On its way out it's a picture of what it was.
            if moving.borrow().gone() < 1.0
                && let Some(whole) = kept.whole.clone()
            {
                ghosts.push(row().key("jose-went").h(20.0).center_y().child(whole).pin(Some(kept.from - SIDES), Some(0.0), None, None));
            } else {
                *kept = Kept::default();
            }
        }
    }
    let sway = ui.local::<Sway>(BAR);
    if at.is_none() && moving.borrow().gone() >= 1.0 {
        // On the panel itself: Rune draws again only what `child` has told its parents of.
        return panel.child(behind(bare(ui, sway)));
    }
    let layer = |over: bool| {
        let (moving, over_it, sway) = (moving.clone(), [told.over, told.held], sway.clone());
        let drawing = swaying(ui, || true, move |size, t, shape| draw(&moving, over_it, over, size, sway.borrow().on(true, t), shape));
        let [side, up] = [Some(-SIDES), Some(-OVER)];
        drawing.pin(side, up, side, up).instant_changes().inert().a11y_hidden()
    };
    let children = std::mem::take(&mut line.children);
    let mut all = vec![layer(false).key("jose-under").paint_order(-2)];
    all.extend(ghosts.into_iter().map(|ghost| ghost.inert().a11y_hidden().paint_order(-1)));
    all.push(layer(true).key("jose-over").paint_order(0));
    // The tape closes over the notice, and lies under what else is in the bar.
    all.extend(children.into_iter().enumerate().map(|(i, child)| child.paint_order(if Some(i) == at { -1 } else { 1 })));
    line.children = all;
    panel
}

fn find<'a>(el: &'a El, key: &str) -> Option<&'a El> {
    if el.key_ref() == Some(key) { Some(el) } else { el.children.iter().find_map(|child| find(child, key)) }
}

fn find_mut<'a>(el: &'a mut El, key: &str) -> Option<&'a mut El> {
    if el.key_ref() == Some(key) { Some(el) } else { el.children.iter_mut().find_map(|child| find_mut(child, key)) }
}

/// The notice's sign: what's before its words.
fn sign_of(notice: &El) -> Option<El> {
    let beside = |el: &El| el.children.iter().position(|child| child.key_ref() == Some("notice-text"));
    fn holder<'a>(el: &'a El, is: &dyn Fn(&El) -> bool) -> Option<&'a El> {
        if is(el) { Some(el) } else { el.children.iter().find_map(|child| holder(child, is)) }
    }
    let line = holder(notice, &|el| beside(el).is_some())?;
    beside(line).filter(|at| *at > 0).map(|at| line.children[at - 1].clone())
}

fn cream(words: El) -> El {
    words.color(Color::srgb(CREAM))
}

/// The notice with its words in cream, coming with what's drawn round them.
fn lit(mut el: El, lives: &Lives) -> El {
    if el.key_ref() == Some("notice-text") {
        return cream(el).live_opacity(&lives.words);
    }
    let children = std::mem::take(&mut el.children);
    // The sign before the words goes with them.
    let words = children.iter().position(|child| child.key_ref() == Some("notice-text"));
    let is_sign = |i: usize| words.is_some_and(|at| i + 1 == at);
    el.children = children
        .into_iter()
        .enumerate()
        .map(|(i, child)| if is_sign(i) { child.live_opacity(&lives.words) } else { lit(child, lives) })
        .collect();
    el
}

/// What the drawings go by.
struct Stage {
    /// The window's width, and the middle of the bar.
    w: f32,
    mid: f32,
    t: f64,
    /// Where the notice is.
    from: f32,
    till: f32,
    /// Seconds since it came to an empty bar, and since the newest came (99: long ago).
    open: f32,
    newest: f32,
    /// A newer one took the place of another.
    turned: bool,
    gone: f32,
    kind: Kind,
    bad: bool,
    count: String,
    over: f32,
    held: f32,
}

impl Stage {
    /// A bar of `w` × `h` with no notice.
    fn empty(w: f32, h: f32, t: f64) -> Stage {
        let (count, kind) = (String::new(), Kind::Receipt);
        let [from, till, over, held] = [0.0; 4];
        Stage { w, mid: h / 2.0, t, from, till, open: 99.0, newest: 99.0, turned: false, gone: 1.0, kind, bad: false, count, over, held }
    }

    /// How far the tape is off the level at `x`: it bows, and sways.
    fn lift(&self, x: f32, low: bool) -> f32 {
        let along = (2.0 * (x - TAPE_IN) / (self.w - 2.0 * TAPE_IN) - 1.0).clamp(-1.0, 1.0);
        wave(self.t, 1.3, x * 0.008 + if low { 1.3 } else { 0.0 }) - 3.0 * (1.0 - along * along)
    }

    fn top(&self, x: f32) -> f32 {
        self.mid - TAPE_H / 2.0 + 1.0 + self.lift(x, false)
    }

    fn foot(&self, x: f32) -> f32 {
        self.mid + TAPE_H / 2.0 - 1.0 + self.lift(x, true)
    }

    /// Where the middle of the count's star or moon is.
    fn badge(&self) -> [f32; 2] {
        [self.till - PAD - ARROW - badge_wide(&self.count, self.kind) / 2.0, self.mid]
    }

    /// Points along the tape's top edge or its foot, `from` to `till`.
    fn edge(&self, from: f32, till: f32, low: bool) -> impl DoubleEndedIterator<Item = [f32; 2]> + '_ {
        let bends = (((till - from) / 30.0).ceil() as usize).max(1);
        (0..=bends).map(move |k| {
            let x = from + (till - from) * k as f32 / bends as f32;
            [x, if low { self.foot(x) } else { self.top(x) }]
        })
    }

    /// The tape's left piece, torn off at `till`.
    fn left(&self, till: f32) -> Outline {
        let mut points: Outline = self.edge(TAPE_IN, till, false).collect();
        points.extend(self.tear(till, 7));
        points.extend(self.edge(TAPE_IN, till, true).rev());
        points.push([TAPE_IN + 14.0, self.mid + self.lift(TAPE_IN, false)]);
        points
    }

    /// Its right piece, torn off at `from`.
    fn right(&self, from: f32) -> Outline {
        let end = self.w - TAPE_IN;
        let mut points: Outline = self.edge(from, end - 10.0, false).collect();
        points.push([end, self.mid + self.lift(end, false)]);
        points.extend(self.edge(from, end - 10.0, true).rev());
        let mut tear = self.tear(from, 7);
        tear.reverse();
        points.extend(tear);
        points
    }

    /// Its left or its right piece, cut straight at `x`.
    fn cut(&self, x: f32, left: bool) -> Outline {
        let mut points = if left { self.left(x) } else { self.right(x) };
        let tear = self.tear(x, 7);
        points.retain(|point| !tear.contains(point));
        points
    }

    fn whole(&self) -> Outline {
        let mut points = self.right(self.w / 2.0);
        // The right piece without its tear, and the left's end.
        points.truncate(points.len() - TEARS as usize + 1);
        points.extend(self.edge(TAPE_IN, self.w / 2.0, true).rev());
        points.push([TAPE_IN + 14.0, self.mid + self.lift(TAPE_IN, false)]);
        points.extend(self.edge(TAPE_IN, self.w / 2.0, false));
        points
    }

    /// The teeth of a tear at `x`, from the top down.
    fn tear(&self, x: f32, seed: u32) -> Outline {
        (1..TEARS)
            .map(|k| {
                let bite = 1.4 + 2.6 * noise(seed.wrapping_mul(31) + k);
                let y = self.top(x) + (self.foot(x) - self.top(x)) * k as f32 / TEARS as f32;
                [x + if k % 2 == 1 { bite } else { -bite * 0.7 }, y]
            })
            .collect()
    }
}

const TEARS: u32 = 6;

/// A piece of tape.
fn taped(shape: Shape, piece: Outline) -> Shape {
    glow(shape, &piece, 6.0, Color::srgb(TAPE), 0.2).fill_gradient(piece, flat(Color::srgb(TAPE).alpha(0.9)))
}

fn draw(bar: &Rc<RefCell<Moving<Bar>>>, [over, held]: [f32; 2], above: bool, [w, h]: [f32; 2], t: f64, shape: Shape) -> Shape {
    let bar = bar.borrow();
    let gone = bar.gone();
    let stage = Stage {
        w,
        mid: h / 2.0,
        t,
        from: bar.seen.span[0],
        till: bar.at_end,
        open: bar.since(bar.opened),
        newest: bar.since(bar.newest),
        turned: bar.newest > bar.opened,
        gone,
        kind: bar.seen.kind,
        bad: bar.seen.bad,
        count: bar.seen.count.clone(),
        over,
        held,
    };
    if gone >= 1.0 {
        return if above { shape } else { taped(shape, stage.whole()) };
    }
    match (idea(), above) {
        (2, false) => ribbon::under(&stage, shape),
        (2, true) => ribbon::over(&stage, shape),
        (3, false) => stars::under(&stage, shape),
        (3, true) => stars::over(&stage, shape),
        (_, false) => comet::under(&stage, shape),
        (_, true) => comet::over(&stage, shape),
    }
}

/// The room › takes, and the count's star: a smaller one with no number on it.
const ARROW: f32 = 15.0;

/// An error alone has no star after it: it has one of its own.
fn badge_wide(count: &str, kind: Kind) -> f32 {
    match (idea(), count) {
        (_, "") if kind == Kind::Error => 2.0,
        (1, "") => 24.0,
        (3, "") => 22.0,
        (_, "") => 6.0,
        (1, count) => rune::text::advance(count, badge_face()).max(8.0) + 24.0,
        (_, count) => rune::text::advance(count, badge_face()).max(8.0) + 22.0,
    }
}

fn badge_face() -> rune::TextStyle {
    figures(13.0)
}

/// The notice's button in the bar, after its words: how many there are, and ›. The star or the moon the count is on is the bar's.
pub fn count(ui: &Ui, b: &ButtonData) -> El {
    let f = b.flags;
    let go = |name, on: bool| {
        let to = f32::from(u8::from(on));
        if ui.reduced_motion() { to } else { ui.spring(b.key, name, to, HOVER).clamp(0.0, 1.15) }
    };
    let (over, held) = (go("over", f.hovered || f.focused), go("held", f.pressed));
    let bad = b.emphasis == Emphasis::Error;
    let told = ui.local::<Told>(BAR);
    let mut told = told.borrow_mut();
    (told.bad, told.count, told.over, told.held) = (bad, b.label.to_owned(), over, held);
    let lives = ui.moves::<Bar>(BAR, |_| {}).borrow().lives.clone();
    let ink = Color::srgb(if idea() == 1 { INK } else { CREAM });
    let number = (!b.label.is_empty()).then(|| text(b.label.to_owned()).font(badge_face()).color(ink));
    let badge = row().w(badge_wide(b.label, told.kind)).h(20.0).center().children(number).scale(1.0 + 0.12 * over - 0.14 * held);
    let arrow = match b.after {
        Some(After::Icon(glyph)) => Some(icon(ui.icon(glyph), 14.0).color(Color::srgb(LEMON)).offset(2.5 * over, 0.0).instant_changes()),
        _ => None,
    };
    let arrow = row().w(ARROW).h(20.0).center_y().justify_end().children(arrow);
    row().h(20.0).center_y().live_offset(&lives.slide).live_opacity(&lives.count).child(badge.instant_changes()).child(arrow)
}

/// The sign before a notice's words, `size` large: `None` where it's the drawing's own.
pub fn sign(ui: &Ui, glyph: Icon, size: f32) -> Option<El> {
    let kind = match glyph {
        Icon::Error => Kind::Error,
        Icon::Warning => Kind::Warning,
        Icon::Info => Kind::Info,
        _ => return None,
    };
    if ui.ground() == Ground::Panel {
        ui.local::<Told>(BAR).borrow_mut().kind = kind;
    }
    let on = Color::srgb(SMOKE);
    let (c, k) = (size / 2.0, size / 16.0);
    let line = |shape: Shape, a: [f32; 2], b: [f32; 2]| {
        shape.line([c + a[0] * k, c + a[1] * k], [c + b[0] * k, c + b[1] * k], 2.1 * k, LineCap::Round, on)
    };
    let shape = match kind {
        // The burning star is the comet's own.
        Kind::Error if idea() == 1 => Shape::new(),
        Kind::Error => {
            let shape = Shape::new().fill(circle(c, c, 7.8 * k), Color::srgb(ERROR));
            line(line(shape, [-2.6, -2.6], [2.6, 2.6]), [2.6, -2.6], [-2.6, 2.6])
        }
        Kind::Warning => {
            let sign = soft(&[[c, 0.2], [size + 0.3, size - 1.0 * k], [-0.3, size - 1.0 * k]], 2.6 * k);
            line(Shape::new().fill(sign, Color::srgb(LEMON)), [0.0, -2.2], [0.0, 1.8]).fill(circle(c, c + 4.4 * k, 1.25 * k), on)
        }
        _ => line(Shape::new().fill(circle(c, c, 7.6 * k), Color::srgb(CREAM)), [0.0, 0.0], [0.0, 3.4])
            .fill(circle(c, c - 3.6 * k, 1.25 * k), on),
    };
    let sign = rune::canvas(shape).size(size, size).pin(Some(0.0), Some(0.0), None, None).inert();
    Some(el().size(size, size).child(sign))
}

/// How long ago a note under a field came, and what's bound to its words.
#[derive(Clone)]
struct Note {
    is_still: bool,
    began: Option<f64>,
    secs: f32,
    shows: Live<f32>,
}

impl Default for Note {
    fn default() -> Note {
        Note { is_still: false, began: None, secs: 0.0, shows: Live::new(0.001) }
    }
}

impl Moves for Note {
    fn step(&mut self, now: f64) -> bool {
        self.secs = if self.is_still { NOTE } else { ((now - *self.began.get_or_insert(now)) as f32).min(NOTE) };
        let over = self.secs >= NOTE;
        let from = if idea() == 1 { 0.27 } else { 0.12 };
        self.shows.set(if over { 1.0 } else { ease(from, from + 0.18, self.secs).max(0.001) });
        !over
    }
}

/// What's refused, on its note under the field.
pub fn refusal(ui: &Ui, d: &BackdropData, mut note: El) -> El {
    let way = ui.moves::<Note>(d.key, |n| n.is_still = ui.reduced_motion());
    let shows = way.borrow().shows.clone();
    for line in &mut note.children {
        if let Some(words) = line.children.last_mut() {
            let was = std::mem::replace(words, el());
            *words = was.font(face(14.0)).color(Color::srgb(CREAM));
        }
        let was = std::mem::replace(line, el());
        *line = was.live_opacity(&shows);
    }
    let drawn = swaying(
        ui,
        || true,
        move |size, t, shape| {
            let secs = way.borrow().secs;
            let secs = if secs >= NOTE { 99.0 } else { secs };
            match idea() {
                2 => ribbon::note(size, t, secs, shape),
                3 => stars::note(size, t, secs, shape),
                _ => comet::note(size, t, secs, shape),
            }
        },
    );
    let note = note.child(behind(drawn)).instant_changes();
    if d.gone.rests() { note } else { el().child(note).live_opacity(&d.gone.live(|gone| (1.0 - gone).max(0.001))) }
}

// What the drawings are made of.

/// A ribbon along `points`, as wide at each as `wide` says for how far along it is, 0 to 1: a comet's tail.
fn tail(points: &[[f32; 2]], wide: impl Fn(f32) -> f32) -> Outline {
    let n = points.len();
    if n < 2 {
        return Outline::new();
    }
    let side = |i: usize, way: f32| {
        let (a, b) = (points[i.saturating_sub(1)], points[(i + 1).min(n - 1)]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let half = way * wide(i as f32 / (n - 1) as f32) / 2.0 / dx.hypot(dy).max(1e-3);
        [points[i][0] - dy * half, points[i][1] + dx * half]
    };
    (0..n).map(|i| side(i, 1.0)).chain((0..n).rev().map(|i| side(i, -1.0))).collect()
}

/// `points` from `from` to `till` of their length, 0 to 1.
fn part(points: &[[f32; 2]], from: f32, till: f32) -> Vec<[f32; 2]> {
    let far = |a: [f32; 2], b: [f32; 2]| (b[0] - a[0]).hypot(b[1] - a[1]);
    let all: f32 = points.windows(2).map(|two| far(two[0], two[1])).sum();
    let (from, till) = (from.clamp(0.0, 1.0) * all, till.clamp(0.0, 1.0) * all);
    let (mut gone, mut kept) = (0.0, Vec::new());
    for two in points.windows(2) {
        let long = far(two[0], two[1]).max(1e-4);
        let at = |d: f32| [0, 1].map(|i| two[0][i] + (two[1][i] - two[0][i]) * ((d - gone) / long).clamp(0.0, 1.0));
        if gone + long >= from && gone <= till {
            if kept.is_empty() {
                kept.push(at(from));
            }
            kept.push(at(till));
        }
        gone += long;
    }
    kept
}

/// A curve from `from` to `to`, bent toward `one` and `two`, in `steps`.
fn curve(from: [f32; 2], one: [f32; 2], two: [f32; 2], to: [f32; 2], steps: usize) -> impl Iterator<Item = [f32; 2]> {
    (1..=steps).map(move |k| {
        let u = k as f32 / steps as f32;
        let v = 1.0 - u;
        let share = [v * v * v, 3.0 * v * v * u, 3.0 * v * u * u, u * u * u];
        [0, 1].map(|i| share[0] * from[i] + share[1] * one[i] + share[2] * two[i] + share[3] * to[i])
    })
}

/// 0 to 1 over `takes` seconds from `from`, a little past 1 and back.
fn snap(from: f32, takes: f32, secs: f32) -> f32 {
    let (x, over) = (((secs - from) / takes).clamp(0.0, 1.0) - 1.0, 2.2);
    (1.0 + (over + 1.0) * x.powi(3) + over * x * x).max(0.0)
}

/// 1 + `by` at its height, `takes` after `from`, and 1 before and long after: how a star takes a hit.
fn swell(from: f32, takes: f32, by: f32, secs: f32) -> f32 {
    let k = ((secs - from) / takes).clamp(0.0, 1.0);
    1.0 + by * (k * std::f32::consts::PI).sin() * (1.0 - 0.3 * k)
}

/// A plump star with its light round it; with nothing written on it, paler in the middle.
fn lit_star(shape: Shape, at: [f32; 2], r: f32, turn: f32, bare: bool) -> Shape {
    let body = star(at, r, turn);
    let shape = glow(shape, &body, r * 0.6, Color::srgb(LEMON_GLOW), 0.5).fill_gradient(body, flat(Color::srgb(LEMON)));
    if bare { shape.fill_gradient(star(at, r * 0.52, turn), flat(Color::srgb(0xfffef0))) } else { shape }
}

/// The same, on fire: tongues of flame behind it, blown toward `away` (an angle).
fn burning_star(shape: Shape, at: [f32; 2], r: f32, turn: f32, away: f32, t: f64, bare: bool) -> Shape {
    let flame = |long: f32, wide: f32, k: f32| -> Outline {
        const TONGUES: usize = 5;
        let (sin, cos) = away.sin_cos();
        let place = |x: f32, y: f32| [at[0] + x * cos - y * sin, at[1] + x * sin + y * cos];
        let mut points: Outline =
            (0..=8).map(|i| std::f32::consts::FRAC_PI_2 * (1.0 + i as f32 / 4.0)).map(|a| place(a.cos() * wide, a.sin() * wide)).collect();
        // Its far side, from the top down: a tongue, a notch, a tongue.
        let mut far: Outline = Vec::new();
        for i in 0..TONGUES {
            let across = -1.0 + 2.0 * (i as f32 + 0.5) / TONGUES as f32;
            let lick = 0.75 + 0.25 * wave(t, 7.0 + i as f32 * 1.7, k + i as f32 * 2.1);
            let reach = long * (1.0 - 0.55 * across * across) * lick;
            far.push(place(reach, across * wide * 0.92));
            if i + 1 < TONGUES {
                let between = -1.0 + 2.0 * (i as f32 + 1.0) / TONGUES as f32;
                far.push(place(reach * 0.5, between * wide * 0.95));
            }
        }
        points.extend(far);
        soft(&points, 1.6)
    };
    let red = flame(r * 1.9, r * 1.08, 0.0);
    let shape = glow(shape, &red, r * 0.5, Color::srgb(0xff2a3a), 0.45).fill_gradient(red, flat(Color::srgb(0xe8263f)));
    let shape = shape.fill_gradient(flame(r * 1.55, r * 0.8, 1.3), flat(Color::srgb(0xff8a4a)));
    let body = star(at, r * 0.98, turn);
    let shape = shape.fill_gradient(body, flat(Color::srgb(LEMON)));
    if bare { shape.fill_gradient(star(at, r * 0.5, turn), flat(Color::srgb(0xfffef0))) } else { shape }
}
