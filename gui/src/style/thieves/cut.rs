//! How a large shape is drawn cheaply. Rune shades every pixel of the box around each line and each triangle, so one
//! long diagonal costs as much as the window, and a torn sheet, fanned out into triangles as long as itself, twenty
//! windows. Here a shape is drawn as pieces whose boxes hold little else:
//!
//! - **A sheet or a slab** ([`Cut`]): upright boxes over its middle, which lie over each other and over the inner side of
//!   what draws its outline: a line along each side of a slab ([`slab`]), a band of triangles along a torn edge
//!   ([`sheet`]). What overlaps is one opaque color, so no seam shows at any scale or place.
//! - **What runs across the window** ([`strips`]), the poster's shards and a hatch: strips of the window, each with its
//!   part of every shape. They're cut between two rows of pixels, so nothing shows there either.

use rune::{Color, El, LineCap, Shape, canvas, el};

type Point = [f32; 2];

/// Shapes drawn in pieces. What's larger than a control goes through these and not through Rune's own `fill` and
/// `line`; what's small already, or see-through, is drawn by them as it is.
pub trait Cut {
    /// The inside of `points`, as [`Shape::fill`].
    fn cut(self, points: impl Into<Vec<Point>>, color: Color) -> Shape;
}

impl Cut for Shape {
    fn cut(self, points: impl Into<Vec<Point>>, color: Color) -> Shape {
        let points = points.into();
        match pieces(&points, color.a >= 1.0) {
            Some(Pieces { boxes, triangles, lines, deep }) => {
                let shape = if triangles.is_empty() { self } else { self.triangles(triangles, [color]) };
                let shape = lines.into_iter().fold(shape, |shape, [a, b]| shape.segment(a, b, deep, LineCap::Butt, color));
                boxes.into_iter().fold(shape, |shape, b| shape.rect(b, color))
            }
            None => self.fill(points, color),
        }
    }
}

/// Past a strip's edge, so what's cut there has no end inside it.
const PAST: f32 = 3.0;

/// A drawing over the window `w` × `h` in strips `tall` each, from its top down. Rune puts an element's edges between two
/// pixels, so the strips meet there. `draw` adds what's between two heights to a strip's shape.
pub fn strips(size: [f32; 2], tall: f32, draw: impl Fn(Shape, [f32; 2]) -> Shape) -> Vec<El> {
    strips_of(size, tall, |between| canvas(draw(Shape::new(), between)))
}

/// [`strips`] of canvases, each given what's between two heights to draw.
pub fn strips_of([w, h]: [f32; 2], tall: f32, canvas: impl Fn([f32; 2]) -> El) -> Vec<El> {
    (0..(h / tall).ceil() as u32)
        .map(|i| {
            let top = i as f32 * tall;
            let foot = (top + tall).min(h);
            let canvas = canvas([top - PAST, foot + PAST]);
            let strip = el().key(format!("strip-{i}")).absolute(0.0, top).size(w, foot - top).clip_y();
            strip.child(canvas.size(w, h).absolute(0.0, -top)).inert()
        })
        .collect()
}

/// What of the inside of `points`, which bulge all round, is between two heights.
pub fn part(points: &[Point], [top, foot]: [f32; 2]) -> Vec<Point> {
    [(top, 1.0), (foot, -1.0)].into_iter().fold(points.to_vec(), |points, (y, way)| {
        let mut kept = Vec::new();
        for (a, b) in around(&points) {
            let [u, v] = [a, b].map(|p| (p[1] - y) * way);
            if u >= 0.0 {
                kept.push(a);
            }
            if u * v < 0.0 {
                kept.push([x_at(a, b, y), y]);
            }
        }
        kept
    })
}

/// What of the line `a` to `b`, which isn't level, is between two heights.
pub fn stretch([a, b]: [Point; 2], between: [f32; 2]) -> Option<[Point; 2]> {
    let [one, other] = between.map(|y| ((y - a[1]) / (b[1] - a[1])).clamp(0.0, 1.0));
    (one != other).then(|| [one, other].map(|t| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]))
}

/// How far in from the outline a sheet's boxes keep, so they never touch the pixels it's drawn in.
const IN: f32 = 1.5;
/// How far each box reaches into the next, and into the band. These hold at half the size, on a screen with one pixel to a point.
const OVER: f32 = 1.25;
/// How far a box may fall short of the sheet's side: less makes for more boxes and a thinner band.
const STEPS: [f32; 2] = [3.0, 8.0];
/// How deep the band along a torn edge is at least. Of its triangles every other one only comes to a point on the outline,
/// where it isn't smoothed: the deeper the band, the blunter the point, and the fewer pixels it touches there.
const BAND: f32 = 16.0;
/// The same as `STEPS` for a slab.
const SLAB_STEP: f32 = 1.5;
/// How large the pieces at a slab's corners are.
const CORNER: f32 = 4.0;
/// How far those and the lines between them overlap: enough that no gap shows, and so little that the outline's smoothed
/// pixels, which both draw there, are hardly stronger.
const MEET: f32 = 0.3;
/// How far off square those may be, as a sine: past it the square ends of the lines along its sides would reach out.
const ASKEW: f32 = 0.25;
/// What a piece costs beside what it shades, in square points.
const PIECE: f32 = 150.0;
/// What's cheaper than this is drawn whole.
const SMALL: f32 = 6000.0;

struct Pieces {
    /// `[x, y, width, height]`.
    boxes: Vec<[f32; 4]>,
    /// Three points each.
    triangles: Vec<Point>,
    /// `deep` wide.
    lines: Vec<[Point; 2]>,
    deep: f32,
}

impl Pieces {
    /// How many square points are shaded.
    fn area(&self) -> f32 {
        let triangles = self.triangles.as_chunks::<3>().0.iter().map(|t| {
            let [w, h] = extent(t);
            w * h
        });
        let lines = self.lines.iter().map(|line| {
            let [w, h] = extent(line);
            (w + self.deep) * (h + self.deep)
        });
        triangles.chain(lines).chain(self.boxes.iter().map(|b| b[2] * b[3])).sum()
    }

    fn cost(&self) -> f32 {
        self.area() + PIECE * (self.boxes.len() + self.triangles.len() / 3 + self.lines.len()) as f32
    }
}

fn extent(points: &[Point]) -> Point {
    [0, 1].map(|i| {
        let (least, most) = points.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p[i]), b.max(p[i])));
        most - least
    })
}

/// The cheapest pieces for the inside of `points`; `None` where it's best drawn whole.
fn pieces(points: &[Point], opaque: bool) -> Option<Pieces> {
    let [w, h] = extent(points);
    // Four corners make two triangles, each in nearly the whole box; of more corners, most are thin.
    let whole = w * h * if points.len() > 4 { (points.len() as f32 * 0.15).max(2.0) } else { (points.len() as f32 - 2.0).max(0.0) };
    if !opaque || whole < SMALL || !whole.is_finite() {
        return None;
    }
    let mut points = points.to_vec();
    points.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-3);
    let all = if points.len() == 4 { vec![slab(&points)] } else { STEPS.map(|step| sheet(&points, step)).into() };
    let all = all.into_iter().flatten().map(|p| (p.cost(), p));
    all.min_by(|a, b| a.0.total_cmp(&b.0)).filter(|(cost, _)| *cost < whole).map(|(_, p)| p)
}

fn turn(a: Point, b: Point, c: Point) -> f32 {
    (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])
}

/// 1 for a clockwise outline, -1 for the other way round.
fn way(points: &[Point]) -> f32 {
    let area: f32 = around(points).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum();
    if area > 0.0 { 1.0 } else { -1.0 }
}

/// An outline's sides.
fn around(points: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    points.iter().zip(points.iter().cycle().skip(1)).map(|(a, b)| (*a, *b))
}

/// `points` moved in by `d`, corner for corner; `None` where that isn't inside, or a corner is too sharp for it.
fn inset(points: &[Point], d: f32) -> Option<Vec<Point>> {
    let (n, way) = (points.len(), way(points));
    let normal = |a: Point, b: Point| {
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        let long = x.hypot(y);
        [-way * y / long, way * x / long]
    };
    (0..n)
        .map(|i| {
            let (a, b, c) = (points[(i + n - 1) % n], points[i], points[(i + 1) % n]);
            let (p, q) = (normal(a, b), normal(b, c));
            let both = 1.0 + p[0] * q[0] + p[1] * q[1];
            // A bend may turn the outline in, but no more than paper is torn.
            let inward = way * turn(a, b, c) < 0.0 && both < 1.7;
            let at = [b[0] + (p[0] + q[0]) * d / both, b[1] + (p[1] + q[1]) * d / both];
            (both > 0.2 && !inward && holds(points, at)).then_some(at)
        })
        .collect()
}

/// Whether `p` is inside `points`.
fn holds(points: &[Point], p: Point) -> bool {
    let crossed = |(a, b): &(Point, Point)| (a[1] <= p[1]) != (b[1] <= p[1]) && p[0] < x_at(*a, *b, p[1]);
    around(points).filter(crossed).count() % 2 == 1
}

/// Where the line through `a` and `b` is at the height `y`.
fn x_at(a: Point, b: Point, y: f32) -> f32 {
    a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1])
}

/// Boxes over the middle of `points`, and a band of triangles along its outline. `step` is how far a box may fall
/// short of a side. Any point the boxes leave out is within `step` of the outline (and what they keep in and overlap by):
/// from it, straight across or straight up or down, the outline is no further.
fn sheet(points: &[Point], step: f32) -> Option<Pieces> {
    let deep = (IN + step + 3.0 * OVER).max(BAND);
    let (inner, within) = (inset(points, deep)?, inset(points, IN)?);
    let mut triangles = Vec::new();
    for ((a, b), (c, d)) in around(points).zip(around(&inner)) {
        let along = [b[0] - a[0], b[1] - a[1]];
        let long = along[0].hypot(along[1]);
        let on = |p: Point| ((p[0] - a[0]) * along[0] + (p[1] - a[1]) * along[1]) / (long * long);
        // A slanted side goes in short lengths. They're cut square to it, or its edge would show a nick at each cut.
        let (from, to) = (on(c).max(0.0), on(d).min(1.0));
        let n = if from < to { (along[0].abs().min(along[1].abs()) * (to - from) / deep).ceil().max(1.0) } else { 1.0 };
        let normal = way(points) * deep / long;
        let mut last = (a, c);
        for i in 1..=n as u32 {
            let next = if i as f32 == n {
                (b, d)
            } else {
                let t = from + (to - from) * i as f32 / n;
                let p = [a[0] + along[0] * t, a[1] + along[1] * t];
                (p, [p[0] - along[1] * normal, p[1] + along[0] * normal])
            };
            triangles.extend([last.0, next.0, next.1, last.0, next.1, last.1]);
            last = next;
        }
    }
    let boxes = boxes(&within, step);
    (!boxes.is_empty()).then_some(Pieces { boxes, triangles, lines: Vec::new(), deep })
}

/// Boxes over the middle of a quad with nearly square corners, a line along the inside of each side, and the corners
/// themselves, which two lines would draw the smoothed pixels of twice.
fn slab(points: &[Point]) -> Option<Pieces> {
    let deep = IN + SLAB_STEP + 3.0 * OVER;
    let within = inset(points, IN)?;
    let (mut lines, mut triangles) = (Vec::new(), Vec::new());
    for i in 0..4 {
        let [z, a, b] = [3, 0, 1].map(|k| points[(i + k) % 4]);
        let toward = |p: Point| {
            let long = (p[0] - a[0]).hypot(p[1] - a[1]);
            ([(p[0] - a[0]) / long, (p[1] - a[1]) / long], long)
        };
        let ((back, _), (along, long)) = (toward(z), toward(b));
        if long < 2.0 * CORNER + deep || (along[0] * back[0] + along[1] * back[1]).abs() > ASKEW {
            return None;
        }
        let at = |on: f32, back_on: f32| [0, 1].map(|k| a[k] + along[k] * on + back[k] * back_on);
        // It widens inward, further over the lines' ends.
        let inner = at(2.0 * CORNER, 2.0 * CORNER);
        triangles.extend([a, at(CORNER, 0.0), inner, a, inner, at(0.0, CORNER)]);
        let half = way(points) * deep / 2.0;
        lines.push([CORNER - MEET, long - CORNER + MEET].map(|on| {
            let [x, y] = at(on, 0.0);
            [x - along[1] * half, y + along[0] * half]
        }));
    }
    let boxes = boxes(&within, SLAB_STEP);
    (!boxes.is_empty()).then_some(Pieces { boxes, triangles, lines, deep })
}

/// Between two of an outline's heights with no corner between them: where it starts and ends across, at both.
struct Level {
    y: [f32; 2],
    left: [f32; 2],
    right: [f32; 2],
}

/// How far an outline's left side and its right side go across, over some of its height.
#[derive(Clone, Copy)]
struct Span {
    left: [f32; 2],
    right: [f32; 2],
}

impl Span {
    const NONE: Span = Span { left: [f32::MAX, f32::MIN], right: [f32::MAX, f32::MIN] };

    /// With what `levels` are from `from` down to `to`.
    fn with(self, levels: &[Level], from: f32, to: f32) -> Span {
        levels.iter().filter(|l| l.y[0] <= to && l.y[1] >= from).fold(self, |span, l| {
            let at = |x: [f32; 2], y: f32| x[0] + (x[1] - x[0]) * ((y - l.y[0]) / (l.y[1] - l.y[0])).clamp(0.0, 1.0);
            let wider = |r: [f32; 2], x: [f32; 2]| [from, to].iter().fold(r, |r, y| [r[0].min(at(x, *y)), r[1].max(at(x, *y))]);
            Span { left: wider(span.left, l.left), right: wider(span.right, l.right) }
        })
    }

    /// How far a box inside both sides falls short of them at most.
    fn short(self) -> f32 {
        (self.left[1] - self.left[0]).max(self.right[1] - self.right[0])
    }
}

/// Boxes inside `points`, from its top to its foot, each into the next.
fn boxes(points: &[Point], step: f32) -> Vec<[f32; 4]> {
    let mut ys: Vec<f32> = points.iter().map(|p| p[1]).collect();
    ys.sort_by(f32::total_cmp);
    ys.dedup_by(|a, b| *a - *b < 1e-3);
    let level = |y: &[f32; 2]| {
        let middle = (y[0] + y[1]) / 2.0;
        let mut sides: Vec<(Point, Point)> = around(points).filter(|(a, b)| (a[1] <= middle) != (b[1] <= middle)).collect();
        sides.sort_by(|a, b| x_at(a.0, a.1, middle).total_cmp(&x_at(b.0, b.1, middle)));
        let wide = |s: &[(Point, Point); 2]| x_at(s[1].0, s[1].1, middle) - x_at(s[0].0, s[0].1, middle);
        let [left, right] = *sides.as_chunks::<2>().0.iter().max_by(|a, b| wide(a).total_cmp(&wide(b)))?;
        let of = |(a, b): (Point, Point)| y.map(|y| x_at(a, b, y));
        Some(Level { y: *y, left: of(left), right: of(right) })
    };
    let levels: Vec<Level> = ys.array_windows().filter_map(level).collect();
    let (Some(top), Some(foot)) = (levels.first().map(|l| l.y[0]), levels.last().map(|l| l.y[1])) else { return Vec::new() };
    let (mut boxes, mut from) = (Vec::new(), top);
    while from < foot {
        let start = (from - OVER).max(top);
        let mut to = (from + step).min(foot);
        let mut span = Span::NONE.with(&levels, start, (to + OVER).min(foot));
        while to < foot {
            let next = (to + step).min(foot);
            let taller = span.with(&levels, to, (next + OVER).min(foot));
            if taller.short() > step {
                break;
            }
            (to, span) = (next, taller);
        }
        let (left, right) = (span.left[1], span.right[0]);
        if right - left > 1.0 {
            boxes.push([left, start, right - left, (to + OVER).min(foot) - start]);
        }
        from = to;
    }
    boxes
}

#[cfg(test)]
mod tests {
    use rune::render::cpu_boot::{Scene, Target, paint};
    use rune::{Env, Runtime};

    use super::super::paper::{Edge, Paper, Side};
    use super::super::shapes::{blade, noise};
    use super::*;

    const SIZE: (f32, f32) = (420.0, 260.0);

    /// `shape` in red over blue, its element `scale` times as large and `at` from the window's corner.
    fn drawn(shape: Shape, pixels: f32, scale: f32, at: Point) -> Vec<[u8; 4]> {
        painted(vec![canvas(shape).size(SIZE.0, SIZE.1).absolute(at[0], at[1]).scale(scale).pixel_snap(false)], pixels)
    }

    /// `els` over blue.
    fn painted(els: Vec<El>, pixels: f32) -> Vec<[u8; 4]> {
        let view = |els: &Vec<El>, _: &mut rune::Cx<Vec<El>>| el().w_full().h_full().fill(Color::srgb(0x0000ff)).children(els.clone());
        let mut rt = Runtime::new(els, view, SIZE, Env { system_dark: true, scale: pixels });
        rt.frame(0.0);
        rt.frame(1.0);
        let (w, h) = ((SIZE.0 * pixels) as u32, (SIZE.1 * pixels) as u32);
        let scene = Scene::new(&rt.instances, &rt.text.atlas, &rt.images, (w, h), rt.clear_color()).srgb_blend(rt.srgb_blend());
        let mut bytes = vec![0; (w * h * 4) as usize];
        paint(&scene, &mut Target::new(&mut bytes, w, h), 1).expect("drawn without a graphics chip");
        bytes.as_chunks::<4>().0.to_vec()
    }

    /// How far `p` is from the outline `points`.
    fn off(points: &[Point], p: Point) -> f32 {
        let from = |(a, b): (Point, Point)| {
            let d = [b[0] - a[0], b[1] - a[1]];
            let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1])).clamp(0.0, 1.0);
            (a[0] + d[0] * t - p[0]).hypot(a[1] + d[1] * t - p[1])
        };
        around(points).map(from).fold(f32::MAX, f32::min)
    }

    /// Shapes of every kind the style cuts: torn sheets, slabs a little turned, the status bar's.
    fn shapes() -> Vec<Vec<Point>> {
        let torn = |seed: u32| {
            let edges = Side::ALL.map(|side| Edge::of(seed, side));
            Paper { ragged: 1.6, left: 12.0, right: 400.3, top: [9.0, 13.0], foot: 240.6, edges, up_from: None }.outline().face
        };
        let slab = |seed: u32| blade(340.0, 180.0, 12.0, seed).into_iter().map(|[x, y]| [x + 40.0, y + 40.0]).collect();
        let shard = |points: [Point; 4]| points.map(|[x, y]| [x * SIZE.0, y * SIZE.1]).to_vec();
        let mut all: Vec<Vec<Point>> = (0..4).map(torn).chain((0..6).map(slab)).collect();
        all.push(shard([[0.05, 0.1], [0.95, 0.12], [0.95, 0.9], [0.05, 0.9]]));
        all
    }

    /// Cut or whole, a shape is the same picture but for how some pixels on its very outline are smoothed: no seam, at any
    /// scale, while it grows, and wherever between two pixels it is.
    #[test]
    fn a_shape_in_pieces_looks_as_it_does_whole() {
        for (i, points) in shapes().into_iter().enumerate() {
            for (n, (pixels, scale)) in
                [(1.0, 1.0), (2.0, 1.0), (1.25, 1.0), (1.5, 1.0), (1.0, 0.55), (2.0, 0.6), (2.0, 1.03)].into_iter().enumerate()
            {
                let at = [noise((i * 31 + n) as u32), noise((i * 17 + n + 5) as u32)];
                // A see-through one shows what's drawn twice, too.
                for color in [Color::srgb(0xff0000), Color::srgb(0xff0000).alpha(0.62)] {
                    let whole = drawn(Shape::new().fill(points.clone(), color), pixels, scale, at);
                    let cut = drawn(Shape::new().cut(points.clone(), color), pixels, scale, at);
                    let wide = (SIZE.0 * pixels) as usize;
                    let differs = |k: usize| whole[k].iter().zip(&cut[k]).any(|(a, b)| a.abs_diff(*b) > 40);
                    // A torn one's outline has a few either way, others whole than in pieces.
                    for step in [1, wide].into_iter().filter(|_| points.len() == 4) {
                        let run = (0..whole.len() - 3 * step).find(|k| (0..4).all(|i| differs(k + i * step)));
                        let run = run.map(|k| [k % wide, k / wide]);
                        assert!(run.is_none(), "shape {i}, {color:?}, {pixels}, {scale}: a nick in its outline at {run:?}");
                    }
                    for (k, (a, b)) in whole.iter().zip(&cut).enumerate() {
                        let most = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
                        if most <= 1 {
                            continue;
                        }
                        // The pixel's middle, in the shape's points: it's scaled about its own middle.
                        let back = |v: usize, at: f32, size: f32| ((v as f32 + 0.5) / pixels - at - size / 2.0) / scale + size / 2.0;
                        let p = [back(k % wide, at[0], SIZE.0), back(k / wide, at[1], SIZE.1)];
                        let far = off(&points, p) * pixels * scale;
                        assert!(
                            far < 1.5,
                            "shape {i}, {color:?}, {pixels} pixels to a point, {scale} as large: {most} off, {far} pixels from its outline, at {p:?}"
                        );
                    }
                }
            }
        }
    }

    /// Shards and a hatch in strips are the same picture as whole.
    #[test]
    fn a_window_in_strips_looks_as_it_does_whole() {
        let (red, seen) = (Color::srgb(0xff0000), Color::srgb(0x00ff00).alpha(0.6));
        let shards = [
            [[0.0, 0.0], [0.60, 0.0], [0.26, 1.0], [0.0, 1.0]],
            [[0.0, 0.10], [0.20, 0.0], [0.27, 0.0], [0.0, 0.42]],
            [[0.485, 0.0], [0.492, 0.0], [0.098, 1.0], [0.082, 1.0]],
        ];
        let shards = shards.map(|s| s.map(|[x, y]| [x * SIZE.0, y * SIZE.1]));
        let lines: Vec<[Point; 2]> = (0..12).map(|i| i as f32 * 14.3).map(|x| [[x, SIZE.1], [x + SIZE.1, 0.0]]).collect();
        // The app's zoom multiplies a screen's pixels to a point.
        for pixels in [1.0, 1.25, 1.5, 2.0, 0.75, 0.9, 1.1, 1.8, 2.2] {
            let whole = shards.iter().fold(Shape::new(), |shape, s| shape.fill(s.to_vec(), red));
            let whole = lines.iter().fold(whole, |shape, [a, b]| shape.line(*a, *b, 2.0, LineCap::Butt, seen));
            let whole = painted(vec![canvas(whole).size(SIZE.0, SIZE.1)], pixels);
            let cut = strips([SIZE.0, SIZE.1], 32.0, |shape, between| {
                let shape = shards.iter().fold(shape, |shape, s| shape.fill(part(s, between), red));
                let lines = lines.iter().filter_map(|line| stretch(*line, between));
                lines.fold(shape, |shape, [a, b]| shape.segment(a, b, 2.0, LineCap::Butt, seen))
            });
            let cut = painted(cut, pixels);
            let off = |(a, b): (&[u8; 4], &[u8; 4])| a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > 6);
            // Rune puts corners on 64ths of a pixel. A pixel where two triangles come to a point may differ.
            let count = whole.iter().zip(&cut).filter(|p| off(*p)).count();
            assert!(count < 12, "{count} pixels differ at {pixels}");
        }
    }

    /// What's shaded beside the shape itself is a band along its outline, however large it is.
    #[test]
    fn little_but_the_shape_is_shaded() {
        for (i, points) in shapes().into_iter().enumerate() {
            let shown = around(&points).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f32>().abs() / 2.0;
            let round: f32 = around(&points).map(|(a, b)| (b[0] - a[0]).hypot(b[1] - a[1])).sum();
            // A slab too far off square for lines along its sides is drawn whole, as two triangles.
            let shaded = pieces(&points, true).map_or(2.2 * shown, |p| p.area());
            assert!(points.len() == 4 || shaded < shown + 60.0 * round, "shape {i}: {shaded} for {shown}, {round} round");
            assert!(shaded < 2.5 * shown, "shape {i}: {shaded} for {shown}");
        }
    }
}
