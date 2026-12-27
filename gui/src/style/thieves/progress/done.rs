//! Round 3 of a bar of Done's own (#1012): prototypes, picked by `PHANTOM_DONE_BAR` (`1a` to `5b`; round 3's are `1c` to `1g`) in a debug build;
//! none is today's, the Downloading bar full and still. `all` gives torrents 11, 13 to 21 those of `BOARD`. Throwaway.
//!
//! 1 is drawn over the bar's slot in ransom letters. 3 and 5 are marks on the bar's own track, which changes with the
//! shutter every status has; the mark then lands once.

use rune::{Color as Paint, El, FillRule, Path, Shape, canvas_with, el};

use super::super::palette::{black, paper, red};
use super::super::shapes::{inflate, moved, turned};
use super::{BAR, BLOCK, Drawing, FIRST, GAP, PAD, SHUTTER, SLANT, face};
use crate::ui::{Ground, Ui};

type Points = Vec<[f32; 2]>;

const OPTIONS: [&str; 12] = ["1a", "1b", "1c", "1d", "1e", "1f", "1g", "3a", "3b", "3c", "5a", "5b"];
const BOARD: [&str; 6] = ["1b", "1c", "1d", "1e", "1f", "1g"];

/// Which one `key`'s row shows: `None` for today's.
fn option(key: &str) -> Option<&'static str> {
    static PICKED: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| std::env::var("PHANTOM_DONE_BAR").unwrap_or_default());
    if !cfg!(debug_assertions) {
        return None;
    }
    match PICKED.as_str() {
        "all" => key.parse::<usize>().ok().and_then(|id| id.checked_sub(11)).filter(|n| n % 2 == 0).and_then(|n| BOARD.get(n / 2).copied()),
        one => OPTIONS.into_iter().find(|o| *o == one),
    }
}

/// How long each takes to come, in seconds.
fn length(option: &str) -> f64 {
    if option.starts_with('1') && option != "1f" { 0.5 } else { SHUTTER + 0.16 }
}

/// When a bar became Done, and what it showed before.
#[derive(Default)]
struct Came {
    last: Option<(Drawing, bool)>,
    from: Option<(Drawing, f64)>,
}

/// What a Done row (`done`) draws: which option, what it had before while it's still changing, and the seconds since.
pub struct Now {
    option: &'static str,
    going: Option<Drawing>,
    t: f32,
}

pub fn now(ui: &Ui, key: &str, done: bool, new: Drawing) -> Option<Now> {
    let option = option(key)?;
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
    Some(Now { option, going: going.map(|g| g.0), t: going.map_or(99.0, |g| g.1) })
}

impl Now {
    /// The whole slot, where the option covers more than the track. `old` draws the bar and the box it had.
    pub fn slot(&self, ui: &Ui, new: Drawing, old: impl Fn(Drawing) -> El) -> Option<El> {
        let whole = match self.option {
            "1a" => true,
            "1b" | "1c" | "1d" | "1e" | "1g" => false,
            _ => return None,
        };
        let (option, t, chosen) = (self.option, self.t, ui.ground() == Ground::Chosen);
        let boxed = (rune::text::measure("100%", &[], face(), None).0 + 2.0 * PAD + SLANT).ceil();
        let drawn = canvas_with(move |[w, _], _| match option {
            "1a" => over(t, chosen, w, true),
            "1b" => over(t, chosen, w - boxed - GAP, false),
            _ => calm(option, t, chosen, w - boxed - GAP),
        })
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert()
        .a11y_hidden();
        let mut slot = el().key("done-bar").w_full().h(BLOCK).instant_changes();
        // What was there goes as each scrap covers its part.
        if let Some(was) = self.going {
            let (room, ends) = (6.0, 16.0);
            let from = match option {
                "1a" => ((t - 0.08) / 0.07).max(0.0) * 29.0,
                // Bare letters cover nothing: the old bar goes ahead of them.
                "1g" => (t / 0.07 + 1.2) * 17.0,
                _ => ((t - 0.08) / 0.07).max(0.0) * 18.0,
            };
            let left = from - ends;
            let window = el().pin(Some(left), Some(-room), Some(-ends), None).h(BLOCK + 2.0 * room).clip_rounded(0.0);
            slot = slot.child(window.child(old(was).pin(Some(-left), Some(room), Some(ends), None).h(BLOCK)));
        }
        if !whole {
            slot = slot.child(super::block(ui, new).pin(None, Some(0.0), Some(0.0), None));
        }
        Some(slot.child(drawn))
    }

    /// The bar alone, as Paused's and Fetching's are: the black track on its shadow, and one mark on it.
    pub fn bar(&self) -> El {
        let (option, t) = (self.option, self.t);
        canvas_with(move |[w, _], _| mark(option, t, w)).inert()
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

// 1: OVER!, cut out letter by letter.

/// The letters, cut by hand on a box 10 wide and 14 tall: outlines, holes among them.
fn letters() -> [(f32, Vec<Points>); 5] {
    [
        (
            10.0,
            vec![
                vec![[2.8, 0.0], [7.4, 0.2], [10.0, 3.0], [10.0, 11.0], [7.2, 14.0], [2.6, 14.0], [0.0, 11.2], [0.0, 2.8]],
                vec![[4.0, 3.0], [6.1, 3.0], [7.0, 4.2], [7.0, 9.9], [6.0, 11.0], [3.9, 11.0], [3.0, 9.8], [3.0, 4.1]],
            ],
        ),
        (10.4, vec![vec![[0.0, 0.0], [3.6, 0.0], [5.3, 8.2], [6.9, 0.0], [10.4, 0.0], [7.2, 14.0], [3.3, 14.0]]]),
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
            10.2,
            vec![
                vec![[0.0, 0.0], [7.4, 0.0], [9.7, 2.0], [9.7, 7.2], [7.7, 9.2], [3.4, 9.2], [3.4, 14.0], [0.0, 14.0]],
                vec![[3.4, 3.1], [5.8, 3.1], [6.4, 3.7], [6.4, 5.5], [5.8, 6.2], [3.4, 6.2]],
            ],
        ),
        (4.6, vec![vec![[0.2, 0.0], [4.6, 0.0], [3.7, 9.0], [1.1, 9.0]], vec![[1.0, 10.6], [3.9, 10.6], [3.7, 14.0], [0.8, 14.0]]]),
    ]
}

/// The scraps over `w` points: `whole` as large as the row lets them, else no wider than the bar.
fn over(t: f32, chosen: bool, w: f32, whole: bool) -> Shape {
    let red = if chosen { black() } else { red() };
    let third = if chosen { black() } else { red };
    // Each scrap: where its middle is along the slot, how wide (a part of it) and tall, how far up, its turn, its colors.
    let scraps: [(f32, f32, f32, f32, f32, Paint, Paint); 5] = if whole {
        [
            (0.095, 0.208, 20.0, 0.2, -0.06, paper(), black()),
            (0.310, 0.206, 18.5, -0.8, 0.05, red, paper()),
            (0.522, 0.206, 20.0, 0.8, -0.05, paper(), third),
            (0.734, 0.206, 18.5, -0.8, 0.06, red, paper()),
            (0.918, 0.130, 21.0, 0.0, -0.07, paper(), black()),
        ]
    } else {
        [
            (0.1035, 0.205, 17.5, 0.2, -0.05, paper(), black()),
            (0.316, 0.205, 16.5, -0.5, 0.04, red, paper()),
            (0.5285, 0.205, 17.5, 0.5, -0.04, paper(), third),
            (0.741, 0.205, 16.5, -0.5, 0.05, red, paper()),
            (0.923, 0.140, 18.0, 0.0, -0.05, paper(), black()),
        ]
    };
    let edge = if whole { 3.6 } else { 2.0 };
    let mut s = Shape::new();
    for (k, ((at, wide, tall, up, turn, ground, ink), (across, outlines))) in scraps.into_iter().zip(letters()).enumerate() {
        let since = t - 0.07 * k as f32;
        if since < 0.0 {
            continue;
        }
        // The small ones reach as far as the slanted track does.
        let (from, span) = if whole { (0.0, w) } else { (-5.0, w + 9.0) };
        let wide = wide * span;
        let size = slam(since, if whole { 1.9 } else { 1.6 });
        let c = [from + at * span, BLOCK / 2.0 + up];
        let lean = 1.6 - (k % 3) as f32 * 0.8;
        let cut = vec![
            [c[0] - wide / 2.0 + lean, c[1] - tall / 2.0],
            [c[0] + wide / 2.0 + 0.8, c[1] - tall / 2.0 + 0.7],
            [c[0] + wide / 2.0 - lean, c[1] + tall / 2.0],
            [c[0] - wide / 2.0 - 0.8, c[1] + tall / 2.0 - 0.7],
        ];
        let place = |q: &[[f32; 2]]| scaled(&turned(q, turn, c[0], c[1]), size, c);
        s = put(s, &place(&inflate(&cut, if chosen { 0.6 } else { 1.1 })), black());
        s = put(s, &place(&cut), ground);
        let bang = k == 4;
        let sx = if bang { (wide - 2.0 * edge) / 6.6 } else { (wide - 2.0 * edge) / 10.4 };
        let sy = (tall - if whole { 5.0 } else { 4.2 }) / 14.0;
        let letter: Vec<Points> = outlines
            .iter()
            .map(|q| place(&q.iter().map(|p| [c[0] + (p[0] - across / 2.0) * sx, c[1] + (p[1] - 7.0) * sy]).collect::<Points>()))
            .collect();
        s = holed(s, &letter, ink);
        // R's leg on its own: with it the outline is too hollow to fill cleanly.
        if k == 3 {
            let leg = [[4.4, 8.6], [8.0, 8.6], [10.4, 14.0], [6.7, 14.0]];
            s = put(s, &place(&leg.map(|p| [c[0] + (p[0] - across / 2.0) * sx, c[1] + (p[1] - 7.0) * sy])), ink);
        }
    }
    s
}

// Round 3: 1b's word in calmer colours, its letters a touch larger and clear of each other.

/// Each letter's middle and width, as parts of the room, its turn and how far up. None overlaps.
const PLACES: [(f32, f32, f32, f32); 5] = [
    (0.1075, 0.215, -0.035, 0.2),
    (0.335, 0.215, 0.03, -0.3),
    (0.5525, 0.195, -0.03, 0.3),
    (0.7675, 0.210, 0.035, -0.3),
    (0.9425, 0.115, -0.03, 0.0),
];

/// A letter's card (its ground, its edge), if it has one, and its ink.
type Look = (Option<(Paint, Paint)>, Paint);

fn look(option: &str, k: usize, chosen: bool) -> Look {
    let light = (Some((paper(), paper())), black());
    let dark = (Some((black(), paper())), paper());
    match option {
        "1c" if k % 2 == 0 => light,
        "1e" if k == 4 && !chosen => (Some((red(), paper())), paper()),
        "1c" | "1d" | "1e" => dark,
        // As the list's names are set: bare letters, one of them inverted.
        "1g" if k == 2 => (Some((paper(), paper())), if chosen { red() } else { black() }),
        _ => (None, paper()),
    }
}

/// Letter `k` of the word around `c`, `size` wide and tall, as `place` moves it.
fn letter(mut s: Shape, k: usize, c: [f32; 2], size: [f32; 2], ink: Paint, place: impl Fn(&[[f32; 2]]) -> Points) -> Shape {
    let (across, outlines) = letters()[k].clone();
    let set = |q: &[[f32; 2]]| {
        place(&q.iter().map(|p| [c[0] + (p[0] / across - 0.5) * size[0], c[1] + (p[1] / 14.0 - 0.5) * size[1]]).collect::<Points>())
    };
    s = holed(s, &outlines.iter().map(|q| set(q)).collect::<Vec<_>>(), ink);
    // R's leg on its own: with it the outline is too hollow to fill cleanly.
    if k == 3 { put(s, &set(&[[4.4, 8.6], [8.0, 8.6], [10.4, 14.0], [6.7, 14.0]]), ink) } else { s }
}

fn calm(option: &str, t: f32, chosen: bool, w: f32) -> Shape {
    let mut s = Shape::new();
    for (k, (at, wide, turn, up)) in PLACES.into_iter().enumerate() {
        let since = t - 0.07 * k as f32;
        if since < 0.0 {
            continue;
        }
        let (size, wide) = (slam(since, 1.35), wide * (w + 9.0));
        let c = [-5.0 + at * (w + 9.0), BLOCK / 2.0 + up];
        let place = |q: &[[f32; 2]]| scaled(&turned(q, turn, c[0], c[1]), size, c);
        let (card, ink) = look(option, k, chosen);
        let tall = 18.4;
        if let Some((ground, edge)) = card {
            let lean = 0.7 - (k % 3) as f32 * 0.5;
            let (x, y) = (wide / 2.0, tall / 2.0);
            let cut = [[c[0] - x + lean, c[1] - y], [c[0] + x, c[1] - y + 0.5], [c[0] + x - lean, c[1] + y], [c[0] - x, c[1] + y - 0.5]];
            s = put(s, &place(&cut), edge);
            if ground != edge {
                s = put(s, &place(&inflate(&cut, -0.75)), ground);
            }
        }
        // An edge needs room between it and the letter.
        let edged = card.is_some_and(|(ground, edge)| ground != edge);
        let margin = if edged {
            2.6
        } else if card.is_some() {
            2.1
        } else {
            1.0
        };
        s = letter(s, k, c, [wide - 2.0 * margin, tall - if edged { 5.4 } else { 4.4 }], ink, place);
    }
    s
}

/// The word flat on the bar's own track.
fn on_track(mut s: Shape, t: f32, w: f32) -> Shape {
    for (k, (at, wide, turn, _)) in PLACES.into_iter().enumerate() {
        let since = t - 0.18 - 0.025 * k as f32;
        if since < 0.0 {
            continue;
        }
        let (size, room) = (slam(since, 1.35), w - 3.0);
        let c = [0.5 + at * room, BAR / 2.0];
        let place = |q: &[[f32; 2]]| scaled(&turned(q, turn, c[0], c[1]), size, c);
        s = letter(s, k, c, [wide * room - 1.8, 9.4], paper(), place);
    }
    s
}
// 3 and 5: one mark on the bar's own track.

/// The app icon's mask, on its 1024 grid, and its eyes, a little larger than there.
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
const EYES: [[[f32; 2]; 3]; 2] = [[[312.0, 408.0], [474.0, 436.0], [420.0, 484.0]], [[716.0, 408.0], [554.0, 436.0], [608.0, 484.0]]];

fn mask(s: Shape, c: [f32; 2], tall: f32, size: f32, ink: Paint, eyes: Paint) -> Shape {
    let up = tall / 163.0 * size;
    let set = |q: &[[f32; 2]]| -> Points { q.iter().map(|p| [c[0] + (p[0] - 514.0) * up * 0.86, c[1] + (p[1] - 425.5) * up]).collect() };
    let s = put(s, &set(&MASK), ink);
    EYES.iter().fold(s, |s, eye| put(s, &set(eye), eyes))
}

fn mark(option: &str, t: f32, w: f32) -> Shape {
    let (h, y) = (BAR, BAR / 2.0);
    let track = [[0.5, 0.0], [w + 5.0, 0.0], [w + 0.5, h], [-9.0, h]];
    let mut s = put(put(Shape::new(), &moved(&track, 2.5, 2.5), paper()), &track, black());
    // The line comes with the shutter's opening, then the mark settles once.
    let drawn = ease((t - 0.18) / 0.16);
    let on = t - 0.28;
    let settle = 1.0 + 0.35 * (1.0 - ease(on / 0.16));
    // A line from `a` to `b`, `thick`, its ends as slanted as the track's.
    let line = |a: f32, b: f32, thick: f32| -> Points {
        let (k, z) = (0.6 * thick / 2.0, thick / 2.0);
        vec![[a + k, y - z], [b + k, y - z], [b - k, y + z], [a - k, y + z]]
    };
    let to = |a: f32, b: f32| a + (b - a) * drawn;
    match option {
        "1f" => s = on_track(s, t, w),
        "3a" | "3b" => {
            let c = [w - 5.5, y + 0.4];
            let (a, b) = (1.5, w - 14.5);
            if drawn > 0.0 {
                s = put(s, &line(a, to(a, b), 2.0), paper());
            }
            if on > 0.0 {
                s = put(s, &five(c, 5.9 * settle, 0.0), if option == "3a" { red() } else { paper() });
            }
        }
        "3c" => {
            let c = [w / 2.0 - 1.0, y + 0.4];
            if drawn > 0.0 {
                s = put(s, &line(to(c[0] - 9.0, 1.5), c[0] - 9.0, 2.0), paper());
                s = put(s, &line(c[0] + 9.0, to(c[0] + 9.0, w - 3.5), 2.0), paper());
            }
            if on > 0.0 {
                s = put(s, &five(c, 5.9 * settle, 0.0), paper());
            }
        }
        "5a" | "5b" if on > 0.0 => {
            s = mask(s, [w / 2.0 - 1.0, y], 9.6, settle, if option == "5a" { paper() } else { red() }, black());
        }
        _ => {}
    }
    s
}
