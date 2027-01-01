//! The shop's progress bars ([SPEC: Progress bars](../../../../design/persona5/SPEC.md#progress-bars-1)): one round track with a pale rim, and
//! a fill of its own for each of six designs: sparkles drift through Downloading's lemon, stars rise in Seeding's cyan, a wave of
//! them twinkles over what's checked, Paused's moons sleep, Fetching's stars look for each other, and an error's is warning tape. The number
//! beside it stands on nothing.
//!
//! A change of status is a cross-fade of the two fills on the one track. What moves is drawn from the window's clock as it's painted, on
//! the same beat as the sky, and the list isn't built for it.

use std::cell::RefCell;

use rune::{Color, El, LineCap, Shape, canvas_with, el, row, text};

use kit::{Bar, Doing, Follow, ProgressData, Ui, percent};

use super::fonts::figures;
use super::palette::{BLOOD, CYAN, ERROR, INK, LEMON, MILK, NAVY, PALE_LEMON, UNKNOWN};
use super::shapes::{Outline, clipped, crescent, ease, flat, glow, moved, noise, rounded, star, wave};
use super::sway::{STILL, swaying};
use super::text::{edged, on_flag};

/// How long a change of status takes, in seconds.
const CHANGE: f64 = 0.32;
/// The track's height, and its place's.
const TRACK: f32 = 10.0;
const HEIGHT: f32 = 12.0;
/// Between the bar and its number, and the room either side of the number.
const GAP: f32 = 6.0;
const PAD: f32 = 5.0;
/// The least of a fill that's there to see.
const STUB: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Design {
    Downloading,
    Seeding,
    Checking,
    Paused,
    Fetching,
    Error,
}

/// What a bar is drawn from: its design, whether it moves, and how far it is, if that's known.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drawing {
    design: Design,
    moves: bool,
    value: Option<f32>,
}

fn drawing(doing: Doing, bar: Bar, off: bool) -> Drawing {
    let (design, moves) = match doing {
        Doing::Running | Doing::Moving => (Design::Downloading, true),
        Doing::Done | Doing::Queued => (Design::Downloading, false),
        Doing::Sharing => (Design::Seeding, true),
        Doing::Checking => (Design::Checking, true),
        Doing::Paused => (Design::Paused, true),
        Doing::Waiting => (Design::Fetching, true),
        Doing::Unknown => (Design::Fetching, false),
        Doing::Failed => (Design::Error, true),
    };
    let value = match bar {
        Bar::Fraction(f) => Some(f.clamp(0.0, 1.0)),
        Bar::Unknown | Bar::NotYet => None,
    };
    Drawing { design, moves: moves && !off, value }
}

impl Drawing {
    /// How full it's drawn. An error has no number: its bar is full.
    fn full(self) -> f32 {
        self.value.unwrap_or(if self.design == Design::Error { 1.0 } else { 0.0 })
    }

    /// Lemon marks don't show on a chosen row's milky track: these keep the navy one there.
    fn keeps_navy(self) -> bool {
        matches!(self.design, Design::Paused | Design::Fetching)
    }
}

/// A bar's change of status: what it showed before, and since when.
#[derive(Default)]
struct Change {
    /// The status it shows, in the app's words, and how that's drawn.
    now: Option<(String, Drawing)>,
    was: Option<(Drawing, f64)>,
}

impl Change {
    /// `status` is drawn as `new` from now on, `now`: the bar it still fades from, and since when.
    fn follow(&mut self, status: &str, new: Drawing, now: f64) -> Option<(Drawing, f64)> {
        if let Some((was, old)) = self.now.replace((status.to_owned(), new))
            && was != status
        {
            self.was = Some((old, now));
        }
        self.was = self.was.filter(|(_, since)| now - since < CHANGE);
        self.was
    }
}

/// How strong the old fill and the new one are `t` seconds into a change: together they never thin out half way.
fn fades(t: f64) -> [f32; 2] {
    let k = (t / CHANGE).clamp(0.0, 1.0) as f32;
    [1.0 - k * k, 1.0 - (1.0 - k) * (1.0 - k)]
}

/// The progress bar's slot ([`kit::blocks::ProgressBar`]).
pub fn bar(ui: &Ui, d: &ProgressData) -> El {
    let (chosen, new) = (on_flag(ui), drawing(d.doing, d.bar, ui.is_off()));
    let [_, now] = ui.clocks();
    let was = {
        let change = ui.local::<Change>(d.key);
        let mut change = change.borrow_mut();
        let was = change.follow(d.words, new, now);
        if ui.reduced_motion() { None } else { was }
    };
    let follow = follow(ui, d.key, new);
    let drawn = match was {
        Some((old, since)) => {
            // Under Reduce Motion and in a window that stands still nothing would paint it on.
            let next = |_| 0.0;
            ui.canvas_on_clock(next, move |[w, _], t, shape| {
                let [out, into] = fades(t - since);
                layers(&[(old, old.full(), out), (new, follow(t), into)], t, chosen, w, shape)
            })
        }
        None if new.moves => swaying(ui, || true, move |[w, _], t, shape| layers(&[(new, follow(t), 1.0)], t, chosen, w, shape)),
        None => canvas_with(move |[w, _], _| layers(&[(new, new.full(), 1.0)], STILL, chosen, w, Shape::new())),
    };
    let bar = el().key("progress-bar").grow(1.0).min_w(0.0).h(HEIGHT).child(drawn.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).inert());
    let bar = if ui.is_off() { bar.opacity(0.45) } else { bar };
    row().w_full().gap(GAP).center_y().child(bar).child(number(ui, new, chosen)).instant_changes()
}

/// Where the bar is at a time: after its reports smoothly, while things move.
fn follow(ui: &Ui, key: &str, d: Drawing) -> impl Fn(f64) -> f32 + 'static {
    let value = d.full();
    let follow = (d.moves && ui.runs() && d.value.is_some()).then(|| ui.local::<Follow>(&format!("{key}\u{0}{:?}", d.design)));
    move |t| match &follow {
        Some(follow) => {
            let mut follow = RefCell::borrow_mut(follow);
            follow.report(value, t);
            follow.at(t)
        }
        None => value,
    }
}

/// The number, as wide on every row; "??" where there's none.
fn number(ui: &Ui, d: Drawing, chosen: bool) -> El {
    let font = figures(12.8);
    let wide = (rune::text::measure("100%", &[], font, None).0 + 2.0 * PAD).ceil();
    let ink = match d.design {
        Design::Error => Color::srgb(if chosen { BLOOD } else { ERROR }),
        _ if chosen => Color::srgb(INK),
        _ if d.value.is_none() || ui.is_off() => Color::srgb(UNKNOWN),
        _ => ui.tokens().c.text_base,
    };
    let number = text(d.value.map_or_else(|| "??".to_owned(), percent)).font(font).color(ink);
    row().w(wide).center().child(if chosen { number } else { edged(number) })
}

/// The track, `w` long, with each of `layers`' fills on it, so full and so strong.
fn layers(layers: &[(Drawing, f32, f32)], t: f64, chosen: bool, w: f32, mut shape: Shape) -> Shape {
    let navy = Color::srgb(NAVY);
    let top = (HEIGHT - TRACK) / 2.0;
    // An error's bar jolts now and then, whole, and settles.
    let jolt = match layers {
        [(d, ..)] if d.design == Design::Error && d.moves => jolt(t),
        _ => [0.0; 2],
    };
    let quad = move |to: f32| moved(&rounded(to.max(TRACK), TRACK, TRACK / 2.0), jolt[0], top + jolt[1]);
    let track = quad(w);
    let full = |value: f32| (w * value).max(if value > 0.0 { STUB } else { 0.0 });
    let dark: f32 = if chosen { layers.iter().filter(|(d, ..)| d.keeps_navy()).map(|l| l.2).sum::<f32>().min(1.0) } else { 1.0 };
    for &(d, value, strong) in layers {
        let (color, strongest) = match d.design {
            Design::Seeding => (CYAN, 0.42),
            Design::Error => (ERROR, 0.42),
            Design::Fetching => (LEMON, 0.18),
            Design::Checking => (PALE_LEMON, 0.42),
            Design::Downloading | Design::Paused => (LEMON, 0.42),
        };
        // Paused's fill is its moons alone, and nothing of an empty bar glows.
        if value > 0.0 && d.design != Design::Paused {
            shape = glow(shape, &quad(full(value)), 6.0, Color::srgb(color), strongest * strong);
        }
    }
    if dark < 1.0 {
        shape = shape.fill(track.clone(), Color::srgb(MILK).alpha(0.75 * (1.0 - dark)));
    }
    if dark > 0.0 {
        shape = shape.fill(track.clone(), navy.alpha(0.85 * dark));
    }
    for &(d, value, strong) in layers {
        shape = pattern(d.design, t, [w, full(value)], chosen, strong, &quad, shape);
    }
    let rim = if dark < 0.5 { navy.alpha(0.8) } else { Color::srgb(PALE_LEMON).alpha(0.7) };
    shape.stroke_with(track, true, 1.0, LineCap::Round, rim)
}

/// How far off its place an error's bar is at `t`.
fn jolt(t: f64) -> [f32; 2] {
    let (every, long) = (2.5, 0.125);
    let k = t.rem_euclid(every) / long;
    if k >= 1.0 {
        return [0.0; 2];
    }
    let fall = 1.0 - k as f32;
    [wave(t, 55.0, 0.0) * 0.9 * fall, wave(t, 43.0, 1.57) * 0.8 * fall]
}

/// A design's fill, `fill` points of the track's `w`, `strong` in all.
fn pattern(
    design: Design,
    t: f64,
    [w, fill]: [f32; 2],
    chosen: bool,
    strong: f32,
    quad: &dyn Fn(f32) -> Outline,
    mut shape: Shape,
) -> Shape {
    let [navy, lemon, white] = [Color::srgb(NAVY), Color::srgb(LEMON), Color::WHITE];
    let middle = HEIGHT / 2.0;
    // What's in a fill fades in over its first points and out over its last.
    let fade = |x: f32| ease(0.0, 8.0, x) * ease(0.0, 8.0, fill - x);
    match design {
        Design::Downloading => {
            const PITCH: f32 = 14.0;
            shape = shape.fill(quad(fill), if chosen { navy } else { lemon }.alpha(strong));
            let mut x = (t * 18.0).rem_euclid(f64::from(PITCH)) as f32 - PITCH;
            while x < fill {
                let shown = fade(x);
                if shown > 0.01 {
                    let long = 3.4 * (0.7 + 0.3 * wave(t, 3.0, x * 0.3));
                    let color = if chosen { lemon.alpha(shown * strong) } else { white.alpha(0.95 * shown * strong) };
                    shape = shape
                        .fill(vec![[x - long, middle], [x, middle - 0.7], [x + long, middle], [x, middle + 0.7]], color)
                        .fill(vec![[x, middle - long * 0.8], [x + 0.7, middle], [x, middle + long * 0.8], [x - 0.7, middle]], color);
                }
                x += PITCH;
            }
        }
        Design::Seeding => {
            shape = shape.fill(quad(fill), Color::srgb(CYAN).alpha(strong));
            for k in 0..6 {
                let up = (t * f64::from(0.35 + 0.2 * noise(k * 5 + 1)) + f64::from(noise(k * 5 + 2))).fract() as f32;
                let x = 5.0 + (fill - 10.0) * noise(k * 5 + 3);
                let shown = (up * 4.0).min(1.0) * (1.0 - up) * fade(x);
                shape = shape.fill(star([x, HEIGHT - 1.5 - (HEIGHT - 3.0) * up], 2.6, 0.0), white.alpha(shown * strong));
            }
        }
        Design::Checking => {
            shape = shape.fill(quad(fill), Color::srgb(PALE_LEMON).alpha(if chosen { 0.7 } else { 0.9 } * strong));
            let passes = (t * 0.9).fract() as f32 * (fill + 30.0) - 15.0;
            let mut x = 4.0;
            while x < fill - 3.0 {
                let near = (-((x - passes) / 7.0).powi(2)).exp();
                // One the fill has just reached grows in.
                let grown = ease(0.0, 7.0, fill - 3.0 - x);
                let r = (1.2 + 1.6 * (x / fill)) * (1.0 + 0.6 * near) * grown;
                shape = shape.fill(star([x, middle], r, 0.0), navy.alpha((0.7 + 0.3 * near) * grown * strong));
                if near > 0.05 {
                    shape = shape.fill(star([x, middle], r * 0.55, 0.0), white.alpha(near * strong));
                }
                x += 7.0;
            }
        }
        Design::Paused => {
            const PITCH: f32 = 10.0;
            // The first moon is whole however little is there: the smallest stub.
            let fill = fill.max(6.0 + PITCH + 2.0);
            let moons =
                || (0..).map(|j| 6.0 + PITCH * j as f32).take_while(|x| *x < fill - 2.0).map(|x| (x, ease(0.0, PITCH, fill - 2.0 - x)));
            for (x, grown) in moons() {
                for piece in crescent([x, middle], 3.5 * grown.max(0.05), 0.3) {
                    shape = shape.fill_gradient(piece, flat(lemon.alpha(0.5 * grown * strong)));
                }
            }
            // Two z's rise from every other one.
            for (j, (x, grown)) in moons().enumerate().step_by(2) {
                for k in 0..2 {
                    let up = (t * 0.4 + f64::from(k) * 0.5 + j as f64 * 0.37).fract() as f32;
                    let shown = (1.0 - up) * ease(0.0, 0.2, up) * grown * strong;
                    let at = [(x + 2.0 + 3.0 * k as f32 + 2.0 * up).max(2.0) + 0.6, 4.2 - 3.0 * up];
                    let z = [[0.0, 0.0], [2.7, 0.0], [0.0, 3.0], [2.7, 3.0]].map(|p| [at[0] + p[0], at[1] + p[1]]);
                    shape = shape.stroke(z.to_vec(), 0.8, Color::srgb(PALE_LEMON).alpha(shown));
                }
            }
        }
        Design::Fetching => {
            const STARS: usize = 9;
            if fill > 0.0 {
                shape = shape.fill(quad(fill), lemon.alpha(0.4 * strong));
            }
            let head = (t * 6.0).rem_euclid(STARS as f64 + 3.0) as f32;
            for i in 0..STARS {
                let behind = head - i as f32;
                let lit = if (0.0..3.0).contains(&behind) { 1.0 - behind / 3.0 } else { 0.0 };
                let at = [w / STARS as f32 * (i as f32 + 0.5), middle];
                shape = shape.fill(star(at, 2.4, 0.0), lemon.alpha((0.18 + 0.82 * lit) * strong));
            }
        }
        Design::Error => {
            let tape = quad(fill);
            shape = shape.fill(tape.clone(), Color::srgb(ERROR).alpha(strong));
            let (left, top) = (tape.iter().map(|p| p[0]).fold(f32::MAX, f32::min), tape.iter().map(|p| p[1]).fold(f32::MAX, f32::min));
            let mut x = -6.0;
            while x < fill {
                let [a, b] = [left + x, left + x + 4.0];
                let stripe = [[a + 3.0, top + 1.0], [b + 3.0, top + 1.0], [b, top + 9.0], [a, top + 9.0]];
                let stripe = clipped(&stripe, &tape);
                if stripe.len() >= 3 {
                    shape = shape.fill(stripe, navy.alpha(0.8 * strong));
                }
                x += 8.0;
            }
        }
    }
    shape
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A change of words fades from what was there for [`CHANGE`], and a change of the value alone doesn't.
    #[test]
    fn a_change_of_status_fades_and_a_change_of_value_does_not() {
        let at = |doing, value| drawing(doing, Bar::Fraction(value), false);
        let mut change = Change::default();
        assert_eq!(change.follow("Downloading", at(Doing::Running, 0.4), 0.0), None);
        assert_eq!(change.follow("Downloading", at(Doing::Running, 0.5), 1.0), None);
        let was = Some((at(Doing::Running, 0.5), 2.0));
        assert_eq!(change.follow("Paused", at(Doing::Paused, 0.5), 2.0), was);
        assert_eq!(change.follow("Paused", at(Doing::Paused, 0.5), 2.0 + CHANGE / 2.0), was);
        assert_eq!(change.follow("Paused", at(Doing::Paused, 0.5), 2.01 + CHANGE), None);
        assert_eq!((fades(0.0), fades(CHANGE)), ([1.0, 0.0], [0.0, 1.0]));
    }

    /// An error says no number and its bar is full; an unknown one's is empty.
    #[test]
    fn a_bar_with_no_number_is_full_for_an_error_alone() {
        assert_eq!(drawing(Doing::Failed, Bar::Unknown, false).full(), 1.0);
        assert_eq!(drawing(Doing::Waiting, Bar::Unknown, false).full(), 0.0);
    }
}
