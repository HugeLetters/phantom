//! The main window's two panes (#1012, panes round 1): the black sheets under the list and under the
//! details, in three shapes, laid out as the app lays them out (`gui/src/model/layout.rs`), at any height and
//! while the gap between them is dragged. `P5_SCENE=panes`, with:
//! - `P5_PANES`: `A` stepped slab, `B` one sheet cut in two, `C` crooked paper; `today` the app's before the round; `strips` was dropped;
//! - `P5_DATA`: `usual`, `long` (twenty torrents, no details), `empty`, `drag` (fourteen torrents and twelve files);
//! - `P5_ON`: the selected row, counted from 0; the third without it;
//! - `P5_PANE`: the height the gap was dragged to; without it the pane is as tall as the app makes it;
//! - `P5_GRIP`: `plate`, `lips` or `none`, and `P5_GAP`: `rest`, `hover` or `drag`;
//! - `P5_DRAG=1`: [`drag_at`]'s drag, played from 1.6 s, with its pointer;
//! - `P5_TOOL`: `rest`, `hover`, `press` or `focus` for the toolbar's buttons and field, `P5_SEED` the hover's own tilt.
//!
//! The columns, the band and the toolbar are where the app has them; what's new in the shapes is measured from there.
//!
//! `P5_SCENE=panes-compare` puts the three side by side. `P5_REACH=1` prints how far a button reaches.
//!
//! **What keeps an outline still while it's resized:** its sides are lines fixed in the window, and its steps so
//! many points below its own top: never a share of its height. Only the gap's two edges move.

use super::*;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ver {
    Stepped,
    OneSheet,
    Paper,
    /// The app's, before this round.
    Today,
    /// Tried and dropped: too close to the stepped slab.
    Strips,
}

thread_local! {
    static FORCED: std::cell::Cell<Option<Ver>> = const { std::cell::Cell::new(None) };
    static FORCED_DATA: std::cell::Cell<Option<Show>> = const { std::cell::Cell::new(None) };
}

fn ver() -> Ver {
    FORCED.get().unwrap_or_else(|| match env("P5_PANES").as_deref() {
        Some("A") => Ver::Stepped,
        Some("B") => Ver::OneSheet,
        Some("C") => Ver::Paper,
        Some("today") => Ver::Today,
        Some("strips") => Ver::Strips,
        v => panic!("P5_PANES: A, B, C, today or strips, not {v:?}"),
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Show {
    Usual,
    Long,
    Empty,
    Drag,
}

fn show() -> Show {
    FORCED_DATA.get().unwrap_or_else(|| match env("P5_DATA").as_deref() {
        None | Some("usual") => Show::Usual,
        Some("long") => Show::Long,
        Some("empty") => Show::Empty,
        Some("drag") => Show::Drag,
        Some(v) => panic!("P5_DATA: {v}"),
    })
}

// ------------------------------------------------------------------ the app's layout

const MARGIN: f32 = 18.0;
/// Where the list's box starts, and how far off the window's foot the last pane's ends.
const TOP: f32 = 54.0;
const FOOT: f32 = 46.0;
/// The gap between the two boxes, which is what a drag can grab.
const GAP: f32 = 20.0;
const ROW: f32 = 28.0;
const HEAD: f32 = 30.0;
/// The details' header: whole with its tabs, and as one line.
const WHOLE: f32 = 84.0;
const ONE: f32 = 36.0;
/// The middle of the toolbar's controls: 2 higher than in the app, whose band is 54 with this one 50.
const TOOL_MID: f32 = 25.0;
const TOOL_MID_TODAY: f32 = 27.0;
/// How far past the box's right the black reaches at least, at any row: the band ends 2 inside it.
const BLACK: f32 = 5.0;
/// The one sheet's cut corner at the foot.
const CUT: f32 = 16.0;
const LEAST: f32 = ONE + HEAD + ROW;

/// The most the pane may take of `room`.
fn most(room: f32) -> f32 {
    (room - (HEAD + 5.0 * ROW) - GAP).max(0.0)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Header {
    Whole,
    OneLine,
    Collapsed,
}

/// `pane_with` of the app's layout: the pane's height and header in `room`, over `rows` torrents.
fn pane_with(room: f32, files: usize, dragged: Option<f32>, rows: usize) -> (f32, Header) {
    let most = most(room);
    if most < LEAST {
        return (ONE, Header::Collapsed);
    }
    // The Info tab's four lines count too: the pane is as tall as the taller tab.
    let content = |header: f32| header + (HEAD + files as f32 * ROW).max(24.0 + 4.0 * 26.0);
    let useful = ONE + HEAD + 2.0 * ROW;
    let spare = room - GAP - (HEAD + rows.max(5) as f32 * ROW);
    let cap = dragged.unwrap_or((room * 0.4).max(useful).max(spare)).min(most);
    let whole = content(WHOLE) <= cap || cap - WHOLE - HEAD >= 2.0 * ROW;
    if whole { (content(WHOLE).min(cap), Header::Whole) } else { (content(ONE).min(cap), Header::OneLine) }
}

// ------------------------------------------------------------------ outlines

/// A straight line through two points, and where two of them cross.
type Line = [[f32; 2]; 2];
fn cross([a, b]: Line, [c, d]: Line) -> [f32; 2] {
    let (r, s) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let den = r[0] * s[1] - r[1] * s[0];
    if den.abs() < 1e-5 {
        return b;
    }
    let t = ((c[0] - a[0]) * s[1] - (c[1] - a[1]) * s[0]) / den;
    [a[0] + r[0] * t, a[1] + r[1] * t]
}

/// `q`, clockwise, with each side moved out by its own `[from, to]` at its two ends: a rim that isn't as wide
/// everywhere.
fn grown_by(q: &[[f32; 2]], out: &[[f32; 2]]) -> Pts {
    let n = q.len();
    let side = |i: usize| -> Line {
        let (a, b) = (q[i], q[(i + 1) % n]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dy).max(1e-4);
        let (nx, ny) = (dy / l, -dx / l);
        [[a[0] + nx * out[i][0], a[1] + ny * out[i][0]], [b[0] + nx * out[i][1], b[1] + ny * out[i][1]]]
    };
    (0..n).map(|i| cross(side((i + n - 1) % n), side(i))).collect()
}

/// A pane's sheet: convex pieces, each with its rim and its black edge, and the rim along the gap.
#[derive(Default)]
struct Sheet {
    pieces: Vec<Pts>,
    rims: Vec<Pts>,
    edges: Vec<Pts>,
    lip: Pts,
}

impl Sheet {
    /// A piece whose sides (from its top, clockwise) have these rims, and these black edges round them.
    fn piece(&mut self, q: Pts, rim: &[[f32; 2]], edge: &[f32]) {
        let both: Vec<[f32; 2]> = rim.iter().zip(edge).map(|(r, e)| [r[0] + e, r[1] + e]).collect();
        self.rims.push(grown_by(&q, rim));
        self.edges.push(grown_by(&q, &both));
        self.pieces.push(q);
    }
    /// The rim along side `k` of the last piece is the gap's.
    fn lip(&mut self, k: usize) {
        let (q, r) = (self.pieces.last().unwrap(), self.rims.last().unwrap());
        let j = (k + 1) % q.len();
        self.lip = vec![q[k], r[k], r[j], q[j]];
    }
    /// `glow`: how red the gap's rim is.
    fn draw(&self, w: f32, h: f32, glow: f32) -> El {
        let all = |sh: Shape, p: &[Pts], c: Color| p.iter().fold(sh, |sh, q| sh.fill(q.clone(), c));
        let sh = all(Shape::new(), &self.edges, black());
        let mut sh = all(sh, &self.rims, paper());
        if glow > 0.001 && !self.lip.is_empty() {
            sh = sh.fill(self.lip.clone(), paper().mix(red(), glow.min(1.0)));
        }
        layer(all(sh, &self.pieces, black()), w, h)
    }
}

/// Where a pane lies: its box is `w` × `h`, its top at `y` in the window, the panes' room from [`TOP`] to `end`.
#[derive(Clone, Copy)]
struct Place {
    w: f32,
    h: f32,
    y: f32,
    end: f32,
    /// The details, not the list.
    details: bool,
    /// The other pane is there too.
    gap: bool,
}

/// The top edge's height at its left and right end, and the foot's below the box. The list's top falls to the
/// right, under the buttons; the gap's two sides rise together.
fn ends(p: Place) -> ([f32; 2], [f32; 2]) {
    let top = if p.details { [1.0, -1.5] } else { [-1.5, 1.5] };
    let foot = if p.details || !p.gap { [-1.0, 1.0] } else { [2.5, 0.0] };
    (top, [p.h + foot[0], p.h + foot[1]])
}

fn sheet(v: Ver, p: Place) -> Sheet {
    let mut s = Sheet::default();
    let (w, h) = (p.w, p.h);
    let (top, foot) = ends(p);
    match v {
        // As the app draws it before this round: every edge with the same rim, the steps at a share of the height.
        Ver::Today => {
            let y = h * if p.details { 0.75 } else { 0.25 };
            let (rim, edge) = ([[3.0, 3.0]; 4], [2.8; 4]);
            s.piece(vec![[-4.5, 1.5], [w - 1.0, -1.5], [w + 0.5, y + 9.0], [-2.5, y + 9.0]], &rim, &edge);
            s.piece(vec![[1.0, y - 9.0], [w + 6.0, y], [w + 4.0, h + 1.0], [-0.5, h - 1.0]], &rim, &edge);
        }
        // Two slabs past each other. The step is so many points below the pane's own top.
        Ver::Stepped => {
            let rim = [[3.0, 3.0]; 4];
            let edge = [1.2, 1.4, 1.2, 2.4];
            let last = [1.2, 1.4, 1.6, 2.4];
            // Out at the left first, where the details' name plate lies, and then at the right.
            let ([al, ar], [bl, br]) = ([-6.5, w + BLACK], [0.0, w + BLACK + 3.7]);
            let at = if p.details { 52.0 } else { 100.0 };
            // A pane that's only its header is one slab.
            if h < at + 24.0 {
                s.piece(vec![[al, top[0]], [ar, top[1]], [ar + 0.5, foot[1]], [al + 0.5, foot[0]]], &rim, &last);
                s.lip(if p.details { 0 } else { 2 });
                return s;
            }
            s.piece(vec![[al, top[0]], [ar, top[1]], [ar + 0.8, at + 8.0], [al + 1.6, at + 8.0]], &rim, &edge);
            if p.details {
                s.lip(0);
            }
            // The lower slab's sides are lines in the window, so its foot stays where it is while its top moves.
            let lean = |y: f32| 2.0 * (p.y + y - TOP) / (p.end - TOP);
            let side = |x: f32, y: f32| x + 0.4 - lean(y);
            let q = vec![
                [side(bl, at - 7.0), at - 7.0],
                [side(br, at - 1.0), at - 1.0],
                [side(br, foot[1]), foot[1]],
                [side(bl, foot[0]), foot[0]],
            ];
            s.piece(q, &rim, &last);
            if !p.details {
                s.lip(2);
            }
        }
        // One slab from the toolbar to the status bar, its sides leaning as the buttons do, with two cut corners.
        // The gap is a cut across it: the sides are the same two lines wherever the cut is.
        Ver::OneSheet => {
            let u = |y: f32| (p.y + y - TOP) / (p.end - TOP);
            let left = |y: f32| -0.5 - 4.5 * u(y);
            let right = |y: f32| w + BLACK + 3.5 * (1.0 - u(y));
            let wide = |y: f32| (5.0 - 2.4 * u(y), 2.4 + 2.4 * u(y));
            let (first, last) = (!p.details, p.details || !p.gap);
            let (c, d) = (15.0, CUT);
            // Each side's rim is measured where the side ends, so it's the same line at any height.
            let right_rim = [wide(0.0).1, wide(if last { h - d } else { h }).1];
            let left_rim = [wide(h).0, wide(if first { c } else { 0.0 }).0];
            // From the top left, clockwise: top, right side, (cut corner,) foot, left side(, cut corner).
            let mut q: Pts = vec![if first { [left(0.0) + c, top[0]] } else { [left(0.0), top[0]] }, [right(0.0), top[1]]];
            let mut rim = vec![[3.0, 3.0], right_rim];
            let mut edge = vec![1.2, 1.6];
            if last {
                q.extend([[right(h - d), foot[1] - d], [right(h) - d, foot[1]]]);
                rim.extend([[3.6, 3.6], [3.0, 3.0]]);
                edge.extend([2.0, 1.6]);
            } else {
                q.push([right(h), foot[1]]);
                rim.push([3.0, 3.0]);
                edge.push(1.2);
            }
            q.push([left(h), foot[0]]);
            rim.push(left_rim);
            edge.push(1.6);
            if first {
                q.push([left(c), top[0] + c]);
                rim.push([3.6, 3.6]);
                edge.push(1.2);
            }
            s.piece(q, &rim, &edge);
            if p.gap {
                s.lip(if p.details { 0 } else { 2 });
            }
        }
        // A black sheet lying crooked on an off-white one, whose sides show as wedges. The two panes lie crosswise.
        Ver::Paper => {
            let u = move |y: f32| (p.y + y - TOP) / (p.end - TOP);
            let (bl, br) = if p.details { (-4.0, w + BLACK) } else { (-1.0, w + BLACK) };
            let q: Pts = vec![[bl, top[0]], [br, top[1]], [br, foot[1]], [bl, foot[0]]];
            // The list's sheet leans as the buttons do, the details' the other way.
            let (l, r): (Box<dyn Fn(f32) -> f32>, Box<dyn Fn(f32) -> f32>) = if p.details {
                (Box::new(move |y| -11.4 + 5.6 * u(y)), Box::new(move |y| w + BLACK + 1.2 + 5.6 * u(y)))
            } else {
                (Box::new(move |y| -2.6 - 8.2 * u(y)), Box::new(move |y| w + BLACK + 6.8 - 5.4 * u(y)))
            };
            let (t, f) = (if p.details { [2.4, 4.2] } else { [4.6, 2.4] }, if p.gap && !p.details { [2.4, 4.4] } else { [3.6, 2.4] });
            let y = [top[0] - t[0], top[1] - t[1], foot[1] + f[1], foot[0] + f[0]];
            let sheet: Pts = vec![[l(y[0]), y[0]], [r(y[1]), y[1]], [r(y[2]), y[2]], [l(y[3]), y[3]]];
            s.edges.push(grown_by(&sheet, &[[1.2; 2]; 4]));
            s.lip = if p.details { vec![q[0], sheet[0], sheet[1], q[1]] } else { vec![q[2], sheet[2], sheet[3], q[3]] };
            if !p.gap {
                s.lip.clear();
            }
            s.rims.push(sheet);
            s.pieces.push(q);
        }
        // A strip for the headings, then one for every one to three rows, each pushed out its own way. The details:
        // the header's strip over one plain slab.
        Ver::Strips => {
            let rim = [[3.4, 3.4]; 4];
            let edge = [1.2, 1.2, 1.2, 1.2];
            if p.details {
                let l = foot[0].min(ONE + 1.0);
                if h > ONE + 8.0 {
                    s.piece(vec![[0.0, 20.0], [w + 1.0, 20.0], [w - 0.5, foot[1]], [-1.5, foot[0]]], &rim, &edge);
                }
                let r = if h > ONE + 8.0 { ONE - 1.5 } else { foot[1] };
                s.piece(vec![[-4.5, top[0]], [w + 6.0, top[1]], [w + 4.5, r], [-6.0, l]], &rim, &edge);
                s.lip(0);
                return s;
            }
            let (cl, cr) = (-2.0, w + 2.5);
            let mut y = 0.0;
            let mut was = [0.0f32; 2];
            for i in 0..64u32 {
                if y >= h - 1.0 {
                    break;
                }
                let rows = if i == 0 { HEAD } else { ROW * (1.0 + (noise(i * 17 + 5) * 2.99).floor()) };
                // Never close to the strip above.
                let pick = |k: u32, was: f32| {
                    let x = noise(i * 31 + k);
                    if (x - was).abs() < 0.42 { (x + 0.5).fract() } else { x }
                };
                was = [pick(3, was[0]), pick(8, was[1])];
                // A strip grows out of the closing one as the foot passes it.
                let grown = ((h - y) / 16.0).clamp(0.0, 1.0);
                let l = cl + (0.8 - 7.2 * was[0] - cl) * grown;
                let r = cr + (w - 0.8 + 7.2 * was[1] - cr) * grown;
                let to = (y + rows).min(foot[0].min(foot[1]));
                let (t0, t1) = if i == 0 { (top[0], top[1]) } else { (y - 1.0 - noise(i * 7), y - 1.0 - noise(i * 13)) };
                let d = 1.4 * (noise(i * 5 + 2) - 0.5) * grown;
                s.piece(vec![[l + d, t0], [r + d, t1], [r - d, to], [l - d, to]], &rim, &edge);
                y += rows;
            }
            s.piece(vec![[cl + 0.4, h - 14.0], [cr + 0.4, h - 14.0], [cr - 0.4, foot[1]], [cl - 0.4, foot[0]]], &rim, &edge);
            if p.gap {
                s.lip(2);
            }
        }
    }
    s
}

// ------------------------------------------------------------------ the gap

/// How the gap shows that it drags, and how far that is: under the pointer, held, and at each limit.
#[derive(Clone, Copy, Default)]
struct Grip {
    hover: f32,
    held: f32,
    /// It can't go up (the pane is at its largest), or down.
    up_ends: f32,
    down_ends: f32,
}

fn grip_kind() -> &'static str {
    match env("P5_GRIP").as_deref() {
        None | Some("plate") => "plate",
        Some("lips") => "lips",
        Some("none") => "none",
        Some(v) => panic!("P5_GRIP: {v}"),
    }
}

/// The plate in the gap's middle, round (0, 0): black in an off-white rim, an arrow each way it can go. Under the
/// pointer the button's two copies come out; held, it's red, as a pressed button.
fn plate(g: Grip) -> El {
    let (w, h) = (52.0, 12.0);
    let q: Pts = vec![[4.0, 0.0], [w + 1.0, 0.6], [w - 4.0, h], [-1.0, h - 0.6]];
    let mid = |p: &[[f32; 2]], k: f32| grown(p, w / 2.0, h / 2.0, k);
    let k = 1.0 + 0.10 * g.hover - 0.06 * g.held;
    let mut sh = Shape::new();
    if g.hover > 0.001 {
        sh = sh
            .fill(mid(&moved(&q, -4.5 * g.hover, -2.0 * g.hover), k), cyan())
            .fill(mid(&moved(&q, 5.0 * g.hover, 2.0 * g.hover), k), red());
    }
    let face = black().mix(red(), g.held.clamp(0.0, 1.0));
    sh = sh.fill(mid(&inflate(&q, 2.7), k), black()).fill(mid(&inflate(&q, 1.6), k), paper()).fill(mid(&q, k), face);
    let ink = |ends: f32| paper().mix(face, 0.78 * ends);
    let (l, r, m) = (w / 2.0 - 8.0, w / 2.0 + 8.0, h / 2.0);
    sh = sh.fill(mid(&[[l - 5.5, m + 3.0], [l + 0.5, m - 3.4], [l + 5.0, m + 2.6]], k), ink(g.up_ends));
    sh = sh.fill(mid(&[[r - 5.0, m - 2.6], [r + 5.5, m - 3.0], [r - 0.5, m + 3.4]], k), ink(g.down_ends));
    el().size(w, h).child(layer(sh, w, h))
}

// ------------------------------------------------------------------ the drag

/// The drag's pointer `t` seconds in: where it is, and how far it has pulled the gap up since the press, if it's
/// held. From the smallest pane past the largest, back past the smallest, and off.
fn drag_at(t: f32, gap: f32) -> ([f32; 2], Option<f32>) {
    let ease = |from: f32, to: f32| {
        let k = ((t - from) / (to - from)).clamp(0.0, 1.0);
        k * k * k * (10.0 - 15.0 * k + 6.0 * k * k)
    };
    let x = 556.0;
    let pull = 246.0 * ease(0.95, 2.15) - 276.0 * ease(2.45, 3.70) + 30.0 * ease(3.95, 4.15);
    let (come, go) = (1.0 - ease(0.0, 0.55), ease(4.35, 4.80));
    let at = [x + 130.0 * come + 90.0 * go, gap - pull - 120.0 * come - 80.0 * go];
    (at, (0.80..4.25).contains(&t).then_some(pull))
}

fn pointer(at_: [f32; 2], row: bool) -> El {
    let mut sh = Shape::new();
    if row {
        // The system's up and down arrows with a bar between.
        for (d, c) in [(1.3, white()), (0.0, black())] {
            for q in [
                vec![[-6.0, -0.9], [6.0, -0.9], [6.0, 0.9], [-6.0, 0.9]],
                vec![[-0.9, -7.0], [0.9, -7.0], [0.9, 7.0], [-0.9, 7.0]],
                vec![[0.0, -10.0], [3.8, -5.4], [-3.8, -5.4]],
                vec![[-3.8, 5.4], [3.8, 5.4], [0.0, 10.0]],
            ] {
                sh = sh.fill(inflate(&q, d), c);
            }
        }
    } else {
        for (d, c) in [(1.3, white()), (0.0, black())] {
            sh = sh.fill(inflate(&[[0.0, 0.0], [11.0, 11.0], [0.0, 15.5]], d), c);
            sh = sh.fill(inflate(&[[3.2, 11.0], [5.8, 9.9], [8.8, 16.9], [6.2, 18.0]], d), c);
        }
    }
    at(el().size(20.0, 20.0).child(layer(sh, 20.0, 20.0)).instant_changes().inert(), at_[0], at_[1])
}

// ------------------------------------------------------------------ what's on the panes

/// The usual torrents, the selected one downloading, so that its last column has a text.
fn listed() -> [Torrent; 6] {
    let mut all = torrents(Data::Usual);
    let t = &mut all[2];
    (t.progress, t.kind, t.status, t.down, t.peers, t.eta) = (0.48, Kind::Downloading, "Downloading", "20.0 MiB/s", "12", "45s");
    all
}

/// The list's headings and rows, level, in a `w` × `h` box that cuts them at its foot.
/// `rows` cut at their box's foot, level, and at the sides only where the pane's black ends, so that the band's end
/// is whole. Over a cut corner the clip is rounded just inside the cut: nothing scrolled there lies on the rim.
fn cut_rows(rows: El, w: f32, h: f32, corner: bool) -> El {
    let out = 8.0;
    let level = el().size(w + out + BLACK, h).clip_rounded(0.0).child(at(rows, out, 0.0));
    if !corner {
        return el().size(w, h).child(at(level, -out, 0.0));
    }
    // The least radius whose arc is inside a corner cut at 45°, begun above the rows so that only the foot has it.
    let r = 1.0 + (CUT - 1.0) * (1.0 + std::f32::consts::FRAC_1_SQRT_2);
    let round = el().size(w + out + BLACK, h + r).clip_rounded(r).child(at(level, 0.0, r));
    el().size(w, h).child(at(round, -out, -r))
}

fn list(s: &S, v: Ver, w: f32, h: f32, count: usize, corner: bool) -> El {
    let shown: Vec<Torrent> = listed().into_iter().cycle().take(count).collect();
    // The last column's text ends 10 inside the box, as in the app.
    let (x0, cw) = (10.0, w - 20.0);
    let columns = columns(&shown, cw);
    let name_w = cw - columns.iter().map(|c| c.1).sum::<f32>();
    let mut rows = el().size(w, h - HEAD);
    // Three or more: the third is selected. The band's right end leans as much as the app's ever does; the pane's
    // black lets it end 5 points further right than today, so the last column's text is all on it.
    let chosen = std::env::var("P5_ON").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
    if count > chosen {
        let by = chosen as f32 * ROW;
        let right = if v == Ver::Today { w - 2.0 } else { w + 2.8 };
        let band = vec![[4.0, by + ROW / 2.0 + 2.0], [20.0, by + 2.0], [right, by], [right - 11.0, by + ROW - 3.0], [16.0, by + ROW - 1.0]];
        let sliver = moved(&living(w * 0.36, ROW - 8.0, 3.0, 1.3, 7), w * 0.6 - 8.0, by + 4.0);
        rows = rows.child(layer(Shape::new().fill(sliver, cyan()).fill(band, red()), w, h));
    }
    for (i, t) in shown.iter().enumerate().take(((h - HEAD) / ROW).ceil() as usize) {
        let on = i == chosen;
        let (ink, ground) = if on { (white(), red()) } else { (paper(), black()) };
        let step = step_offset(i);
        let mut r = el().size(cw + 8.0, ROW);
        if !on && i + 1 < count && i + 1 != chosen {
            let rule = Shape::new().line([0.0, ROW - 0.5], [cw + 6.0, ROW - 0.5], 1.0, LineCap::Butt, hex("#333333"));
            r = r.child(layer(rule, cw + 8.0, ROW));
        }
        let play = matches!(t.kind, Kind::Paused | Kind::Error);
        r = r.child(at(row_button(play, 60 + i as u32), 2.0 + step, 5.0));
        r = r.child(at(say(Role::Name, t.name, ink, ground, name_w - 44.0 - step, ROW), 34.0 + step, 0.0));
        let mut x = name_w + step;
        for (c, w) in &columns {
            let value = |v: &str| {
                let (v, unit) = v.split_once(' ').unwrap_or((v, ""));
                value(v, unit, ink)
            };
            let cell = match *c {
                "Progress" => (PARTS.progress)(s, t, w - 14.0),
                "Status" => status(t.status, if t.kind == Kind::Error { error_red() } else { ink }),
                "Down" if t.down != "–" && !on => speed(t.down, true),
                "Up" if t.up != "–" => speed(t.up, false),
                "Size" => value(t.size),
                "Down" => value(t.down),
                "Up" => value(t.up),
                "Peers" => value(t.peers),
                _ => value(t.eta),
            };
            let b = row().w(w - 6.0).h(ROW).items_center();
            let b = if matches!(*c, "Progress" | "Status") { b } else { b.justify_end() };
            r = r.child(at(b.child(cell), x + 6.0 - step * 0.6, 0.0));
            x += w;
        }
        rows = rows.child(at(r, x0, i as f32 * ROW));
    }
    let rows = cut_rows(rows, w, h - HEAD, corner);
    let mut e = el().size(w, h).child(at(rows, 0.0, HEAD));
    let mut heads = vec![("Name", x0 + 34.0, 200.0, false)];
    let mut x = x0 + name_w;
    for (t, c) in &columns {
        heads.push((*t, x + 6.0, c - 6.0, !matches!(*t, "Progress" | "Status")));
        x += c;
    }
    e = headings(e, w, 4.0, 5, &heads);
    e
}

/// The approved strip with its headings, `y` down in a `w`-wide pane.
fn headings(e: El, w: f32, y: f32, seed: u32, heads: &[(&str, f32, f32, bool)]) -> El {
    let strip = moved(&cut(w - 7.0, 24.0, 12.0, seed), 6.0, y);
    let mut e = e.child(layer(Shape::new().fill(strip, paper()), w, 34.0));
    for (t, x, cw, right) in heads {
        let r = row().w(*cw).h(24.0).items_center();
        let r = if *right { r.justify_end() } else { r };
        e = e.child(at(r.child(set_line(t, look(Role::Heading), black(), paper(), 200.0).0), *x, y - 1.8 + 3.0 * x / w));
    }
    e
}

const MORE_FILES: [(&str, f32, Kind, &str, &str, &str); 7] = [
    ("Subtitles/English.srt", 1.0, Kind::Seeding, "44.0", "KiB", "Normal"),
    ("Subtitles/Français.srt", 1.0, Kind::Seeding, "46.0", "KiB", "Normal"),
    ("Soundtrack/01 Opening.flac", 0.72, Kind::Downloading, "31.0", "MiB", "Normal"),
    ("Soundtrack/02 The Meadow.flac", 0.31, Kind::Downloading, "28.0", "MiB", "Normal"),
    ("Soundtrack/03 Butterflies.flac", 0.4, Kind::Downloading, "35.0", "MiB", "Low"),
    ("Poster.jpg", 1.0, Kind::Seeding, "2.1", "MiB", "Normal"),
    ("Readme.txt", 1.0, Kind::Seeding, "4.0", "KiB", "Normal"),
];

/// The details in a `w` × `h` box, `files` of them.
fn details(s: &S, w: f32, h: f32, header: Header, files: usize, corner: bool) -> El {
    let ink = paper();
    let mut e = el().size(w, h);
    let tabs = |e: El, x: f32, y: f32| {
        let slab = vec![[x, y + 2.0], [x + 55.0, y], [x + 51.0, y + 23.0], [x - 6.0, y + 25.0]];
        e.child(layer(Shape::new().fill(slab, red()), w, h))
            .child(at(say(Role::Label, "Files", white(), red(), 50.0, 24.0), x + 6.0, y))
            .child(at(say(Role::Label, "Info", ink, black(), 50.0, 24.0), x + 68.0, y))
    };
    if header != Header::Whole {
        let tabs_w = if header == Header::Collapsed { 0.0 } else { 118.0 };
        let line = row()
            .w(w - 12.0 - tabs_w)
            .h(ONE)
            .items_center()
            .gap(8.0)
            .child(tag(Role::LeadName, "Big Buck Bunny (2008)", w * 0.45, false).0)
            .child(value("1.7", "GiB", paper()))
            .child(text("·").font(detail_font(13.0)).color(off_grey()))
            .child(text("~/Downloads/Big Buck Bunny (2008)").font(face("nunito", 13.0)).color(paper()));
        e = e.child(at(line, 0.0, 1.0));
        if header == Header::Collapsed {
            return e;
        }
        e = tabs(e, w - 116.0, 5.0);
    } else {
        e = e.child(at(tag(Role::LeadName, "Big Buck Bunny (2008)", w - 260.0, false).0, 0.0, 4.0));
        let sums = row()
            .w(w - 16.0)
            .h(26.0)
            .items_center()
            .justify_end()
            .gap(7.0)
            .child(value("1.7", "GiB", ink))
            .child(text("·").font(detail_font(13.0)).color(off_grey()))
            .child(value("38.0", "MiB Off", off_grey()));
        e = e.child(at(sums, 0.0, 6.0));
        e = e.child(at(say(Role::Path, "~/Downloads/Big Buck Bunny (2008)", ink, black(), w * 0.6, 18.0), 16.0, 38.0));
        e = tabs(e, 12.0, 58.0);
    }
    let hy = if header == Header::Whole { WHOLE } else { ONE };
    let (cp, cs, co) = (168.0, 100.0, 84.0);
    let name_w = w - cp - cs - co - 34.0;
    let rh = ROW;
    let mut plain = s.clone();
    plain.selected = None;
    let view = h - hy - HEAD;
    let mut rows = el().size(w, view);
    for (k, (t, progress, kind, v, unit, prio)) in FILES.into_iter().chain(MORE_FILES).take(files).enumerate() {
        if k as f32 * rh >= view {
            break;
        }
        let off = prio == "Off";
        let ink = if off { off_grey() } else { paper() };
        let torrent = Torrent { name: "", progress, kind, status: "", size: "", down: "", up: "", peers: "", eta: "" };
        let bar = (PARTS.progress)(&plain, &torrent, cp - 26.0).opacity(if off { 0.62 } else { 1.0 });
        let rule = hex(if k + 1 < files { "#333333" } else { "#0b0b0b" });
        let sh = Shape::new().line([0.0, rh - 0.5], [w - 24.0, rh - 0.5], 1.0, LineCap::Butt, rule);
        let r = el()
            .size(w - 20.0, rh)
            .child(layer(sh, w - 20.0, rh))
            .child(at(say(Role::Item, t, ink, black(), name_w - 24.0, rh), 4.0 + step_offset(k), 0.0))
            .child(at(row().h(rh).items_center().child(bar), name_w + 4.0, 0.0))
            .child(at(row().w(cs).h(rh).items_center().justify_end().child(value(v, unit, ink)), name_w + cp + 4.0, 0.0))
            .child(at(row().h(rh).items_center().child(value(prio, "", ink)), name_w + cp + cs + 22.0, 0.0));
        rows = rows.child(at(r, 10.0, k as f32 * rh));
    }
    e = e.child(at(cut_rows(rows, w, view, corner), 0.0, hy + HEAD));
    let heads = [
        ("File", 14.0, 120.0, false),
        ("Progress", 14.0 + name_w, 120.0, false),
        ("Size", 14.0 + name_w + cp, cs, true),
        ("Priority", 14.0 + name_w + cp + cs + 18.0, 120.0, false),
    ];
    headings(e, w, hy + 3.0, 8, &heads)
}

/// The app's empty state, in the middle of a `w` × `h` pane.
fn nothing(w: f32, h: f32) -> El {
    let hint = "Paste a magnet link (⌘V), drop a .torrent file here, or click Add file… (⌘O)";
    col()
        .size(w, h)
        .items_center()
        .justify_center()
        .gap(12.0)
        .child(set_line("No torrents", look(Role::LeadName), paper(), black(), w - 40.0).0)
        .child(text(hint).font(face("nunito", 13.5)).color(paper()))
}

// ------------------------------------------------------------------ the toolbar

/// The toolbar's controls as `P5_TOOL` has them, their middle `mid` down the window.
fn toolbar(s: &S, win_w: f32, mid: f32) -> El {
    let state = env("P5_TOOL").unwrap_or_else(|| "rest".into());
    let burger = (0..3).fold(Shape::new(), |sh, k| {
        let y = 9.0 + k as f32 * 6.0;
        sh.fill(vec![[2.0, y + 0.6], [19.0, y - 0.6], [18.0, y + 2.2], [1.0, y + 2.8]], paper())
    });
    let used = button_box("ADD") + button_box("ADD FILE…") + 16.0;
    let field = (win_w - 292.0).min(466.0);
    let on = |hov, prs, foc| crate::destructive::Amounts { hov, prs, dis: 0.0, foc };
    let a = match &*state {
        "hover" => on(1.0, 0.0, 0.0),
        "press" => on(1.0, 1.0, 0.0),
        "focus" => on(0.0, 0.0, 1.0),
        _ => on(0.0, 0.0, 0.0),
    };
    let off = crate::destructive::Amounts { hov: 0.0, prs: 0.0, dis: 1.0, foc: 0.0 };
    let bar = row()
        .h(BAR_H)
        .items_center()
        .gap(8.0)
        .child((PARTS.field)(s, field, "Paste a magnet link, .torrent URL or info hash"))
        .child(slab_button(s, "add", "add", "ADD", true, if state == "rest" { off } else { a }))
        .child(slab_button(s, "open", "open", "ADD FILE…", false, a));
    // As in the app: the field and its buttons are in the window's middle, free room to drag the window by at both sides.
    let x = ((win_w - field - used) / 2.0).max(57.0);
    el().size(win_w, 2.0 * mid).child(at(el().size(24.0, 30.0).child(layer(burger, 24.0, 30.0)), 16.0, mid - 15.0)).child(at(
        bar,
        x,
        mid - BAR_H / 2.0,
    ))
}
// ------------------------------------------------------------------ the window

pub fn window(s: &S) -> El {
    let (win_w, win_h) = crate::win();
    let (v, data) = (ver(), show());
    let w = win_w - 2.0 * MARGIN;
    let end = win_h - FOOT;
    let room = end - TOP;
    let (count, files) = match data {
        Show::Usual => (6, 5),
        Show::Long => (20, 0),
        Show::Empty => (0, 0),
        Show::Drag => (14, 12),
    };
    let top_most = most(room).max(LEAST);
    let mut dragged = env("P5_PANE").map(|v| v.parse::<f32>().expect("points"));
    let gap_mid = |pane: f32| end - pane - GAP / 2.0;
    let mut grip = Grip::default();
    let mut drawn_pointer = None;
    if env("P5_DRAG").is_some() {
        let t = s.t - 1.6;
        let (p, held) = drag_at(t, gap_mid(LEAST) - 2.0);
        // As the app: the height at the press, less how far the pointer has gone down since, within the limits.
        let pulled = LEAST + held.unwrap_or(0.0);
        // To a whole pixel (the pictures are at 2x): between two, the foot's edge moves by up to one as the top does.
        let h = (pulled.clamp(LEAST, top_most) * 2.0).round() / 2.0;
        dragged = Some(h);
        let over = held.is_some() || (p[1] - gap_mid(h)).abs() <= GAP / 2.0;
        let on = |b: bool| f32::from(u8::from(b));
        let amount = |what: &str, to: f32| spring_to(s.t, &format!("grip/{what}"), to, (24.0, 1.0)).min(1.0);
        grip = Grip {
            hover: amount("hover", on(over)),
            held: amount("held", on(held.is_some())),
            up_ends: amount("up", on(over && h >= top_most - 0.01)),
            down_ends: amount("down", on(over && h <= LEAST + 0.01)),
        };
        drawn_pointer = Some(pointer(p, over));
    }
    let pane = (files > 0).then(|| pane_with(room, files, dragged, count));
    match env("P5_GAP").as_deref() {
        Some("hover") => grip.hover = 1.0,
        Some("drag") => (grip.hover, grip.held) = (1.0, 1.0),
        _ => {}
    }
    if let (Some((h, _)), Some(_)) = (pane, env("P5_GAP")) {
        grip.up_ends = f32::from(u8::from(h >= top_most - 0.01));
        grip.down_ends = f32::from(u8::from(h <= LEAST + 0.01));
    }
    let lips = if grip_kind() == "lips" { grip.hover * (1.0 - grip.up_ends.max(grip.down_ends) * grip.held) } else { 0.0 };

    let mut root = el().size(win_w, win_h);
    root = root.child(grounds::dir().window((win_w, win_h), None, data == Show::Empty, s.t, 9.0, REDUCED.get()).instant_changes());
    root = root.child(grounds::dir().status_band((win_w, win_h)));

    let list_h = pane.map_or(room, |(h, _)| room - GAP - h);
    let at_list = Place { w, h: list_h, y: TOP, end, details: false, gap: pane.is_some() };
    let content = if count == 0 { nothing(w, list_h) } else { list(s, v, w, list_h, count, v == Ver::OneSheet && pane.is_none()) };
    root = root.child(at(el().size(w, list_h).child(sheet(v, at_list).draw(w, list_h, lips)).child(content), MARGIN, TOP));
    if let Some((h, header)) = pane {
        let y = end - h;
        let place = Place { w, h, y, end, details: true, gap: true };
        let e = el().size(w, h).child(sheet(v, place).draw(w, h, lips)).child(details(s, w, h, header, files, v == Ver::OneSheet));
        root = root.child(at(e, MARGIN, y));
        // Nothing to grab with where the room is too small for a pane.
        if grip_kind() == "plate" && v != Ver::Today {
            root = root.child(at(plate(grip), win_w / 2.0 - 26.0, y - GAP / 2.0 - 5.6));
        }
    }
    root = root.child(at(status_bar(w, "Connected", count > 0, false), MARGIN, win_h - 29.0));
    // Over the panes: a hovered button is never behind one.
    root = root.child(toolbar(s, win_w, if v == Ver::Today { TOOL_MID_TODAY } else { TOOL_MID }));
    let root = root.children(drawn_pointer);
    if env("P5_DRAG").is_some() { root.instant_changes() } else { root }
}

/// The three versions side by side: the main window above, a full list below. 1980 × 878.
pub fn compare(s: &S) -> El {
    let mut e = el().size(1980.0, 878.0).fill(hex("#5a5a5a"));
    let (ww, wh) = crate::win();
    let all = [
        (Ver::Stepped, "A  Stepped slab (today's, improved)"),
        (Ver::OneSheet, "B  One sheet, cut in two"),
        (Ver::Paper, "C  Crooked paper"),
    ];
    for (i, (v, t)) in all.into_iter().enumerate() {
        let x = 15.0 + i as f32 * 655.0;
        e = e.child(at(text(t).font(face("nunito", 20.0)).color(white()), x, 8.0));
        for (data, y) in [(Show::Usual, 42.0), (Show::Long, 462.0)] {
            (FORCED.set(Some(v)), FORCED_DATA.set(Some(data)));
            let clip = el().size(ww, wh).clip_rounded(0.0).child(window(s));
            e = e.child(at(clip.origin(0.0, 0.0).scale(0.6667), x, y));
        }
    }
    (FORCED.set(None), FORCED_DATA.set(None));
    e
}

// ------------------------------------------------------------------ the buttons' reach

/// How far below and above its middle a hovered button's drawing gets, over many hovers of 3 s, with the app's
/// numbers (`gui/src/style/thieves/button.rs`): `peak` while it swings in, `settled` after 1 s.
pub fn reach() {
    for (label, name) in [("ADD FILE…", "open"), ("ADD", "add")] {
        let (w, h) = (crate::button_w(label), 26.0);
        let slab = cut(w, h, h * 0.5, key_seed(name));
        let mut far = [[0.0f32; 2]; 2];
        let mut worst = 0;
        for n in 0..4000u32 {
            let seed = key_seed(name) ^ n.wrapping_mul(2654435761);
            let (mut hov, mut k, mut a) = ([0.0f32; 2], [0.0f32; 2], [0.0f32; 2]);
            let dt = 1.0 / 240.0;
            let go = |x: &mut [f32; 2], to: f32, (o, z): (f32, f32)| {
                x[1] += (o * o * (to - x[0]) - 2.0 * z * o * x[1]) * dt;
                x[0] += x[1] * dt;
            };
            for f in 0..720 {
                let t = f as f32 * dt + n as f32 * 0.37;
                go(&mut hov, 1.0, (17.0, 0.62));
                let e = hov[0].max(0.0);
                go(&mut k, 0.064 * e, (22.44, 0.55));
                go(&mut a, tilt(seed, 0.032, 0.088) * e, (22.44, 0.55));
                let tight = moved(&living(w - 8.0, h - 6.0, 2.0, t, seed), 4.0, 3.0);
                let m = e.min(1.0);
                let q: Pts = slab.iter().zip(tight).map(|(a, b)| [a[0] + (b[0] - a[0]) * m, a[1] + (b[1] - a[1]) * m]).collect();
                let d = |n: u32| e * (3.0 + 3.0 * (0.5 + 0.5 * (t * (2.0 + n as f32) + n as f32).sin()));
                let all = [moved(&q, -d(1), -d(2) * 0.7), moved(&q, d(3), d(4) * 0.7), inflate(&q, 2.0)];
                for p in all.iter().flatten() {
                    let (x, y) = (p[0] - w / 2.0, p[1] - h / 2.0);
                    let y = (1.0 + k[0]) * (x * a[0].sin() + y * a[0].cos());
                    if y > far[0][0] {
                        (far[0][0], worst) = (y, n);
                    }
                    far[0][1] = far[0][1].min(y);
                    if f >= 240 {
                        far[1] = [far[1][0].max(y), far[1][1].min(y)];
                    }
                }
            }
        }
        let rest = inflate(&slab, 2.0).iter().chain(&moved(&slab, 4.0, 4.0)).map(|p| p[1] - h / 2.0).fold(0.0, f32::max);
        println!(
            "REACH {label}: at rest {rest:.1} below its middle; hovered, settled {:.1} below and {:.1} above; swinging in {:.1} below and {:.1} above (hover {worst})",
            far[1][0], -far[1][1], far[0][0], -far[0][1]
        );
    }
}
