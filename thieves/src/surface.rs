//! Phantom Thieves' Surface ([design/persona5/SPEC.md](../../design/persona5/SPEC.md),
//! Dialog): two offset slabs of one grey that read as one stepped shape ([`super::slabs`]), an
//! uneven off-white rim round the pair, whose top right corner is the ×, the title in black on a
//! slanted off-white bar, and a black hatched scrim. It opens as one object, which grows, overshoots and settles, and closes as one,
//! its content first.
//!
//! The slabs' shape is picked as it opens and kept while it's open: content that grows stretches it.
//! What the frame leaves of a window ([`room`]) is worked out by the functions that lay it out
//! ([`Frame`]), so a list sized before the frame is drawn fits in it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::{El, Family, LineCap, Live, Pixels, Shape, TextStyle, Transition, canvas, canvas_with, col, el};

use super::cut::{Cut, part, stretch, strips, strips_of};
use super::lettering::{self, Base, Glyph};
use super::palette::Palette;
use super::shapes::{cover, inflate, moved, noise, turned};
use super::slabs::{Content, Quad, ROOM, Recipe, slabs};
use super::sprung::{Springs, sprung};
use super::{button, fonts};
use kit::wiring::Flags;
use kit::{Room, ScrimData, Spring, Surface, SurfaceData, SurfaceParts, SurfaceWiring, Tokens, Ui};

/// The block, whole.
pub fn block(pal: Palette) -> Surface {
    Surface {
        draw: Rc::new(move |ui, data, parts, wiring| draw(pal, ui, data, parts, wiring)),
        scrim: Rc::new(move |ui, data| scrim(pal, ui, data)),
        room: Rc::new(room),
        exit: Some(CLOSES),
    }
}

/// `t` with every warning in the style's one yellow (its text and its sign), and the error's sign in the red of what's
/// wrong, whatever the primary.
pub fn signed(pal: Palette, mut t: Tokens) -> Tokens {
    (t.kit.c.warning.icon, t.kit.c.warning.fg) = (pal.yellow, pal.yellow);
    t.kit.c.danger.icon = pal.wrong;
    t
}

/// The tokens of what's on the slabs, from Phantom's in Dark: it reads in the off-white, its quieter text
/// a little greyer, all of it in the rounded face.
pub fn tokens(pal: Palette, mut tokens: Tokens) -> Tokens {
    let k = &mut tokens.kit;
    let c = &mut k.c;
    (c.text_strong, c.text_base, c.icon_base) = (pal.paper, pal.paper, pal.paper);
    (c.text_weak, c.text_muted, c.text_faint) = (pal.surface_muted, pal.surface_muted, pal.surface_muted);
    let ty = &mut k.ty;
    for each in [
        &mut ty.ui,
        &mut ty.ui_medium,
        &mut ty.ui_compact,
        &mut ty.small,
        &mut ty.small_medium,
        &mut ty.body,
        &mut ty.body_medium,
        &mut ty.text_small,
        &mut ty.text_small_medium,
        &mut ty.text_xsmall,
        &mut ty.text_xsmall_medium,
    ] {
        *each = TextStyle { weight: 700.0, ..*each }.family(Family::Named(fonts::ROUNDED));
    }
    tokens
}

/// The tokens of what's on the window's plates and panels: as on the slabs, but in the off-white however quiet, since
/// grey means off there. The count beside the status bar's notice, the one text in that size, keeps its face with its
/// pill, which has no look of this style yet.
pub fn plated(pal: Palette, on: Tokens) -> Tokens {
    let count = on.kit.ty.text_xsmall_medium;
    let mut tokens = tokens(pal, on);
    let c = &mut tokens.kit.c;
    (c.text_weak, c.text_muted, c.text_faint) = (pal.paper, pal.paper, pal.paper);
    tokens.kit.ty.text_xsmall_medium = count;
    tokens
}

/// The widest its content gets, where it asks for no width.
const WIDTH: f32 = 484.0;
/// The bar's tilt, and its title's with it.
const TILT: f32 = 1.6 * std::f32::consts::PI / 180.0;
/// Between the title's bar and the body, and between the body and the buttons: as designed, and
/// in the lowest window, whose height a list needs.
const GAPS: [[f32; 2]; 2] = [[22.0, 18.0], [8.0, 6.0]];
/// The heights of window the gaps go between those in.
const LOW: [f32; 2] = [340.0, 480.0];
/// Between the bar and the content's right side, which the × reaches into.
const CLOSE: f32 = 38.0;
/// A row of buttons, each with the room its shadow and swell take.
const BUTTONS: f32 = button::HEIGHT;
/// The title's sizes: as designed, and smaller where a name would have to be cut to almost nothing.
const SIZES: [f32; 3] = [23.0, 20.0, 17.0];
/// The least of a name a title shows before it's set smaller, in characters.
const NAME: usize = 16;

/// How the frame is laid out in a window, before its body's height is known.
struct Frame {
    /// The window, less what it keeps free at its top.
    win: (f32, f32),
    top: f32,
    w: f32,
    bar_w: f32,
    title: Title,
    gaps: [f32; 2],
}

impl Frame {
    fn of(data: &SurfaceData) -> Frame {
        // Its first view may come before the window's size does.
        let (win_w, win_h) = data.window.unwrap_or((960.0, 600.0));
        let win = (win_w, win_h - data.top);
        let w = data.width.unwrap_or(WIDTH).min(win_w - 2.0 * ROOM[0]);
        let bar_w = if data.closes { w - CLOSE } else { w };
        let k = ((win.1 - LOW[0]) / (LOW[1] - LOW[0])).clamp(0.0, 1.0);
        let gaps = std::array::from_fn(|i| GAPS[1][i] + (GAPS[0][i] - GAPS[1][i]) * k);
        Frame { win, top: data.top, w, bar_w, title: Title::fit(data, bar_w - 28.0), gaps }
    }

    fn bar_h(&self) -> f32 {
        self.title.h + 14.0
    }

    /// The bar with what its tilt adds.
    fn head_h(&self) -> f32 {
        self.bar_h() + self.bar_w * TILT.sin() + 4.0
    }

    /// What of the content isn't body.
    fn around_body(&self) -> f32 {
        self.head_h() + self.gaps[0] + self.gaps[1] + BUTTONS
    }

    /// The tallest its content gets: any shape's slabs and rim still fit round it.
    fn most(&self) -> f32 {
        self.win.1 - 2.0 * ROOM[1]
    }

    /// The bar over the content's box, before its tilt, and where it's turned about.
    fn bar(&self) -> (Vec<[f32; 2]>, f32) {
        let (w, h) = (self.bar_w, self.bar_h());
        (vec![[-3.0, 2.0], [w + 5.0, -5.0], [w - 2.0, h + 1.0], [6.0, h + 1.0]], (self.head_h() - h) / 2.0 + 1.0)
    }

    /// The slabs round content `h` high, in the content's points.
    fn slabs(&self, recipe: &Recipe, h: f32) -> [Quad; 2] {
        let (bar, y) = self.bar();
        // Where the bar's top edge, turned with it, passes the content's sides.
        let ends = turned(&bar[..2], -TILT, self.bar_w / 2.0, self.bar_h() / 2.0);
        let slope = (ends[1][1] - ends[0][1]) / (ends[1][0] - ends[0][0]);
        let top = [0.0, self.w].map(|x| y + ends[0][1] + slope * (x - ends[0][0]));
        slabs(recipe, Content { w: self.w, h, top }, self.win)
    }

    /// Where content `h` high lies in the window.
    fn at(&self, h: f32) -> [f32; 2] {
        [(self.win.0 - self.w) / 2.0, (self.win.1 - h) / 2.0]
    }
}

fn room(_: &Ui, data: &SurfaceData) -> Room {
    let frame = Frame::of(data);
    Room { width: frame.w, taken: data.window.map_or(0.0, |(_, h)| h) - (frame.most() - frame.around_body()) }
}

/// A title as it fits its bar: two lines at most, the name in it cut in its middle.
struct Title {
    text: String,
    lines: Vec<Vec<Glyph>>,
    /// A line's height.
    line: f32,
    h: f32,
}

impl Title {
    fn fit(data: &SurfaceData, w: f32) -> Title {
        let name = data.name_in_title.clone().unwrap_or(0..data.title.len());
        let (before, after) = (&data.title[..name.start], &data.title[name.end..]);
        let name = &data.title[name];
        let whole = name.chars().count();
        for (i, size) in SIZES.into_iter().enumerate() {
            let line = (size * 1.1).round();
            let set = |keep: usize| {
                let text = format!("{before}{}{after}", middle_cut(name, keep));
                let lines = lettering::wrap(lettering::glyphs(data.title, &text, Base::Geometric, size, line), w);
                let h = lines.len() as f32 * line;
                Title { text, lines, line, h }
            };
            let fits = |t: &Title| t.lines.len() <= 2 && t.lines.iter().all(|l| lettering::width(l) <= w + 1.0);
            let least = if i + 1 < SIZES.len() { NAME.min(whole) } else { 1 };
            if !fits(&set(least)) && i + 1 < SIZES.len() {
                continue;
            }
            // The most of the name that fits.
            let (mut keep, mut over) = (least, whole + 1);
            while over - keep > 1 {
                let mid = (keep + over) / 2;
                if fits(&set(mid)) { keep = mid } else { over = mid }
            }
            return set(keep);
        }
        unreachable!("the last size returns")
    }
}
/// `name` with its middle cut out, `keep` characters left.
fn middle_cut(name: &str, keep: usize) -> String {
    let n = name.chars().count();
    if n <= keep {
        return name.to_owned();
    }
    let head = keep.div_ceil(2);
    name.chars().take(head).chain(std::iter::once('…')).chain(name.chars().skip(n - (keep - head))).collect()
}

/// What an open surface keeps: when it opened, its shape's seed, and its content's height as last
/// laid out.
#[derive(Default)]
struct Open {
    since: Option<f64>,
    /// It has opened: only the hatch behind it still moves, and that's painted by itself.
    open: bool,
    seed: u32,
    height: Rc<Cell<f32>>,
}

/// How long it takes to open, and to close: its slabs are gone by 0.13, and the scrim after.
const OPENS: f32 = 0.2;
const CLOSES: f32 = 0.2;

/// Eases out, past 1 by about a twentieth and back.
fn snap(u: f32) -> f32 {
    let (x, over) = ((u / OPENS).clamp(0.0, 1.0) - 1.0, 0.9);
    1.0 + (over + 1.0) * x.powi(3) + over * x * x
}

fn draw(pal: Palette, ui: &Ui, data: &SurfaceData, parts: SurfaceParts, wiring: &SurfaceWiring) -> Vec<El> {
    let key = data.key;
    let frame = Rc::new(Frame::of(data));
    let still = ui.reduced_motion();
    let (u, seed, height) = {
        let open = ui.local::<Open>(&format!("{key}\u{0}surface"));
        let mut open = open.borrow_mut();
        // Read until it has opened; with nothing moving, once, for the shape.
        let landed = still || open.open;
        let now = if landed && open.seed != 0 { 0.0 } else { ui.clock() };
        let since = *open.since.get_or_insert(now);
        if open.seed == 0 {
            open.seed = (now.to_bits() as u32 ^ (now.to_bits() >> 32) as u32) | 1;
        }
        let u = if landed { f32::MAX } else { (now - since) as f32 };
        open.open = u >= OPENS;
        (u, open.seed, open.height.clone())
    };
    let leaving = !data.gone.rests();
    let leaves = |part: fn(&Leaves) -> f32| data.gone.live(move |gone| part(&Leaves::at(gone * CLOSES)));

    // A body that clips what it scrolls comes with room at its sides: that goes past the frame's content, so the body's
    // own lies in line with the title and the buttons.
    let pad = parts.body_pad;
    let body = if pad > 0.0 { parts.body.mx(-pad).w(frame.w + 2.0 * pad) } else { parts.body };
    let laid = height.clone();
    let panel = col().w(frame.w).max_h(frame.most()).on_layout_any(move |[_, _, _, h], tx| {
        // What takes the pointer follows in the frame this asks for; the slabs are painted by this one's.
        if (laid.replace(h) - h).abs() < 0.01 {
            tx.live_only();
        }
    });
    // As last laid out; before the first time, as tall as it is with no body.
    let h = if height.get() > 0.0 { height.get() } else { frame.around_body() };
    let recipe = Recipe::seeded(seed);
    let quads = frame.slabs(&recipe, h);
    let mut closing = None;
    let close = wiring.close(|flags| {
        closing = Some(flags);
        el().size(HIT, HIT)
    });
    // Placed with its behaviour on it: the wiring keeps an element round what it's given.
    let [x, y] = Corner::of(&quads[0]).at.map(|p| p - HIT / 2.0);
    let close = close.map(|close| close.pin(Some(x), Some(y), None, None));
    // The content shows once the slabs lie at their own tilts.
    // Never quite 0: Rune takes what's at 0 as hidden, and a key pressed meanwhile (Return, Tab) and the
    // default button's focus would miss it.
    let shown = if still { 1.0 } else { ((u - 0.055) / 0.025).clamp(0.001, 1.0) };
    let shown = data.gone.live(move |gone| shown * Leaves::at(gone * CLOSES).content);
    let content = col()
        .w_full()
        .shrink()
        .min_h(0.0)
        .child(head(pal, key, &frame, data.title, close))
        .child(el().h(frame.gaps[0]))
        .child(body)
        .child(el().h(frame.gaps[1]))
        .child(parts.buttons)
        .live_opacity(&shown);
    let framed = frame.clone();
    let turned = leaving.then(|| Turned { fan: leaves(|l| l.fan), shows: leaves(|l| l.slabs) });
    // Drawn again alone as the × lights up.
    let slabs = sprung(ui, &format!("{key}\u{0}slabs"), el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)), move |s| {
        slabs_drawn(pal, framed.clone(), seed, u, turned.clone(), closing.map(|flags| Mark::of(s, flags)), s.ui)
    });
    let panel = wiring.panel(panel.child(slabs).children(reach(key, &quads, wiring)).child(content));

    let k = within(0.55 + 0.45 * snap(u), &quads, frame.at(h), frame.win);
    wiring.shows(&shown);
    let whole = el()
        .key(format!("{key}-layer"))
        .pin(Some(0.0), Some(frame.top), Some(0.0), Some(0.0))
        .center()
        .child(panel)
        .pixel_snap(false)
        .instant_changes()
        // It comes and goes by the poses above, not Rune's fade.
        .transition(Transition::none());
    // Not a matrix: a popup anchored in it takes its scale, but not one bound to a value. Under such a one Rune sets type at the
    // nearest of a few sizes, too, which shows once it's smaller than 0.92: by then none of the content is left, unless it was
    // closed as it opened. For those two the view is built for each frame.
    let whole = match leaving {
        false => whole.scale(k),
        true if u >= OPENS && !wiring.holds_popups() => whole.live_scale(&data.gone.live(move |gone| k * Leaves::at(gone * CLOSES).scale)),
        true => whole.scale(k * Leaves::at(data.gone.get() * CLOSES).scale),
    };
    vec![whole]
}

/// How the slabs lie as it leaves: how far they're turned back, and how opaque they are.
#[derive(Clone)]
struct Turned {
    fan: Live<f32>,
    shows: Live<f32>,
}

/// How it's drawn `v` seconds into its closing, on top of how open it is: the content goes first, then
/// the slabs turn back over each other as all of it shrinks and fades.
struct Leaves {
    scale: f32,
    slabs: f32,
    /// How far the slabs turn back, as they come in opening.
    fan: f32,
    content: f32,
}

impl Leaves {
    fn at(v: f32) -> Leaves {
        let part = |from: f32, takes: f32| ((v - from) / takes).clamp(0.0, 1.0);
        Leaves {
            scale: 1.0 - 0.4 * part(0.02, 0.11).powi(2),
            slabs: 1.0 - part(0.06, 0.07),
            fan: part(0.055, 0.075).powi(2),
            content: 1.0 - part(0.0, 0.055),
        }
    }
}

fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

/// The scale `k`, its overshoot cut so that no corner of the slabs or their rim passes the window's
/// edge: the whole surface gives way together.
fn within(k: f32, quads: &[Quad; 2], [x0, y0]: [f32; 2], (win_w, win_h): (f32, f32)) -> f32 {
    /// The most it overshoots by.
    const MOST: f32 = 0.0545;
    let half = |p: f32, win: f32| ((p - win / 2.0).abs() + RIM) / (win / 2.0 - 2.0);
    let reach = quads.iter().flatten().map(|p| half(x0 + p[0], win_w).max(half(y0 + p[1], win_h))).fold(0.0, f32::max);
    1.0 + (k - 1.0) * if k > 1.0 { ((1.0 / reach - 1.0) / MOST).clamp(0.0, 1.0) } else { 1.0 }
}

/// The most the rim goes past a slab's corner.
const RIM: f32 = 11.5;

/// The rim round a slab: each side thin at one end and thick at the other, as `seed` picks. `k`
/// scales it.
fn rim(seed: u32, i: usize, q: &[[f32; 2]], k: f32) -> Vec<[f32; 2]> {
    let r = |n: usize| noise(seed.wrapping_mul(7717).wrapping_add((n + 8 * i) as u32));
    widened(
        q,
        std::array::from_fn(|s| {
            let (thin, thick) = (1.5 + r(s), 4.5 + 3.0 * r(s + 4));
            let ends = if (s + seed as usize).is_multiple_of(2) { [thin, thick] } else { [thick, thin] };
            ends.map(|v| v * k)
        }),
    )
}

/// How much of the rim there's room for: it stops 2 points short of the window's edge.
fn rim_scale(quads: &[Quad; 2], [x0, y0]: [f32; 2], (win_w, win_h): (f32, f32)) -> f32 {
    let room = quads.iter().flatten().fold(f32::MAX, |r, p| {
        let (x, y) = (x0 + p[0], y0 + p[1]);
        r.min(x).min(y).min(win_w - x).min(win_h - y)
    });
    ((room - 2.0) / RIM).clamp(0.0, 1.0)
}

/// A clockwise quad with each side moved out, by one distance at its start and another at its end.
fn widened(q: &[[f32; 2]], ends: [[f32; 2]; 4]) -> Vec<[f32; 2]> {
    let side = |i: usize| {
        let (a, b) = (q[i], q[(i + 1) % 4]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dy).max(1e-4);
        let out = |p: [f32; 2], d: f32| [p[0] + dy / l * d, p[1] - dx / l * d];
        (out(a, ends[i][0]), out(b, ends[i][1]))
    };
    (0..4)
        .map(|i| {
            let ((a, b), (c, d)) = (side((i + 3) % 4), side(i));
            let (r, s) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
            let t = ((c[0] - a[0]) * s[1] - (c[1] - a[1]) * s[0]) / (r[0] * s[1] - r[1] * s[0]);
            [a[0] + r[0] * t, a[1] + r[1] * t]
        })
        .collect()
}

/// The slabs in their rim and the × in its corner, `u` seconds into their opening: each slab turns to its
/// own tilt first, the × with its slab. Shaped as they're painted, by the height laid out in the same
/// frame, so content that grows never shows past them.
fn slabs_drawn(pal: Palette, frame: Rc<Frame>, seed: u32, u: f32, leaves: Option<Turned>, mark: Option<Mark>, ui: &Ui) -> El {
    let recipe = Recipe::seeded(seed);
    let fan = (1.0 - u / 0.055).max(0.0).powf(1.5);
    let alpha = (u / 0.03).clamp(0.0, 1.0);
    let draw = move |[_, h]: [f32; 2], fan: f32, shape: Shape| {
        let quads = frame.slabs(&recipe, h);
        let k = rim_scale(&quads, frame.at(h), frame.win);
        let posed: [Quad; 2] = std::array::from_fn(|i| {
            let q = &quads[i];
            let mid = |axis: usize| q.iter().map(|p| p[axis]).sum::<f32>() / 4.0;
            let turned = turned(q, [-0.2, 0.15][i] * fan, mid(0), mid(1));
            std::array::from_fn(|p| turned[p])
        });
        let shape = posed.iter().enumerate().fold(shape, |shape, (i, q)| shape.cut(rim(seed, i, q, k), pal.paper));
        let shape = posed.iter().fold(shape, |shape, q| shape.cut(q.to_vec(), pal.surface));
        match &mark {
            Some(mark) => mark.draw(pal, shape, &Corner::of(&posed[0])),
            None => shape,
        }
    };
    let slabs = match leaves {
        None => canvas_with(move |size, _| draw(size, fan, Shape::new())).opacity(alpha),
        // Cut anew as they turn, with no view built for it.
        Some(Turned { fan: back, shows }) => {
            ui.canvas_on_clock(|_| f64::INFINITY, move |size, _, shape| draw(size, fan + back.get(), shape)).live_opacity(&shows)
        }
    };
    slabs.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
}

/// The slabs' own areas, for the pointer: a box leaned as each is.
fn reach(key: &str, quads: &[Quad; 2], wiring: &SurfaceWiring) -> Vec<El> {
    quads
        .iter()
        .enumerate()
        .map(|(i, q)| {
            let c = cover(q);
            wiring.reach(el().key(format!("{key}-slab-{i}")).size(c.w, c.h).slant(c.angle).pin(Some(c.x), Some(c.y), None, None))
        })
        .collect()
}

/// The title on its bar, and the ×, whose place is in the content's points as the bar's is.
fn head(pal: Palette, key: &str, frame: &Frame, whole: &str, close: Option<El>) -> El {
    let (w, h) = (frame.bar_w, frame.bar_h());
    let (bar, y) = frame.bar();
    let title = &frame.title;
    let lines = title.lines.iter().map(|line| lettering::line(line, pal.black, pal.paper, title.line, kit::Cut::Never));
    let text = col().key(format!("{key}-title")).w(w - 28.0).h(title.h).children(lines.collect::<Vec<_>>());
    let text = if title.text == whole { text } else { text.help(whole.to_owned()) };
    let bar = el()
        .size(w, h)
        .child(canvas(Shape::new().cut(bar, pal.paper)).size(w, h).pin(Some(0.0), Some(0.0), None, None).inert())
        .child(text.pin(Some(14.0), Some((h - title.h) / 2.0), None, None))
        .rotate(-TILT);
    el().size(frame.w, frame.head_h()).child(bar.pin(Some(0.0), Some(y), None, None)).children(close)
}

/// The ×'s box, which takes the pointer.
const HIT: f32 = 32.0;
/// How far its middle is from the slab's corner, along both its edges.
const IN: f32 = 15.0;
/// How it turns red under the pointer.
const LIT: Spring = Spring { omega: 24.0, zeta: 1.0 };

/// The ×: the rim widens into the upper slab's top right corner, and a black × is cut in it.
struct Corner {
    /// Its middle, in the content's points.
    at: [f32; 2],
    /// The slab's own tilt there.
    tilt: f32,
    /// The off-white corner, in points round the middle.
    patch: Vec<[f32; 2]>,
}

impl Corner {
    fn of([left, corner, foot, _]: &Quad) -> Corner {
        let unit = |b: &[f32; 2]| {
            let (dx, dy) = (b[0] - corner[0], b[1] - corner[1]);
            let l = dx.hypot(dy);
            [dx / l, dy / l]
        };
        let (u, v) = (unit(left), unit(foot));
        // `a` along the top edge from the corner, `b` down the side.
        let inward = |a: f32, b: f32| [corner[0] + u[0] * a + v[0] * b, corner[1] + u[1] * a + v[1] * b];
        let at = inward(IN, IN);
        // Half a point over the slab's edges, so no grey shows between it and the rim.
        let patch = [inward(37.0, -0.5), inward(-0.5, -0.5), inward(-0.5, 34.0), inward(29.0, 30.0)];
        Corner { at, tilt: (-u[1]).atan2(-u[0]), patch: moved(&patch, -at[0], -at[1]) }
    }
}

/// How the × looks now: red under the pointer, inside its off-white edge; over a cyan copy with the
/// keyboard's focus; the × itself smaller while it's pressed.
struct Mark {
    lit: f32,
    focused: bool,
    pressed: bool,
}

impl Mark {
    fn of(s: &Springs, f: Flags) -> Mark {
        let on = f32::from(u8::from(f.hovered || f.pressed));
        let lit = if s.ui.reduced_motion() { on } else { s.spring("lit", on, LIT).clamp(0.0, 1.0) };
        Mark { lit, focused: f.focused, pressed: f.pressed }
    }

    fn draw(&self, pal: Palette, mut shape: Shape, corner: &Corner) -> Shape {
        let [x, y] = corner.at;
        if self.focused {
            shape = shape.fill(moved(&corner.patch, x - 3.5, y + 3.5), pal.cyan);
        }
        shape = shape.fill(moved(&corner.patch, x, y), pal.paper);
        if self.lit > 0.0 {
            shape = shape.fill(moved(&inflate(&corner.patch, -3.0), x, y), pal.primary.alpha(self.lit));
        }
        let (r, ink) = (if self.pressed { 4.5 } else { 5.0 }, pal.black.mix(pal.on_primary, self.lit));
        [1.0, -1.0].into_iter().fold(shape, |shape, d| {
            let ends = turned(&[[x - r, y - r * d], [x + r, y + r * d]], corner.tilt, x, y);
            shape.line(ends[0], ends[1], 2.8, LineCap::Butt, ink)
        })
    }
}

/// The window behind: black, under charcoal lines on the slant that drift right, 9 points a second,
/// swept in from the left.
/// The hatch's seconds: it drifts for as long as something is open.
#[derive(Default)]
struct Hatch {
    since: Option<f64>,
    /// Where it stopped, not running: it goes on from there.
    held: Option<f32>,
}

impl Hatch {
    /// Its seconds at `now`; `still`, it stops once it has covered the window.
    fn at(&mut self, still: bool, now: f64) -> f32 {
        if let Some(held) = self.held.filter(|_| still) {
            return held;
        }
        if let Some(held) = self.held.take() {
            self.since = Some(now - f64::from(held));
        }
        let t = (now - *self.since.get_or_insert(now)) as f32;
        self.held = (still && t >= OPENS).then_some(t);
        t
    }
}

fn scrim(pal: Palette, ui: &Ui, data: &ScrimData) -> El {
    let window @ (w, h) = data.window.unwrap_or((960.0, 600.0));
    // Its seconds, and how far in it is.
    let hatch = (!ui.reduced_motion()).then(|| ui.local::<Hatch>(data.key));
    let [now, painted] = ui.clocks();
    let t = hatch.as_ref().map(|hatch| hatch.borrow_mut().at(!ui.runs(), now));
    let came = t.map_or(1.0, |t| ease_out(t / OPENS));
    let left = |gone: f32| 1.0 - ease_out(gone);
    let drawn = match hatch {
        // All the way in, only its lines move: one tile of them, made anew for each picture.
        Some(hatch) if came >= 1.0 && ui.runs() && data.gone.rests() => {
            let tile = ui.local::<Tile>(data.key);
            let host = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
            vec![ui.turning(data.key, host, [f64::from(PITCH / DRIFT), 1.0 / 120.0], move |at, now| {
                // Read, so this runs again for the next picture.
                at.get();
                woven(pal, &tile, hatch.borrow_mut().at(false, now))
            })]
        }
        // All the way in and standing still.
        _ if came >= 1.0 && data.gone.rests() => vec![woven(pal, &ui.local::<Tile>(data.key), t.unwrap_or(0.0))],
        // On its way out, its edge sweeps back: painted from the clock, with no view built for it.
        Some(hatch) if came >= 1.0 && ui.runs() => {
            let ahead = now - painted;
            let k = data.gone.live(left);
            strips_of([w, h], 32.0, |between| {
                let (hatch, k) = (hatch.clone(), k.clone());
                ui.canvas_on_clock(
                    |_| 0.0,
                    move |_, at, shape| {
                        let t = hatch.borrow_mut().at(false, at + ahead);
                        hatched(pal, shape, window, t, k.get(), between)
                    },
                )
            })
        }
        _ => {
            if t.is_some_and(|t| t < OPENS) {
                ui.clock();
            }
            let k = came * left(data.gone.get());
            strips([w, h], 32.0, |shape, between| hatched(pal, shape, window, t.unwrap_or(0.0), k, between))
        }
    };
    el().children(drawn)
        // The strips come with the first line in them: whole, not fading in.
        .instant_changes()
        .transition(Transition::none())
}

/// How far apart the scrim's lines are, across, and how far they drift in a second.
const PITCH: f32 = 14.0;
const DRIFT: f32 = 9.0;
/// The scrim's black and its lines.
const VEIL: f32 = 0.62;
const INK: f32 = 0.6;
/// A line's half width.
const HALF: f32 = 1.0;

/// A [`PITCH`] square of the scrim, with two pixels to a point, and the picture it holds.
#[derive(Default)]
struct Tile {
    pixels: Pixels,
    holds: Vec<u8>,
}

/// The whole scrim `t` seconds in, once it's all the way in: a tile of it, repeated. Its lines would shade the window three
/// times over, stroke by stroke; this shades it once. Each pixel is what [`hatched`] leaves there.
fn woven(pal: Palette, tile: &RefCell<Tile>, t: f32) -> El {
    const DENSITY: f32 = 2.0;
    let side = (PITCH * DENSITY) as u32;
    let black = pal.black.premul_srgb(VEIL);
    let line = pal.scrim_lines.premul_srgb(INK);
    let drift = (t * DRIFT).rem_euclid(PITCH);
    let mut rgba = Vec::with_capacity((side * side * 4) as usize);
    for (x, y) in (0..side).flat_map(|y| (0..side).map(move |x| (x, y))) {
        // A line runs on the slant through every point whose x + y is the drift, and each pitch from it.
        let on = ((x + y + 1) as f32 / DENSITY - drift).rem_euclid(PITCH);
        let off = on.min(PITCH - on) * std::f32::consts::FRAC_1_SQRT_2;
        let cover = (0.5 - (off - HALF) * DENSITY).clamp(0.0, 1.0);
        let pixel: [f32; 4] = std::array::from_fn(|i| line[i] * cover + black[i] * (1.0 - line[3] * cover));
        let straight = |i: usize| if i < 3 { pixel[i] / pixel[3] } else { pixel[i] };
        rgba.extend((0..4).map(|i| (straight(i) * 255.0).round() as u8));
    }
    let mut tile = tile.borrow_mut();
    if tile.holds != rgba {
        tile.pixels.set(side, side, rgba.clone());
        tile.holds = rgba;
    }
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .pixels_tile(&tile.pixels, [PITCH; 2])
        .instant_changes()
        .transition(Transition::none())
}

/// The scrim's black and its lines `between` two heights of the window, `t` seconds in and `k` of the way across.
fn hatched(pal: Palette, shape: Shape, (w, h): (f32, f32), t: f32, k: f32, between: [f32; 2]) -> Shape {
    if k <= 0.001 {
        return shape;
    }
    /// How far the sweep's edge leans.
    const LEAN: f32 = 80.0;
    let x = (w + LEAN) * k - LEAN;
    // Once it's all the way in, a box: a box is shaded once, and two triangles twice.
    let mut shape = match x >= w {
        true => shape.rect([0.0, between[0], w, between[1] - between[0]], pal.black.alpha(VEIL)),
        false => shape.fill(part(&[[-1.0, 0.0], [x + LEAN, 0.0], [x, h], [-1.0, h]], between), pal.black.alpha(VEIL)),
    };
    let color = pal.scrim_lines.alpha(INK * k);
    let mut at = -h - PITCH + (t * DRIFT).rem_euclid(PITCH);
    while at < w {
        // The line runs through (at + u, h - u), as far as the window and the sweep's edge.
        let (from, to) = ((-at).max(0.0), h.min(w - at).min((x - at) / (1.0 - LEAN / h)));
        if to > from
            && let Some([a, b]) = stretch([[at + from, h - from], [at + to, h - to]], between)
        {
            shape = shape.segment(a, b, 2.0 * HALF, LineCap::Butt, color);
        }
        at += PITCH;
    }
    shape
}

#[cfg(test)]
mod tests {
    use rune::render::cpu_boot::{Scene, Target, paint};
    use rune::{Color, Env, Runtime};

    use super::*;
    use kit::Level;

    /// Once the scrim is all the way in, its repeated tile leaves what its strokes would.
    #[test]
    fn the_scrims_tile_is_what_its_strokes_draw() {
        const SIZE: (f32, f32) = (280.0, 196.0);
        type State = (RefCell<Tile>, f32, bool);
        let painted = |t: f32, strokes: bool| {
            let view = |(tile, t, strokes): &State, _: &mut rune::Cx<State>| {
                let (pal, t) = (Palette::default(), *t);
                let drawn = match *strokes {
                    true => strips([SIZE.0, SIZE.1], 32.0, |shape, between| hatched(pal, shape, SIZE, t, 1.0, between)),
                    false => vec![woven(pal, tile, t)],
                };
                el().w_full().h_full().fill(Color::srgb(0xd8d2c8)).children(drawn)
            };
            let mut rt = Runtime::new((RefCell::default(), t, strokes), view, SIZE, Env { system_dark: true, scale: 2.0 });
            rt.frame(0.0);
            rt.frame(1.0);
            let (w, h) = ((SIZE.0 * 2.0) as u32, (SIZE.1 * 2.0) as u32);
            let scene = Scene::new(&rt.instances, &rt.text.atlas, &rt.images, (w, h), rt.clear_color()).srgb_blend(rt.srgb_blend());
            let mut bytes = vec![0; (w * h * 4) as usize];
            paint(&scene, &mut Target::new(&mut bytes, w, h), 1).expect("drawn without a graphics chip");
            bytes
        };
        for t in [0.0, 0.25, 0.7, 1.1, 5.0] {
            let [strokes, tile] = [true, false].map(|s| painted(t, s));
            // A tile's colors are rounded to bytes once more. At the window's very edge the strokes' ends, cut square to
            // them, leave nicks, which the tile fills.
            let inner = |(i, _): &(usize, _)| (4..556).contains(&(i % 560)) && (4..388).contains(&(i / 560));
            let pixels = strokes.as_chunks::<4>().0.iter().zip(tile.as_chunks::<4>().0).enumerate().filter(inner);
            let most = pixels.flat_map(|(_, (a, b))| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b))).max();
            assert_eq!(most.map(|d| d <= 1), Some(true), "at {t} s: {most:?} off");
        }
    }

    fn data(title: &str, window: (f32, f32), level: Level) -> SurfaceData<'_> {
        let sheet = level == Level::Sheet;
        SurfaceData {
            key: "t",
            level,
            kind: None,
            window: Some(window),
            top: if sheet { 52.0 } else { 0.0 },
            width: sheet.then_some(760.0),
            closes: !sheet,
            title,
            name_in_title: None,
            gone: Default::default(),
        }
    }

    const LONG: &str = "Sousou.no.Frieren.S01E01.Complete.2160p.BluRay.Remux.HEVC.DTS-HD.MA.5.1-Group.mkv is already in Downloads";

    /// The room a body is told it has is what every shape leaves: content that fills it keeps its slabs,
    /// their rim and what the opening overshoots inside the window.
    #[test]
    fn the_room_is_what_the_frame_leaves() {
        for place in [Level::Dialog, Level::Sheet] {
            for win in [(640.0, 320.0), (640.0, 420.0), (960.0, 600.0), (1600.0, 1000.0)] {
                for title in ["Open 12 files?", LONG] {
                    let d = data(title, win, place);
                    let frame = Frame::of(&d);
                    let room = room(&Ui::of(super::super::built()), &d);
                    let body = win.1 - room.taken;
                    assert_eq!(room.width, frame.w);
                    let h = body + frame.around_body();
                    assert!((h - frame.most()).abs() < 0.01, "a body that fills its room makes the content {h}, of {}", frame.most());
                    for seed in 0..2000 {
                        let quads = frame.slabs(&Recipe::seeded(seed), h);
                        let at = frame.at(h);
                        let k = rim_scale(&quads, at, frame.win);
                        // The ×'s corner, and all of what takes its click.
                        let corner = Corner::of(&quads[0]);
                        let hit = [[-16.0, -16.0], [16.0, -16.0], [16.0, 16.0], [-16.0, 16.0]];
                        for p in corner.patch.iter().chain(&hit) {
                            let (x, y) = (at[0] + corner.at[0] + p[0], at[1] + corner.at[1] + p[1]);
                            assert!(
                                x >= 2.0 && x <= frame.win.0 - 2.0 && y >= 2.0 && y <= frame.win.1 - 2.0,
                                "seed {seed} in {win:?}: the × at {x},{y} is off the window"
                            );
                        }
                        // A sheet has no ×, and its bar takes the width.
                        if place == Level::Dialog {
                            let (bar, y) = frame.bar();
                            let bar = turned(&bar, -TILT, frame.bar_w / 2.0, frame.bar_h() / 2.0);
                            let end = bar.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
                            assert!(
                                corner.at[0] - 16.0 > end,
                                "seed {seed} in {win:?}: the × at {:?} is on the bar, to {end}, {y}",
                                corner.at
                            );
                        }
                        for (i, q) in quads.iter().enumerate() {
                            for p in rim(seed, i, &moved(q, at[0], at[1]), k) {
                                assert!(
                                    p[0] >= 0.0 && p[0] <= frame.win.0 && p[1] >= 0.0 && p[1] <= frame.win.1,
                                    "seed {seed} in {win:?}: {p:?} is off the window"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_dialog_has_room_for_a_list_in_the_smallest_window() {
        for title in ["Move poster.jpg to", LONG] {
            let room = room(&Ui::of(super::super::built()), &data(title, (640.0, 320.0), Level::Dialog));
            assert!(320.0 - room.taken >= 90.0, "{} left for the body under {title}", 320.0 - room.taken);
        }
    }

    #[test]
    fn a_long_title_keeps_to_two_lines_and_its_question() {
        let mut d = data(LONG, (960.0, 600.0), Level::Dialog);
        d.name_in_title = Some(0..LONG.find(" is already").unwrap());
        let t = Title::fit(&d, 418.0);
        assert!(t.h <= 2.0 * t.line + 1.0 && t.text.contains('…') && t.text.ends_with(" is already in Downloads"), "{}", t.text);
    }

    /// At every width where the whole title takes two lines, nothing of the name is cut: the space a
    /// line is broken after takes no room from the name.
    #[test]
    fn a_name_is_cut_only_when_the_whole_title_takes_more_than_two_lines() {
        let title = "debian-13.7.0-amd64-netinst.iso is already in Clash";
        let mut d = data(title, (960.0, 600.0), Level::Dialog);
        d.name_in_title = Some(0..title.find(" is already").unwrap());
        let line = (SIZES[0] * 1.1).round();
        let mut whole = 0;
        for w in 300..700 {
            let w = w as f32;
            let lines = lettering::wrap(lettering::glyphs(title, title, Base::Geometric, SIZES[0], line), w);
            let widest = lines.iter().map(|l| lettering::width(l)).fold(0.0, f32::max);
            if lines.len() <= 2 && widest <= w {
                whole += 1;
                assert_eq!(Title::fit(&d, w).text, title, "{w} wide");
            }
        }
        assert!(whole > 100, "{whole} widths have room for it");
    }

    /// Every kind of question, whatever the name in it: two lines at most, none past the bar nor with a
    /// space at an end, and the question's own words whole.
    #[test]
    fn a_title_stays_in_its_bar_whatever_its_name() {
        let names = [
            "a",
            "debian-13.7.0-amd64-netinst.iso",
            "Sousou.no.Frieren.S01E01.Complete.2160p.BluRay.Remux.HEVC.DTS-HD.MA.5.1-Group.mkv",
            "The Long Way Home (2011) Complete Series [1080p BluRay x265]",
            "Музейные записи, том второй, полное собрание",
            "シーズン6 - 長い道のり",
        ];
        let kinds = [
            ("", " is already in Downloads"),
            ("", " can't go into Films\u{a0}·\u{a0}2\u{a0}of\u{a0}12"),
            ("A new name for ", " in Downloads"),
            ("Move ", " to"),
            ("Replace your ", " with the torrent's? Yours goes to the Trash."),
        ];
        for name in names {
            for (before, after) in kinds {
                let title = format!("{before}{name}{after}");
                let mut d = data(&title, (960.0, 600.0), Level::Dialog);
                d.name_in_title = Some(before.len()..before.len() + name.len());
                for w in (400..720).step_by(20) {
                    let w = w as f32;
                    let t = Title::fit(&d, w);
                    let lines: Vec<String> = t.lines.iter().map(|l| l.iter().map(|g| g.text.as_str()).collect()).collect();
                    assert!(lines.len() <= 2 && t.lines.iter().all(|l| lettering::width(l) <= w + 1.0), "{w} wide: {lines:?}");
                    assert!(lines.iter().all(|l| l.trim() == l && !l.is_empty()), "{w} wide: {lines:?}");
                    assert!(t.text.starts_with(before) && t.text.ends_with(after), "{w} wide: {lines:?}");
                }
            }
        }
    }
}
