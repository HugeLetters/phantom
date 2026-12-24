//! The window's backgrounds (#1012, round 1): what lies behind Phantom Thieves' main window, its
//! panes and Settings, in three directions. `P5_GROUND` picks one, and without it everything is
//! drawn as text round 5 left it:
//! - `1` **still rays:** the red with its rays, deeper and standing still; the list, the pane and
//!   Settings' sections on torn black sheets;
//! - `2` **torn poster:** a dark red wall under one off-white and one black shard with nested stars;
//!   the panes are stepped black slabs, as the dialogs are;
//! - `3` **red cut:** a black window with no panes, slashed by one red cut between its parts.
//!
//! [`Dir`]'s methods are the only place that says what a direction draws. The boards at the end
//! (`P5_SCENE=compare`, `reds`) set the directions side by side.

use super::*;
use crate::themes::PARTS;

/// A direction of the round, or what it's compared with.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dir {
    Today,
    Rays,
    Poster,
    Slash,
}

thread_local! {
    /// A board draws several directions in one picture.
    static FORCED: std::cell::Cell<Option<Dir>> = const { std::cell::Cell::new(None) };
    static STRIKE: std::cell::Cell<Option<Strike>> = const { std::cell::Cell::new(None) };
}

pub fn dir() -> Dir {
    FORCED.get().unwrap_or_else(|| match env("P5_GROUND").as_deref() {
        None => Dir::Today,
        Some("1") => Dir::Rays,
        Some("2") => Dir::Poster,
        Some("3") => Dir::Slash,
        Some(d) => panic!("P5_GROUND: 1-3, not {d}"),
    })
}

/// `make` drawn in the direction `d`.
fn drawn_in<T>(d: Dir, make: impl FnOnce() -> T) -> T {
    let before = FORCED.replace(Some(d));
    let made = make();
    FORCED.set(before);
    made
}

/// The off-white of a shard: a step darker than the bands and the field, which lie on it.
fn shard_white() -> Color {
    hex("#e4e1da")
}

type Pts = Vec<[f32; 2]>;

fn boxed(w: f32, h: f32) -> Pts {
    vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]]
}

/// From 0 to 1 over `dur` seconds from `from`, slowing down; 1 at once with Reduced Motion.
fn arriving(t: f32, from: f32, dur: f32, reduced: bool) -> f32 {
    if reduced {
        return 1.0;
    }
    let k = ((t - from) / dur).clamp(0.0, 1.0);
    1.0 - (1.0 - k).powi(3)
}

/// One nested star's outline, `r` out and `band` wide, clipped to the convex `room`.
fn star_band(mut sh: Shape, c: [f32; 2], r: f32, band: f32, turn: f32, color: Color, room: &[[f32; 2]]) -> Shape {
    let ring = |r: f32| -> Pts {
        (0..10)
            .map(|i| {
                let a = turn + i as f32 * std::f32::consts::TAU / 10.0;
                let k = if i % 2 == 0 { r } else { r * 0.56 };
                [c[0] + a.cos() * k, c[1] + a.sin() * k]
            })
            .collect()
    };
    let (out, inn) = (ring(r), ring((r - band).max(0.0)));
    for i in 0..10 {
        let j = (i + 1) % 10;
        let piece = clip_convex(&[out[i], out[j], inn[j], inn[i]], room);
        if piece.len() >= 3 {
            sh = sh.fill(piece, color);
        }
    }
    sh
}

/// Stars in one another round `c`, every `pitch`, from `from` out to `to`.
#[allow(clippy::too_many_arguments)]
fn stars(mut sh: Shape, c: [f32; 2], from: f32, to: f32, pitch: f32, band: f32, turn: f32, color: Color, room: &[[f32; 2]]) -> Shape {
    let mut r = from;
    while r < to {
        sh = star_band(sh, c, r, band, turn, color, room);
        r += pitch;
    }
    sh
}

/// The red cut's faint stars in the lower right corner, where there's nothing to read.
fn nest(sh: Shape, (w, h): (f32, f32)) -> Shape {
    stars(sh, [w - 60.0, h - 10.0], 60.0, (h * 0.55).min(330.0), 38.0, 15.0, 0.5, hex("#1a1919"), &boxed(w, h))
}

impl Dir {
    /// The window's red (or, in the red cut, the cut's).
    pub fn ground_red(self) -> Color {
        match self {
            Dir::Today => red(),
            Dir::Rays => hex("#c4000f"),
            Dir::Poster => hex("#8a0009"),
            Dir::Slash => hex("#c4000f"),
        }
    }
    /// Its shade: the rays, the wall's shadows.
    pub fn ground_deep(self) -> Color {
        match self {
            Dir::Today => deep(),
            Dir::Rays => hex("#a3000c"),
            Dir::Poster => hex("#720007"),
            Dir::Slash => hex("#8f0009"),
        }
    }
    /// What Settings' rows are filled with.
    pub fn row_fill(self) -> Color {
        if self == Dir::Poster { black() } else { hex("#262626") }
    }
    /// The space between the list and the details pane.
    pub fn gap(self) -> f32 {
        match self {
            Dir::Today => 14.0,
            Dir::Rays => 14.0,
            Dir::Poster => 20.0,
            Dir::Slash => 22.0,
        }
    }

    /// Behind everything, `w` × `h`. `gap` is the middle of the space between the panes, where there
    /// are two; `stars_too` where nothing is read in the lower right corner; `t` the time since the window opened, `pane` since the details pane did.
    pub fn window(self, (w, h): (f32, f32), gap: Option<f32>, stars_too: bool, t: f32, pane: f32, reduced: bool) -> El {
        let full = boxed(w, h);
        let sh = match self {
            Dir::Today => Shape::new().fill(full, red()),
            Dir::Rays => {
                let mut sh = Shape::new().fill(full.clone(), self.ground_red());
                let c = [w - 150.0, -46.0];
                // The rays swing into place as the window opens, then stand still.
                let turn = 0.30 * (1.0 - arriving(t, 0.0, 0.9, reduced));
                // Each its own width, as cut by hand.
                let mut a = 0.10 + turn;
                for i in 0..14u32 {
                    let width = 0.10 + 0.13 * noise(i * 7 + 3);
                    let far = 1700.0;
                    let ray =
                        [c, [c[0] + a.cos() * far, c[1] + a.sin() * far], [c[0] + (a + width).cos() * far, c[1] + (a + width).sin() * far]];
                    let ray = clip_convex(&ray, &full);
                    if ray.len() >= 3 {
                        sh = sh.fill(ray, self.ground_deep());
                    }
                    a += width + 0.09 + 0.10 * noise(i * 11 + 5);
                }
                // Black dots climb both lower corners.
                let k = (h / 600.0).min(1.0);
                halftone(sh, w, h, 9.0, black(), |x, y| {
                    let left = (x * 0.55).hypot(h - y) / k;
                    let right = ((w - x) * 0.8).hypot(h - y) / k;
                    (5.2 - left / 62.0).max(4.4 - right / 40.0).max(0.0)
                })
            }
            Dir::Poster => {
                let mut sh = Shape::new().fill(full.clone(), self.ground_red());
                // The wall's own shadows: two broad cuts a shade deeper.
                for q in [
                    vec![[0.0, h * 0.10], [w * 0.20, 0.0], [w * 0.27, 0.0], [0.0, h * 0.42]],
                    vec![[0.0, h * 0.72], [w * 0.17, h * 0.55], [w * 0.13, h], [0.0, h]],
                ] {
                    sh = sh.fill(q, self.ground_deep());
                }
                // The black shard with the nested stars, then the off-white one over its edge.
                let dark = vec![[w * 0.60, 0.0], [w, 0.0], [w, h], [w * 0.26, h]];
                sh = sh.fill(dark.clone(), black());
                sh = stars(sh, [w - 96.0, 34.0], 26.0, w * 1.25, 34.0, 13.0, 0.24, hex("#33302f"), &dark);
                sh = sh.fill(vec![[w * 0.50, 0.0], [w * 0.655, 0.0], [w * 0.335, h], [w * 0.115, h]], shard_white());
                sh.fill(vec![[w * 0.485, 0.0], [w * 0.492, 0.0], [w * 0.098, h], [w * 0.082, h]], shard_white())
            }
            Dir::Slash => {
                let mut sh = Shape::new().fill(full.clone(), black());
                if stars_too {
                    sh = nest(sh, (w, h));
                }
                // One cut, there and back: in from the right over the toolbar, across between the
                // panes, and out along the status bar.
                let top = vec![[w * 0.36, 0.0], [w, 0.0], [w, 45.0]];
                sh = sh.fill(vec![[w * 0.30, 0.0], [w, 0.0], [w, 49.0]], shard_white()).fill(top, self.ground_red());
                if let Some(y) = gap {
                    let k = arriving(pane, 0.0, 0.28, reduced);
                    let sweep = vec![[-1.0, 0.0], [(w + 40.0) * k - 40.0, 0.0], [(w + 40.0) * k, h], [-1.0, h]];
                    for (q, c) in [
                        (vec![[0.0, y - 1.0], [w, y - 14.0], [w, y + 10.0], [0.0, y + 5.5]], shard_white()),
                        (vec![[0.0, y + 0.5], [w, y - 14.0], [w, y + 6.5], [0.0, y + 4.0]], self.ground_red()),
                    ] {
                        let q = clip_convex(&q, &sweep);
                        if q.len() >= 3 {
                            sh = sh.fill(q, c);
                        }
                    }
                }
                sh
            }
        };
        layer(sh, w, h)
    }

    /// The sheet a pane's content lies on, `w` × `h` from the shape's origin. `at` is how far down the
    /// torn poster's slabs step.
    pub fn sheet(self, w: f32, h: f32, seed: u32, at: f32) -> Shape {
        let sh = Shape::new();
        match self {
            Dir::Today | Dir::Rays => {
                let s = jagged(0.0, 0.0, w, h, 1.2, 40.0, seed);
                sh.fill(moved(&s, 9.0, 8.0), black()).fill(inflate(&s, 3.3), paper()).fill(s, black())
            }
            Dir::Poster => {
                // Two slabs that step past each other, as the dialogs' do: the upper one out at the left,
                // the lower one at the right, so what's on them never meets an edge.
                let y = h * at;
                let up = vec![[-4.5, 1.5], [w - 1.0, -1.5], [w + 0.5, y + 9.0], [-2.5, y + 9.0]];
                let low = vec![[1.0, y - 9.0], [w + 6.0, y], [w + 4.0, h + 1.0], [-0.5, h - 1.0]];
                [(5.8, black()), (3.0, paper()), (0.0, black())].into_iter().fold(sh, |sh, (d, c)| {
                    if d > 0.0 {
                        sh.fill(inflate(&up, d), c).fill(inflate(&low, d), c)
                    } else {
                        sh.fill(up.clone(), c).fill(low.clone(), c)
                    }
                })
            }
            Dir::Slash => sh,
        }
    }

    /// [`Dir::sheet`] where nothing is read in its lower right corner: still rays has faint dots there.
    pub fn quiet_sheet(self, w: f32, h: f32, at: f32) -> Shape {
        let sh = self.sheet(w, h, 77, at);
        if self != Dir::Rays {
            return sh;
        }
        halftone(sh, w - 8.0, h - 8.0, 6.0, hex("#1e1e1e"), |x, y| (x / w * (y / h) * 4.0 - 1.4).max(0.0))
    }

    /// The faint dots in the lower right corner of a sheet that may have text there.
    pub fn sheet_dots(self) -> bool {
        self == Dir::Today
    }

    /// The status bar's band across a `w` × `h` window, in the window's points.
    pub fn status_band(self, (w, h): (f32, f32)) -> El {
        let sh = Shape::new();
        let sh = match self {
            Dir::Today => sh,
            // The strip of today, run out to the window's edges and foot.
            Dir::Rays => sh
                .fill(vec![[0.0, h - 36.0], [w, h - 39.5], [w, h], [0.0, h]], paper())
                .fill(vec![[0.0, h - 33.4], [w, h - 36.0], [w, h], [0.0, h]], black()),
            Dir::Poster => {
                let edge = |d: f32| vec![[0.0, h - 33.0 - d], [w * 0.31, h - 35.5 - d], [w * 0.305, h - 39.0 - d], [w, h - 35.0 - d]];
                // Two pieces: a step in one outline isn't convex.
                let part = |d: f32| {
                    let e = edge(d);
                    [vec![e[0], e[1], [w * 0.31, h], [0.0, h]], vec![e[2], e[3], [w, h], [w * 0.30, h]]]
                };
                [(6.0, black()), (3.0, paper()), (0.0, black())]
                    .into_iter()
                    .fold(sh, |sh, (d, c)| part(d).into_iter().fold(sh, |sh, q| sh.fill(q, c)))
            }
            Dir::Slash => sh
                .fill(vec![[0.0, h - 39.5], [w, h - 36.0], [0.0, h - 32.5]], self.ground_red())
                .fill(vec![[0.0, h - 33.5], [w * 0.6, h - 34.3], [0.0, h - 32.0]], shard_white()),
        };
        layer(sh, w, h)
    }

    /// The band Settings' tabs lie on: black, since the chosen tab is red.
    pub fn tab_band(self, w: f32) -> El {
        let sh = Shape::new();
        let sh = match self {
            Dir::Today => sh.fill(boxed(w, 46.0), black()),
            Dir::Rays => sh
                .fill(vec![[0.0, 0.0], [w, 0.0], [w, 45.0], [0.0, 48.5]], paper())
                .fill(vec![[0.0, 0.0], [w, 0.0], [w, 42.4], [0.0, 45.4]], black()),
            Dir::Poster => [(6.0, black()), (3.0, paper()), (0.0, black())].into_iter().fold(sh, |sh, (d, c)| {
                sh.fill(vec![[0.0, 0.0], [w * 0.70, 0.0], [w * 0.695, 41.0 + d], [0.0, 44.0 + d]], c)
                    .fill(vec![[w * 0.69, 0.0], [w, 0.0], [w, 40.0 + d], [w * 0.69, 45.5 + d]], c)
            }),
            Dir::Slash => sh
                .fill(boxed(w, 45.0), black())
                .fill(vec![[0.0, 42.0], [w, 40.5], [w, 52.0], [0.0, 44.6]], shard_white())
                .fill(vec![[0.0, 42.0], [w, 38.0], [w, 49.0], [0.0, 43.6]], self.ground_red()),
        };
        layer(sh, w, 56.0)
    }

    /// Behind Settings, under its rows.
    pub fn settings(self, (w, h): (f32, f32), t: f32, reduced: bool) -> El {
        let base = el().size(w, h);
        match self {
            Dir::Today => base,
            // One sheet, the list's, for all of it.
            Dir::Rays => {
                let sheet = self.quiet_sheet(w - 34.0, h - 78.0, 0.5);
                base.child(self.window((w, h), None, true, t, 0.0, reduced)).child(layer(sheet, w, h).pin(
                    Some(12.0),
                    Some(62.0),
                    None,
                    None,
                ))
            }
            Dir::Poster => base.child(self.window((w, h), None, true, t, 0.0, reduced)),
            Dir::Slash => {
                let mut sh = Shape::new().fill(boxed(w, h), black());
                sh = nest(sh, (w, h));
                base.child(layer(sh, w, h))
            }
        }
    }

    /// A Settings row's slab, `q` its outline.
    pub fn settings_row(self, q: &[[f32; 2]]) -> Shape {
        let sh = Shape::new();
        let sh = if self == Dir::Poster { sh.fill(inflate(q, 4.6), black()).fill(inflate(q, 2.2), paper()) } else { sh };
        sh.fill(q.to_vec(), self.row_fill())
    }
}

// ------------------------------------------------------------------ the off strike

/// The line through a part that's off.
#[derive(Clone, Copy)]
pub struct Strike {
    core: Color,
    /// A black edge along both sides.
    edged: bool,
}

const fn strike(core: Color, edged: bool) -> Strike {
    Strike { core, edged }
}

impl Strike {
    fn now() -> Strike {
        STRIKE.get().unwrap_or_else(|| if dir() == Dir::Today { strike(red(), false) } else { strike(strike_red(), true) })
    }
}

/// The proposed strike's red: lighter than every red it could lie on.
fn strike_red() -> Color {
    hex("#ff4854")
}

/// The off strike from `a` to `b`, `width` thick, at `alpha`.
pub fn off_strike(sh: Shape, a: [f32; 2], b: [f32; 2], width: f32, alpha: f32) -> Shape {
    let s = Strike::now();
    let long = (b[0] - a[0]).hypot(b[1] - a[1]);
    let u = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
    // With its edge the line is a little thicker than without, no more: the word under it still shows.
    let (width, edge) = if s.edged { (width * 0.82, (width * 0.28).clamp(0.9, 1.2)) } else { (width, 0.0) };
    let sh = if s.edged {
        let (a, b) = ([a[0] - u[0] * edge, a[1] - u[1] * edge], [b[0] + u[0] * edge, b[1] + u[1] * edge]);
        sh.line(a, b, width + 2.0 * edge, LineCap::Butt, black().alpha(alpha))
    } else {
        sh
    };
    sh.line(a, b, width, LineCap::Butt, s.core.alpha(alpha))
}

// ------------------------------------------------------------------ the boards

/// The app's field that's off (`gui/src/style/thieves/field.rs`).
fn field_off(w: f32) -> El {
    let h = 28.0;
    let slab = cut(w, h, 7.0, 41);
    let sh = Shape::new().fill(moved(&slab, 6.0, 5.0), grey(black())).fill(inflate(&slab, 2.0), grey(black())).fill(slab, grey(paper()));
    let over = off_strike(Shape::new(), [-6.0, h * 0.60], [w + 6.0, h * 0.44], 2.6, 1.0);
    el().size(w, h)
        .child(layer(sh, w, h))
        .child(row().size(w, h).items_center().px(12.0).child(text("51413").font(super::titled::face("nunito", 13.0)).color(grey(red()))))
        .child(layer(over, w, h))
}

/// The app's switch that's off and can't be changed (`gui/src/style/thieves/toggle.rs`), at rest.
fn switch_off() -> El {
    let (w, h) = (76.0, 14.0);
    let bar = vec![[2.8, 0.0], [w, 0.4], [w - 2.8, h], [0.0, h - 0.3]];
    let (pale, rim) = (grey(paper()), hex("#54524e"));
    let mut sh = Shape::new().fill(moved(&inflate(&bar, 3.0), 3.0, 3.0), black());
    sh = sh.fill(inflate(&bar, 3.0), pale).fill(inflate(&bar, 1.8), rim).fill(bar.clone(), pale);
    let x = w * 0.86;
    sh = sh.fill(clip_convex(&[[x - 3.5, -2.0], [w + 20.0, -2.0], [w + 20.0, h + 2.0], [x + 3.5, h + 2.0]], &bar), rim);
    let mut word = row().items_center();
    for (c, k, turn, lift) in [("O", 1.1, -0.07, 0.6), ("N", 0.97, 0.06, -0.8)] {
        let font = super::titled::face("jost", 24.0 * k);
        word = word.child(text(c).font(font).color(hex("#343331")).text_stroke(2.4, hex("#959393")).rotate(turn).mt(lift));
    }
    let word = row().size(72.0, 48.0).items_center().child(word).origin(0.0, 0.5).scale_xy(0.72, 1.0).rotate(-0.11).pixel_snap(false);
    let over = off_strike(Shape::new(), [-9.0, h * 1.15], [w + 9.0, h * -0.15], 5.0, 1.0);
    el().size(w, h)
        .child(layer(sh, w, h))
        .child(word.pin(Some(-4.0), Some(h / 2.0 - 23.0), None, None).instant_changes())
        .child(layer(over, w, h))
}

fn contrast(a: Color, b: Color) -> f32 {
    let (a, b) = (a.luminance(), b.luminance());
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
fn code(c: Color) -> String {
    c.hex()[..7].to_owned()
}
fn note(t: String, size: f32, ink: Color) -> El {
    text(t).font(super::titled::face("nunito", size)).color(ink)
}
fn put(e: El, x: f32, y: f32) -> El {
    e.pin(Some(x), Some(y), None, None)
}

/// The direction's reds beside each other, then four strikes on the parts that are off, on every
/// background they occur on; under each its contrast. 1400 × 900.
pub fn reds(s: &S) -> El {
    let d = dir();
    let (w, h) = (1400.0, 900.0);
    let mut e = el().size(w, h).fill(hex("#5a5a5a"));
    // The reds.
    let chosen = red();
    let swatches: [(&str, Color, f32); 4] = [
        ("Background red", d.ground_red(), 0.0),
        ("Its deeper shade", d.ground_deep(), 0.0),
        ("Selected row", chosen, 0.0),
        ("Proposed off strike", strike_red(), 0.0),
    ];
    for (k, (t, c, _)) in swatches.into_iter().enumerate() {
        let x = 170.0 + k as f32 * 305.0;
        e = e.child(put(el().size(305.0, 96.0).fill(c), x, 0.0));
        e = e.child(put(note(format!("{t}  {}", code(c)), 16.0, hex("#ffffff")), x + 14.0, 12.0));
        let on = [("black", black()), ("background", d.ground_red()), ("selected", chosen)];
        let line = on
            .into_iter()
            .filter(|(_, o)| code(*o) != code(c))
            .map(|(n, o)| format!("{n} {:.1}", contrast(c, o)))
            .collect::<Vec<_>>()
            .join(" · ");
        e = e.child(put(note(line, 13.0, hex("#ffffff")), x + 14.0, 38.0));
    }
    let options = [
        ("Now in the app", strike(hex("#a8000c"), false)),
        ("The selected row's red", strike(red(), false)),
        ("Lighter red", strike(strike_red(), false)),
        ("Proposed: black edge", strike(strike_red(), true)),
    ];
    let window = if d == Dir::Slash { black() } else { d.ground_red() };
    let grounds = [
        (if d == Dir::Slash { "Window (black)" } else { "Window (red)" }, window),
        (if d == Dir::Slash { "Red cut" } else { "Pane, black" }, if d == Dir::Slash { d.ground_red() } else { black() }),
        ("Settings' row", d.row_fill()),
        ("Dialog", hex("#424242")),
    ];
    for (k, (t, o)) in options.into_iter().enumerate() {
        let x = 170.0 + k as f32 * 305.0;
        e = e.child(put(note(format!("{t}, {}", code(o.core)), 15.0, hex("#ffffff")), x + 14.0, 108.0));
        for (j, (name, g)) in grounds.into_iter().enumerate() {
            let y = 136.0 + j as f32 * 190.0;
            if k == 0 {
                e = e.child(put(note(name.into(), 16.0, hex("#ffffff")), 16.0, y + 70.0)).child(put(
                    note(code(g), 13.0, hex("#ffffff")),
                    16.0,
                    y + 92.0,
                ));
            }
            STRIKE.set(Some(o));
            let one = |key: &str, label: &str, primary: bool| (PARTS.button)(s, key, label, primary, Look::Disabled);
            let cell = el()
                .size(302.0, 186.0)
                .fill(g)
                .child(put(one("add", "ADD", true), 22.0, 20.0))
                .child(put(one("mi", "ACTUAL SIZE", false), 108.0, 20.0))
                .child(put(field_off(118.0), 24.0, 82.0))
                .child(put(switch_off(), 188.0, 90.0));
            STRIKE.set(None);
            // What the line is told from: beside it the edge where it has one, else the ground.
            let slab = grey(paper());
            let far = |on: Color| {
                let own = contrast(o.core, on);
                if o.edged { own.max(contrast(black(), on)) } else { own }
            };
            let line = format!("background {:.1} · light slab {:.1} · dark slab {:.1}", far(g), far(slab), far(grey(black())));
            let ink = if g.luminance() > 0.4 { black() } else { hex("#ffffff") };
            e = e.child(put(cell.child(put(note(line, 13.0, ink), 14.0, 156.0)), x, y));
        }
    }
    e
}

/// The three directions side by side: `main` above, `settings` below. 1980 × 878.
pub fn compare(main: impl Fn() -> El, settings: impl Fn() -> El) -> El {
    let mut e = el().size(1980.0, 878.0).fill(hex("#5a5a5a"));
    let k = 0.6667;
    let (ww, wh) = crate::win();
    for (i, (d, t)) in [(Dir::Rays, "1  Still rays"), (Dir::Poster, "2  Torn poster"), (Dir::Slash, "3  Red cut")].into_iter().enumerate() {
        let x = 15.0 + i as f32 * 655.0;
        e = e.child(put(note(t.into(), 20.0, hex("#ffffff")), x, 8.0));
        let (m, st) = drawn_in(d, || (main(), settings()));
        for (win, y) in [(m, 42.0), (st, 462.0)] {
            let clip = el().size(ww, wh).clip_rounded(0.0).child(win);
            e = e.child(put(clip.origin(0.0, 0.0).scale(k), x, y));
        }
    }
    e
}
