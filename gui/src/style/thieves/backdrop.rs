//! The Phantom Thieves' backgrounds ([SPEC: Ground and window](../../../../design/persona5/SPEC.md#ground-and-window)): a torn
//! poster behind each window, a dark red wall under one off-white shard and one black; the list and the
//! details pane two black slabs that step past each other, as a dialog's do, in an off-white rim over a
//! black edge; Settings' rows a plate each.
//!
//! None of it moves or asks for a frame. Each is one element kept by its key ([`kept`]), its shape cut
//! only when its size changes.

use rune::{Color, El, Shape, canvas, canvas_with};

use super::palette::{black, paper, poster_red, poster_shade, shard};
use super::shapes::{inflate, key_seed, moved, noise};
use crate::ui::{BackdropData, Backing, Ui};

/// A plate's rim: how far its off-white, and the black edge round that, reach past it.
const RIM: [f32; 2] = [2.2, 4.6];
/// The same for a panel's, and for the status bar's.
const PANEL_RIM: [f32; 2] = [3.0, 4.2];
const FOOT_RIM: [f32; 2] = [3.0, 5.8];
/// How far a panel's black reaches past its box's right side at least, at every height: the end of a chosen
/// row's band lies on it ([`super::highlight`]).
pub(super) const BLACK: f32 = 5.0;

/// The Backdrop's slot ([`crate::ui::blocks::BlockOverrides::backdrop`]).
pub fn backdrop(ui: &Ui, d: &BackdropData, el: El) -> El {
    match d.backing {
        // The black under all of it is the black shard, and where its stars will go.
        Backing::Window(_) => el.fill(black()).child(kept(ui, d.key, poster)),
        Backing::Panel => {
            let seed = key_seed(d.key);
            el.child(kept(ui, d.key, move |w, h| panel(w, h, seed)))
        }
        Backing::StatusBar => el.child(kept(ui, d.key, foot)),
        // Its rows have plates of their own.
        Backing::Card => el,
        Backing::Row => {
            let seed = key_seed(d.key);
            el.child(kept(ui, d.key, move |w, h| plated(Shape::new(), &row(w, h, seed), black())))
        }
    }
}

/// A drawing behind the element it's put in, as large as it, that takes no pointer. The same element
/// each time the view is built, so Rune sees it hasn't changed and cuts its shape again only for another
/// size: `draw` may depend on nothing but `key`.
pub(super) fn kept(ui: &Ui, key: &str, draw: impl Fn(f32, f32) -> Shape + 'static) -> El {
    let kept = ui.local::<Option<El>>(&format!("{key}\u{0}backdrop"));
    let mut kept = kept.borrow_mut();
    let make = || behind(canvas_with(move |[w, h], _| draw(w, h)).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)));
    kept.get_or_insert_with(make).clone()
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
pub(super) fn plated(shape: Shape, q: &[[f32; 2]], fill: Color) -> Shape {
    let [rim, edge] = RIM;
    shape.fill(inflate(q, edge), black()).fill(inflate(q, rim), paper()).fill(q.to_vec(), fill)
}

/// The poster, but for the black shard: the wall with two broad cuts a shade deeper, the off-white shard
/// down the middle, and a thin strip of it to its left.
fn poster(w: f32, h: f32) -> Shape {
    let at = |points: [[f32; 2]; 4]| points.map(|[x, y]| [x * w, y * h]).to_vec();
    Shape::new()
        .fill(at([[0.0, 0.0], [0.60, 0.0], [0.26, 1.0], [0.0, 1.0]]), poster_red())
        .fill(at([[0.0, 0.10], [0.20, 0.0], [0.27, 0.0], [0.0, 0.42]]), poster_shade())
        .fill(at([[0.0, 0.72], [0.17, 0.55], [0.13, 1.0], [0.0, 1.0]]), poster_shade())
        .fill(at([[0.50, 0.0], [0.655, 0.0], [0.335, 1.0], [0.115, 1.0]]), shard())
        .fill(at([[0.485, 0.0], [0.492, 0.0], [0.098, 1.0], [0.082, 1.0]]), shard())
}

/// The status bar's black in its box, which ends at the window's sides and foot: a slab whose top steps up
/// a third of the way along, in the panels' rim. It's low enough that the edge of the panel above it doesn't
/// hide the rim.
fn foot(w: f32, h: f32) -> Shape {
    let [rim, edge] = FOOT_RIM;
    // Two pieces: a step in one outline isn't convex.
    [(edge, black()), (rim, paper()), (0.0, black())].into_iter().fold(Shape::new(), |shape, (up, color)| {
        shape
            .fill(vec![[0.0, h - 32.0 - up], [w * 0.31, h - 34.0 - up], [w * 0.31, h], [0.0, h]], color)
            .fill(vec![[w * 0.305, h - 37.0 - up], [w, h - 34.0 - up], [w, h], [w * 0.30, h]], color)
    })
}

/// A panel's two slabs: the upper one out at the left, the lower one at the right, so nothing on them
/// meets an edge. The top falls to the right, away from the toolbar's buttons. With the rim they leave 5 to 9
/// points of the poster at the window's sides.
fn slabs(w: f32, h: f32, seed: u32) -> [[[f32; 2]; 4]; 2] {
    // Two panels, one over the other, step in different places.
    let y = h * if noise(seed) < 0.5 { 0.25 } else { 0.75 };
    [
        [[-4.5, -1.5], [w + BLACK, 1.5], [w + BLACK, y + 9.0], [-2.5, y + 9.0]],
        [[1.0, y - 9.0], [w + BLACK + 3.5, y], [w + BLACK + 1.5, h + 1.0], [-0.5, h - 1.0]],
    ]
}

fn panel(w: f32, h: f32, seed: u32) -> Shape {
    let slabs = slabs(w, h, seed);
    let [rim, edge] = PANEL_RIM;
    [(edge, black()), (rim, paper()), (0.0, black())]
        .into_iter()
        .fold(Shape::new(), |shape, (out, color)| slabs.iter().fold(shape, |shape, q| shape.fill(inflate(q, out), color)))
}

/// A row's plate, cut on the slant, a little different for each.
fn row(w: f32, h: f32, seed: u32) -> [[f32; 2]; 4] {
    [[6.0, 1.0], [w - 2.0, 1.0 + 1.5 * noise(seed)], [w - 8.0, h - 2.0], [-1.0, h - 1.0 - 1.5 * noise(seed.wrapping_add(1))]]
}

/// The off-white plate of a heading that lies on the window, and its shadow.
pub(super) fn tag(w: f32, h: f32) -> Shape {
    let q = [[0.0, -0.5], [w + 4.0, -4.5], [w - 3.0, h + 1.5], [5.0, h + 3.5]];
    Shape::new().fill(moved(&q, 3.5, 3.5), black()).fill(q.to_vec(), paper())
}

/// The black plate of a line that lies on the window.
pub(super) fn slip(w: f32, h: f32) -> Shape {
    plated(Shape::new(), &[[4.0, 0.0], [w + 2.0, 1.0], [w - 3.0, h], [-2.0, h - 0.5]], black())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use rune::{Env, Runtime, el};

    use super::*;
    use crate::style::{Look, ThemeHalf};
    use crate::ui::Locals;

    /// The end of a chosen row's band, past the panel's right side, lies on the panel's black at any height.
    #[test]
    fn a_panels_black_reaches_past_its_right_side_all_the_way_down() {
        for (h, seed) in [94.0, 200.0, 800.0].into_iter().flat_map(|h| (0..8).map(move |seed| (h, seed))) {
            let (w, slabs) = (600.0, slabs(600.0, h, seed));
            for y in 2..h as u32 - 2 {
                let on = slabs.iter().any(|q| super::super::shapes::inside(q, [w + BLACK - 0.1, y as f32]));
                assert!(on, "{h} tall, seed {seed}: the poster or the rim at {y}");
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
                panel(w, h, 0)
            };
            el().key("root").w_full().h_full().child(kept(&ui, "panel", draw))
        };
        let cuts = Rc::new(Cell::new(0));
        let ui = Look::build(&ThemeHalf::defaults(&crate::style::thieves::THIEVES)).ui;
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
