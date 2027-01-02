//! Menus, their submenus and dropdown lists ([SPEC: Menus](../../../../design/persona5/SPEC.md#menus-1)): a pane of dark glass
//! in a lemon rim and glow, what's behind it blurred, a moon and two stars hooked on its corner. The lit row lies on the list's
//! wavy flag, which stretches in from the left: its words are in black up to the flag's end and in cream past it. Each key is on
//! a small plate of its own.

use std::cell::Cell;
use std::rc::Rc;

use rune::{BoolHandler, Color, El, FillRule, LineCap, Live, Path, Shape, Transition, canvas, canvas_with, el, row, text};

use kit::{BackdropData, Glide, HighlightData, HighlightWiring, Moves, Spring, Ui, keys_of};

use super::backdrop::behind;
use super::flag::flag;
use super::floats::{Pose, comes};
use super::fonts::face;
use super::palette::{LEMON, LEMON_GLOW, PALE_LEMON, PLATE, SMOKE};
use super::shapes::{Outline, flat, inflate, moved, noise, rounded, soft, star, wave};
use super::sway::swaying;

/// The glass, the user's to choose among three (`design-pass-desk/jose-r2`, a here): how dark its tint is over what's behind,
/// how far it blurs that (points), the tint, and how much thicker the smoke right behind the words is.
struct Glass {
    dark: f32,
    blur: f32,
    tint: u32,
    smoke: f32,
}

const GLASS: Glass = Glass { dark: 0.45, blur: 4.0, tint: 0x1b2f8f, smoke: 0.6 };

/// Its corners' radius.
pub(super) const CORNER: f32 = 9.0;
/// How many seconds it takes to leave.
pub const CLOSES: f32 = 0.12;
/// How long it takes to settle once open.
const COMES: f32 = 0.26;
/// Its room over the first row and under the last, round a line between two groups (over and under it, and at its ends), and past
/// its sides for the flag and its glow.
pub const PAD: f32 = 8.0;
pub const RULE: [f32; 2] = [5.0, 14.0];
pub const BLEED: f32 = 16.0;

/// The flag's spring as it comes, with a bounce, and as it goes; and a row's whose submenu is open.
const COMING: Spring = Spring { omega: 22.0, zeta: 0.62 };
const GOING: Spring = Spring { omega: 22.0, zeta: 1.0 };
const HELD: Spring = Spring { omega: 20.0, zeta: 1.0 };
/// The flag under a row whose submenu is open, the pointer and keys elsewhere.
const HELD_AT: f32 = 0.26;
/// How far the flag reaches past the row's box each side, and where it unfurls from.
const PAST: f32 = 9.0;
const FROM: f32 = -5.0;
/// How far a lit row's words step right.
const NUDGE: f32 = 7.0;
/// Where nothing of the black words shows.
const AWAY: f32 = 1.0e4;

/// The pane behind `el`, a menu or a submenu (`sub`), on its way in or out.
pub fn pane(ui: &Ui, d: &BackdropData, el: El, sub: bool) -> El {
    let coming = comes(ui, d.key, COMES, opening);
    let way = coming.borrow();
    // An open submenu's row holds what it's placed beside.
    let holds_sub = holds(&el, &|key| key.ends_with("-beside"));
    let seed = if sub { 1700 } else { 900 };
    let el = el.child(behind(canvas_with(|[w, h], _| shadow(w, h)).blur(9.0)));
    let el = if sub { el } else { el.children(corner()) };
    let el = el
        .child(behind(canvas_with(|[w, h], _| ring_shape(w, h, 5.0, Color::srgb(LEMON_GLOW).alpha(0.75))).blur(5.0)))
        .child(behind(glass(ui, seed)))
        .child(behind(canvas_with(|[w, h], _| ring_shape(w, h, 1.5, Color::srgb(LEMON)))));
    // On its way in it's moved as it's painted; one that's closed before it has landed, or that holds an open submenu then,
    // is built for each frame: a submenu takes its menu's size from `El::scale`, and none from a scale bound to a value.
    let (over, on_its_way) = (way.secs >= COMES, way.secs < COMES && d.gone.rests() && !holds_sub);
    let shown = if on_its_way {
        way.shows.clone()
    } else {
        if !over {
            ui.clock();
        }
        let came = way.pose().shows;
        d.gone.live(move |gone| (came * (1.0 - gone)).clamp(0.001, 1.0))
    };
    let el = el.live_opacity(&shown).instant_changes().transition(Transition::none());
    let el = match () {
        () if sub => el,
        () if on_its_way => el.origin(0.0, 0.0).live_scale(&way.grown),
        () => el.origin(0.0, 0.0).scale(way.pose().grown),
    };
    // In a box of its own, whose scale is what it hangs on's.
    rune::el().child(el)
}

/// Whether `el`, or anything in it, has a key that's `wanted`.
pub(super) fn holds(el: &El, wanted: &dyn Fn(&str) -> bool) -> bool {
    el.key_ref().is_some_and(wanted) || el.children.iter().any(|part| holds(part, wanted))
}

/// How much of a pane shows `secs` into its coming, and its size.
fn opening(secs: f32) -> Pose {
    Pose { shows: (secs / 0.09).min(1.0), grown: 0.9 + 0.1 * snap(secs / COMES), ..Pose::REST }
}

/// Eases out, past 1 and back.
fn snap(x: f32) -> f32 {
    let (x, over) = (x.clamp(0.0, 1.0) - 1.0, 1.9);
    1.0 + (over + 1.0) * x.powi(3) + over * x * x
}

pub(super) fn ring_shape(w: f32, h: f32, wide: f32, color: Color) -> Shape {
    let mut ring = rounded(w, h, CORNER);
    ring.push(ring[0]);
    Shape::new().stroke(ring, wide, color)
}

/// Its shadow, none of it under the pane, where it would darken the glass.
pub(super) fn shadow(w: f32, h: f32) -> Shape {
    let card = rounded(w, h, CORNER);
    let path = Path::new().polygon(moved(&inflate(&card, 1.0), 3.0, 6.0)).polygon(inflate(&card, 1.5));
    Shape::new().fill_path_gradient_with(&path, FillRule::EvenOdd, flat(Color::BLACK.alpha(0.6)))
}

/// A crescent holding the pane's foot corner, behind it, and two stars with it, turning slowly.
fn corner() -> [El; 2] {
    let moon = |w: f32, h: f32, grown: f32| crescent([w - 4.0, h - 2.0], 25.0, 2.5, grown);
    let glow = canvas_with(move |[w, h], _| Shape::new().fill_path(&moon(w, h, 2.0), Color::srgb(LEMON_GLOW).alpha(0.5))).blur(5.0);
    let lit = canvas_with(move |[w, h], _| {
        let shape = Shape::new().fill_path(&moon(w, h, 0.0), Color::srgb(0xffec1f));
        [([w + 14.0, h - 34.0], 8.0, 0.4), ([w - 40.0, h + 10.0], 6.5, -0.3)]
            .into_iter()
            .fold(shape, |shape, (at, r, turn)| shape.fill(star(at, r, turn), Color::srgb(0xfff27a)))
    });
    [behind(glow), behind(lit)]
}

/// A crescent `r` in radius as one outline, `grown` all round: horn to horn along the outside and back along the inside.
/// `turn` 0 opens it to the right.
pub(super) fn crescent([cx, cy]: [f32; 2], r: f32, turn: f32, grown: f32) -> Path {
    const STEPS: usize = 40;
    let (outer, inner, gap) = (r + grown, (0.8 * r - grown).max(0.01), 0.4 * r);
    let horn = (outer * outer - inner * inner + gap * gap) / (2.0 * gap);
    let from = [(horn / outer).clamp(-1.0, 1.0).acos(), ((horn - gap) / inner).clamp(-1.0, 1.0).acos()];
    let (sin, cos) = turn.sin_cos();
    let place = |x: f32, y: f32| [cx + x * cos - y * sin, cy + x * sin + y * cos];
    let arc = |from: f32, r: f32, off: f32, k: usize| {
        let a = from + (std::f32::consts::TAU - 2.0 * from) * k as f32 / STEPS as f32;
        place(off + a.cos() * r, a.sin() * r)
    };
    let out = (0..=STEPS).map(|k| arc(from[0], outer, 0.0, k));
    let back = (1..STEPS).rev().map(|k| arc(from[1], inner, gap, k));
    Path::new().polygon(out.chain(back).collect::<Outline>())
}

/// The glass, its dust of stars twinkling in it, fainter behind the words.
pub(super) fn glass(ui: &Ui, seed: u32) -> El {
    let dust = |halo: bool| {
        swaying(
            ui,
            || true,
            move |[w, h], t, mut shape| {
                let count = (w * h / 1500.0) as u32;
                for i in 0..count {
                    let q = seed + i * 5;
                    let (x, y) = (noise(q + 1) * w, noise(q + 2) * h);
                    let big = noise(q + 4).powi(3);
                    let twinkle = 0.6 + 0.4 * wave(t, 0.4 + 0.8 * noise(q + 3), i as f32 * 1.7);
                    let faint = if x < w * 0.74 { 0.35 } else { 1.0 };
                    let strong = (0.25 + 0.75 * big) * twinkle * 0.7 * faint;
                    let color = Color::srgb(if noise(q + 5) < 0.2 { LEMON } else { 0xdff6ff });
                    let r = 0.45 + 0.9 * big;
                    // A star's glow is two faint discs, not a blur: the blur took 3 ms of the graphics chip's time each frame.
                    let discs: &[[f32; 2]] = if halo { &[[4.5, 0.16], [2.6, 0.22]] } else { &[[1.0, 1.0]] };
                    for [wide, part] in discs {
                        shape = shape.fill(super::shapes::circle(x, y, r * wide), color.alpha(part * strong));
                    }
                }
                shape
            },
        )
    };
    el().clip_rounded(CORNER)
        .backdrop_blur(GLASS.blur)
        .fill(Color::srgb(GLASS.tint).alpha(GLASS.dark))
        .child(behind(dust(true)))
        .child(behind(dust(false)))
}

/// A line between two groups of items.
pub fn rule(el: El) -> El {
    el.fill(Color::srgb(PALE_LEMON).alpha(0.35))
}

/// How wide the thumb of a menu too tall for the window is.
pub const THUMB: f32 = 4.0;

/// That thumb, in the pane.
pub fn thumb(el: El) -> El {
    el.child(behind(canvas_with(|[w, h], _| Shape::new().fill(rounded(w, h, w / 2.0), Color::srgb(PALE_LEMON).alpha(0.8)))))
}

/// What a row's flag goes by.
#[derive(Clone, Copy, Default)]
struct Doing {
    lit: bool,
    /// Its submenu is open, and it isn't lit.
    held: bool,
    still: bool,
}

#[derive(Clone)]
struct Springs {
    doing: Doing,
    lit: Glide,
    held: Glide,
    /// How far the flag is out, and how strong it is where it's held.
    at: [f32; 2],
    /// The row's width, as last painted.
    wide: Rc<Cell<f32>>,
    /// Where the black words' window is, and the words in it, which puts them back over the cream ones.
    window: Live<[f32; 2]>,
    words: Live<[f32; 2]>,
    nudge: Live<[f32; 2]>,
}

impl Default for Springs {
    fn default() -> Self {
        let (doing, lit, held, at, wide) = Default::default();
        Springs { doing, lit, held, at, wide, window: Live::new([-AWAY, 0.0]), words: Live::new([AWAY, 0.0]), nudge: Live::new([0.0; 2]) }
    }
}

impl Moves for Springs {
    fn step(&mut self, now: f64) -> bool {
        let d = self.doing;
        let go = |g: &mut Glide, to: bool, spring: Spring| {
            let to = f32::from(u8::from(to));
            if d.still { g.land(to, now) } else { g.toward(to, spring, now) }
        };
        let out = go(&mut self.lit, d.lit, if d.lit { COMING } else { GOING }).max(0.0);
        self.at = [out, go(&mut self.held, d.held, HELD).clamp(0.0, 1.0)];
        let wide = self.wide.get();
        // The words change color where the flag's end passes.
        let end = if out > 0.98 { wide } else { ((wide + 11.0) * out - 8.0).clamp(0.0, wide) };
        let hidden = if wide > 0.0 && out > 0.003 { wide - end } else { AWAY };
        self.window.set([-hidden, 0.0]);
        self.words.set([hidden, 0.0]);
        self.nudge.set([NUDGE * out.min(1.0), 0.0]);
        // Until the row has been painted once, its width isn't known.
        !(self.lit.rests() && self.held.rests()) || (d.lit && wide <= 0.0)
    }
}

/// What the row's own handlers have seen: a row whose submenu is open stays selected, and it's lit only while the pointer or
/// the keys are on it.
#[derive(Default)]
struct On {
    pointer: bool,
    focus: bool,
}

/// The highlight of a menu's row.
pub fn highlight(ui: &Ui, d: &HighlightData, content: El, wiring: &HighlightWiring) -> El {
    let f = d.flags;
    let on = ui.local::<On>(&format!("{}\u{0}menu-on", d.key));
    let lit = f.selected && !f.off && (!f.in_use || on.borrow().pointer || on.borrow().focus);
    let doing = Doing { lit, held: f.in_use && !lit, still: ui.reduced_motion() };
    let springs = ui.moves::<Springs>(d.key, |s| s.doing = doing);
    let (moving, at, wide) = {
        let s = springs.borrow();
        (s.on_its_way(), s.at, s.wide.clone())
    };

    let smoke = smoke(ui, &content);
    let mut content = content.no_focus_ring();
    // The arrow to a submenu is the flag's color.
    for part in &mut content.children {
        if part.key_ref() == Some("chevron") {
            *part = std::mem::replace(part, el()).color(Color::srgb(LEMON));
        }
    }
    let s = springs.borrow();
    let shows = lit || f.in_use || moving || at[0] > 0.003 || at[1] > 0.003;
    // The words once more, in black, seen only as far as the flag is out.
    let inked = (lit || moving || at[0] > 0.003).then(|| {
        let mut words = content.clone().key("inked").role("none").inert().a11y_hidden().instant_changes();
        words.children.retain(|part| !part.key_ref().is_some_and(|key| key.ends_with("-beside")));
        for part in &mut words.children {
            let was = std::mem::replace(part, el()).live_offset(&s.nudge);
            // A key stays on its plate.
            *part = if was.key_ref() == Some("shortcut") { was } else { was.brightness(0.0) };
        }
        let words = rune::col().w_full().live_offset(&s.words).child(words);
        rune::col().pin(Some(0.0), Some(0.0), Some(0.0), None).clip_rounded(0.0).live_offset(&s.window).child(words).inert()
    });
    for part in &mut content.children {
        if part.key_ref().is_some_and(|key| !key.ends_with("-beside")) {
            *part = std::mem::replace(part, el()).live_offset(&s.nudge);
        }
    }
    let (seen, focus) = (on.clone(), on);
    let hears = el().key("menu-on").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    let hears = hears.on_hover_change_any(move |inside, _| seen.borrow_mut().pointer = inside);
    let content = content.chain_on_focus_change_handler(BoolHandler::any(move |now, _| focus.borrow_mut().focus = now));
    let content = content.child(hears);

    let flag = shows.then(|| {
        let (now, then, wide) = (springs.clone(), springs.clone(), wide);
        let drawn = swaying(
            ui,
            move || then.borrow().at.iter().any(|a| *a > 0.003),
            move |[w, h], t, shape| {
                wide.set(w);
                flagged(now.borrow().at, t, [w, h], shape)
            },
        );
        behind(drawn).paint_order(0)
    });
    // Its own row is painted over the ones beside it, whose edges its glow and sway reach.
    let place = rune::col().self_stretch().instant_changes().paint_order(i16::from(shows));
    place
        .child(behind(smoke))
        .child(wiring.attach(content))
        .children(flag.map(|flag| flag.paint_order(1)))
        .children(inked.map(|words| words.paint_order(2)))
}

/// The flag over a `w` × `h` row, `at` as [`Springs::at`].
fn flagged([out, held]: [f32; 2], t: f64, [w, h]: [f32; 2], mut shape: Shape) -> Shape {
    let whole = moved(&flag(t, w + 2.0 * PAST, h), -PAST, 0.0);
    if held > 0.003 {
        shape = shape.fill(whole.clone(), Color::srgb(LEMON).alpha(HELD_AT * held));
    }
    if out > 0.003 {
        let unfurled: Outline = whole.into_iter().map(|[x, y]| [FROM + (x - FROM) * out, y]).collect();
        shape = super::shapes::glow(shape, &unfurled, 7.0, Color::srgb(LEMON_GLOW), 0.45 * out.min(1.0));
        shape = shape.fill_gradient(unfurled, flat(Color::srgb(LEMON)));
    }
    shape
}

/// The thicker smoke behind a row's words, thinning out past them so that no edge of it shows on a yellow row, and behind its
/// submenu's arrow.
fn smoke(ui: &Ui, content: &El) -> El {
    let part = |key: &str| content.children.iter().find(|part| part.key_ref() == Some(key));
    let icon = part("content").is_some_and(|words| words.children.len() > 1);
    let words = content.label_ref().map_or(0.0, |label| ui.label_width(label));
    let end = if icon { 42.0 } else { 14.0 } + words + 6.0;
    let arrow = part("chevron").is_some();
    canvas_with(move |[w, h], _| {
        const BANDS: usize = 9;
        // Each takes the same share of what the ones under it let through.
        let share = 1.0 - (1.0 - GLASS.smoke).powf(1.0 / BANDS as f32);
        let mut shape = Shape::new();
        for k in 0..BANDS {
            let u = k as f32 / (BANDS - 1) as f32;
            let (more, up) = (4.0 + 56.0 * u, 3.0 * (1.0 - u));
            let end = end.min(w);
            let band = vec![[6.0, up], [end + more, up], [end + more - 8.0, h - up], [6.0, h - up]];
            shape = shape.fill(band, Color::srgb(SMOKE).alpha(share));
        }
        if arrow {
            shape = shape.fill(super::shapes::circle(w - 14.5, h / 2.0, 11.0), Color::srgb(SMOKE).alpha(GLASS.smoke));
        }
        shape
    })
    .blur(4.0)
}

/// A key's plate: its size, and how far its letters lie.
const KEY: f32 = 11.5;
const KEY_TALL: f32 = 18.0;
const KEY_LEAST: f32 = 19.0;
const KEY_GAP: f32 = 3.0;

fn key_wide(key: &str) -> f32 {
    (rune::text::advance(key, face(KEY)) + 9.0).max(KEY_LEAST).ceil()
}

/// What [`keys`] takes.
pub fn keys_size(shortcut: &str) -> (f32, f32) {
    let keys = keys_of(shortcut);
    let gaps = keys.len().saturating_sub(1) as f32 * KEY_GAP;
    (keys.iter().map(|key| key_wide(key)).sum::<f32>() + gaps, KEY_TALL)
}

/// `shortcut`, each of its keys on a small plate of its own.
pub fn keys(shortcut: &str) -> El {
    keys_on(shortcut, Color::srgb(PLATE).alpha(0.86))
}

/// [`keys`] on plates of `plate`'s color: a lighter one shows on a tooltip, which is as dark as theirs.
pub fn keys_on(shortcut: &str, plate: Color) -> El {
    row().gap(KEY_GAP).center_y().children(keys_of(shortcut).into_iter().map(|key| {
        let w = key_wide(key);
        let face_of = soft(&[[1.0, 0.5], [w, 1.0], [w - 1.0, 17.5], [0.0, 17.0]], 2.5);
        let shape = Shape::new().fill_gradient(face_of, flat(plate)).line(
            [4.0, 14.6],
            [w - 4.0, 14.6],
            1.0,
            LineCap::Round,
            Color::srgb(LEMON).alpha(0.85),
        );
        let drawn = canvas(shape).size(w, KEY_TALL).pin(Some(0.0), Some(0.0), None, None).inert();
        let letters = text(key.to_owned()).font(face(KEY)).color(Color::srgb(0xfffcd0)).mb(2.0);
        el().size(w, KEY_TALL).center().child(drawn).child(letters)
    }))
}
