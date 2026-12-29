//! The Phantom Thieves' backgrounds ([SPEC: Ground and window](../../design/persona5/SPEC.md#ground-and-window)): a torn
//! poster behind each window, a dark red wall under one off-white shard and one black; the list and the
//! details pane black sheets of one paper ([`super::paper`]), torn from each other along the gap; Settings' rows
//! a plate each, but for those under a head row, which share a field.
//!
//! Only the poster's stars move ([`super::stars`]), and what floats as it comes and goes ([`super::float`]). The
//! rest asks for no frame: each is one element kept by its key ([`kept`]), its shape cut
//! only when its size changes.

use rune::{Color, El, Shape, canvas, canvas_with};

use super::cut::{Cut, part, strips};
use super::palette::Palette;
use super::paper::{Edge, Outline, Paper, RIM as PAPER_RIM, Side, depth};
use super::shapes::{inflate, key_seed, moved, noise};
use super::stars::{covers, stars};
use kit::style::Sides;
use kit::{BackdropData, Backing, Ground, PanelPlace, Ui};

/// A plate's rim: how far its off-white, and the black edge round that, reach past it.
const RIM: [f32; 2] = [2.2, 4.6];
/// The same for a pane's, and for the status bar's.
const PANE_RIM: [f32; 2] = [PAPER_RIM, PAPER_RIM + 1.2];
const FOOT_RIM: [f32; 2] = [3.0, 5.8];
/// How far a panel's black reaches past its box's right side at least, at every height: the end of a chosen
/// row's band lies on it ([`super::highlight`]).
pub(super) const BLACK: f32 = 5.0;
/// How ragged the panes' paper is: as the palette (the user, 2026-12-25).
const RAGGED: f32 = 1.6;

/// How far in from a pane's top and foot its black is whole, wherever its edges wander.
const TORN: [f32; 2] = [8.0, 4.0];
/// How far down from its box's top the status bar's black starts, at the window's left side and at its right: the line over
/// the bar falls from one to the other.
pub(super) const FOOT_TOP: [f32; 2] = [9.0, 14.0];
/// How far in from the status bar's top its black is whole.
const FOOT: f32 = 15.0;

/// The Backdrop's slot ([`kit::blocks::Blocks::backdrop`]).
pub fn backdrop(pal: Palette, ui: &Ui, d: &BackdropData, el: El) -> El {
    match d.backing {
        // The black under all of it is the black shard; the rest of the poster covers the stars that reach past it.
        Backing::Window(_) => el.fill(pal.black).child(stars(pal, ui, SHARD)).child(poster(pal, ui, d.key)),
        // Where the pane lands between two pixels, as in a resize, it's drawn there: rounded, its top and its
        // height would go apart, and its bends tremble.
        Backing::Panel(place) => {
            let sheet = kept(pal, ui, d.key, move |w, h| sheet(pal, &pane(place, w, h).outline()));
            let foot = kept(pal, ui, &format!("{}\u{0}foot", d.key), move |w, h| over_rows(pal, &pane(place, w, h).outline()));
            let covers = covers(ui, d.key, TORN);
            el.child(covers).child(sheet.pixel_snap(false)).child(foot.pixel_snap(false).paint_order(1))
        }
        Backing::StatusBar => el.child(covers(ui, d.key, [FOOT, 0.0])).child(kept(pal, ui, d.key, move |w, h| foot(pal, w, h))),
        Backing::Header => el.child(kept(pal, ui, d.key, move |w, h| header(pal, w, h))),
        // Its rows have plates of their own.
        Backing::Card => el,
        Backing::Rule => el.fill(ui.tokens().c.border_muted).rotate(super::float::MENU_RULE_TURN),
        Backing::Cut { top } => {
            let (seed, ground) = (key_seed(d.key), if ui.ground() == Ground::Secondary { pal.surface } else { pal.black });
            el.child(kept(pal, ui, d.key, move |w, h| cut(pal, w, h, top, seed, ground)))
        }
        Backing::ScrollThumb => el.child(kept(pal, ui, d.key, move |w, h| scroll_thumb(pal, w, h))),
        Backing::Float(kind) => super::float::float(pal, ui, d, kind, el),
        Backing::Search => super::float::search(pal, ui, d, el),
        Backing::Row => {
            let seed = key_seed(d.key);
            el.child(kept(pal, ui, d.key, move |w, h| plated(pal, Shape::new(), &row(w, h, seed), pal.black)))
        }
        // Its place is in the key: a theme saved or deleted changes which row is the last.
        Backing::UnderHead { first, last } => {
            el.child(kept(pal, ui, &format!("{}\u{0}{first} {last}", d.key), move |w, h| tooth(pal, w, h, first, last)))
        }
    }
}

/// How wide a scroll bar's thumb is.
pub const SCROLL_THUMB: f32 = 6.0;

/// A scroll bar's thumb: a slip of off-white paper, its ends on the slant, with no track.
fn scroll_thumb(pal: Palette, w: f32, h: f32) -> Shape {
    const LEAN: f32 = 4.0;
    Shape::new().cut(vec![[0.0, LEAN], [w, 0.0], [w, h - LEAN], [0.0, h]], pal.paper)
}

/// A drawing behind the element it's put in, as large as it, that takes no pointer. The same element
/// each time the view is built, so Rune sees it hasn't changed and cuts its shape again only for another
/// size, or once the palette is another: `draw` may depend on nothing but `key` and `pal`.
pub(super) fn kept(pal: Palette, ui: &Ui, key: &str, draw: impl Fn(f32, f32) -> Shape + 'static) -> El {
    let kept = ui.local::<Option<(Palette, El)>>(&format!("{key}\u{0}backdrop"));
    let mut kept = kept.borrow_mut();
    if let Some((_, drawing)) = kept.as_ref().filter(|(was, _)| *was == pal) {
        return drawing.clone();
    }
    let drawing = behind(canvas_with(move |[w, h], _| draw(w, h)).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)));
    *kept = Some((pal, drawing.clone()));
    drawing
}

/// `drawing` under what else is in its parent, taking no pointer and unheard.
pub(super) fn behind(drawing: El) -> El {
    drawing.instant_changes().paint_order(-1).inert().a11y_hidden()
}

/// `shape`, `w` × `h`, behind what it's put in.
pub(super) fn under(shape: Shape, w: f32, h: f32) -> El {
    behind(canvas(shape).size(w, h).pin(Some(0.0), Some(0.0), None, None))
}

/// The plate `q` in its rim.
pub(super) fn plated(pal: Palette, shape: Shape, q: &[[f32; 2]], fill: Color) -> Shape {
    let [rim, edge] = RIM;
    shape.cut(inflate(q, edge), pal.black).cut(inflate(q, rim), pal.paper).cut(q.to_vec(), fill)
}

/// Where the off-white shard ends and the black one begins, at the window's top and at its foot, in its widths.
const SHARD: [f32; 2] = [0.655, 0.335];

/// The poster, but for the black shard: the wall with two broad cuts a shade deeper, the off-white shard
/// down the middle, and a thin strip of it to its left.
fn poster(pal: Palette, ui: &Ui, key: &str) -> El {
    let (w, h) = ui.window_size().unwrap_or((960.0, 600.0));
    let kept = ui.local::<Option<(Palette, [f32; 2], El)>>(&format!("{key}\u{0}poster"));
    let mut kept = kept.borrow_mut();
    if let Some((_, _, poster)) = kept.as_ref().filter(|(was, size, _)| (*was, *size) == (pal, [w, h])) {
        return poster.clone();
    }
    let shards = [
        ([[0.0, 0.0], [0.60, 0.0], [0.26, 1.0], [0.0, 1.0]], pal.poster),
        ([[0.0, 0.10], [0.20, 0.0], [0.27, 0.0], [0.0, 0.42]], pal.poster_shade),
        ([[0.0, 0.72], [0.17, 0.55], [0.13, 1.0], [0.0, 1.0]], pal.poster_shade),
        ([[0.50, 0.0], [SHARD[0], 0.0], [SHARD[1], 1.0], [0.115, 1.0]], pal.shard),
        ([[0.485, 0.0], [0.492, 0.0], [0.098, 1.0], [0.082, 1.0]], pal.shard),
    ];
    let shards = shards.map(|(points, color)| (points.map(|[x, y]| [x * w, y * h]), color));
    let draw = |shape, between| shards.iter().fold(shape, |shape: Shape, (points, color)| shape.fill(part(points, between), *color));
    let poster = behind(rune::el().size(w, h).pin(Some(0.0), Some(0.0), None, None).children(strips([w, h], 64.0, draw)));
    *kept = Some((pal, [w, h], poster.clone()));
    poster
}

/// The status bar's black in its box, which ends at the window's sides and foot: a slab in the panels' rim, whose top
/// falls from left to right.
fn foot(pal: Palette, w: f32, h: f32) -> Shape {
    let [rim, edge] = FOOT_RIM;
    [(edge, pal.black), (rim, pal.paper), (0.0, pal.black)]
        .into_iter()
        .fold(Shape::new(), |shape, (up, color)| shape.cut(foot_slab(w, h, up).to_vec(), color))
}

/// [`foot`]'s black, its top `up` higher. The top is so far in from the box's that the edge of the panel above it
/// doesn't hide the rim. It's measured up from the foot, by the box's height in whole points: at 110 % zoom it's drawn
/// a hair off that, which mustn't blur its edge.
fn foot_slab(w: f32, h: f32, up: f32) -> [[f32; 2]; 4] {
    let at = |down: f32| h - (h.round() - down) - up;
    [[0.0, at(FOOT_TOP[0])], [w, at(FOOT_TOP[1])], [w, h], [0.0, h]]
}

/// A pane's paper over its `w` × `h` box. The black reaches past both sides by [`BLACK`] at least; the list's top
/// falls to the right, under the toolbar's buttons. The foot wanders up from the box's own, never below it, so rows
/// cut at the box's foot always run in under the rim. The details' top is the other side of the list's foot, so the
/// gap is as wide all along.
fn pane(place: PanelPlace, w: f32, h: f32) -> Paper {
    const LIST: u32 = 556;
    const DETAILS: u32 = 91;
    let tear = Edge::of(LIST, Side::Foot);
    let (seed, foot, top_edge, top, up_from) = match place {
        PanelPlace::Above => (LIST, tear, Edge::of(LIST, Side::Top), [-0.5, 3.5], None),
        // Its foot stays where it is while the gap is dragged.
        PanelPlace::Below => (DETAILS, Edge::of(DETAILS, Side::Foot), Edge { against: true, ..tear }, [1.0; 2], Some(h)),
    };
    Paper {
        ragged: RAGGED,
        left: -BLACK,
        right: w + BLACK,
        top,
        foot: h - depth(RAGGED),
        edges: [Edge::of(seed, Side::Left), foot, Edge::of(seed, Side::Right), top_edge],
        up_from,
    }
}

fn sheet(pal: Palette, outline: &Outline) -> Shape {
    let [rim, edge] = PANE_RIM;
    // The black under the rim's middle, then a band down each side: the black line, a little of it under the rim.
    let sheet = Shape::new().cut(inflate(&outline.face, rim / 2.0), pal.black);
    let sheet = Side::ALL.into_iter().fold(sheet, |sheet, side| outline.band(sheet, side, [rim - 1.0, edge], pal.black));
    Side::ALL.into_iter().fold(sheet, |sheet, side| outline.band(sheet, side, [0.0, rim], pal.paper))
}

/// The foot's rim once more, over the rows, which it cuts along the bent edge. A little narrower than the rim under it,
/// whose own outer edge stays the one that shows.
const OVER: f32 = PAPER_RIM - 0.5;

fn over_rows(pal: Palette, outline: &Outline) -> Shape {
    outline.band(Shape::new(), Side::Foot, [0.0, OVER], pal.paper)
}

/// A row's plate, cut on the slant, a little different for each.
fn row(w: f32, h: f32, seed: u32) -> [[f32; 2]; 4] {
    [[6.0, 1.0], [w - 2.0, 1.0 + 1.5 * noise(seed)], [w - 8.0, h - 2.0], [-1.0, h - 1.0 - 1.5 * noise(seed.wrapping_add(1))]]
}

/// Where the rows under a head row stand on their field: 26 points in from the head's, clear of the head's plate and of
/// the field's foot.
pub(super) const UNDER_HEAD: Sides = Sides { left: 26.0, top: 7.0, right: 0.0, bottom: 3.0 };
/// Where the field's sides are at a row's foot: in from the left of the row's box, and from its right.
const TOOTH: [f32; 2] = [14.0, 8.0];
/// How far they lean right over a point up: as a plate's do ([`row`]).
const LEAN: [f32; 2] = [0.164, 0.142];
/// How far they lean over a whole row at most: a name wrapped over many lines stays clear of them.
const DEEP: f32 = 12.0;
/// How far the first row's part goes up behind the head's plate.
const BEHIND: f32 = 20.0;

/// A row's part of the black field the rows under a head row lie on, over its `w` × `h` box. Its sides lean as a
/// plate's do and step back at the next row, so the field's are toothed. Only its outside has a rim: the parts' blacks
/// meet, each drawn once, with the list's line between two.
fn tooth(pal: Palette, w: f32, h: f32, first: bool, last: bool) -> Shape {
    let [rim, edge] = RIM;
    let foot = [TOOTH[0], w - TOOTH[1]];
    let [left, right] = [0, 1].map(|side| move |y: f32| foot[side] + LEAN[side].min(DEEP / h) * (h - y));
    let top = if first { -BEHIND } else { 0.0 };
    let mut shape = Shape::new();
    if last {
        shape = shape
            .rect(between([foot[0] - edge, h - 1.0], [foot[1] + edge, h + edge]), pal.black)
            .rect(between([foot[0] - rim, h - 1.0], [foot[1] + rim, h + rim]), pal.paper);
    }
    // The step back in at the left, under the row above.
    if !first {
        shape = shape
            .rect(between([foot[0] - edge, -1.0], [left(0.0), edge]), pal.black)
            .rect(between([foot[0] - rim, -1.0], [left(0.0), rim]), pal.paper);
    }
    // The step out at the right: from under the head too.
    shape = shape
        .rect(between([foot[1] + rim, -edge], [right(0.0) + edge, 1.0]), pal.black)
        .rect(between([foot[1], -rim], [right(0.0) + rim, 1.0]), pal.paper);
    // A little under the next row, which is drawn over it: where a row's height isn't whole pixels, its last one would
    // let the poster through.
    let end = if last { h } else { h + 1.0 };
    // Under the step, but the first's goes on up behind the head.
    let from = |y: f32| if first { top } else { y };
    shape = shape
        .fill(band(left, [-edge, 0.5 - rim], [from(rim), h]), pal.black)
        .fill(band(left, [-rim, 1.0], [from(0.0), h]), pal.paper)
        .fill(band(right, [rim - 0.5, edge], [-edge, h]), pal.black)
        .fill(band(right, [-1.0, rim], [-rim, h]), pal.paper)
        .cut(vec![[left(0.0), 0.0], [right(0.0), 0.0], [right(end), end], [left(end), end]], pal.black);
    if first {
        // The head's plate ends in line with the right side, so only the left's corner shows from behind it.
        let half = w / 2.0;
        shape.fill(vec![[left(top), top], [half, top], [half, 1.0], [left(0.0) - 0.1, 1.0]], pal.black)
    } else {
        shape.rect(between([left(0.0), -0.5], [foot[1], 0.5]), pal.row_line)
    }
}

/// How far past the rows' sides an edge that cuts them is drawn, left and right: over all a chosen row's band reaches on
/// a dialog ([`super::highlight`]). And how far its line does.
const COVERS: [f32; 2] = [13.0, 10.5];
const LINE: [f32; 2] = [9.0, 7.0];
/// The line's thickness, at one end and the other.
const THICK: [f32; 2] = [1.6, 3.8];

/// The edge that cuts what scrolls, over the last `h` points of the rows: an off-white line that climbs to the right, thin
/// at one end, and past it the `ground` they lie on, out to where the box really cuts them. So a row ends at the line,
/// whatever of it shows.
fn cut(pal: Palette, w: f32, h: f32, top: bool, seed: u32, ground: Color) -> Shape {
    // The line's side toward the rows: at the box's cut at one end, nearly `h` in from it at the other.
    let near = |x: f32| {
        let along = (x + COVERS[0]) / (w + COVERS[0] + COVERS[1]);
        if top { h - 1.0 - (h - 3.0) * along } else { h - 1.0 - (h - 2.5) * along }
    };
    let [thin, thick] = THICK;
    let ends = if noise(seed) < 0.5 { [thin, thick] } else { [thick, thin] };
    let out = if top { -1.0 } else { 1.0 };
    let past = if top { -1.0 } else { h + 1.0 };
    let [from, to] = [-COVERS[0], w + COVERS[1]];
    let [a, b] = [-LINE[0], w + LINE[1]];
    Shape::new()
        .cut(vec![[from, near(from)], [to, near(to)], [to, past], [from, past]], ground)
        .cut(vec![[a + 1.5, near(a)], [b, near(b)], [b - 2.0, near(b) + out * ends[1]], [a, near(a) + out * ends[0]]], pal.paper)
}

/// The box between two corners, as [`Shape::rect`] takes it.
fn between(from: [f32; 2], to: [f32; 2]) -> [f32; 4] {
    [from[0], from[1], to[0] - from[0], to[1] - from[1]]
}

/// What's between two points across from `side`, from one height to another.
fn band(side: impl Fn(f32) -> f32, [near, far]: [f32; 2], [top, foot]: [f32; 2]) -> Vec<[f32; 2]> {
    vec![[side(top) + near, top], [side(top) + far, top], [side(foot) + far, foot], [side(foot) + near, foot]]
}

/// The off-white band under a list's column titles, `w` × `h` its whole line, cut as in the picture that was
/// approved. Its ends lean so little that the first title and the last lie whole on it.
fn header(pal: Palette, w: f32, h: f32) -> Shape {
    Shape::new().cut(header_band(w, h).to_vec(), pal.paper)
}

fn header_band(w: f32, h: f32) -> [[f32; 2]; 4] {
    [[7.5, 1.5], [w + 0.5, 6.0], [w - 6.5, h], [1.8, h - 4.5]]
}

/// The off-white plate of a heading that lies on the window, and its shadow.
pub(super) fn tag(pal: Palette, w: f32, h: f32) -> Shape {
    tagged(pal, w, 0.0, h)
}

/// How far [`tag`] reaches over its box.
pub(super) const TAG_OVER: f32 = 4.5;

/// The same inside its box but for the shadow, for a heading in a body that scrolls: that would cut it.
pub(super) fn tag_inside(pal: Palette, w: f32, h: f32) -> Shape {
    tagged(pal, w, TAG_OVER, h - TAG_OVER)
}

fn tagged(pal: Palette, w: f32, top: f32, foot: f32) -> Shape {
    let q = [[0.0, top - 0.5], [w + 4.0, top - TAG_OVER], [w - 3.0, foot + 1.5], [5.0, foot + 3.5]];
    Shape::new().cut(moved(&q, 3.5, 3.5), pal.black).cut(q.to_vec(), pal.paper)
}

/// The black plate of a line that lies on the window.
pub(super) fn slip(pal: Palette, w: f32, h: f32) -> Shape {
    plated(pal, Shape::new(), &[[4.0, 0.0], [w + 2.0, 1.0], [w - 3.0, h], [-2.0, h - 0.5]], pal.black)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use rune::{Env, Runtime, el};

    use super::*;
    use kit::Locals;

    const PLACES: [PanelPlace; 2] = [PanelPlace::Above, PanelPlace::Below];

    /// The status bar's black starts as far in from its box's top however tall it is, and what it hides of the stars is
    /// all black.
    #[test]
    fn the_status_bars_black_is_drawn_to_its_height() {
        for w in [640.0, 1600.0] {
            let [low, tall] = [46.0, 70.0].map(|h| foot_slab(w, h, 0.0));
            assert_eq!(low[..2], tall[..2]);
            assert!(tall[2..].iter().all(|p| p[1] == 70.0));
            assert!(tall[..2].iter().all(|p| p[1] < FOOT), "{tall:?}");
            // A hair taller, it's as far from the foot as it was.
            let more = foot_slab(w, 46.25, 0.0);
            assert!(low.iter().zip(&more).all(|(low, more)| more[1] == low[1] + 0.25));
        }
    }

    /// A list's first title starts, and its last ends, a cell's padding from the band's box, their letters
    /// from 8 to 22 points down it: at both the band's slanted ends are clear of them.
    #[test]
    fn a_lists_first_and_last_title_lie_whole_on_the_band() {
        let (w, h) = (600.0, 30.0);
        let [top_left, top_right, foot_right, foot_left] = header_band(w, h);
        let end = |[a, b]: [[f32; 2]; 2], y: f32| a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]);
        let pad = super::super::CELL_PAD;
        assert!(end([top_left, foot_left], 8.0) + 2.0 <= pad);
        assert!(end([top_right, foot_right], 22.0) - 2.0 >= w - pad);
    }

    /// Where the outline crosses `at` on `axis` (0 a vertical line, 1 a level one), least and most.
    fn crossings(pts: &[[f32; 2]], axis: usize, at: f32) -> [f32; 2] {
        let mut r = [f32::MAX, f32::MIN];
        for (a, b) in pts.iter().zip(pts.iter().cycle().skip(1)) {
            if (a[axis] <= at) != (b[axis] <= at) {
                let v = a[1 - axis] + (b[1 - axis] - a[1 - axis]) * (at - a[axis]) / (b[axis] - a[axis]);
                r = [r[0].min(v), r[1].max(v)];
            }
        }
        r
    }

    /// The end of a chosen row's band, past the pane's right side, lies on the pane's black at any height, and the
    /// poster still shows between its edge and the window's sides.
    #[test]
    fn a_panels_black_reaches_past_its_right_side_all_the_way_down() {
        for place in PLACES {
            for (w, h) in [94.0, 200.0, 800.0].into_iter().flat_map(|h| [604.0, 924.0, 1564.0].map(|w| (w, h))) {
                let face = pane(place, w, h).outline().face;
                let out = inflate(&face, PANE_RIM[1]);
                for y in 4..h as u32 - 3 {
                    let [left, right] = crossings(&face, 1, y as f32);
                    assert!(
                        left <= 1e-3 - BLACK && right >= w + BLACK - 1e-3,
                        "{place:?}, {w} by {h}: black from {left} to {right} at {y}"
                    );
                    let [left, right] = crossings(&out, 1, y as f32);
                    assert!(left > -12.0 && right < w + 12.0, "{place:?}, {w} by {h}: drawn from {left} to {right} at {y}");
                }
            }
        }
    }

    /// No stars are drawn under a pane but [`TORN`] in from its top and foot, so its black is whole there.
    #[test]
    fn a_panes_black_is_whole_where_the_stars_arent_drawn() {
        for place in PLACES {
            for (w, h) in [94.0, 200.0, 800.0].into_iter().flat_map(|h| [604.0, 924.0, 1564.0].map(|w| (w, h))) {
                let face = pane(place, w, h).outline().face;
                for x in (0..=w as u32).map(|x| x as f32) {
                    let [top, foot] = crossings(&face, 0, x);
                    assert!(top <= TORN[0] && foot >= h - TORN[1], "{place:?}, {w} by {h}: black from {top} to {foot} at {x}");
                }
            }
        }
    }

    /// Rows are cut at the box's foot: the edge is never below it, so nothing black shows between a row and the rim,
    /// and the rim reaches past it, so no row shows under the rim.
    #[test]
    fn a_panes_foot_covers_where_its_rows_are_cut() {
        for place in PLACES {
            for w in (604..1564).step_by(7).map(|w| w as f32) {
                let (h, o) = (300.0, pane(place, w, 300.0).outline());
                let [edge, end] = [0.0, OVER].map(|d| o.side(Side::Foot, d));
                let at = |line: &[[f32; 2]], x: f32| {
                    let [b, a] = line.array_windows().find(|[b, a]| a[0] <= x && x <= b[0]).expect("under all of the pane");
                    a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0])
                };
                for x in (-4..=w as i32 + 4).map(|x| x as f32) {
                    let (edge, end) = (at(&edge, x), at(&end, x));
                    assert!((h - 2.3..=h + 1e-3).contains(&edge) && end > h + 0.2, "{place:?}, {w} wide: {edge} to {end} at {x}");
                }
            }
        }
    }

    /// The gap is a tear: as wide at every point across.
    #[test]
    fn the_panes_are_torn_from_one_sheet() {
        let (w, h) = (924.0, 200.0);
        let [list, details] = PLACES.map(|place| pane(place, w, h).outline().face);
        let gap = |x: f32| h + 20.0 + crossings(&details, 0, x)[0] - crossings(&list, 0, x)[1];
        for x in (0..=924).step_by(3).map(|x| x as f32) {
            assert!((gap(x) - gap(0.0)).abs() < 0.02, "{} at {x}, {} at 0", gap(x), gap(0.0));
        }
    }

    /// In a resize or a drag of the gap no bend moves: each stays where it is from the end that stays put, the list's
    /// top left, the details' foot and left. A new one comes only at the other end.
    #[test]
    fn growing_a_pane_uncovers_bends_and_moves_none() {
        // The outline as seen from the point that stays put, without what's next to the other end.
        let kept = |place: PanelPlace, w: f32, h: f32, least: [f32; 2]| -> Vec<[f32; 2]> {
            let face = pane(place, w, h).outline().face;
            let y = |y: f32| if place == PanelPlace::Below { h - y } else { y };
            let seen = face.iter().map(|p| [p[0], y(p[1])]);
            // The side at the left, and the edge along it.
            seen.filter(|p| (p[0] < 0.0 && p[1] < least[1] - 9.0) || (p[1] < 9.0 && p[0] < least[0] - 9.0)).collect()
        };
        for place in PLACES {
            let least = [604.0, 94.0];
            let first = kept(place, least[0], least[1], least);
            assert!(first.len() > 16, "{place:?}: {first:?}");
            for step in 1..400 {
                let (w, h) = (least[0] + step as f32, least[1] + step as f32 * 0.6);
                let now = kept(place, w, h, least);
                assert_eq!(now.len(), first.len(), "{place:?}, {w} by {h}");
                for (a, b) in first.iter().zip(&now) {
                    // The list's top slants by 4 points over its width, so a wider one's bends rise a little.
                    let rise = if place == PanelPlace::Above && a[1] < 9.0 {
                        4.0 * a[0] * (1.0 / (least[0] + BLACK) - 1.0 / (w + BLACK))
                    } else {
                        0.0
                    };
                    assert!((a[0] - b[0]).abs() < 0.05 && (a[1] - rise - b[1]).abs() < 0.05, "{place:?}, {w} by {h}: {a:?} went to {b:?}");
                }
            }
        }
    }

    struct Window {
        ui: Ui,
        locals: Locals,
        cuts: Rc<Cell<u32>>,
    }

    /// A window that's built again with the same size cuts no shape again, and one resized cuts it once.
    #[test]
    fn a_shape_is_cut_only_for_a_new_size() {
        let view = |s: &Window, _: &mut rune::Cx<Window>| {
            s.locals.begin();
            let ui = s.ui.in_window(&s.locals);
            let cuts = s.cuts.clone();
            let draw = move |w: f32, h: f32| {
                cuts.set(cuts.get() + 1);
                sheet(Palette::default(), &pane(PanelPlace::Above, w, h).outline())
            };
            el().key("root").w_full().h_full().child(kept(Palette::default(), &ui, "panel", draw))
        };
        let cuts = Rc::new(Cell::new(0));
        let ui = Ui::of(super::super::built());
        let window = Window { ui, locals: Locals::default(), cuts: cuts.clone() };
        let mut rt = Runtime::new(window, view, (400.0, 300.0), Env { system_dark: true, scale: 1.0 });
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        let first = cuts.get();
        assert!(first > 0, "drawn");
        for _ in 0..10 {
            rt.update(|_, _| ());
            assert!(!rt.frame(1.0 / 60.0), "at rest it asks for no frame");
        }
        assert_eq!(cuts.get(), first, "built again, not cut again");
        rt.set_viewport((420.0, 300.0), 1.0);
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(cuts.get(), first + 1, "one new size");
    }
}
