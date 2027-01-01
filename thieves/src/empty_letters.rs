//! The empty list as a calling card: what there is to say cut letter by letter out of other papers and slapped on a red slash
//! across the whole sheet, as large as the sheet takes, with the hint on a slip of paper over its foot.
//!
//! The slash says the state too. Nothing yet: whole. On its way: only its outline. Lost: torn in two, and the letters slipped.
//! Outdated: under a second one, in paper.

use rune::{Color, El, Family, Shape, TextStyle, canvas, el, row, text};

use super::coming::{coming, slam};
use super::fonts;
use super::palette::Palette;
use super::shapes::{inflate, key_seed, moved, noise, turned};
use kit::{Ground, Nothing, NothingData, Ui};

/// How far the slash climbs to the right, as an angle.
const CLIMBS: f32 = -0.075;
/// The faces of the letters: family, weight, and how tall its capitals are, of its size.
const FACES: [(&str, f32, f32); 3] = [(fonts::GEOMETRIC, 800.0, 0.70), (fonts::SERIF, 900.0, 0.72), (fonts::ROUNDED, 800.0, 0.72)];
/// How far in from the area's top and foot the sheet is whole.
const WHOLE: [f32; 2] = [4.5, 2.0];

/// How tall the hint's slip is, about, and what's between it and the slash.
const SLIP: f32 = 56.0;

/// A letter on its paper.
struct Letter {
    c: char,
    font: TextStyle,
    /// Its paper's size, and its place and turn on the line.
    size: [f32; 2],
    at: [f32; 2],
    turn: f32,
    seed: u32,
    first: bool,
}

/// `line` with capitals about `cap` tall, and how wide it is.
fn letters(line: &str, cap: f32, seed: u32) -> (Vec<Letter>, f32) {
    let mut x = 0.0;
    let mut out = Vec::new();
    let mut starts = true;
    for (i, c) in line.to_uppercase().chars().enumerate() {
        if c == ' ' {
            (x, starts) = (x + cap * 0.55, true);
            continue;
        }
        let seed = seed.wrapping_add(i as u32 * 131);
        let r = |k: u32| noise(seed.wrapping_add(k));
        let (family, weight, ratio) = FACES[if starts { 1 } else { (r(1) * 3.0) as usize % 3 }];
        // The first letter of a word is the largest.
        let tall = cap * if starts { 1.24 } else { 0.84 + 0.26 * r(2) };
        let font = TextStyle::new(tall / ratio, weight).family(Family::Named(family)).lh(tall * 1.28);
        let wide = rune::text::advance(&c.to_string(), font);
        let small = ".…'’".contains(c);
        let size = [wide + cap * if small { 0.12 } else { 0.26 }, tall * 1.28];
        let turn = (r(3) - 0.5) * 0.17;
        out.push(Letter { c, font, size, at: [x, (r(4) - 0.5) * cap * 0.16], turn, seed, first: starts });
        x += size[0] + cap * 0.045;
        starts = false;
    }
    (out, x)
}

/// The words on as many lines as make the letters largest in `w` by `h`, and how tall their capitals are then.
fn set(words: &str, w: f32, h: f32) -> (Vec<String>, f32) {
    let all: Vec<&str> = words.split(' ').collect();
    let fits = |lines: &[String]| {
        let wide = lines.iter().map(|line| letters(line, 100.0, key_seed(line)).1).fold(1.0, f32::max);
        (w / wide * 100.0).min(h / (1.5 * lines.len() as f32))
    };
    (1..=all.len().min(3))
        .map(|n| {
            // Each line as long as the others, about.
            let total: usize = words.chars().count();
            let mut lines = vec![String::new()];
            for word in &all {
                let full = lines.len() == n;
                let last = lines.last_mut().expect("a line");
                if !last.is_empty() && last.chars().count() + word.chars().count() / 2 >= total.div_ceil(n) && !full {
                    lines.push((*word).to_owned());
                } else {
                    let space = if last.is_empty() { "" } else { " " };
                    last.push_str(&format!("{space}{word}"));
                }
            }
            let cap = fits(&lines);
            (lines, cap)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .expect("there's a word")
}

pub fn draw(pal: Palette, ui: &Ui, d: &NothingData) -> Option<El> {
    let come = coming(ui, d.key, d.shown, key_seed(d.title))?;
    let [w, h] = d.room;
    let small = h < 300.0;
    let under = if small { 62.0 } else { (h * 0.24).clamp(84.0, 150.0) };
    let room = [w * 0.88, (h - under - if small { 14.0 } else { h * 0.10 }).min(w * 0.42)];
    let (lines, cap) = set(d.title, room[0], room[1]);
    let cap = cap.min((h * 0.24).max(110.0));
    // All of them have landed by then, however many there are.
    let beat = (0.19 / d.title.chars().count() as f32).min(0.018);
    let step = cap * 1.46;
    let tall = step * lines.len() as f32;
    let half = tall.max(cap * 1.9) * 0.60;
    // The slash with the slip under it, in the middle of the sheet.
    let middle = [w / 2.0, if small { (h - under) / 2.0 + 2.0 } else { (h - SLIP) / 2.0 }];

    let mut all = vec![slash(pal, &come, d.what, [w, h], middle[1], half)];
    let mut n = 0;
    for (k, line) in lines.iter().enumerate() {
        let (letters, wide) = letters(line, cap, key_seed(line));
        // The lines aren't under each other's middle: one hangs out to the left, the next to the right.
        let out = if lines.len() > 1 { (w * 0.03).min(room[0] - wide).max(0.0) * if k % 2 == 0 { -1.0 } else { 1.0 } } else { 0.0 };
        let left = middle[0] - wide / 2.0 + out;
        let y = middle[1] - tall / 2.0 + step * (k as f32 + 0.5);
        for letter in letters {
            let at = [left + letter.at[0], 0.0];
            let climbs = (at[0] + letter.size[0] / 2.0 - w / 2.0) * CLIMBS;
            let slips = if d.what == Nothing::Lost { (noise(letter.seed + 9) - 0.35) * cap * 0.36 } else { 0.0 };
            let lies = [at[0], y + climbs + letter.at[1] + slips - letter.size[1] / 2.0];
            let (from, far) = (0.05 + beat * n as f32, w * 0.9);
            let by = come.live(move |t| [(1.0 - slam(t, from, 0.2, 1.1)) * far, (1.0 - slam(t, from, 0.2, 1.1)) * far * CLIMBS]);
            all.push(paper(pal, &letter, n, cap).absolute(lies[0], lies[1]).live_offset(&by));
            n += 1;
        }
    }

    // The hint, on paper, over the slash's foot; what to press beside it.
    let slip = ui.on(Ground::Slip);
    let [px, py] = if small { [16.0, 7.0] } else { [22.0, 11.0] };
    let most = (w * 0.86 - 2.0 * px - if d.action.is_some() { 150.0 } else { 0.0 }).min(470.0);
    let hint = row().px(px).py(py).child((d.hint)(&slip, most));
    let plate = rune::canvas_with(move |[w, h], _| {
        let q = [[2.0, 3.0], [w + 5.0, -2.0], [w - 4.0, h - 1.0], [-5.0, h + 2.0]];
        Shape::new().fill(moved(&q, 4.0, 4.0), pal.black).fill(inflate(&q, 1.6), pal.black).fill(q.to_vec(), pal.paper)
    });
    let plate = plate.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).paint_order(-1).inert();
    let by = come.live(move |t| [0.0, (1.0 - slam(t, 0.14, 0.24, 1.4)) * (under + 40.0)]);
    let foot = row().w_full().justify_center().center_y().gap(ui.spacing().s7).child(hint.child(plate)).children(d.action.clone());
    let foot = if small {
        foot.pin(Some(0.0), None, Some(0.0), Some(12.0))
    } else {
        foot.pin(Some(0.0), Some((middle[1] + half + 6.0).min(h - SLIP - 8.0)), Some(0.0), None)
    };
    let foot = foot.live_offset(&by).paint_order(2);

    let sheet = el().pin(Some(-4.0), Some(WHOLE[0]), Some(-4.0), Some(WHOLE[1])).clip_rounded(0.0);
    let inner = el().size(w, h).absolute(4.0, -WHOLE[0]).children(all).child(foot);
    Some(sheet.child(inner))
}

/// A letter on its paper, black, off-white or red in turn.
fn paper(pal: Palette, l: &Letter, n: usize, cap: f32) -> El {
    let (ground, ink): (Color, Color) = match (l.first, n % 4) {
        (true, _) => (pal.paper, pal.black),
        (_, 0) | (_, 2) => (pal.black, pal.paper),
        (_, 1) => (pal.paper, pal.black),
        _ => (pal.black, pal.primary_on_black),
    };
    let [w, h] = l.size;
    let r = |k: u32| (noise(l.seed.wrapping_mul(7).wrapping_add(k)) - 0.5) * cap * 0.13;
    let q = [[r(1), r(2)], [w + r(3), r(4)], [w + r(5), h + r(6)], [r(7), h + r(8)]];
    let (rim, falls) = ((cap * 0.028).clamp(1.4, 3.6), cap * 0.055);
    let edge = if ground == pal.black { pal.paper } else { pal.black };
    let shape = Shape::new().fill(moved(&inflate(&q, rim), falls, falls), pal.black).fill(inflate(&q, rim), edge).fill(q.to_vec(), ground);
    let drawing = canvas(shape).size(w, h).absolute(0.0, 0.0).inert();
    let letter = row().size(w, h).center().child(text(l.c.to_string()).font(l.font).color(ink));
    el().size(w, h).rotate(l.turn).child(drawing).child(letter).instant_changes()
}

/// The slash behind them, across the sheet, `half` high either way of `y`.
fn slash(pal: Palette, come: &super::coming::Coming, what: Nothing, [w, h]: [f32; 2], y: f32, half: f32) -> El {
    let past = half + 40.0;
    let line = |x: f32, off: f32| [x, y + off + (x - w / 2.0) * CLIMBS];
    // Narrow on the left and broad on the right, as one thrown.
    let band = |from: f32, to: f32, grow: f32| {
        let high = |x: f32| half * (0.70 + 0.42 * x / w) + grow;
        vec![
            line(from + half * 0.5, -high(from)),
            line(to + half * 0.4, -high(to)),
            line(to - half * 0.4, high(to)),
            line(from - half * 0.5, high(from)),
        ]
    };
    let edge = 4.0;
    let shape = match what {
        Nothing::Waiting => {
            let q = band(-past, w + past, 0.0);
            Shape::new().fill(q.clone(), pal.primary).fill(inflate(&q, -5.0), pal.black)
        }
        Nothing::Lost => {
            let (left, right) = (band(-past, w * 0.47, 0.0), band(w * 0.47 + half * 0.5, w + past, 0.0));
            // Broken where it's torn, and each half turned its own way.
            let left = turned(&left, 0.035, 0.0, y);
            let right = moved(&turned(&right, -0.045, w, y), half * 0.34, 0.0);
            [left, right].iter().fold(Shape::new(), |shape, q| shape.fill(inflate(q, edge), pal.paper).fill(q.clone(), pal.primary))
        }
        Nothing::Outdated => {
            let under = turned(&band(-past, w + past, 0.0), 0.10, w / 2.0, y);
            let q = band(-past, w + past, 0.0);
            Shape::new().fill(under, pal.paper).fill(inflate(&q, 7.0), pal.black).fill(q, pal.primary)
        }
        Nothing::Empty => {
            let q = band(-past, w + past, 0.0);
            Shape::new().fill(moved(&inflate(&q, edge), 0.0, 9.0), pal.primary_deep).fill(inflate(&q, edge), pal.paper).fill(q, pal.primary)
        }
    };
    let by = come.live(move |t| {
        let to = 1.0 - slam(t, 0.0, 0.18, 0.0);
        [-to * (w + 2.0 * past), -to * (w + 2.0 * past) * CLIMBS]
    });
    canvas(shape).size(w, h).absolute(0.0, 0.0).inert().live_offset(&by).paint_order(-1)
}
