//! The Phantom Thieves' color picker ([SPEC: Color picker](../../design/persona5/SPEC.md#color-picker)): the
//! square and the bar as they are, each in an uneven paper frame, with shards at the picked color. With the keyboard
//! a field has a cyan copy behind its frame.

use rune::{Color, El, Shape, canvas, el};

use super::button;
use super::palette::Palette;
use super::shapes::{clip_convex, inflate, moved, turned};
use super::sprung::sprung;
use kit::{PickerData, PickerField, Ui};

type Pts = Vec<[f32; 2]>;

pub fn picker(pal: Palette, ui: &Ui, d: &PickerData, field: El) -> El {
    let ((w, h), (x, y)) = (d.size, d.at);
    let to = f32::from(u8::from(d.focused));
    let marks = match d.field {
        PickerField::Square => sight(pal, [x, y], (w, h)),
        PickerField::Bar => shards(pal, y, w),
    };
    let part = d.field;
    let framed = sprung(ui, d.key, el().size(w, h).pin(Some(0.0), Some(0.0), None, None), move |s| {
        let focused = if s.ui.reduced_motion() { to } else { s.spring("focus", to, button::FOCUS) };
        frame(pal, part, (w, h), focused)
    });
    el().size(w, h).child(framed).child(field.no_focus_ring()).child(layer(marks, w, h))
}

fn layer(s: Shape, w: f32, h: f32) -> El {
    canvas(s).size(w, h).pin(Some(0.0), Some(0.0), None, None).instant_changes().inert()
}

/// A card's uneven frame, nowhere less than 2 points from the color, a black line inside it, and `focused` of the cyan
/// copy under it. Only the bands round the field are drawn, as the colors cover the rest, and each of them over its own
/// little of the window (`cut.rs`).
fn frame(pal: Palette, field: PickerField, (w, h): (f32, f32), focused: f32) -> El {
    let [l, t, r, b] = match field {
        PickerField::Square => [2.2, 4.4, 3.4, 4.6],
        PickerField::Bar => [2.0, 3.4, 2.6, 3.8],
    };
    let edge = [[-l, -t], [w + r, -l], [w + l, h + b], [-t, h + l]];
    let mut s = Shape::new();
    if focused > 0.001 {
        let by = 3.8 * focused;
        s = bands(edge.map(|[x, y]| [x + by, y + by]), [by, by, w + by, h + by], pal.cyan, s);
    }
    let s = bands(edge, [0.0, 0.0, w, h], pal.paper, s);
    let line = [[-LINE, -LINE], [w + LINE, -LINE], [w + LINE, h + LINE], [-LINE, h + LINE]];
    layer(bands(line, [0.0, 0.0, w, h], pal.black, s), w, h)
}

/// How wide the black line round a field is.
const LINE: f32 = 1.0;

/// What's between the outline `edge`, clockwise from its top left, and the box from `x0`, `y0` to `x1`, `y1`, a point
/// into the box: a band along the top and the foot, corners and all, and one down each side that lies over their ends,
/// so no seam shows.
fn bands([tl, tr, br, bl]: [[f32; 2]; 4], [x0, y0, x1, y1]: [f32; 4], color: Color, s: Shape) -> Shape {
    const IN: f32 = 1.0;
    let on = |a: [f32; 2], b: [f32; 2], y: f32| [a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]), y];
    let (left, right) = (|y| on(tl, bl, y), |y| on(tr, br, y));
    let (top, foot) = (y0 + IN, y1 - IN);
    s.fill(vec![tl, tr, right(top), left(top)], color)
        .fill(vec![left(foot), right(foot), br, bl], color)
        .fill(vec![left(y0), [x0 + IN, y0], [x0 + IN, y1], left(y1)], color)
        .fill(vec![[x1 - IN, y0], right(y0), right(y1), [x1 - IN, y1]], color)
}

/// White in a black line, whatever is under it.
fn on_any(pal: Palette, parts: &[Pts]) -> Shape {
    let s = parts.iter().fold(Shape::new(), |s, q| s.fill(inflate(q, 1.0), pal.black.alpha(0.8)));
    parts.iter().fold(s, |s, q| s.fill(q.clone(), pal.white))
}

/// The square's point: four shards round it, their tips 4 points off, along the two axes the arrow keys move. Near
/// the field's edge they're cut at it, so none lies on the frame.
fn sight(pal: Palette, [x, y]: [f32; 2], (w, h): (f32, f32)) -> Shape {
    let shard = |i: u8| {
        let q = [[4.0, 0.0], [12.0, -2.9], [13.2, 1.9]];
        let shard = moved(&turned(&q, f32::from(i) * std::f32::consts::FRAC_PI_2, 0.0, 0.0), x, y);
        clip_convex(&shard, &[[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]])
    };
    let shards: Vec<Pts> = (0..4).map(shard).filter(|q| q.len() > 2).collect();
    on_any(pal, &shards)
}

/// The bar's level: a shard each side, its tip on the bar's edge at the level.
fn shards(pal: Palette, y: f32, w: f32) -> Shape {
    let right = vec![[w - 1.0, y], [w + 8.6, y - 5.0], [w + 7.6, y + 4.2]];
    let left = vec![[1.0, y], [-7.6, y - 4.2], [-8.6, y + 5.0]];
    on_any(pal, &[left, right])
}
