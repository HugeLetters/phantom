//! The Phantom Thieves' progress bar ([SPEC: Progress bars](../../design/persona5/SPEC.md#progress-bars)),
//! as the design sketch draws it: a black track, level at its top and bottom with leaning sides, a
//! fill of its own for each of six designs, and the number beside it on a slanted off-white block
//! (deep red with a cyan sliver on a selected row).
//!
//! **Only Done has a bar of its own** ([`drawing`]): a full white bar ending in a chequered finish line
//! ([`finish`]). Everything else takes one of the six, moving or standing still, and what's off Paused's in
//! grey, its number's block too, whatever goes on with it, unless something is wrong. What moves is drawn from the
//! window's clock as it's painted ([`Ui::canvas_on_clock`]), so a running bar repaints itself alone and
//! the list isn't built again for it; an error's bar draws only while it twitches, and one standing
//! still never. While the window reduces motion or saves power ([`Ui::still`]) they all stand still,
//! each at its number.
//!
//! **A change of status is a shutter on the bar** ([`SHUTTER`]): the old bar closes to a line, the
//! new one opens from it. At the line the number changes. The row's status word, the app's to draw,
//! changes at once, in the frame the shutter starts to close.
//! A change to Done has no shutter: the white bar comes from the left over the old one ([`FINISH`]).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::{Color as Paint, El, Family, LineCap, Shape, Spring, TextStyle, canvas_with, el, row, text};

use super::fonts;
use super::palette::Palette;
use super::shapes::{circle, clip_convex, clip_segment, inside, moved, noise};
use kit::{Bar, Doing, Ground, ProgressData, Ui, percent};

/// How long a change of status takes, in seconds: half to close, half to open.
pub const SHUTTER: f64 = 0.32;
/// How long a change to Done takes, in seconds, in the shutter's place.
pub const FINISH: f64 = 0.42;
/// A bar's height; the open shutter is the bar and its shadow, 2.5 points either way.
const BAR: f32 = 12.0;
/// A square of the finish line's chequers: three rows of it make the bar's height.
const SQUARE: f32 = BAR / 3.0;
const ROOM: f32 = 2.5;
/// How far the shutter's clip reaches past the bar's ends, which lean and cast a shadow.
const ENDS: f32 = 14.0;
/// The number's block: its height, the slant of its sides, and the room either side of the number.
const BLOCK: f32 = 17.0;
const SLANT: f32 = 5.0;
const PAD: f32 = 5.0;
/// Between the bar and the block.
const GAP: f32 = 6.0;
/// Where the clock stands for a bar standing still.
const STILL: f64 = 0.55;

/// The six designs of the bar, and Done's.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Design {
    /// A red arrowhead, paper stripes racing through it.
    Downloading,
    /// Paper, red chevrons marching out of it.
    Seeding,
    /// Paper halftone, a red slit scanning across it.
    Checking,
    /// Frozen grey blocks.
    Paused,
    /// A paper shard sliding to and fro, over a pale fill where there's a number.
    Fetching,
    /// A torn red edge and a bolt.
    Error,
    /// White up to a chequered finish line, with no track.
    Finish,
}

/// What a bar is drawn from: its design, whether it moves, how far it is, if that's known, and whether it's grey.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drawing {
    design: Design,
    moves: bool,
    value: Option<f32>,
    off: bool,
}

impl Drawing {
    /// Its paper, grey where it's off.
    fn paper(&self, pal: Palette) -> Paint {
        if self.off { pal.off_text } else { pal.paper }
    }
}

/// The bar what's `doing` takes, with `bar`'s value, in a row that's `off` or not.
fn drawing(doing: Doing, bar: Bar, off: bool) -> Drawing {
    let (design, moves) = match doing {
        Doing::Running | Doing::Moving => (Design::Downloading, true),
        Doing::Sharing => (Design::Seeding, true),
        Doing::Checking => (Design::Checking, true),
        Doing::Paused => (Design::Paused, false),
        Doing::Waiting => (Design::Fetching, true),
        Doing::Unknown => (Design::Fetching, false),
        Doing::Done if bar == Bar::Fraction(1.0) => (Design::Finish, false),
        Doing::Done | Doing::Queued => (Design::Downloading, false),
        Doing::Failed => (Design::Error, true),
    };
    let value = match bar {
        Bar::Fraction(f) => Some(f.clamp(0.0, 1.0)),
        Bar::Unknown | Bar::NotYet => None,
    };
    // What's wrong is red, off or not.
    let off = off && design != Design::Error;
    match value {
        Some(_) if off => Drawing { design: Design::Paused, moves: false, value, off },
        _ => Drawing { design, moves: moves && !off, value, off },
    }
}

/// The number, "??" where there's none, and its color: off-white on a selected row; else red for an
/// error, grey where it's unknown, and black.
fn number(pal: Palette, d: Drawing, selected: bool) -> (String, Paint) {
    let ink = if d.off {
        pal.black
    } else if selected {
        pal.ink_on(pal.primary_deep)
    } else if d.design == Design::Error {
        pal.wrong_on_paper
    } else if d.value.is_none() {
        pal.unknown_number
    } else {
        pal.black
    };
    (d.value.map_or_else(|| "??".into(), percent), ink)
}

/// A bar's change of status, on its way: what it showed before, and since when.
#[derive(Default)]
struct Shutter {
    /// The status it last showed, in the app's words, and how that was drawn.
    now: Option<(String, Drawing)>,
    was: Option<(Drawing, f64)>,
    /// How wide the finish bar was last painted while it came: where the old one is cut follows it,
    /// and only painting knows it.
    wide: Rc<Cell<f32>>,
}

/// How far in a change is on the frame its status arrives: a frame, so that one already shows the
/// shutter closing, with the status word that changes in it.
const FIRST: f64 = 1.0 / 60.0;

impl Shutter {
    /// `status` is drawn as `new` from now on. The clock is read, which draws another frame, only
    /// while a change is on its way: the bar it comes from and how far along it is, from 0.0 to 1.0,
    /// of [`FINISH`] to Done's bar and of [`SHUTTER`] to any other.
    /// Changed again while the old one still goes, it goes on going; while the new one still comes,
    /// that one goes from as far as it came. Changed while the finish bar still comes, the shutter starts
    /// on the whole of it.
    fn follow(&mut self, status: &str, new: Drawing, clock: impl FnOnce() -> f64) -> Option<(Drawing, f32)> {
        let old = self.now.replace((status.to_owned(), new)).filter(|(was, _)| was != status);
        if old.is_none() && self.was.is_none() {
            return None;
        }
        let now = clock();
        if let Some((_, old)) = old {
            self.was = match self.was.take() {
                Some(_) if old.design == Design::Finish => Some((old, now - FIRST)),
                Some(was) if now - was.1 < SHUTTER / 2.0 => Some(was),
                Some(was) if now - was.1 < SHUTTER => Some((old, 2.0 * now - SHUTTER - was.1)),
                _ => Some((old, now - FIRST)),
            };
        }
        let long = if new.design == Design::Finish { FINISH } else { SHUTTER };
        self.was = self.was.filter(|was| now - was.1 < long);
        self.was.map(|(old, at)| (old, ((now - at) / long) as f32))
    }
}

/// The progress bar's slot ([`kit::blocks::ProgressBar`]).
pub fn bar(pal: Palette, ui: &Ui, d: &ProgressData) -> El {
    let new = drawing(d.doing, d.bar, ui.is_off());
    let shutter = ui.local::<Shutter>(d.key);
    let changing = if ui.reduced_motion() {
        *shutter.borrow_mut() = Shutter { now: Some((d.words.to_owned(), new)), ..Shutter::default() };
        None
    } else {
        shutter.borrow_mut().follow(d.words, new, || ui.clock())
    };
    // To Done the finish bar comes over what was there: that one, and the seconds since.
    let coming = changing.filter(|_| new.design == Design::Finish).map(|(old, k)| (old, f64::from(k) * FINISH));
    let (shown, open) = match changing.filter(|_| coming.is_none()) {
        Some((old, k)) if k < 0.5 => (old, 1.0 - k * 2.0),
        Some((_, k)) => (new, k * 2.0 - 1.0),
        None => (new, 1.0),
    };
    let whole = BAR + 2.0 * ROOM;
    let top = whole * (1.0 - open) / 2.0;
    let window = el().pin(Some(-ENDS), Some(top), Some(-ENDS), None).h(whole * open);
    let window = if open < 1.0 { window.clip_rounded(0.0) } else { window };
    let bar = el().key("progress-bar").grow(1.0).min_w(0.0).h(whole);
    let bar = match coming {
        Some((old, t)) => {
            let wide = shutter.borrow().wide.clone();
            let under = going(pal, ui, d.key, old, front(t, wide.get()));
            let new = finish(pal, t, ui.ground() == Ground::Chosen, Some(wide));
            bar.child(under).child(new.pin(Some(0.0), Some(ROOM), Some(0.0), None).h(BAR))
        }
        None => {
            let drawn = filled(pal, ui, d.key, shown).pin(Some(ENDS), Some(ROOM - top), Some(ENDS), None).h(BAR);
            bar.child(window.child(drawn))
        }
    };
    // The bar's value is the torrent's own, not what the shutter still shows.
    let bar = bar.role("progressbar");
    let bar = match new.value {
        Some(v) => bar.range_value((f64::from(v) * 1e4).round() / 1e4, 0.0, 1.0).a11y_value(percent(v)),
        None => bar.a11y_hidden(),
    };
    row().w_full().gap(GAP).center_y().child(bar).child(block(pal, ui, shown)).instant_changes()
}

/// The bar a change to Done takes away: what's left of it right of the finish bar's `front`, which
/// covers its cut edge.
fn going(pal: Palette, ui: &Ui, key: &str, old: Drawing, front: f32) -> El {
    let left = front - 2.0;
    let drawn = filled(pal, ui, key, old).pin(Some(-left), Some(ROOM), Some(ENDS), None).h(BAR);
    el().pin(Some(left), Some(0.0), Some(-ENDS), None).h(BAR + 2.0 * ROOM).clip_rounded(0.0).child(drawn)
}

/// How far the finish bar has come `t` seconds in, over a track `w` wide: from left of it to past it.
fn front(t: f64, w: f32) -> f32 {
    let left = 1.0 - (t / FINISH).clamp(0.0, 1.0) as f32;
    -9.0 + (w + 17.0) * (1.0 - left * left * left)
}

/// Done's bar `t` seconds into its coming, whole from [`FINISH`] on: paper where the track is, ending in
/// a finish line of chequers that keep their size at every width. `chosen`: on the red band, where the
/// dark squares are red. `wide` is told how wide it was painted.
fn finish(pal: Palette, t: f64, chosen: bool, wide: Option<Rc<Cell<f32>>>) -> El {
    canvas_with(move |[w, _], _| {
        if let Some(wide) = &wide {
            wide.set(w);
        }
        let track = [[0.5, 0.0], [w + 5.0, 0.0], [w + 0.5, BAR], [-9.0, BAR]];
        // Its front leans as the track's ends do.
        let x = front(t, w);
        let come = clip_convex(&track, &[[-40.0, 0.0], [x + 2.25, 0.0], [x - 2.25, BAR], [-40.0, BAR]]);
        if come.len() < 3 {
            return Shape::new();
        }
        let mut sh = Shape::new().fill(come.clone(), pal.paper);
        // Three rows of four squares, leaning with the end they lie against.
        let corner = |column: u8, row: u8| {
            let y = f32::from(row) * SQUARE;
            [w - 13.0 + f32::from(column) * SQUARE - 4.5 * y / BAR, y]
        };
        for (column, row) in (0..4).flat_map(|c| (0..3).map(move |r| (c, r))).filter(|(c, r)| (c + r) % 2 == 0) {
            let square = [corner(column, row), corner(column + 1, row), corner(column + 1, row + 1), corner(column, row + 1)];
            let square = clip_convex(&square, &come);
            if square.len() >= 3 {
                sh = sh.fill(square, if chosen { pal.primary_on_paper } else { pal.black });
            }
        }
        sh
    })
    .inert()
}

/// The face of the numbers.
fn face() -> TextStyle {
    TextStyle::new(14.0, 800.0).family(Family::Named(fonts::GEOMETRIC)).tracking(0.4).features("'tnum' 1")
}

/// The number on its block, one width for every row: "100%" as its face sets it, and even room.
fn block(pal: Palette, ui: &Ui, d: Drawing) -> El {
    // An off file's is as grey on the red band.
    let selected = ui.ground() == Ground::Chosen && !d.off;
    let (label, ink) = number(pal, d, selected);
    let w = (rune::text::measure("100%", &[], face(), None).0 + 2.0 * PAD + SLANT).ceil();
    let ground = move |t: f64, s: Shape| {
        let s =
            s.fill(vec![[SLANT, 0.0], [w, 0.0], [w - SLANT, BLOCK], [0.0, BLOCK]], if selected { pal.primary_deep } else { d.paper(pal) });
        if !selected {
            return s;
        }
        // The cyan sliver pulses, as on the game's selected item count.
        let pulse = 3.0 + 3.0 * (0.5 + 0.5 * wave(t, 5.0));
        s.fill(vec![[w - 3.0, -1.0], [w + pulse, BLOCK * 0.3], [w - 3.0 + pulse * 0.4, BLOCK + 1.0], [w - 8.0, BLOCK]], pal.cyan)
    };
    let ground = if selected && !ui.still() {
        ui.canvas_on_clock(|_| 0.0, move |_, t, s| ground(t, s))
    } else {
        canvas_with(move |_, _| ground(STILL, Shape::new()))
    };
    el().size(w, BLOCK)
        .center()
        .child(ground.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).inert().a11y_hidden())
        // As the block behind it, the ink changes at once. A row's `instant_changes` leaves colours on
        // their springs.
        .child(text(label).font(face()).color(ink).motion(Spring::NONE))
}

/// How long until a bar moving as `design`'s does draws otherwise than at `now`: an error's only
/// while it twitches.
fn next(now: f64) -> f64 {
    let at = (now * TWITCH).fract();
    if at < TWITCHING { 0.0 } else { (1.0 - at) / TWITCH }
}
/// How often an error's bar twitches, a second, and for how much of the time between.
const TWITCH: f64 = 0.7;
const TWITCHING: f64 = 0.08;

/// The bar alone, its shadow under it.
fn filled(pal: Palette, ui: &Ui, key: &str, d: Drawing) -> El {
    let selected = ui.ground() == Ground::Chosen;
    let value = d.value.unwrap_or(0.0);
    if d.design == Design::Finish {
        return finish(pal, FINISH, selected, None);
    }
    if !d.moves || ui.still() {
        return canvas_with(move |[w, _], _| draw(pal, d, value, STILL, selected, w, Shape::new())).inert();
    }
    if d.design == Design::Error {
        return ui.canvas_on_clock(next, move |[w, _], t, s| draw(pal, d, value, t, selected, w, s)).inert();
    }
    // Behind another app the pattern stands and the bar is where the last report says; what followed the reports is
    // dropped, so it starts from there once back.
    if !ui.runs() {
        let t = ui.endless_clock();
        return canvas_with(move |[w, _], _| draw(pal, d, value, t, selected, w, Shape::new())).inert();
    }
    // The fill follows the reports smoothly, as it's painted; a bar of another design starts anew.
    let follow = ui.local::<Follow>(&format!("{key}\u{0}{:?}", d.design));
    ui.canvas_on_clock(
        |_| 0.0,
        move |[w, _], t, s| {
            let mut follow = RefCell::borrow_mut(&follow);
            follow.report(value, t);
            let value = follow.at(t);
            draw(pal, d, value, t, selected, w, s)
        },
    )
    .inert()
}

/// What the bar shows between the client's reports (SPEC: "The bar follows the reports smoothly"):
/// a spring after the last report carried on at the recent speed, for one report's interval at most,
/// never moving against the last report's direction.
#[derive(Default)]
struct Follow {
    /// The last four reports that said something new, each with when it came; the newest last.
    reports: Vec<(f64, f32)>,
    at: f32,
    speed: f32,
    stepped: f64,
}

/// The spring's stiffness, and the step it's taken in, in seconds; after [`CATCH_UP`] unpainted it's
/// simply there.
const OMEGA: f32 = 6.0;
const STEP: f64 = 1.0 / 120.0;
const CATCH_UP: f64 = 1.0;

impl Follow {
    fn report(&mut self, value: f32, now: f64) {
        match self.reports.last() {
            None => (self.at, self.stepped) = (value, now),
            Some((_, last)) if *last == value => return,
            Some(_) => {}
        }
        self.reports.push((now, value));
        if self.reports.len() > 4 {
            self.reports.remove(0);
        }
    }

    /// Where the bar is at `now`.
    fn at(&mut self, now: f64) -> f32 {
        let Some(&(_, last)) = self.reports.last() else { return self.at };
        if now - self.stepped > CATCH_UP {
            (self.at, self.speed) = (last, 0.0);
            self.stepped = now;
        }
        while self.stepped + STEP <= now {
            self.stepped += STEP;
            let (target, dir) = self.target(self.stepped);
            let pull = OMEGA * OMEGA * (target - self.at) - 2.0 * OMEGA * self.speed;
            self.speed += pull * STEP as f32;
            if dir * self.speed < 0.0 {
                self.speed = 0.0;
            }
            self.at = (self.at + self.speed * STEP as f32).clamp(0.0, 1.0);
        }
        self.at
    }

    /// What the spring goes after at `now`, and which way the last report went.
    fn target(&self, now: f64) -> (f32, f32) {
        let n = self.reports.len();
        let (at, last) = self.reports[n - 1];
        if n < 2 {
            return (last, 0.0);
        }
        let dir = (last - self.reports[n - 2].1).signum();
        let mut speeds: Vec<f32> =
            self.reports.windows(2).map(|r| (r[1].1 - r[0].1) / ((r[1].0 - r[0].0) as f32).max(STEP as f32)).collect();
        speeds.sort_by(f32::total_cmp);
        let before = self.reports[n - 2].0;
        // Reports that turned round (a check started over) say nothing of the speed yet.
        let speed = speeds[speeds.len() / 2];
        let speed = if speed * dir > 0.0 { speed } else { 0.0 };
        let ahead = (now - at).clamp(0.0, at - before) as f32;
        ((last + speed * ahead).clamp(0.0, 1.0), dir)
    }
}

/// A sine `rate` radians a second quick, at `t` seconds: an app open for days keeps its precision.
fn wave(t: f64, rate: f64) -> f32 {
    (t * rate).sin() as f32
}
/// How far a pattern that repeats every `pitch` points has gone at `t`, at `speed` points a second.
fn gone(t: f64, speed: f64, pitch: f32) -> f32 {
    (t * speed).rem_euclid(f64::from(pitch)) as f32
}

/// The bar `w` points wide in `sh`, `value` full, at the time `t`: the sketch's `bar`.
fn draw(pal: Palette, d: Drawing, value: f32, t: f64, selected: bool, w: f32, sh: Shape) -> Shape {
    let h = BAR;
    // 0 is drawn as the smallest stub, as 1% looks; only Fetching's 0 is no fill at all.
    let least = if value > 0.0 || d.design != Design::Fetching { 6.0 } else { 0.0 };
    let fill = (w * value).max(least);
    // An error's bar twitches now and then, whole.
    let twitch = if d.design == Design::Error && next(t) == 0.0 { wave(t, 90.0) * 1.5 } else { 0.0 };
    let track = moved(&[[0.5, 0.0], [w + 5.0, 0.0], [w + 0.5, h], [-9.0, h]], twitch, 0.0);
    let sh = match d.design {
        Design::Seeding => sh,
        // Its shadow is red, but off-white on the red band.
        Design::Error if !selected => sh.fill(moved(&track, 2.5, 2.5), pal.wrong_on_black),
        _ => sh.fill(moved(&track, 2.5, 2.5), d.paper(pal)),
    };
    patterned(pal, d, value, t, sh.fill(track.clone(), pal.black), &track, [w, fill])
}

/// The fill in the track `quad`, `w` points long, its patterns straight and cut by the track's
/// leaning ends, not stretched: the sketch's `straight_fill`.
fn patterned(pal: Palette, d: Drawing, p: f32, t: f64, mut sh: Shape, quad: &[[f32; 2]], [w, fw]: [f32; 2]) -> Shape {
    let h = BAR;
    // Where the track's left and right edges are at height y, and how a point moves onto the bar.
    let left = |y: f32| quad[0][0] + (quad[3][0] - quad[0][0]) * (y / h);
    let right = |y: f32| quad[1][0] + (quad[2][0] - quad[1][0]) * (y / h);
    let place = |p: [f32; 2]| [left(p[1]) + p[0] / w * (right(p[1]) - left(p[1])), p[1]];
    let region = |pts: Vec<[f32; 2]>| -> Vec<[f32; 2]> { pts.into_iter().map(place).collect() };
    let in_track = |pts: Vec<[f32; 2]>| clip_convex(&region(pts), quad);
    // A slanted front edge reaches 5 points further at 100, so its foot meets the track's end too.
    let reach = fw + 5.0 * p;
    let slanted = |to: f32| in_track(vec![[0.0, 0.0], [to.max(0.0), 0.0], [(to - 5.0).max(0.0), h], [0.0, h]]);
    match d.design {
        Design::Downloading => {
            // Never smaller than at 15%, so the arrowhead always carries a stripe; at 100 it runs
            // past the end and the track cuts it, filling the bar.
            let body = p.max(0.15) * (w + 12.0) - 8.0;
            let arrow = |tip: f32| in_track(vec![[0.0, 0.0], [body, 0.0], [body + tip, h / 2.0], [body, h], [0.0, h]]);
            let head = arrow(12.0);
            if head.len() >= 3 {
                sh = sh.fill(head, pal.primary_on_black);
            }
            // The stripes, short of its tip.
            let clip = arrow(6.0);
            let inner = between(&clip, h);
            let pitch = 9.0;
            let mut x = -20.0 - h + gone(t, 26.0, pitch);
            while x < w + 10.0 && clip.len() >= 3 {
                let (a, b) = ([x, h], [x + h, 0.0]);
                let whole = inner[0] <= x && x + h <= inner[1];
                if let Some((a, b)) = if whole { Some((a, b)) } else { clip_segment(a, b, &clip) } {
                    sh = sh.line(a, b, 3.0, LineCap::Butt, pal.ink_on(pal.primary_on_black).alpha(0.85));
                }
                x += pitch;
            }
        }
        Design::Seeding => {
            let area = region(vec![[0.0, 0.0], [fw, 0.0], [fw, h], [0.0, h]]);
            sh = sh.fill(area.clone(), pal.paper);
            let inner = between(&area, h);
            let pitch = 12.0;
            let mut x = -24.0 + gone(t, 10.0, pitch);
            while x < fw + 8.0 {
                let whole = inner[0] <= x - CHEVRON[0] && x + CHEVRON[1] <= inner[1];
                for piece in chevron(x, h) {
                    let r = if whole { piece } else { clip_convex(&piece, &area) };
                    if r.len() >= 3 {
                        sh = sh.fill(r, pal.primary_on_paper);
                    }
                }
                x += pitch;
            }
        }
        Design::Checking => {
            let fill = slanted(reach);
            if fill.len() >= 3 {
                sh = sh.fill(fill, pal.paper);
            }
            let dots = in_track(vec![[0.0, 0.0], [(reach - 4.0).max(0.0), 0.0], [(reach - 9.0).max(0.0), h], [0.0, h]]);
            let pitch = 4.0;
            for j in 0..=((h / (pitch * 0.5)) as i32 + 1) {
                let y = j as f32 * pitch * 0.5;
                let mut x = -12.0 + if j % 2 == 0 { 0.0 } else { pitch * 0.5 };
                while x < fw {
                    let r = (0.4 + 1.2 * (x.max(0.0) / fw)).min(pitch * 0.72);
                    if dots.len() >= 3 && inside(&dots, [x, y]) {
                        sh = sh.fill(circle(x, y, r), pal.black);
                    }
                    x += pitch;
                }
            }
            let sx = place([(t * 0.9).fract() as f32 * fw, h / 2.0])[0];
            sh = sh.fill(vec![[sx, -2.0], [sx + 4.0, -2.0], [sx + 1.0, h + 2.0], [sx - 3.0, h + 2.0]], pal.primary_on_paper);
        }
        Design::Paused => {
            let area = region(vec![[0.0, 0.0], [fw, 0.0], [fw, h], [0.0, h]]);
            let mut x = -10.0;
            while x < fw + 10.0 {
                let block = vec![[x + 2.0, 1.5], [x + 7.0, 1.5], [x + 5.0, h - 1.5], [x, h - 1.5]];
                if block.iter().all(|&p| inside(&area, p)) {
                    sh = sh.fill(block, if d.off { pal.off_frozen } else { pal.frozen });
                }
                x += 10.0;
            }
        }
        Design::Fetching => {
            if p > 0.0 {
                let fill = slanted(reach);
                if fill.len() >= 3 {
                    sh = sh.fill(fill, d.paper(pal).alpha(0.55));
                }
            }
            // The shard floats over the whole bar, fill or not.
            let long = 22.0;
            let x = wave(t, 2.4) * 0.5 + 0.5;
            let sx = place([x * (w - long) + long / 2.0, h / 2.0])[0] - long / 2.0;
            sh = sh.fill(vec![[sx + 5.0, 1.0], [sx + long, 1.0], [sx + long - 5.0, h - 1.0], [sx, h - 1.0]], d.paper(pal));
        }
        // Drawn by `finish`, with no track.
        Design::Finish => {}
        Design::Error => {
            // The torn edge and its bolt stop short of the end; past that the bolt stretches right,
            // filling the bar at 100.
            let xt = fw.min(w - 20.0);
            let mut torn = vec![[0.0, 0.0]];
            torn.extend((0..5).map(|k| [xt + (noise(50 + k) - 0.3) * 8.0, h * k as f32 / 4.0]));
            torn.push([0.0, h]);
            let dx = place([xt, h / 2.0])[0];
            sh = sh.fill(region(torn), pal.wrong_on_black);
            let bolt = moved(&[[6.0, 0.0], [12.0, 6.0], [9.0, 8.0], [16.0, h]], dx, 0.0);
            sh = sh.stroke(bolt.clone(), 1.6, pal.wrong_on_black);
            let stretch = 1.25 * (fw - xt).max(0.0);
            if stretch > 0.0 {
                for leg in bolt.windows(2) {
                    let (a, b) = (leg[0], leg[1]);
                    let leg = [[a[0] - 0.8, a[1]], [b[0] - 0.8, b[1]], [b[0] + stretch + 0.8, b[1]], [a[0] + stretch + 0.8, a[1]]];
                    let r = clip_convex(&leg, quad);
                    if r.len() >= 3 {
                        sh = sh.fill(r, pal.wrong_on_black);
                    }
                }
            }
        }
    }
    sh
}

/// From where to where, across, the convex `area`, whose top is at 0 and whose foot is at `h`, is whole all the way
/// down: what's drawn there needs no cutting.
fn between(area: &[[f32; 2]], h: f32) -> [f32; 2] {
    [0.0, h].into_iter().fold([f32::MIN, f32::MAX], |[from, to], y| {
        let xs = || area.iter().filter(|p| p[1] == y).map(|p| p[0]);
        [from.max(xs().fold(f32::MAX, f32::min)), to.min(xs().fold(f32::MIN, f32::max))]
    })
}

/// How far a chevron reaches left and right of its back, at most.
const CHEVRON: [f32; 2] = [2.0, 7.0];

/// A chevron with its back at `x`, 2.4 points thick with a mitred tip and round ends, in convex
/// pieces (cut whole, the concave outline would fill its notch).
fn chevron(x: f32, h: f32) -> [Vec<[f32; 2]>; 4] {
    let half = 1.2;
    let (a, b, c) = ([x, 2.5], [x + 4.5, h / 2.0], [x, h - 2.5]);
    let normal = |from: [f32; 2], to: [f32; 2]| {
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let l = dx.hypot(dy);
        [dy / l, -dx / l]
    };
    let (n1, n2) = (normal(a, b), normal(b, c));
    let miter = {
        let s = [n1[0] + n2[0], n1[1] + n2[1]];
        let k = half / (s[0] * n1[0] + s[1] * n1[1]);
        [s[0] * k, s[1] * k]
    };
    let by = |p: [f32; 2], n: [f32; 2], k: f32| [p[0] + n[0] * k, p[1] + n[1] * k];
    let (out, inner) = (by(b, miter, 1.0), by(b, miter, -1.0));
    [
        vec![by(a, n1, half), out, inner, by(a, n1, -half)],
        vec![out, by(c, n2, half), by(c, n2, -half), inner],
        circle(a[0], a[1], half),
        circle(c[0], c[1], half),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What isn't cut is what the cut would have left, to the bit.
    #[test]
    fn a_stripe_between_a_bars_ends_is_whole() {
        let h = BAR;
        let (mut stripes, mut chevrons) = (0, 0);
        for i in 0..400 {
            let (w, x) = (30.0 + 1.7 * i as f32, 0.37 * i as f32);
            let quad = [[0.5, 0.0], [w + 5.0, 0.0], [w + 0.5, h], [-9.0, h]];
            let arrow = [[0.5, 0.0], [w * 0.6, 0.0], [w * 0.6 + 6.0, h / 2.0], [w * 0.6 - 4.0, h], [-9.0, h]];
            for area in [quad.to_vec(), clip_convex(&arrow, &quad)] {
                let [from, to] = between(&area, h);
                assert!(to - from > 8.0 && (0..=6).all(|y| inside(&area, [from, 2.0 * y as f32]) && inside(&area, [to, 2.0 * y as f32])));
                if from <= x && x + h <= to {
                    let ([a, b], (c, d)) = ([[x, h], [x + h, 0.0]], clip_segment([x, h], [x + h, 0.0], &area).expect("inside"));
                    assert!(a == c && b[1] == d[1] && (b[0] - d[0]).abs() < 1e-4, "{a:?} {b:?}, cut {c:?} {d:?}");
                    stripes += 1;
                }
                let pieces = chevron(x, h);
                let reach = |p: &[f32; 2]| (x - CHEVRON[0]..=x + CHEVRON[1]).contains(&p[0]) && (0.0..=h).contains(&p[1]);
                assert!(pieces.iter().flatten().all(reach), "{pieces:?}");
                if from <= x - CHEVRON[0] && x + CHEVRON[1] <= to {
                    assert!(pieces.iter().all(|p| clip_convex(p, &area) == *p));
                    chevrons += 1;
                }
            }
        }
        assert!(stripes > 100 && chevrons > 100, "{stripes}, {chevrons}");
    }

    /// A row that changes from Downloading to Paused at 1 s, then to Error at `again`: the bar it comes
    /// from and how far along, at `at`.
    fn changed(again: Option<f64>, at: f64) -> Option<(Design, f32)> {
        let draw = |doing| drawing(doing, Bar::Fraction(0.5), false);
        let mut s = Shutter::default();
        let mut follow = |doing: Doing, now: f64| s.follow(&format!("{doing:?}"), draw(doing), || now).map(|(old, k)| (old.design, k));
        assert_eq!(follow(Doing::Running, 0.0), None, "the first status is no change");
        follow(Doing::Paused, 1.0);
        match again {
            Some(again) => {
                follow(Doing::Checking, again);
                follow(Doing::Checking, at)
            }
            None => follow(Doing::Paused, at),
        }
    }

    #[test]
    fn the_shutter_starts_on_its_first_frame_and_goes_on_from_where_it_is_when_changed_again() {
        let near = |got: Option<(Design, f32)>, design: Design, k: f64, why: &str| {
            let (was, at) = got.expect(why);
            assert!(was == design && (f64::from(at) - k).abs() < 1e-4, "{why}: {was:?} {at}, not {k}");
        };
        near(changed(None, 1.0), Design::Downloading, FIRST / SHUTTER, "a frame in as the status arrives");
        near(changed(None, 1.1), Design::Downloading, (0.1 + FIRST) / SHUTTER, "then on the clock");
        assert_eq!(changed(None, 1.0 + SHUTTER), None, "and it's over");
        near(changed(Some(1.1), 1.1), Design::Downloading, (0.1 + FIRST) / SHUTTER, "still closing: it goes on closing");
        near(changed(Some(1.24), 1.24), Design::Paused, 1.0 - (0.24 + FIRST) / SHUTTER, "opening: it closes from there");
        near(changed(Some(1.5), 1.5), Design::Paused, FIRST / SHUTTER, "landed: a new change");
    }

    /// Two of the app's statuses may be one to the kit, and so drawn alike: the shutter goes by the app's words.
    #[test]
    fn a_change_of_words_alone_is_a_change_of_status() {
        let failed = drawing(Doing::Failed, Bar::Unknown, false);
        let mut s = Shutter::default();
        assert_eq!(s.follow("Missing files", failed, || 0.0), None);
        assert_eq!(s.follow("Missing files", failed, || panic!("no clock while nothing changes")), None);
        let (old, _) = s.follow("Destination unavailable", failed, || 2.0).expect("a change");
        assert_eq!(old, failed);
    }

    /// The bar each state takes, moving or still, as the design lists them (SPEC: "Which bar a status
    /// takes").
    #[test]
    fn each_state_takes_the_designs_bar() {
        let pal = Palette::default();
        use Design::*;
        for (doing, design, moves) in [
            (Doing::Running, Downloading, true),
            (Doing::Moving, Downloading, true),
            (Doing::Done, Downloading, false),
            (Doing::Queued, Downloading, false),
            (Doing::Sharing, Seeding, true),
            (Doing::Checking, Checking, true),
            (Doing::Paused, Paused, false),
            (Doing::Waiting, Fetching, true),
            (Doing::Unknown, Fetching, false),
            (Doing::Failed, Error, true),
        ] {
            // Unknown: "??", grey, or red for an error; off-white on a selected row, whatever it is.
            let unknown = matches!(design, Fetching | Error);
            let d = drawing(doing, if unknown { Bar::Unknown } else { Bar::Fraction(0.4) }, false);
            assert_eq!((d.design, d.moves), (design, moves), "{doing:?}");
            assert_eq!(d.value, (!unknown).then_some(0.4), "{doing:?}");
            let ink = match design {
                Error => pal.primary,
                Fetching => pal.unknown_number,
                _ => pal.black,
            };
            let label = if unknown { "??" } else { "40%" };
            assert_eq!(number(pal, d, false), (label.into(), ink), "{doing:?}");
            assert_eq!(number(pal, d, true), (label.into(), pal.paper), "{doing:?}, selected");
            assert_eq!(drawing(doing, Bar::NotYet, false).value, None, "{doing:?}");
        }
    }

    /// Done's finish line is for what's all there, on a row that isn't off.
    #[test]
    fn only_a_done_full_bar_has_the_finish_line() {
        let design = |fraction, off| drawing(Doing::Done, Bar::Fraction(fraction), off).design;
        assert_eq!(design(1.0, false), Design::Finish);
        assert_eq!(design(0.999, false), Design::Downloading);
        assert_eq!(design(1.0, true), Design::Paused);
    }

    #[test]
    fn an_error_draws_again_only_while_it_twitches() {
        assert_eq!(next(0.0), 0.0);
        assert_eq!(next(0.1), 0.0, "0.114 s of it");
        let wait = next(0.2);
        assert!(wait > 1.0 && (next(0.2 + wait + 1e-6)) == 0.0, "then none for {wait} s");
    }

    /// Between reports a second apart the bar moves on by itself, ahead of the last one by no more than
    /// a report, and never back; it lands where they stop.
    #[test]
    fn a_bar_glides_between_reports_and_never_moves_back() {
        let mut f = Follow::default();
        let mut last = 0.0;
        for frame in 0..600 {
            let now = f64::from(frame) / 60.0;
            if frame % 60 == 0 {
                f.report(0.1 * (now.min(5.0) as f32), now);
            }
            let at = f.at(now);
            assert!(at >= last - 1e-6, "back from {last} to {at} at {now} s");
            assert!(at - last < 0.01, "a jump from {last} to {at} at {now} s");
            last = at;
        }
        assert!((0.499..=0.61).contains(&last), "{last}");
        // A check that starts over: down, and never up.
        f.report(0.0, 10.0);
        for frame in 0..120 {
            let at = f.at(10.0 + f64::from(frame) / 60.0);
            assert!(at <= last + 1e-6);
            last = at;
        }
        assert!(last < 0.01, "{last}");
    }
}
