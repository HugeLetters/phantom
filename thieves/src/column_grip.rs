//! The Phantom Thieves' column grip ([SPEC: Column titles](../../design/persona5/SPEC.md#the-list), the
//! user's choice): a red zigzag under the title the pointer is on, thicker while pressed. A title being dragged is
//! a red slab with off-white letters, wiped in from the left, that glides from place to place as its column moves;
//! let go, the slab draws back to the left while it lands.

use rune::{Color, El, Live, Shape, canvas, el, row};
use rune_kit::SortDir;

use super::lettering::{self, Base, Glyph};
use super::palette::Palette;
use super::shapes::{Zigzag, clip_convex};
use kit::{Cut, Glide, GripData, Icon, Moves, Spring, Ui};

const HOVER: Spring = Spring { omega: 22.0, zeta: 1.0 };
const TAKEN: Spring = Spring { omega: 20.0, zeta: 0.62 };
const LEFT: Spring = Spring { omega: 26.0, zeta: 1.0 };
/// The slab keeps up with its column's place.
const GOES: Spring = Spring { omega: 26.0, zeta: 0.75 };
/// The title's line and its sort mark, as the list's header sets them.
const LINE: f32 = 18.0;
const MARK: f32 = 14.0;
const MARK_GAP: f32 = 2.0;
/// Past this the slab is there to see.
const SEEN: f32 = 0.004;

/// What the title is doing, as the view last saw it.
#[derive(Clone, Copy, Default)]
struct Doing {
    hovered: bool,
    pressed: bool,
    dragged: bool,
    /// The window reduces motion: everything is where it ends at once.
    still: bool,
    /// Its place in the list, and its width.
    start: f32,
    width: f32,
}

/// How far each has come, 0–1.
#[derive(Clone, Copy, Default)]
struct Amounts {
    hover: f32,
    held: f32,
    taken: f32,
}

#[derive(Clone)]
struct Slab {
    doing: Doing,
    glides: [Glide; 4],
    at: Amounts,
    /// From its column's place to where the slab is.
    offset: Live<[f32; 2]>,
    /// How much of the title is in the slab's letters, from the left.
    shown: Live<f32>,
}

impl Default for Slab {
    fn default() -> Self {
        let (doing, glides, at) = Default::default();
        Slab { doing, glides, at, offset: Live::new([0.0; 2]), shown: Live::new(0.0) }
    }
}

/// Where the wipe's edge is, from the grip's left.
fn edge(taken: f32, width: f32) -> f32 {
    -6.0 + (width + 14.0) * taken.clamp(0.0, 1.0)
}

impl Moves for Slab {
    fn step(&mut self, now: f64) -> bool {
        let d = self.doing;
        let on = |on: bool| f32::from(u8::from(on));
        let go = |glide: &mut Glide, to: f32, spring: Spring| {
            if d.still { glide.land(to, now) } else { glide.toward(to, spring, now) }
        };
        let [hover, held, taken, x] = &mut self.glides;
        let hover = go(hover, on(d.hovered && !d.dragged), HOVER).clamp(0.0, 1.0);
        let held = go(held, on(d.pressed && !d.dragged), HOVER).clamp(0.0, 1.0);
        let taken = go(taken, on(d.dragged), if d.dragged { TAKEN } else { LEFT });
        // The slab glides; with none to see, the title is in its column's place.
        let x = if d.dragged || taken > SEEN { go(x, d.start, GOES) } else { x.land(d.start, now) };
        self.at = Amounts { hover, held, taken };
        self.offset.set([x - d.start, 0.0]);
        self.shown.set(edge(taken, d.width).clamp(0.0, d.width));
        !self.glides.iter().all(Glide::rests)
    }
}

fn glyphs(title: &str) -> Vec<Glyph> {
    lettering::glyphs(title, title, Base::Geometric, 13.5, LINE)
}

/// The zigzag under a title whose words run from `x0` for `words`, in a header `h` tall.
fn underline(pal: Palette, a: Amounts, (x0, words): (f32, f32), h: f32, shape: Shape) -> Shape {
    if a.hover <= 0.001 {
        return shape;
    }
    let line = Zigzag { x0, x1: x0 + words, y: h - 6.8, pitch: 6.0, amp: 2.4 };
    line.draw(shape, 1.9 + 1.1 * a.held, pal.primary_on_paper.alpha(a.hover))
}

/// The red slab of a `w` × `h` title, wiped in from the left, the cyan sliver behind its right end last.
fn slab(pal: Palette, taken: f32, [w, h]: [f32; 2], shape: Shape) -> Shape {
    if taken <= SEEN {
        return shape;
    }
    let q = [[1.4, 0.0], [w + 4.6, 2.2], [w + 0.6, h - 0.2], [-4.4, h - 2.6]];
    let edge = edge(taken, w);
    let wiped = clip_convex(&q, &[[-20.0, -9.0], [edge + 4.0, -9.0], [edge - 4.0, h + 9.0], [-20.0, h + 9.0]]);
    let mut shape = shape;
    if taken > 0.6 {
        let sliver = [[w - 14.0, h * 0.3], [w + 9.4 * taken, h * 0.36], [w + 5.6 * taken, h - 1.4], [w - 14.0, h - 5.0]];
        shape = shape.fill(sliver.to_vec(), pal.cyan.alpha(((taken - 0.6) / 0.4).min(1.0)));
    }
    if wiped.len() > 2 { shape.fill(wiped, pal.primary) } else { shape }
}

/// The title as the slab has it, where the header has it.
fn title(ui: &Ui, d: &GripData, ink: Color, ground: Color, h: f32) -> El {
    let words = lettering::line(&glyphs(d.title), ink, ground, LINE, Cut::Never);
    let mark = d.sorted.map(|way| {
        let icon = if way == SortDir::Ascending { Icon::SortAscending } else { Icon::SortDescending };
        rune::icon(ui.icon(icon), MARK).color(ink)
    });
    let line = row().size(d.width, h).center_y().px(d.pad).pin(Some(0.0), Some(0.0), None, None);
    let line = if d.end { line.justify_end() } else { line };
    line.child(row().gap(MARK_GAP).center_y().child(words).children(mark))
}

/// One of the grip's drawings: at some amounts, over a title's words (where they start, and how wide), in a box this large.
type Draw = fn(Palette, Amounts, (f32, f32), [f32; 2], Shape) -> Shape;

/// The column grip's slot ([`kit::ColumnGrip`]).
pub fn column_grip(pal: Palette, ui: &Ui, d: &GripData, hovered: bool, grip: El) -> El {
    let (w, h) = (d.width, ui.spacing().table_header);
    let doing = Doing { hovered, pressed: d.pressed, dragged: d.dragged, still: ui.reduced_motion(), start: d.start, width: w };
    let moving = ui.moves::<Slab>(&format!("column-grip-{}", d.key), |s| s.doing = doing);
    let words = lettering::width(&glyphs(d.title));
    let marked = if d.sorted.is_some() { MARK_GAP + MARK } else { 0.0 };
    let under = (if d.end { w - d.pad - words - marked } else { d.pad }, words);
    let (on_its_way, at) = (moving.borrow().on_its_way(), moving.borrow().at);
    // On its way, it's drawn from its springs as it's painted, and the view isn't built for it.
    let draw = |of: Draw| {
        let drawing = if on_its_way {
            let now = moving.clone();
            ui.canvas_on_clock(|_| f64::INFINITY, move |_, _, shape| of(pal, now.borrow().at, under, [w, h], shape))
        } else {
            canvas(of(pal, at, under, [w, h], Shape::new()))
        };
        drawing.size(w, h).pin(Some(0.0), Some(0.0), None, None).instant_changes()
    };
    let layer = || el().size(w, h).pin(Some(0.0), Some(0.0), None, None).instant_changes();
    let mut over = layer().inert().a11y_hidden().child(draw(|pal, a, under, [_, h], s| underline(pal, a, under, h, s)));
    if d.dragged || at.taken > SEEN {
        let now = moving.borrow();
        let letters = el().h(h).instant_changes().live_width(&now.shown).clip_rounded(0.0).pin(Some(0.0), Some(0.0), None, None);
        let taken = layer().live_offset(&now.offset).pixel_snap(false);
        over = over.child(taken.child(draw(|pal, a, _, size, s| slab(pal, a.taken, size, s))).child(letters.child(title(
            ui,
            d,
            pal.on_primary,
            pal.primary,
            h,
        ))));
    }
    grip.child(over)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f64 = 1.0 / 60.0;

    fn go(s: &mut Slab, now: &mut f64, doing: Doing, frames: usize) -> Vec<[f32; 2]> {
        s.doing = doing;
        let step = |_| {
            *now += FRAME;
            s.step(*now);
            // Where the slab is in the list.
            [doing.start + s.offset.get()[0], s.at.taken]
        };
        (0..frames).map(step).collect()
    }

    /// Its column moved, the slab glides there from where it was, the title offset from its new place, and lands on it.
    #[test]
    fn the_slab_glides_to_its_columns_new_place() {
        let (mut s, mut now) = (Slab::default(), 0.0);
        let at = Doing { pressed: true, dragged: true, start: 100.0, width: 80.0, ..Doing::default() };
        go(&mut s, &mut now, Doing { dragged: false, ..at }, 1);
        go(&mut s, &mut now, at, 60);
        let seen = go(&mut s, &mut now, Doing { start: 200.0, ..at }, 4);
        assert!(seen.iter().all(|[x, _]| (100.0..200.0).contains(x)), "on its way: {seen:?}");
        assert!(seen.windows(2).all(|w| w[1][0] > w[0][0]), "going there: {seen:?}");
        go(&mut s, &mut now, Doing { start: 200.0, ..at }, 60);
        assert_eq!((s.at.taken, s.offset.get()), (1.0, [0.0, 0.0]));
    }

    /// With Reduce Motion it's there, and at its column's new place, at once.
    #[test]
    fn with_reduce_motion_it_is_there_at_once() {
        let (mut s, mut now) = (Slab::default(), 0.0);
        let at = Doing { pressed: true, dragged: true, still: true, start: 100.0, width: 80.0, ..Doing::default() };
        go(&mut s, &mut now, Doing { dragged: false, ..at }, 1);
        assert_eq!(go(&mut s, &mut now, at, 1), [[100.0, 1.0]]);
        assert_eq!(go(&mut s, &mut now, Doing { start: 200.0, ..at }, 1), [[200.0, 1.0]]);
        assert_eq!(go(&mut s, &mut now, Doing { dragged: false, start: 200.0, ..at }, 1), [[200.0, 0.0]]);
    }

    /// Let go mid-glide, the slab draws back while it lands, and nothing of it is left.
    #[test]
    fn let_go_mid_glide_it_lands_and_leaves() {
        let (mut s, mut now) = (Slab::default(), 0.0);
        let at = Doing { pressed: true, dragged: true, start: 100.0, width: 80.0, ..Doing::default() };
        go(&mut s, &mut now, Doing { dragged: false, ..at }, 1);
        go(&mut s, &mut now, at, 60);
        go(&mut s, &mut now, Doing { start: 200.0, ..at }, 3);
        let seen = go(&mut s, &mut now, Doing { start: 200.0, width: 80.0, ..Doing::default() }, 60);
        assert!(seen[0][0] < 200.0 && seen[0][1] > 0.5, "still gliding and red: {seen:?}");
        assert_eq!(seen.last(), Some(&[200.0, 0.0]));
        assert_eq!(s.shown.get(), 0.0);
    }
}
