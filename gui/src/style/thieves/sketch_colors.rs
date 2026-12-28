//! Design round (#1012), prototypes: the color controls, two versions (`PT_COLOR` = 1 or 2; else today's). A swatch's color
//! is one flat fill, whole, with a black line between it and any off-white.

use rune::{Color, El, Shape, canvas, el, icon};

use super::button::{self, Amounts};
use super::palette::{black, cyan, paper, red, white};
use super::shapes::{clip_convex, inflate, key_seed, moved, noise, turned};
use crate::ui::{ButtonData, ButtonWiring, Icon, PickerData, SwatchData, Ui};

type Pts = Vec<[f32; 2]>;

fn layer(s: Shape, w: f32, h: f32) -> El {
    canvas(s).size(w, h).pin(Some(0.0), Some(0.0), None, None).instant_changes().inert().a11y_hidden()
}

fn second() -> bool {
    super::option("PT_COLOR") == "2"
}

/// The swatch, in the middle of its `side` × `side` place.
pub fn swatch(ui: &Ui, d: &SwatchData, b: &ButtonData, wiring: &ButtonWiring) -> El {
    let (a, _) = button::amounts(ui, b, ui.reduced_motion());
    let side = d.side;
    let half = d.size / 2.0;
    let mid = side / 2.0;
    let at = |q: &[[f32; 2]]| -> Pts { moved(q, mid, mid) };
    let Amounts { hov, prs, foc, .. } = a;
    let (e, foc) = (hov.max(0.0), foc.clamp(0.0, 1.0));
    let scale = (1.0 + 0.06 * e) * (1.0 - 0.1 * prs);
    let sized = |q: &[[f32; 2]]| -> Pts { q.iter().map(|p| p.map(|v| v * scale)).collect() };
    let square: Pts = vec![[-half, -half], [half, -half], [half, half], [-half, half]];
    // From the outside in: each edge's outline and its color.
    let edges: Vec<(Pts, Color)> = if second() {
        let r = |n: u32| noise(key_seed(d.key).wrapping_mul(37).wrapping_add(n));
        if d.hand_set {
            // Cut out by hand: a card with a wide foot, loose and turned.
            let turn = 0.085 + 0.05 * r(1);
            let card = [
                [-half - 3.6, -half - 3.2 - r(2)],
                [half + 3.4 + r(3), -half - 3.8],
                [half + 3.8, half + 4.4 + r(4)],
                [-half - 3.0 - r(5), half + 6.0],
            ];
            let turned = |q: &[[f32; 2]]| sized(&turned(q, -turn, 0.0, 0.0));
            vec![(turned(&card), paper()), (turned(&inflate(&square, 1.0)), black()), (turned(&square), d.color)]
        } else {
            vec![(sized(&inflate(&square, 2.2)), paper()), (sized(&inflate(&square, 1.0)), black()), (sized(&square), d.color)]
        }
    } else {
        vec![(sized(&inflate(&square, 2.6)), paper()), (sized(&inflate(&square, 1.0)), black()), (sized(&square), d.color)]
    };
    let outer = edges[0].0.clone();
    let mut s = Shape::new();
    let focus = foc * (1.0 - e.min(1.0));
    if focus > 0.001 {
        s = s.fill(at(&moved(&outer, 3.4, 3.4)), cyan().alpha(focus));
    }
    if e > 0.001 {
        let t = button::drift(ui, a);
        let wave = |n: f32| e * (2.6 + 0.9 * (t * (2.0 + n) + n).sin());
        let near = red().mix(cyan(), foc);
        s = s.fill(at(&moved(&outer, -wave(1.0), -wave(2.0) * 0.7)), cyan()).fill(at(&moved(&outer, wave(3.0), wave(4.0) * 0.7)), near);
    }
    for (i, (q, color)) in edges.into_iter().enumerate() {
        // Pressed, the frame goes red; the color never changes.
        s = s.fill(at(&q), if i == 0 { color.mix(red(), prs) } else { color });
    }
    // 1's sign for a color set by hand: a pencil beside the swatch, clear of it.
    let pencil = (d.hand_set && !second())
        .then(|| icon(ui.icon(Icon::Rename), 13.0).color(paper()).a11y_hidden().absolute(side + 4.5, mid - 6.5).inert());
    let part = el().size(side, side).child(layer(s, side, side)).children(pencil);
    wiring.attach(part.no_focus_ring())
}

/// Both of the picker's fields, framed, with their marks over them: the square and the bar themselves are as they were.
pub fn picker(ui: &Ui, d: &PickerData, square: El, bar: El) -> (El, El) {
    let spring = |name, on: bool| {
        let to = f32::from(u8::from(on));
        if ui.reduced_motion() { to } else { ui.spring(d.key, name, to, super::button::FOCUS) }
    };
    let (sf, bf) = (spring("square focus", d.square_focused), spring("bar focus", d.bar_focused));
    let ((w, h), bw) = (d.square, d.bar);
    let framed = |w: f32, h: f32, wide: bool, foc: f32| {
        let field: Pts = vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
        let edge: Pts = if second() {
            // A card's uneven frame, nowhere less than 2 points from the color.
            let [a, b, c, d] = if wide { [2.2, 4.4, 3.4, 4.6] } else { [2.0, 3.4, 2.6, 3.8] };
            vec![[-a, -b], [w + c, -a], [w + a, h + d], [-b, h + a]]
        } else {
            inflate(&field, 2.6)
        };
        let mut s = Shape::new();
        if foc > 0.001 {
            let by = 3.8 * foc.max(0.0);
            s = s.fill(moved(&edge, by, by), cyan());
        }
        let s = s.fill(edge, paper()).fill(inflate(&field, 1.0), black());
        layer(s, w, h)
    };
    let at = [d.hue * w, (1.0 - d.light) * h];
    let level = (1.0 - d.sat) * h;
    let point = if second() { sight(at, (w, h)) } else { ring(at) };
    let line = if second() { shards(level, bw) } else { gate(level, bw) };
    let put = |frame: El, field: El, marks: Shape, w: f32| el().size(w, h).child(frame).child(field).child(layer(marks, w, h));
    (put(framed(w, h, true, sf), square, point, w), put(framed(bw, h, false, bf), bar, line, bw))
}

/// White in a black line, whatever is under it.
fn on_any(s: Shape, parts: &[Pts]) -> Shape {
    let s = parts.iter().fold(s, |s, q| s.fill(inflate(q, 1.0), black().alpha(0.8)));
    parts.iter().fold(s, |s, q| s.fill(q.clone(), white()))
}

/// A box's four sides, `t` thick, inside `x0..x1`, `y0..y1`.
fn sides([x0, y0, x1, y1]: [f32; 4], t: f32) -> [Pts; 4] {
    let r = |a: f32, b: f32, c: f32, d: f32| vec![[a, b], [c, b], [c, d], [a, d]];
    [r(x0, y0, x1, y0 + t), r(x0, y1 - t, x1, y1), r(x0, y0, x0 + t, y1), r(x1 - t, y0, x1, y1)]
}

/// 1's point: today's ring made square, as big, the picked color whole in it.
fn ring([x, y]: [f32; 2]) -> Shape {
    on_any(Shape::new(), &sides([x - 6.5, y - 6.5, x + 6.5, y + 6.5], 2.0))
}

/// 1's level: a slot over all the bar's width and a little past it.
fn gate(y: f32, w: f32) -> Shape {
    on_any(Shape::new(), &sides([-3.5, y - 4.0, w + 3.5, y + 4.0], 2.0))
}

/// 2's point: four shards round it, their tips `4` points off, along the two axes the arrow keys move.
///
/// Near the field's edge they're cut at it, so none lies on the frame.
fn sight([x, y]: [f32; 2], (w, h): (f32, f32)) -> Shape {
    let shard = |i: u8| {
        let q = [[4.0, 0.0], [12.0, -2.9], [13.2, 1.9]];
        let shard = moved(&turned(&q, f32::from(i) * std::f32::consts::FRAC_PI_2, 0.0, 0.0), x, y);
        clip_convex(&shard, &[[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]])
    };
    let shards: Vec<Pts> = (0..4).map(shard).filter(|q| q.len() > 2).collect();
    on_any(Shape::new(), &shards)
}

/// 2's level: a shard each side, its tip on the bar's edge at the level.
fn shards(y: f32, w: f32) -> Shape {
    let right = vec![[w - 1.0, y], [w + 8.6, y - 5.0], [w + 7.6, y + 4.2]];
    let left = vec![[1.0, y], [-7.6, y - 4.2], [-8.6, y + 5.0]];
    on_any(Shape::new(), &[left, right])
}
