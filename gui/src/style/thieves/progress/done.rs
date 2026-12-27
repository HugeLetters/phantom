//! Round 1 of a bar of Done's own (#1012): five prototypes, picked by `PHANTOM_DONE_BAR` in a debug build. 0 is
//! today's, the Downloading bar full and still; `all` gives torrents 11, 13 to 21 the options 0 to 5. Throwaway.
//!
//! Each is drawn over the bar's whole slot, its percent box included, from the time since the torrent became Done.

use rune::{Color as Paint, El, FillRule, Path, Shape, canvas_with, el, text};

use super::super::palette::{black, paper, red};
use super::super::shapes::{circle, clip_convex, inflate, inside, moved, turned};
use super::{BLOCK, Drawing, FIRST, GAP, PAD, SLANT, face};
use crate::ui::{Ground, Ui};

type Points = Vec<[f32; 2]>;

/// Which one `key`'s row shows: 0 for today's.
pub fn option(key: &str) -> u8 {
    static PICKED: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| std::env::var("PHANTOM_DONE_BAR").unwrap_or_default());
    if !cfg!(debug_assertions) {
        return 0;
    }
    match PICKED.as_str() {
        "all" => key.parse::<u8>().ok().and_then(|id| id.checked_sub(11)).map(|n| n / 2).filter(|n| *n <= 5).unwrap_or(0),
        one => one.parse().unwrap_or(0),
    }
}

/// How long each takes to come, in seconds.
fn length(option: u8) -> f64 {
    match option {
        1 => 0.56,
        2 => 0.42,
        3 => 0.44,
        4 => 0.55,
        _ => 0.50,
    }
}

/// When a bar became Done, and what it showed before.
#[derive(Default)]
struct Came {
    last: Option<(Drawing, bool)>,
    from: Option<(Drawing, f64)>,
}

/// The slot of a row whose status is Done (`done`) or not, now drawn as `new`: `None` for a bar that's not
/// Done's own. `old` draws the bar and the box it had.
pub fn slot(ui: &Ui, key: &str, done: bool, new: Drawing, old: impl Fn(Drawing) -> El) -> Option<El> {
    let option = option(key);
    if option == 0 {
        return None;
    }
    let came = ui.local::<Came>(&format!("{key}\u{0}done"));
    let mut came = came.borrow_mut();
    let was = came.last.replace((new, done));
    if !done {
        came.from = None;
        return None;
    }
    if let Some((was, false)) = was
        && !ui.reduced_motion()
    {
        came.from = Some((was, ui.clock() - FIRST));
    }
    let going = came.from.and_then(|(was, at)| {
        let t = ui.clock() - at;
        (t < length(option)).then_some((was, t as f32))
    });
    if going.is_none() {
        came.from = None;
    }
    let t = going.map_or(99.0, |(_, t)| t);
    let chosen = ui.ground() == Ground::Chosen;
    let boxed = (rune::text::measure("100%", &[], face(), None).0 + 2.0 * PAD + SLANT).ceil();
    let drawn = canvas_with(move |[w, _], _| {
        let s = Shape::new();
        let b = w - boxed - GAP;
        match option {
            1 => taken(s, t, chosen, w),
            2 => slashed(s, t, chosen, b),
            3 => line(s, t, chosen, b),
            4 => star(s, t, chosen, w),
            _ => card(s, t, chosen, w),
        }
    })
    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
    .inert()
    .a11y_hidden();
    let mut slot = el().key("done-bar").w_full().h(BLOCK).instant_changes();
    // What was there, on its way out under the new one.
    if let Some((was, t)) = going {
        let (from, open) = leaving(option, t);
        if open > 0.0 {
            let (room, ends) = (6.0, 16.0);
            let whole = BLOCK + 2.0 * room;
            let top = whole * (1.0 - open) / 2.0;
            let left = from - ends;
            let window = el().pin(Some(left), Some(top - room), Some(-ends), None).h(whole * open).clip_rounded(0.0);
            slot = slot.child(window.child(old(was).pin(Some(-left), Some(room - top), Some(ends), None).h(BLOCK)));
        }
    }
    slot = slot.child(drawn);
    // The number, where one is left.
    let number = match option {
        2 => return Some(slot.child(super::block(ui, new).pin(None, Some(0.0), Some(0.0), None))),
        3 if t >= SHUT => Some(paper()),
        5 if t >= SHUT + 0.06 => Some(paper()),
        _ => None,
    };
    if let Some(ink) = number {
        let words = text("100%").font(face()).color(ink).motion(rune::Spring::NONE);
        slot = slot.child(el().center().size(boxed, BLOCK).pin(None, Some(0.0), Some(0.0), None).child(words));
    }
    Some(slot)
}

/// How long the old bar takes to shut, where it does.
const SHUT: f32 = 0.14;

/// Where the old bar and its box still show from, and how far open they are, at `t`.
fn leaving(option: u8, t: f32) -> (f32, f32) {
    match option {
        // Each scrap covers its part as it lands.
        1 => (((t - 0.08) / 0.36).max(0.0) * 150.0, 1.0),
        // The blade uncovers the new one behind it.
        2 => (if t < 0.12 { t / 0.12 * 90.0 } else { 999.0 }, 1.0),
        4 => (if t < FLIGHT { ease(t / FLIGHT) * 150.0 } else { 999.0 }, 1.0),
        _ => (0.0, 1.0 - t / SHUT),
    }
}

fn ease(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// Slams from `far` times its size to 1, a little under on the way: `t` since it started, in seconds.
fn slam(t: f32, far: f32) -> f32 {
    if t >= 0.2 {
        return 1.0;
    }
    if t < 0.08 { far + (0.9 - far) * (t / 0.08) } else { 0.9 + 0.1 * ease((t - 0.08) / 0.12) }
}

fn put(s: Shape, q: &[[f32; 2]], color: Paint) -> Shape {
    if q.len() < 3 { s } else { s.fill_path(&Path::new().polygon(q.to_vec()), color) }
}

/// Several outlines as one, the inner ones holes.
fn holed(s: Shape, qs: &[Points], color: Paint) -> Shape {
    let path = qs.iter().fold(Path::new(), |path, q| path.polygon(q.clone()));
    s.fill_path_with(&path, FillRule::EvenOdd, color)
}

fn scaled(q: &[[f32; 2]], k: f32, [x, y]: [f32; 2]) -> Points {
    q.iter().map(|p| [x + (p[0] - x) * k, y + (p[1] - y) * k]).collect()
}

/// A five-pointed star of radius `r`, turned `a`.
fn five([x, y]: [f32; 2], r: f32, a: f32) -> Points {
    (0..10)
        .map(|i| {
            let r = if i % 2 == 0 { r } else { r * 0.5 };
            let a = a + i as f32 * std::f32::consts::PI / 5.0;
            [x + a.sin() * r, y - a.cos() * r]
        })
        .collect()
}

// 1: TAKEN!, cut out letter by letter.

/// The letters, cut by hand on a box 10 wide and 14 tall: outlines, holes among them.
fn letters() -> [(f32, Vec<Points>); 6] {
    let bang = vec![vec![[0.2, 0.0], [4.6, 0.0], [3.7, 9.0], [1.1, 9.0]], vec![[1.0, 10.6], [3.9, 10.6], [3.7, 14.0], [0.8, 14.0]]];
    [
        (10.0, vec![vec![[0.0, 0.3], [10.0, 0.0], [10.0, 4.0], [6.9, 4.1], [6.6, 14.0], [3.1, 14.0], [3.4, 4.2], [0.0, 4.4]]]),
        (
            10.0,
            vec![
                vec![[3.0, 0.0], [7.2, 0.0], [10.0, 14.0], [6.6, 14.0], [6.2, 11.3], [3.8, 11.3], [3.3, 14.0], [0.0, 14.0]],
                vec![[4.3, 8.3], [5.8, 8.3], [5.1, 3.8]],
            ],
        ),
        (
            10.4,
            vec![vec![
                [0.0, 0.0],
                [3.4, 0.0],
                [3.4, 5.0],
                [6.4, 0.0],
                [10.2, 0.0],
                [6.6, 6.6],
                [10.4, 14.0],
                [6.5, 14.0],
                [4.1, 9.2],
                [3.4, 10.2],
                [3.4, 14.0],
                [0.0, 14.0],
            ]],
        ),
        (
            9.4,
            vec![vec![
                [0.0, 0.0],
                [9.0, 0.0],
                [9.0, 3.4],
                [3.4, 3.4],
                [3.4, 5.4],
                [8.0, 5.4],
                [8.0, 8.6],
                [3.4, 8.6],
                [3.4, 10.6],
                [9.4, 10.6],
                [9.4, 14.0],
                [0.0, 14.0],
            ]],
        ),
        (
            10.0,
            vec![vec![
                [0.0, 0.0],
                [3.4, 0.0],
                [6.6, 7.0],
                [6.6, 0.0],
                [10.0, 0.0],
                [10.0, 14.0],
                [6.8, 14.0],
                [3.4, 6.8],
                [3.4, 14.0],
                [0.0, 14.0],
            ]],
        ),
        (4.6, bang),
    ]
}

fn taken(mut s: Shape, t: f32, chosen: bool, w: f32) -> Shape {
    let red = if chosen { black() } else { red() };
    // Each scrap: where its middle is along the slot, how wide and tall, how far up, its turn, its colors.
    let scraps: [(f32, f32, f32, f32, f32, Paint, Paint); 6] = [
        (0.075, 27.0, 20.0, 0.2, -0.07, paper(), black()),
        (0.255, 24.0, 18.5, -0.8, 0.06, red, paper()),
        (0.430, 26.0, 20.0, 0.9, -0.05, paper(), if chosen { black() } else { red }),
        (0.605, 23.0, 18.0, -1.0, 0.08, red, paper()),
        (0.775, 26.0, 20.5, 0.3, -0.06, paper(), black()),
        (0.925, 16.0, 21.0, -0.4, 0.10, red, paper()),
    ];
    for (k, ((at, wide, tall, up, turn, ground, ink), (across, outlines))) in scraps.into_iter().zip(letters()).enumerate() {
        let since = t - 0.07 * k as f32;
        if since < 0.0 {
            continue;
        }
        let size = slam(since, 2.0);
        let c = [at * w, BLOCK / 2.0 + up];
        let lean = 2.0 - (k % 3) as f32;
        let cut = vec![
            [c[0] - wide / 2.0 + lean, c[1] - tall / 2.0],
            [c[0] + wide / 2.0 + 1.0, c[1] - tall / 2.0 + 0.8],
            [c[0] + wide / 2.0 - lean, c[1] + tall / 2.0],
            [c[0] - wide / 2.0 - 1.0, c[1] + tall / 2.0 - 0.9],
        ];
        let place = |q: &[[f32; 2]]| scaled(&turned(q, turn, c[0], c[1]), size, c);
        s = put(s, &place(&inflate(&cut, if chosen { 0.6 } else { 1.3 })), black());
        s = put(s, &place(&cut), ground);
        let (sx, sy) = ((wide - 7.5) / 10.0 * if k == 5 { 1.6 } else { 1.0 }, (tall - 5.0) / 14.0);
        let letter: Vec<Points> = outlines
            .iter()
            .map(|q| place(&q.iter().map(|p| [c[0] + (p[0] - across / 2.0) * sx, c[1] + (p[1] - 7.0) * sy]).collect::<Points>()))
            .collect();
        s = holed(s, &letter, ink);
    }
    s
}

// 2: cut in two.

fn slashed(mut s: Shape, t: f32, chosen: bool, b: f32) -> Shape {
    let (top, h) = ((BLOCK - 12.0) / 2.0, 12.0);
    // Its foot stands in, so the half that slips left stays in its cell.
    let track: Points = vec![[4.5, top], [b + 5.0, top], [b + 0.5, top + h], [-3.0, top + h]];
    let fill = if chosen { black() } else { red() };
    let flown = (t / 0.12).min(1.0);
    // The halves slip apart once the blade is through.
    let apart = if t < 0.12 { 0.0 } else { 1.0 + 0.5 * (1.0 - ease((t - 0.12) / 0.2)) * f32::from(u8::from(t < 0.32)) };
    let x = b * 0.56;
    let far = 400.0;
    // The cut's line leans, wider than the bar's ends do.
    let (up, down) = ([x + 13.0, -6.0], [x - 13.0, BLOCK + 6.0]);
    let left = [up, down, [-far, BLOCK + 6.0], [-far, -6.0]];
    let right = [up, [far, -6.0], [far, BLOCK + 6.0], down];
    let shown = [[-far, -far], [flown * (b + 30.0) - 9.0, -far], [flown * (b + 30.0) - 9.0, far], [-far, far]];
    for (side, dx, dy) in [(left, -4.0, 2.2), (right, 1.6, -2.2)] {
        let half = clip_convex(&clip_convex(&track, &side), &shown);
        let half = moved(&half, dx * apart, dy * apart);
        s = put(s, &moved(&half, 2.2, 2.4), paper());
        s = put(s, &half, fill);
    }
    // The blade: a long sliver of paper, left in the cut.
    if t >= 0.06 {
        let long = ease((t - 0.06) / 0.1);
        let c = [x + 0.6, BLOCK / 2.0];
        let blade = [[x + 16.5, -6.5], [x + 1.9, 9.6], [x - 15.0, BLOCK + 6.0], [x - 1.0, 7.4]];
        let blade: Points = blade.iter().map(|p| [c[0] + (p[0] - c[0]) * long, c[1] + (p[1] - c[1]) * long]).collect();
        s = put(s, &inflate(&blade, 0.9), if chosen { red() } else { black() });
        s = put(s, &blade, paper());
    }
    s
}

// 3: the bar shut to its line.

fn line(mut s: Shape, t: f32, chosen: bool, b: f32) -> Shape {
    let y = BLOCK / 2.0;
    let k = ease((t - SHUT * 0.6) / 0.1);
    if k <= 0.0 {
        return s;
    }
    s = put(s, &[[-6.0, y + 1.8], [-3.0, y - 0.4], [b - 4.0, y - 0.6], [b - 4.0, y + 0.6]], paper().alpha(k));
    let on = t - SHUT - 0.06;
    if on > 0.0 {
        let c = [b - 3.0, y];
        let star = five(c, 7.0 * slam(on, 2.4), -0.2 + 2.0 * (1.0 - ease(on / 0.2)));
        s = put(s, &inflate(&star, 1.8), if chosen { red() } else { black() });
        s = put(s, &star, if chosen { black() } else { red() });
    }
    s
}

// 4: a shooting star, landed where the number was.

const FLIGHT: f32 = 0.2;

fn star(mut s: Shape, t: f32, chosen: bool, w: f32) -> Shape {
    let red = if chosen { black() } else { red() };
    let y = BLOCK / 2.0;
    let k = ease(t / FLIGHT);
    let c = [(w - 17.0) * k, y];
    // Its tail, thin where it came from.
    let tail = |from: f32, y0: f32, a: f32, z: f32| vec![[from.min(c[0]), y0], [c[0], y + a], [c[0], y + z]];
    s = put(s, &tail(-7.0, y + 5.0, -6.0, 5.5), red);
    s = put(s, &tail(10.0, y + 7.2, 6.4, 8.8), paper());
    s = put(s, &tail(34.0, y - 1.8, -9.0, -7.2), paper());
    // Cuts across it, closer toward its thin end.
    let ground = if chosen { super::red() } else { black() };
    for x in [14.0, 24.0, 37.0, 54.0].into_iter().filter(|x| *x < c[0] - 14.0) {
        s = put(s, &[[x + 6.0, y - 7.0], [x + 8.6, y - 7.0], [x + 2.2, y + 5.9], [x - 0.4, y + 5.9]], ground);
    }
    let landed = t - FLIGHT;
    let size = if landed < 0.0 { 0.8 } else { slam(landed, 1.55) };
    let a = -0.22 - 4.0 * (1.0 - ease(t / (FLIGHT + 0.1)));
    s = put(s, &inflate(&five(c, 14.6 * size, a), 1.8), ground);
    s = put(s, &five(c, 14.6 * size, a), paper());
    s = put(s, &five(c, 10.0 * size, a), black());
    s = put(s, &five(c, 6.8 * size, a), if chosen { super::red() } else { red });
    s
}

// 5: a calling card, stamped with the mask.

/// The app icon's mask, on its 1024 grid, and its eyes.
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

fn card(mut s: Shape, t: f32, chosen: bool, w: f32) -> Shape {
    let y = BLOCK / 2.0;
    let open = ease((t - SHUT) / 0.1);
    if open <= 0.0 {
        return s;
    }
    let stamped = t - SHUT - 0.1;
    // It gives under the stamp.
    let dip = if (0.06..0.2).contains(&stamped) { 1.6 * (1.0 - (stamped - 0.06) / 0.14) } else { 0.0 };
    let flat = |q: &[[f32; 2]]| -> Points { q.iter().map(|p| [p[0], y + (p[1] - y) * open + dip]).collect() };
    let cut: Points = vec![[1.0, 0.4], [w - 0.5, -1.2], [w - 5.0, BLOCK + 0.6], [-4.0, BLOCK + 0.2]];
    let (ground, dots) = if chosen { (black(), super::red()) } else { (red(), black()) };
    s = put(s, &flat(&inflate(&cut, 1.8)), paper());
    s = put(s, &flat(&cut), ground);
    let within = inflate(&cut, -0.4);
    for j in 0..5 {
        for i in 0..34 {
            let p = [w * 0.62 - i as f32 * 4.0 - if j % 2 == 0 { 0.0 } else { 2.0 }, 2.1 + j as f32 * 3.2];
            let r = 0.25 + 1.75 * (1.0 - (p[0] + 8.0) / (w * 0.62 + 8.0));
            if inside(&within, p) && inside(&within, [p[0] - r, p[1]]) {
                s = s.fill(flat(&circle(p[0], p[1], r)), dots);
            }
        }
    }
    if stamped > 0.0 {
        let c = [45.0, y + 0.6];
        let k = 0.072 * slam(stamped, 2.6);
        let set = |q: &[[f32; 2]]| -> Points {
            let q: Points = q.iter().map(|p| [c[0] + (p[0] - 514.0) * k, c[1] + dip + (p[1] - 430.0) * k * 1.25]).collect();
            turned(&q, -0.13, c[0], c[1])
        };
        s = put(s, &inflate(&set(&MASK), 2.0), paper());
        s = put(s, &set(&MASK), black());
        s = EYES.iter().fold(s, |s, eye| put(s, &set(eye), paper()));
    }
    s
}
