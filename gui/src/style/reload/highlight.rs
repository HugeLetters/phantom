//! What a row or an item is doing:
//! - **under the pointer**, and not selected: light from its left side, faint from its middle to its right end; its name is white;
//! - **selected**: a plain dark strip;
//! - **the keyboard's**, where the keys move from: a slanted piece of the look's light at its left end;
//! - **selected and the keyboard's**: a white bar with the edge of another behind it, and the piece on it. In a list that
//!   selects one at a time the bar has no piece: the row selected is always the keyboard's.
//!
//! As the cursor moves, the bar slides to its new row, the edge a little behind ([`HighlightData::passing`]).
//!
//! A tab and a choice's segment are drawn by the pill they're in ([`super::segments`]).

use std::rc::Rc;

use rune::{El, Shape as Drawing, ShapeGradient, Transition, canvas_with, el, row};

use super::capsule::{Body, Inks};
use super::motion::{self, Motion, drawn};
use super::palette::Palette;
use super::{field, has_bar, plunge, segments};
use kit::Ground;
use kit::{Glide, HighlightAttach, HighlightData, HighlightWiring, Moves, Shape, Spring, Ui};

/// How far the edge shows over the bar, how far over its foot it ends, and how far past the bar's right end it goes.
const EDGE: [f32; 3] = [3.5, 1.5, 3.0];
/// The room a list's row keeps at its top, where the edge shows: the bar, the strip, the light and the row's words
/// are all under it. The look's rows are that much taller than what's drawn white ([`super::Reload`]'s `row`).
pub(super) const HEADROOM: f32 = EDGE[0];
/// How far short of the window's side it ends, where the row runs from side to side.
const SHORT: f32 = 8.0;
/// How round their right ends are.
const ROUND: [f32; 2] = [4.5, 5.5];
/// How far inside its row's top and foot the strip and the light are where the row keeps no [`HEADROOM`], so two
/// strips show apart.
const INSET: f32 = 1.5;
/// How wide the slanted piece is at the row's top, and how much narrower for each point down.
const PIECE: [f32; 2] = [17.0, 0.42];
/// The same in a list whose rows start with their text or icon, not with a table's room: clear of those.
const PIECE_SMALL: [f32; 2] = [7.5, 0.18];
/// The light across its row: how far along, and how much of [`super::shades::Shares::lit`]. It's strongest under the name, which is white,
/// and faint where the quieter texts begin, to the row's end.
const LIGHT: [(f32, f32); 4] = [(0.0, 1.0), (0.2, 0.5), (0.42, 0.3), (1.0, 0.25)];

/// What the bar and its edge each go to the next row on.
pub(super) const SLIDES: [Spring; 2] = [Spring { omega: 80.0, zeta: 1.0 }, Spring { omega: 33.0, zeta: 1.0 }];
/// The light under the pointer comes and goes.
const LIT: Spring = Spring { omega: 50.0, zeta: 1.0 };

/// The Highlight's slot, in `pal`.
pub fn highlight(ui: &Ui, h: &HighlightData, content: El, wiring: &HighlightWiring, pal: &Rc<Palette>) -> El {
    let row = lit(ui, h, content, wiring, pal);
    if h.shape == Shape::Row && h.bleed > 0.0 { plunge::row_kept(ui, h.key, row) } else { row }
}

fn lit(ui: &Ui, h: &HighlightData, content: El, wiring: &HighlightWiring, pal: &Rc<Palette>) -> El {
    match h.shape {
        Shape::Row | Shape::Item if h.lit_by_focus => return in_menu(ui, h, content, wiring),
        Shape::Row | Shape::Item => {}
        Shape::Tab | Shape::Segment if segments::in_pill(ui, h.key, h.flags) => return content.no_focus_ring(),
        // Round its label, which is text and takes no children.
        Shape::Tab => return alone(ui, h, row().h_full().center_y().child(content), pal),
        Shape::Segment => return alone(ui, h, content, pal),
        Shape::Heading => return title(h, content, pal),
    }
    let f = h.flags;
    // A list's rows that can have the bar. Tiles and lines only to read keep their size.
    let headroom = if h.index.is_some() && !f.off { HEADROOM } else { 0.0 };
    // A name being typed into a dialog's list is over the names there: all of them start where a field's text does.
    let on_dialog = headroom > 0.0 && h.shape == Shape::Row && ui.ground() == Ground::Secondary;
    let dress = |content: El| {
        let content = if headroom > 0.0 { content.pt(headroom) } else { content };
        if on_dialog { content.pl(field::TEXT) } else { content }.no_focus_ring()
    };
    let content = dress(content);
    let still = ui.reduced_motion();
    let light = ui.moves::<Light>(h.key, |l| (l.on, l.still) = (f.hovered && !f.selected && !f.off, still));

    let doing = Doing { strip: f.selected || f.in_use, bar: has_bar(f), piece: f.focused };
    let spans = if h.shape == Shape::Row { h.bleed.max(0.0) } else { 0.0 };
    let room = if ui.ground() == Ground::Panel { h.room.clamp(0.0, spans) } else { 0.0 };
    let short = if room > 0.0 { SHORT } else { 0.0 };
    let piece = if h.bleed > 0.0 { PIECE } else { PIECE_SMALL };
    let cut = Cut { short, headroom, piece, on_bar: h.several };
    let lit = light.borrow().at;
    if let Some(mut passing) = h.passing() {
        passing.content = dress(passing.content);
        let (light, pal) = (light.clone(), pal.clone());
        return passing.over(content, spans - room, [headroom, short + EDGE[2], 0.0, 0.0], move |[w, h], at| {
            bar(doing.draw(&pal, [w, h], cut, light.borrow().at), &pal, [w, h], [at[0] * h, at[1] * h], cut)
        });
    }
    let on_its_way = light.borrow().on_its_way();
    let drawing = if on_its_way {
        let (light, pal) = (light.clone(), pal.clone());
        let next = still_to_go(light.clone());
        ui.canvas_on_clock(next, move |size, _, _| doing.draw(&pal, size, cut, light.borrow().at))
    } else if doing == Doing::default() && lit == 0.0 {
        return content;
    } else {
        let pal = pal.clone();
        canvas_with(move |size, _| doing.draw(&pal, size, cut, lit))
    };
    let (all, side) = (Some(0.0), Some(spans - room));
    // At once: by default an element fades, and the bar would with it, under words already in its ink.
    let behind = el().pin(side, all, side, all).instant_changes().transition(Transition::none());
    let behind = behind.paint_order(-1).inert().a11y_hidden();
    content.child(behind.child(drawing.pin(all, all, all, all)))
}
/// A menu's row: under the pointer or the keys, or while its submenu is open, on a flat slab ([`super::float`]), which is
/// there and gone at once as Rune paints it.
fn in_menu(ui: &Ui, h: &HighlightData, content: El, wiring: &HighlightWiring) -> El {
    let slab = ui.tokens().c.hover;
    let row = match (h.flags.in_use, h.flags.off) {
        (true, _) => content.fill(slab).motion(rune::Spring::NONE),
        (false, true) => content,
        (false, false) => content.focus_highlight(slab),
    };
    wiring.attach_highlight(row, HighlightAttach { hover: false, ..HighlightAttach::ALL })
}

/// A tab or a segment that's in no such pill ([`segments`]): a pill of its own, white while it's chosen.
fn alone(ui: &Ui, h: &HighlightData, content: El, pal: &Rc<Palette>) -> El {
    let pill = Body::pill(&Inks::of(ui, pal));
    let (f, chosen) = (h.flags, pal.controls.chosen);
    // The one chosen shows no hover, so its outline never gives way.
    let doing = motion::Doing { hovered: f.hovered && !f.selected && !f.off, focused: f.focused, on: f.selected, ..Default::default() };
    let motion = Motion::of(ui, h.key, doing);
    let behind = drawn(ui, &motion, move |m, size| {
        let fill = pill.fill.mix(chosen, m.at.on);
        Body { fill, edge: pill.edge.map(|e| e.mix(fill, m.at.on)), ..pill }.draw(m.at, size)
    });
    content.no_focus_ring().child(behind.paint_order(-1))
}

/// A section's title that folds: with the keyboard, the controls' thin outline, a pill round its chevron and words, and
/// the dark that sets it off as a line inside that, as the title has no body to cover it.
fn title(h: &HighlightData, content: El, pal: &Palette) -> El {
    let line = |by: f32, wide: f32, ink| {
        // A little past the words' room at its ends, where its round would crowd them.
        let (side, by) = (Some(by - 2.0), Some(by));
        el().pin(side, by, side, by).radius(99.0).border(wide, ink).instant_changes().inert().a11y_hidden()
    };
    let lines = h.flags.focused.then(|| [line(0.5, 1.6, pal.controls.outline), line(2.1, 1.1, pal.skin.deep)]);
    content.no_focus_ring().children(lines.into_iter().flatten())
}

/// For a canvas drawn from `moving`: it's drawn again while that's on its way.
fn still_to_go<T: 'static>(moving: std::rc::Rc<std::cell::RefCell<kit::Moving<T>>>) -> impl Fn(f64) -> f64 {
    move |_| if moving.borrow().on_its_way() { 0.0 } else { f64::INFINITY }
}

/// What a row shows at rest.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Doing {
    strip: bool,
    bar: bool,
    piece: bool,
}

/// How a row's place in its list cuts what's drawn in it.
#[derive(Clone, Copy)]
struct Cut {
    /// How far short of the row's right side it ends.
    short: f32,
    /// The row's room at its top ([`HEADROOM`]), or 0.
    headroom: f32,
    /// The keyboard's piece: [`PIECE`], or [`PIECE_SMALL`].
    piece: [f32; 2],
    /// The white bar has it too: another row may be selected than the keyboard's.
    on_bar: bool,
}

impl Doing {
    /// It in a `w` by `h` row, `lit` this much by the pointer, 0.0 to 1.0.
    fn draw(self, pal: &Palette, [w, h]: [f32; 2], cut: Cut, lit: f32) -> Drawing {
        let d = Drawing::new();
        if self.bar {
            return bar(d, pal, [w, h], [0.0, 0.0], cut);
        }
        let (top, foot) = if cut.headroom > 0.0 { (cut.headroom, 0.0) } else { (INSET, INSET) };
        let inside = |w: f32| [0.0, top, w, h - top - foot];
        let d = if self.strip { d.rect(inside(w - cut.short - EDGE[2]), pal.skin.strip) } else { d };
        let d = if lit > 0.0 && !self.strip {
            let (to, ink) = (w - cut.short - EDGE[2], pal.skin.light);
            let stops = LIGHT.map(|(at, much)| (at, ink.alpha(much * pal.shares.lit * lit)));
            d.rect_gradient(inside(to), ShapeGradient::linear([0.0, 0.0], [to, 0.0], stops))
        } else {
            d
        };
        if self.piece { piece(d, pal, cut.headroom, h, cut.piece) } else { d }
    }
}

/// The white bar, its edge, and the keyboard's piece on it if [`Cut::on_bar`], in a row `w` by `h`: the bar and the edge
/// each this far under the row's own place. While they're apart, the edge reaches over the bar whole. In a row with room at
/// its top the edge is in that room and the bar under it; a tile with none has the edge over it.
fn bar(d: Drawing, pal: &Palette, [w, h]: [f32; 2], [bar, edge]: [f32; 2], cut: Cut) -> Drawing {
    let w = w - cut.short;
    let [over, foot, past] = EDGE;
    let right = |r: f32| [0.0, r, r, 0.0];
    let (from, to) = (bar + cut.headroom, bar + h);
    let (top, end) = ((edge + cut.headroom - over).min(from), (edge + h - foot).max(to - 2.0));
    let d = d.rounded_rect_corners([0.0, top, w, end - top], right(ROUND[1]), pal.skin.edge).rounded_rect_corners(
        [0.0, from, w - past, to - from],
        right(ROUND[0]),
        pal.skin.bar,
    );
    if cut.on_bar { piece(d, pal, from, to, cut.piece) } else { d }
}
/// The keyboard's piece at the left end of a row, `from` its top `to` its foot.
fn piece(d: Drawing, pal: &Palette, from: f32, to: f32, [wide, lean]: [f32; 2]) -> Drawing {
    d.fill([[0.0, from], [wide, from], [wide - lean * (to - from), to], [0.0, to]], pal.skin.light)
}

/// The light under the pointer.
#[derive(Clone, Default)]
struct Light {
    on: bool,
    still: bool,
    glide: Glide,
    at: f32,
}

impl Moves for Light {
    fn step(&mut self, now: f64) -> bool {
        let to = f32::from(u8::from(self.on));
        let at = if self.still { self.glide.land(to, now) } else { self.glide.toward(to, LIT, now) };
        self.at = at.clamp(0.0, 1.0);
        !self.glide.rests()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On the light every text reads at 4.5:1: on the open list where the scenery is brightest, the name in a window up to
    /// 1600 points wide and the quieter texts from where they begin; on a dialog or the palette, whatever is where.
    #[test]
    fn texts_read_on_the_light_under_the_pointer() {
        use rune::Color;

        use crate::style::reload::palette::tests::{LOOKS, under_the_list};
        use kit::style::oklab::{contrast, over};
        use kit::style::setting::{Rgb, Space};
        let much = |x: f32| {
            let next = LIGHT.iter().position(|(at, _)| *at >= x).expect("inside the row").max(1);
            let [(from, a), (to, b)] = [LIGHT[next - 1], LIGHT[next]];
            a + (b - a) * (x - from) / (to - from)
        };
        let picks = [None, Some("#9a4dff"), Some("#e01e2c"), Some("#ffcc00"), Some("#20c0c0"), Some("#101018"), Some("#f0f0f0")];
        for (look, light, main) in
            LOOKS.into_iter().flat_map(|look| [(look, false), (look, true)]).flat_map(|(a, b)| picks.map(|c| (a, b, c)))
        {
            let p = Palette::new(look, light, main.and_then(|main| Rgb::parse(main, Space::Srgb)), None);
            let (s, g) = (&p.skin, &p.gauge);
            let reads = |ink: Color, ground: Color, x: f32| {
                let ratio = contrast(ink, over(s.light.alpha(much(x) * p.shares.lit), ground));
                assert!(ratio >= 4.5, "{look:?}, light: {light}, {main:?}: {ink:?} at {x} on {ground:?} is {ratio:.4}:1");
            };
            let quiet = [s.muted, g.failing, s.warning];
            reads(s.strip_ink, under_the_list(&p), 58.0 / 1600.0);
            for ground in [under_the_list(&p), s.panel] {
                quiet.iter().for_each(|ink| [0.42, 0.7, 1.0].iter().for_each(|x| reads(*ink, ground, *x)));
            }
            reads(s.ink, s.panel, 0.0);
            reads(s.muted, s.panel, 0.12);
        }
    }
}
