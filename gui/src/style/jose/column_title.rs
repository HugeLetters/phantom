//! A column's title on the lemon strip ([SPEC: List](../../../../design/persona5/SPEC.md#list-1)). Under the pointer a navy line
//! runs out under its words, a star at its end; pressed, the line is thicker and the star has turned. The one the list is
//! sorted by has a soft triangle after it, which turns over as the way does. A title being dragged is on a slip of tape of its own, lifted off
//! the strip, that glides from place to place as its column moves; let go, it lies down again.

use rune::{Color, El, LineCap, Live, Shape, canvas_with, el, row};

use kit::{Glide, Moves, Role, Spring, TitleData, Ui};
use rune_kit::SortDir;

use super::backdrop::behind;
use super::palette::{LEMON_GLOW, NAVY, TAPE};
use super::shapes::{Outline, flat, glow, moved, soft, star, tape, turned};
use super::text::by_hand;

const HOVER: Spring = Spring { omega: 20.0, zeta: 0.7 };
const TURNS: Spring = Spring { omega: 17.0, zeta: 0.55 };
const TAKEN: Spring = Spring { omega: 20.0, zeta: 0.62 };
const LEFT: Spring = Spring { omega: 26.0, zeta: 1.0 };
/// The slip keeps up with its column's place.
const GOES: Spring = Spring { omega: 26.0, zeta: 0.75 };
/// Where the strip lies in the header: from its top and from its foot.
pub const STRIP: [f32; 2] = [3.5, 3.5];
/// The sort mark's box, as wide as the list keeps free for it.
const MARK: f32 = 14.0;
const MARK_GAP: f32 = 2.0;
const SEEN: f32 = 0.004;

/// What the title is doing, as the view last saw it.
#[derive(Clone, Copy, Default)]
struct Doing {
    hovered: bool,
    pressed: bool,
    dragged: bool,
    sorted: Option<SortDir>,
    /// The window reduces motion: everything is where it ends at once.
    still: bool,
    /// Its place in the list.
    start: f32,
}

/// How far each has come, 0 to 1.
#[derive(Clone, Copy, Default)]
struct Amounts {
    hover: f32,
    held: f32,
    taken: f32,
    /// The sort mark there, and turned over, for descending.
    mark: f32,
    over: f32,
}

#[derive(Clone)]
struct Title {
    doing: Doing,
    glides: [Glide; 6],
    at: Amounts,
    /// From its column's place to where the slip is.
    offset: Live<[f32; 2]>,
    shown: Live<f32>,
}

impl Default for Title {
    fn default() -> Self {
        let (doing, glides, at) = Default::default();
        Title { doing, glides, at, offset: Live::new([0.0; 2]), shown: Live::new(0.0) }
    }
}

impl Moves for Title {
    /// At rest it's drawn as it is, and the slip of one that was dragged isn't there.
    const LANDS: bool = true;

    fn step(&mut self, now: f64) -> bool {
        let d = self.doing;
        let on = |on: bool| f32::from(u8::from(on));
        let go = |glide: &mut Glide, to: f32, spring: Spring| if d.still { glide.land(to, now) } else { glide.toward(to, spring, now) };
        let [hover, held, taken, x, mark, over] = &mut self.glides;
        let hover = go(hover, on(d.hovered && !d.dragged), HOVER).max(0.0);
        let held = go(held, on(d.pressed && !d.dragged), HOVER).clamp(0.0, 1.0);
        let taken = go(taken, on(d.dragged), if d.dragged { TAKEN } else { LEFT }).max(0.0);
        let x = if d.dragged || taken > SEEN { go(x, d.start, GOES) } else { x.land(d.start, now) };
        let turned = on(d.sorted == Some(SortDir::Descending));
        // One that comes, comes the way it points.
        let over =
            if mark.rests() && d.sorted.is_some() && self.at.mark <= SEEN { over.land(turned, now) } else { go(over, turned, TURNS) };
        let mark = go(mark, on(d.sorted.is_some()), if d.sorted.is_some() { TURNS } else { LEFT }).max(0.0);
        self.at = Amounts { hover, held, taken, mark, over };
        self.offset.set([x - d.start, 0.0]);
        self.shown.set(taken.clamp(0.0, 1.0));
        !self.glides.iter().all(Glide::rests)
    }
}

/// The line and its star under words `long` points wide from `from`, in a header `h` high.
fn underline(a: Amounts, [from, long]: [f32; 2], h: f32, shape: Shape) -> Shape {
    if a.hover <= SEEN {
        return shape;
    }
    let (navy, y) = (Color::srgb(NAVY), h - STRIP[1] - 3.4);
    let end = from + long * a.hover.min(1.1);
    shape
        .line([from, y], [end, y], 1.8 + 0.9 * a.held, LineCap::Round, navy)
        .fill(star([end + 1.5, y], 3.6 * a.hover * (1.0 + 0.25 * a.held), a.hover * 2.4 + a.held * 1.3), navy)
}

/// The sort mark in the middle of a box: a triangle pointing up for ascending.
fn triangle(a: Amounts, [w, h]: [f32; 2]) -> Shape {
    let (middle, k) = ([w / 2.0, h / 2.0], a.mark.min(1.2));
    let points: Outline = [[0.0, -3.9], [4.7, 3.4], [-4.7, 3.4]].iter().map(|p| [middle[0] + p[0] * k, middle[1] + p[1] * k]).collect();
    Shape::new().fill(turned(&soft(&points, 1.8 * k), a.over * std::f32::consts::PI, middle), Color::srgb(NAVY))
}

/// The slip of tape under a dragged title, its shadow and the strip's glow round it.
fn slip([w, h]: [f32; 2], seed: u32) -> Shape {
    let sheet = turned(&moved(&tape(w + 10.0, h - 5.0, seed), -5.0, 1.0), -0.02, [w / 2.0, h / 2.0]);
    let shape = Shape::new().fill(moved(&sheet, 2.0, 4.5), Color::BLACK.alpha(0.4));
    glow(shape, &sheet, 5.0, Color::srgb(LEMON_GLOW), 0.5).fill(sheet, Color::srgb(TAPE))
}

/// The column title's slot ([`kit::ColumnTitle`]).
pub fn column_title(ui: &Ui, d: &TitleData, place: El) -> El {
    let doing = Doing {
        hovered: d.hovered(),
        pressed: d.pressed(),
        dragged: d.dragged,
        sorted: d.sorted,
        still: ui.reduced_motion(),
        start: d.start,
    };
    let moving = ui.moves::<Title>(&d.key, |s| s.doing = doing);
    let (on_its_way, at) = (moving.borrow().on_its_way(), moving.borrow().at);
    let drawn = |draw: fn(Amounts, [f32; 2], [f32; 2], Shape) -> Shape, of: [f32; 2]| {
        let now = moving.clone();
        if on_its_way {
            ui.canvas_on_clock(|_| f64::INFINITY, move |size, _, shape| draw(now.borrow().at, of, size, shape))
        } else {
            canvas_with(move |size, _| draw(at, of, size, Shape::new()))
        }
    };
    let mark = || d.sorted.map(|_| el().key("sort").size(MARK, MARK).child(behind(drawn(|a, _, size, _| triangle(a, size), [0.0; 2]))));
    let words = ui.text(Role::Column, d.title);
    let (long, marked) = (words.width(), if d.sorted.is_some() { MARK_GAP + MARK } else { 0.0 });
    let from = if d.end { d.width - d.pad - long - marked } else { d.pad };
    let line = (on_its_way || at.hover > SEEN).then(|| behind(drawn(|a, of, [_, h], shape| underline(a, of, h, shape), [from, long])));
    let (font, ink) = (words.font(), words.ink());
    let place = place.child(words.in_cell()).children(mark()).children(line);
    if !d.dragged && at.taken <= SEEN {
        return place;
    }
    // Over the titles it passes, the next columns' too.
    let now = moving.borrow();
    let seed = super::shapes::seed_of(d.title);
    let lifted = row().size(d.width, ui.spacing().table_header).center_y().gap(MARK_GAP).px(d.pad);
    let lifted = if d.end { lifted.justify_end() } else { lifted };
    let lifted = lifted
        .child(behind(canvas_with(move |size, _| slip(size, seed))))
        .child(by_hand(&d.title.to_uppercase(), font, ink, false))
        .children(mark());
    let lifted = lifted.pin(Some(0.0), Some(0.0), None, None).instant_changes().live_offset(&now.offset).live_opacity(&now.shown);
    place.child(lifted.inert().raise())
}

/// The strip the titles lie on, over the header's width.
pub fn strip([w, h]: [f32; 2]) -> Shape {
    let strip = moved(&tape(w - 12.0, h - STRIP[0] - STRIP[1], 5), 6.0, STRIP[0]);
    let shape = glow(Shape::new(), &strip, 6.0, Color::srgb(LEMON_GLOW), 0.3);
    shape.fill_gradient(strip, flat(Color::srgb(super::palette::LEMON).alpha(0.94)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn go(t: &mut Title, now: &mut f64, doing: Doing, frames: usize) {
        t.doing = doing;
        for _ in 0..frames {
            *now += 1.0 / 60.0;
            t.step(*now);
        }
    }

    /// The slip glides to its column's new place, and lies down there once let go.
    #[test]
    fn a_dragged_title_glides_to_its_columns_new_place() {
        let (mut t, mut now) = (Title::default(), 0.0);
        let at = Doing { start: 100.0, ..Doing::default() };
        go(&mut t, &mut now, at, 1);
        go(&mut t, &mut now, Doing { dragged: true, ..at }, 60);
        go(&mut t, &mut now, Doing { dragged: true, start: 200.0, ..at }, 3);
        let x = 200.0 + t.offset.get()[0];
        assert!((100.0..200.0).contains(&x), "on its way there: {x}");
        go(&mut t, &mut now, Doing { start: 200.0, ..at }, 90);
        assert_eq!((t.at.taken, t.offset.get()), (0.0, [0.0; 2]));
    }

    /// With Reduce Motion it's there, turned and at its new place, at once.
    #[test]
    fn with_reduce_motion_everything_is_there_at_once() {
        let (mut t, mut now) = (Title::default(), 0.0);
        let at = Doing { still: true, sorted: Some(SortDir::Ascending), ..Doing::default() };
        go(&mut t, &mut now, at, 1);
        go(&mut t, &mut now, Doing { sorted: Some(SortDir::Descending), dragged: true, start: 90.0, ..at }, 1);
        assert_eq!((t.at.over, t.at.taken, t.offset.get()), (1.0, 1.0, [0.0; 2]));
    }
}
