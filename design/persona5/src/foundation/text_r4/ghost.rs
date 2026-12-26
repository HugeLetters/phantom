//! The ghost beside the connection state (#1012, ghost round 1): what it does in every state the app shows there.
//! Two directions, `P5_GHOST`:
//! - `A`: a drawing per state: whole, hollow while it isn't connected yet, red and torn once the service is lost;
//! - `B`: it acts: peeks over the window's foot, pops up, drops away and leaves its mask, holds up the warning.
//!
//! `P5_SCENE=ghost-sheet`: every state of one direction; `ghost-compare`: both; `ghost-film`: [`FILM`] played from 1.6 s
//! (`P5_FILM=peers`: [`PEERS`]). In `panes`, `P5_STATE` is the state's place in [`STATES`].
//!
//! Drawn from amounts (ADR 0010), so any state can follow any other midway. Nothing moves once a state has settled.

use rune::Path;

use super::*;
use crate::phantom_thieves::ghost;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way {
    /// The approved one, whatever the state.
    Today,
    Drawings,
    Acts,
}
pub fn way() -> Way {
    match env("P5_GHOST").as_deref() {
        None => Way::Today,
        Some("A") => Way::Drawings,
        Some("B") => Way::Acts,
        Some(v) => panic!("P5_GHOST: A or B, not {v}"),
    }
}

/// What the app tells apart by its dot's tone (gui/src/views/status_bar.rs).
#[derive(Clone, Copy, PartialEq)]
pub enum Mood {
    Good,
    /// Connected, but peers on the internet can't reach it.
    Warning,
    /// Not there yet.
    Waiting,
    Lost,
}
use Mood::*;

/// The app's words for every state, in client/src/display.
pub const STATES: [(&str, Mood); 8] = [
    ("Connected", Good),
    ("Peers can't connect", Warning),
    ("Connecting…", Waiting),
    ("Starting the service…", Waiting),
    ("Restarting the service…", Waiting),
    ("Disconnected", Lost),
    ("An older Phantom service won't stop", Lost),
    ("Phantom was updated", Lost),
];
/// A clip: when each state starts, and its place in [`STATES`].
const FILM: [(f32, usize); 5] = [(0.0, 2), (1.9, 0), (3.2, 5), (4.9, 2), (6.8, 0)];
const PEERS: [(f32, usize); 3] = [(0.0, 0), (0.6, 1), (2.2, 0)];

/// The state `t` seconds into the clip, and how long it has been on.
fn playing(t: f32) -> (usize, f32) {
    let film: &[(f32, usize)] = if env("P5_FILM").as_deref() == Some("peers") { &PEERS } else { &FILM };
    let (from, k) = film.iter().rev().find(|(from, _)| *from <= t).copied().unwrap_or(film[0]);
    (k, t - from)
}

/// The warning's yellow.
fn yellow() -> Color {
    hex("#ffd400")
}

// ------------------------------------------------------------------ the parts, on the icon's 1024 grid

type Q = [[f32; 2]];

fn curve(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> impl Iterator<Item = [f32; 2]> {
    (1..=24).map(move |i| {
        let t = i as f32 / 24.0;
        let u = 1.0 - t;
        [0, 1].map(|k| u * u * u * a[k] + 3.0 * u * u * t * b[k] + 3.0 * u * t * t * c[k] + t * t * t * d[k])
    })
}
fn body() -> Pts {
    let mut q = vec![[292.0, 500.0]];
    q.extend(curve([292.0, 500.0], [292.0, 330.0], [392.0, 226.0], [516.0, 226.0]));
    q.extend(curve([516.0, 226.0], [648.0, 226.0], [736.0, 330.0], [736.0, 490.0]));
    q.extend([[742.0, 640.0], [812.0, 800.0], [700.0, 738.0], [664.0, 822.0], [594.0, 730.0], [532.0, 812.0]]);
    q.extend([[480.0, 722.0], [408.0, 786.0], [384.0, 700.0], [318.0, 742.0], [300.0, 620.0]]);
    q
}
const MASK: [[f32; 2]; 10] = [
    [514.0, 420.0],
    [470.0, 398.0],
    [214.0, 344.0],
    [312.0, 473.0],
    [435.0, 507.0],
    [514.0, 471.0],
    [593.0, 507.0],
    [716.0, 473.0],
    [814.0, 344.0],
    [558.0, 398.0],
];
const EYES: [[[f32; 2]; 3]; 2] = [[[318.0, 418.0], [471.0, 441.0], [422.0, 481.0]], [[710.0, 418.0], [557.0, 441.0], [606.0, 481.0]]];
/// The tear, from under the mask to the hem: its left side, then its right side back up.
const TEAR: [[[f32; 2]; 4]; 2] =
    [[[640.0, 470.0], [530.0, 590.0], [610.0, 640.0], [505.0, 830.0]], [[720.0, 470.0], [600.0, 575.0], [690.0, 620.0], [560.0, 830.0]]];
/// The notices' star and its ! (gui/src/style/thieves/icons.rs), on a grid of 24.
const STAR: &str = "M18.53 11.02L21.61 5.46L15.3 6.29L12.81 1.33L9.59 5.85L4.12 4.68L5.69 10.05L1 13.65L6.54 15.71L6.54 21.43L11.5 18.58L16 22.21L16.83 16.49L22.4 15.22Z";
const BANG: [&str; 2] = ["M10.3 6.4L13.9 6.1L13 13.4L11.1 13.5Z", "M10.9 15L13.2 14.8L13.1 17.2L11 17.3Z"];

fn svg(d: &str) -> Pts {
    let n: Vec<f32> = d.split(['M', 'L', 'Z', ' ']).filter_map(|n| n.parse().ok()).collect();
    n.chunks(2).map(|p| [p[0], p[1]]).collect()
}
/// From the grid to the ghost's 30-point box, as [`ghost`] puts them.
fn boxed_in(q: &Q) -> Pts {
    turned(q, -9f32.to_radians(), 512.0, 512.0).iter().map(|p| [(p[0] - 212.0) * 0.05, (p[1] - 212.0) * 0.05]).collect()
}
fn put(sh: Shape, q: &Q, c: Color) -> Shape {
    if q.len() < 3 { sh } else { sh.fill_path(&Path::new().polygon(q.to_vec()), c) }
}
fn star(sh: Shape, x: f32, y: f32, size: f32, rim: f32) -> Shape {
    if size < 0.5 {
        return sh;
    }
    let set = |d: &str| -> Pts { svg(d).iter().map(|p| [x + (p[0] - 12.0) * size / 24.0, y + (p[1] - 12.0) * size / 24.0]).collect() };
    let sh = if rim > 0.0 { put(sh, &inflate(&set(STAR), rim), black()) } else { sh };
    let sh = put(sh, &set(STAR), yellow());
    BANG.iter().fold(sh, |sh, d| put(sh, &set(d), black()))
}

// ------------------------------------------------------------------ the two ghosts

fn on(b: bool) -> f32 {
    f32::from(u8::from(b))
}

/// A: hollow, filled from the foot up; red wiped in from the right as it tears.
fn drawings(t: f32, key: &str, mood: Mood) -> El {
    let ease = |what: &str, goal: f32, spring: (f32, f32)| spring_to(t, &format!("{key}/{what}"), goal, spring);
    let full = ease("full", on(mood != Waiting), (18.0, 1.0)).min(1.0);
    let lost = ease("lost", on(mood == Lost), (24.0, 1.0)).min(1.0);
    let tear = ease("tear", on(mood == Lost), (22.0, 0.5));
    if full > 0.999 && lost < 0.001 {
        return ghost(30.0, Some(red()));
    }
    let far = 2000.0;
    let b = body();
    let mut sh = Shape::new();
    let shadow = 26.0 * (full * 2.0 - 1.0).max(0.0) * (1.0 - lost);
    if shadow > 0.5 {
        sh = put(sh, &boxed_in(&moved(&b, shadow, shadow)), red());
    }
    sh = put(sh, &boxed_in(&b), Color::WHITE);
    if lost > 0.001 {
        // The wipe's edge leans, as a pressed button's does.
        let x = 960.0 - 820.0 * lost;
        let side = [[x + 60.0, -far], [far, -far], [far, far], [x - 60.0 - 0.06 * far, far]];
        let part = if lost > 0.99 { b.clone() } else { clip_convex(&b, &side) };
        sh = put(sh, &boxed_in(&part), red());
    }
    if full < 0.999 {
        // Thicker at the foot than at the head, as the icons' strokes are.
        let inside = moved(&inflate(&b, -40.0), -5.0, -8.0);
        let y = 880.0 - 700.0 * full;
        let above = [[-far, -far], [far, -far], [far, y - 0.12 * far], [-far, y + 0.12 * far]];
        sh = put(sh, &boxed_in(&clip_convex(&inside, &above)), black());
    }
    if tear > 0.01 {
        let [l, r] = TEAR;
        let mid = |a: [f32; 2], b: [f32; 2], k: f32| {
            [(a[0] + b[0]) / 2.0 + (a[0] - b[0]) / 2.0 * k, (a[1] + b[1]) / 2.0 + (a[1] - b[1]) / 2.0 * k]
        };
        let mut q: Pts = (0..4).map(|i| mid(l[i], r[i], tear)).collect();
        q.extend((0..4).rev().map(|i| mid(r[i], l[i], tear)));
        sh = put(sh, &boxed_in(&q), black());
    }
    sh = put(sh, &boxed_in(&inflate(&MASK, 11.0 + 5.0 * (1.0 - full))), Color::WHITE);
    sh = put(sh, &boxed_in(&MASK), black());
    sh = EYES.iter().fold(sh, |sh, e| put(sh, &boxed_in(e), Color::WHITE));
    layer(sh, 30.0, 30.0)
}

/// How far to the side it looks, -1 to 1, `t` seconds after it peeked out: left, right, then ahead for good.
fn glance(t: f32) -> f32 {
    let step = |from: f32| {
        let k = ((t - from) / 0.12).clamp(0.0, 1.0);
        k * k * (3.0 - 2.0 * k)
    };
    -step(0.45) + 2.0 * step(0.85) - step(1.3)
}

/// B: `since`: how long it has been in this mood. The window's foot must clip it.
fn acts(t: f32, key: &str, mood: Mood, since: f32) -> El {
    /// Where the window's foot is, from the top of the ghost's box, and how far down it peeks.
    const PEEK: f32 = 12.8;
    const GONE: f32 = 38.0;
    let ease = |what: &str, goal: f32, spring: (f32, f32)| spring_to(t, &format!("{key}/{what}"), goal, spring);
    let pop = (19.0, 0.52);
    // Heights from GONE up, so that a pop may shoot past its end.
    let up = ease("up", GONE - if mood == Waiting { PEEK } else { on(mood == Lost) * GONE }, if mood == Lost { (20.0, 1.0) } else { pop });
    let mask_up =
        ease("mask", GONE - if mood == Waiting { PEEK } else { on(mood == Lost) * 12.0 }, if mood == Lost { (17.0, 0.42) } else { pop });
    let fallen = ease("fallen", on(mood == Lost), (17.0, 0.6));
    let dyed = ease("dyed", on(mood == Lost), (40.0, 1.0)).min(1.0);
    let held = ease("star", on(mood == Warning), if mood == Warning { (20.0, 0.5) } else { (26.0, 1.0) });
    let (y, mask_y) = (GONE - up, GONE - mask_up);
    let look = if mood == Waiting && !REDUCED.get() { glance(since) } else { 0.0 };
    if y.abs() < 0.02 && mask_y.abs() < 0.02 && held < 0.001 && fallen < 0.001 && dyed < 0.001 {
        return ghost(30.0, Some(red()));
    }
    // Leaning to where it looks, and away from the star it holds.
    let lean = 5.0 * look - 7.0 * held;
    let pose = |q: Pts, y: f32| moved(&turned(&q, lean.to_radians(), 15.0, 28.0), 0.8 * look, y);
    let mut sh = Shape::new();
    if y < GONE - 0.3 {
        sh = put(sh, &pose(boxed_in(&moved(&body(), 26.0, 26.0)), y), red());
        sh = put(sh, &pose(boxed_in(&body()), y), Color::WHITE);
    }
    // The mask: on the face, or lying at the foot, a third taller so that it reads alone.
    let lies = |q: Pts| -> Pts {
        let q: Pts = q
            .iter()
            .map(|p| [15.0 + (p[0] - 15.0) * (1.0 + 0.02 * fallen) - fallen, 11.0 + (p[1] - 11.0) * (1.0 + 0.4 * fallen)])
            .collect();
        pose(turned(&q, (24.0 * fallen).to_radians(), 15.0, 11.0), mask_y)
    };
    sh = put(sh, &lies(boxed_in(&inflate(&MASK, 11.0 + 5.0 * dyed))), Color::WHITE.mix(red(), dyed));
    sh = put(sh, &lies(boxed_in(&MASK)), black().mix(red(), dyed));
    for (k, e) in EYES.iter().enumerate() {
        let open = [[[322.0, 412.0], [478.0, 438.0], [424.0, 486.0]], [[706.0, 412.0], [550.0, 438.0], [604.0, 486.0]]][k];
        let e: Pts = e.iter().zip(open).map(|(a, b)| [a[0] + (b[0] - a[0]) * dyed + 24.0 * look, a[1] + (b[1] - a[1]) * dyed]).collect();
        sh = put(sh, &lies(boxed_in(&e)), Color::WHITE.mix(black(), dyed));
    }
    if held > 0.05 {
        // No crumb of the tail shows between the star's points.
        sh = put(sh, &circle(27.2, 22.6, 6.8 * held), black());
    }
    layer(star(sh, 27.2, 22.6, 15.0 * held, 1.3), 30.0, 30.0)
}

// ------------------------------------------------------------------ the bar

/// [`status_bar`] in the state `k` of [`STATES`], `since` seconds into it; `words`: not in a close-up.
pub fn bar(s: &S, way: Way, inner: f32, k: usize, since: f32, key: &str, some: bool, words: bool) -> El {
    let (says, mood) = STATES[k];
    if way == Way::Today {
        return status_bar(inner, says, some && mood == Good, mood == Lost);
    }
    let it = if way == Way::Drawings { drawings(s.t, key, mood) } else { acts(s.t, key, mood, since) };
    let mut e = el().size(inner, 28.0).child(at(el().size(30.0, 30.0).child(it), 8.0, -7.0));
    let mut x = 46.0;
    if way == Way::Drawings && mood == Warning {
        // The mark before the words, as before a notice's.
        e = e.child(at(el().size(16.0, 16.0).child(layer(star(Shape::new(), 8.0, 8.0, 17.0, 0.0), 16.0, 16.0)), x - 1.0, 3.5));
        x += 20.0;
    }
    if words {
        let ink = if mood == Lost { error_red() } else { paper() };
        e = e.child(at(say(Role::AppState, says, ink, black(), inner - x - 14.0, 24.0), x, 0.0));
        if some && matches!(mood, Good | Warning) {
            let both = row().gap(8.0).child(value("↓ 68.0", "MiB/s", paper())).child(value("↑ 1.5", "MiB/s", paper()));
            e = e.child(at(row().w(inner - 14.0).h(24.0).items_center().justify_end().child(both), 0.0, 0.0));
        }
    }
    e.rotate(-0.004)
}

/// How much of the window's foot the pictures show.
const FOOT: f32 = 46.0;

/// The foot of a window `w` wide, cut off there.
fn foot(s: &S, way: Way, w: f32, k: usize, since: f32, key: &str, some: bool) -> El {
    let ground = el().size(w, FOOT).fill(hex("#8a0009")).child(grounds::dir().status_band((w, FOOT)));
    ground.clip_rounded(0.0).child(at(bar(s, way, w - 36.0, k, since, key, some, true), 18.0, FOOT - 29.0))
}

const NEAR: (f32, f32) = (62.0, FOOT);
/// The ghost's end of the bar, `z` times as large.
fn near(s: &S, way: Way, z: f32, k: usize, since: f32, key: &str) -> El {
    let (w, h) = NEAR;
    let real = el().size(200.0, h).fill(hex("#8a0009")).child(grounds::dir().status_band((960.0, h))).child(at(
        bar(s, way, 924.0, k, since, key, false, false),
        18.0,
        h - 29.0,
    ));
    // It grows from its middle.
    let by = (z - 1.0) / 2.0;
    el().size(w * z, h * z).clip_rounded(0.0).child(at(real.scale(z), 200.0 * by - 21.0 * z, h * by))
}

fn note(t: &str, size: f32, w: f32) -> El {
    line(t, detail_font(size), white(), w, size * 1.4)
}
/// The four pictures, each with the words that go with it.
const LOOKS: [(usize, &str); 4] = [
    (0, "Connected"),
    (1, "Peers can't connect"),
    (2, "Connecting…, Starting…, Restarting…"),
    (5, "Disconnected, won't stop, was updated"),
];

/// `P5_SCENE=ghost-sheet`, 1080 × 810.
pub fn sheet(s: &S) -> El {
    let w = way();
    let mut e = el().size(1080.0, 810.0).fill(hex("#3a3a3a"));
    let head = if w == Way::Drawings { "A: a drawing for each state" } else { "B: it acts the state out" };
    e = e.child(at(note(head, 20.0, 800.0), 24.0, 14.0));
    for k in 0..STATES.len() {
        e = e.child(at(foot(s, w, 960.0, k, 99.0, &format!("sheet-{k}"), true), 24.0, 54.0 + k as f32 * 60.0));
    }
    for (i, (k, t)) in LOOKS.into_iter().enumerate() {
        let x = 24.0 + i as f32 * 262.0;
        e = e.child(at(near(s, w, 4.0, k, 99.0, &format!("near-{k}")), x, 550.0)).child(at(note(t, 12.5, 250.0), x, 742.0));
    }
    e.child(at(note("Top: real size, the whole bar. Bottom: 4 times as large.", 12.5, 800.0), 24.0, 774.0)).instant_changes()
}

/// `P5_SCENE=ghost-compare`, 1120 × 900.
pub fn compare(s: &S) -> El {
    let mut e = el().size(1120.0, 900.0).fill(hex("#3a3a3a"));
    for (j, (w, head)) in [(Way::Drawings, "A: a drawing for each state"), (Way::Acts, "B: it acts the state out")].into_iter().enumerate()
    {
        let x = 24.0 + j as f32 * 548.0;
        e = e.child(at(note(head, 20.0, 500.0), x, 14.0));
        for (i, (k, _)) in LOOKS.into_iter().enumerate() {
            let y = 58.0 + i as f32 * 208.0;
            e = e.child(at(near(s, w, 4.0, k, 99.0, &format!("near-{j}-{k}")), x, y));
            e = e.child(at(foot(s, w, 272.0, k, 99.0, &format!("real-{j}-{k}"), false), x + 262.0, y + 69.0));
        }
    }
    e.instant_changes()
}

/// `P5_SCENE=ghost-film`, 960 × 260: the bar, and the ghost's end of it 4 times as large.
pub fn film(s: &S) -> El {
    let w = way();
    let (k, since) = playing(s.t - 1.6);
    el().size(960.0, 260.0)
        .fill(hex("#3a3a3a"))
        .child(at(foot(s, w, 960.0, k, since, "film", true), 0.0, 0.0))
        .child(at(near(s, w, 4.0, k, since, "film-near"), 24.0, 62.0))
        .instant_changes()
}

/// The bar of a whole window (`panes`).
pub fn of_window(s: &S, inner: f32, some: bool) -> El {
    let k = env("P5_STATE").map_or(0, |v| v.parse().expect("a state's number"));
    bar(s, way(), inner, k, 99.0, "window", some, true)
}
