//! The window's backgrounds (#1012, rounds 1 to 3): what lies behind Phantom Thieves' main window, its
//! panes and Settings, in three directions. `P5_GROUND` picks one, and without it everything is
//! drawn as text round 5 left it:
//! - `1` **still rays:** the red with its rays, deeper and standing still; the list, the pane and
//!   Settings' sections on torn black sheets;
//! - `2` **torn poster:** a dark red wall under one off-white and one black shard with nested stars;
//!   the panes are stepped black slabs, as the dialogs are. The user's choice; `A`, `B` and `C` are it
//!   with round 2's stars ([`super::star_field`]);
//! - `3` **red cut:** a black window with no panes, slashed by one red cut between its parts.
//!
//! [`Dir`]'s methods are the only place that says what a direction draws. The boards at the end
//! (`P5_SCENE=compare`, `stars`) show the stars' three versions side by side, and one of them alone.

use super::star_field::Stars;
use super::*;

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
    static FORCED_STARS: std::cell::Cell<Option<Stars>> = const { std::cell::Cell::new(None) };
    /// The boxes (left, top, right, bottom) the next [`Dir::window`] shows nothing through, so that no moving
    /// stars are worked out there.
    static HIDDEN: std::cell::Cell<Vec<[f32; 4]>> = const { std::cell::Cell::new(vec![]) };
}

pub fn hide(boxes: Vec<[f32; 4]>) {
    HIDDEN.set(boxes);
}

pub fn dir() -> Dir {
    FORCED.get().unwrap_or_else(|| match env("P5_GROUND").as_deref() {
        None => Dir::Today,
        Some("1") => Dir::Rays,
        Some("2" | "A" | "B" | "C" | "V1" | "V2") => Dir::Poster,
        Some("3") => Dir::Slash,
        Some(d) => panic!("P5_GROUND: 1-3, A-C, V1 or V2, not {d}"),
    })
}

/// The torn poster's star pattern: round 3's V1 or V2, round 2's A, B or C, or round 1's one big star.
fn star_pattern() -> Stars {
    FORCED_STARS.get().unwrap_or_else(|| match env("P5_GROUND").as_deref() {
        Some("A") => Stars::Game,
        Some("B") => Stars::Quiet,
        Some("C") => Stars::Repeat,
        Some("V1") => Stars::Slight,
        Some("V2") => Stars::More,
        _ => Stars::One,
    })
}

/// The off-white of a shard: a step darker than the bands and the field, which lie on it.
pub fn shard_white() -> Color {
    hex("#e4e1da")
}

pub type Pts = Vec<[f32; 2]>;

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
        let mut moving = None;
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
                // The black shard with its stars; the wall and the off-white shard then cover what sticks out.
                let dark = vec![[w * 0.60, 0.0], [w, 0.0], [w, h], [w * 0.26, h]];
                let (pattern, hidden) = (star_pattern(), HIDDEN.take());
                moving = pattern.shaded((w, h), [w * 0.655 + 5.0, w * 0.335 + 5.0], &hidden, reduced);
                let sh = Shape::new();
                let sh = match pattern {
                    // They lie under this shape, with the same black edge.
                    _ if moving.is_some() => sh,
                    Stars::One => stars(sh.fill(full, black()), [w - 96.0, 34.0], 26.0, w * 1.25, 34.0, 13.0, 0.24, hex("#33302f"), &dark),
                    // A black edge along the off-white shard, so the stars' lines don't run into it.
                    pattern => pattern
                        .draw(sh.fill(full, black()), (w, h), &dark, reduced)
                        .fill(vec![[w * 0.60, 0.0], [w * 0.655 + 5.0, 0.0], [w * 0.335 + 5.0, h], [w * 0.26, h]], black()),
                };
                let mut sh = sh.fill(vec![[0.0, 0.0], [w * 0.60, 0.0], [w * 0.26, h], [0.0, h]], self.ground_red());
                // The wall's own shadows: two broad cuts a shade deeper.
                for q in [
                    vec![[0.0, h * 0.10], [w * 0.20, 0.0], [w * 0.27, 0.0], [0.0, h * 0.42]],
                    vec![[0.0, h * 0.72], [w * 0.17, h * 0.55], [w * 0.13, h], [0.0, h]],
                ] {
                    sh = sh.fill(q, self.ground_deep());
                }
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
        match moving {
            Some(stars) => el().size(w, h).child(stars).child(layer(sh, w, h)),
            None => layer(sh, w, h),
        }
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

/// The line through a part that's off, from `a` to `b`, `width` thick, at `alpha`: the app's dark red
/// (`off_strike` in `gui/src/style/thieves/palette.rs`), with no edge.
pub fn off_strike(sh: Shape, a: [f32; 2], b: [f32; 2], width: f32, alpha: f32) -> Shape {
    sh.line(a, b, width, LineCap::Butt, deep().alpha(alpha))
}

// ------------------------------------------------------------------ the boards

fn note(t: String, size: f32, ink: Color) -> El {
    text(t).font(super::titled::face("nunito", size)).color(ink)
}
fn put(e: El, x: f32, y: f32) -> El {
    e.pin(Some(x), Some(y), None, None)
}

/// B, V1 and V2 side by side: `main` above, `settings` below. 1980 × 878.
pub fn compare(main: impl Fn() -> El, settings: impl Fn() -> El) -> El {
    let mut e = el().size(1980.0, 878.0).fill(hex("#5a5a5a"));
    let k = 0.6667;
    let (ww, wh) = crate::win();
    let versions = [
        (Stars::Quiet, "B, as it was: one brightness"),
        (Stars::Slight, "V1  Four brightnesses, very slight"),
        (Stars::More, "V2  Four brightnesses, a little stronger"),
    ];
    for (i, (p, t)) in versions.into_iter().enumerate() {
        let x = 15.0 + i as f32 * 655.0;
        e = e.child(put(note(t.into(), 20.0, hex("#ffffff")), x, 8.0));
        FORCED_STARS.set(Some(p));
        let (m, st) = (main(), settings());
        FORCED_STARS.set(None);
        for (win, y) in [(m, 42.0), (st, 462.0)] {
            let clip = el().size(ww, wh).clip_rounded(0.0).child(win);
            e = e.child(put(clip.origin(0.0, 0.0).scale(k), x, y));
        }
    }
    e
}

/// The pattern alone over the whole window, and nothing else.
pub fn stars_alone(reduced: bool) -> El {
    let (w, h) = crate::win();
    let full = boxed(w, h);
    if let Some(e) = star_pattern().shaded((w, h), [0.0, 0.0], &[], reduced) {
        return el().size(w, h).child(e).instant_changes();
    }
    layer(star_pattern().draw(Shape::new().fill(full.clone(), black()), (w, h), &full, reduced), w, h)
}
