//! Text round 2 (#1012): direction 1 with what the user picked from 2 and 3, in two amounts of
//! ransom lettering. `P5_SET=a`: titles, headings, setting names and every name. `P5_SET=b`:
//! titles and headings only, names in Jost Heavy. `P5_SCENE` as in [`super::text_r1`], plus
//! `lists` (the main window, narrow, with names that stress the lettering) and `pair` (Settings'
//! icon pair both ways); `P5_PAIR` is `toward` or `apart`, how that pair leans in Settings.
//!
//! The lettering is SPEC's: one ink, the first letter a larger slab capital, some letters in the
//! slab face (at most half of a word), the rest in the rounded one with a few in the geometric
//! one, and exactly one letter, never the first, inverted. Phantom's own words are set in
//! capitals, some of them lowered; a name keeps its own case, so it's never misquoted.

use std::sync::LazyLock;

use rune::Pixels;

use super::text_r1::{
    ChipState, EPISODES, Half, ICONS, IconRow, PAIRS, Pts, SEASONS, State, at, detail_font, highlight, line, moon, number_font, room,
    shell_with, sun, svg_of, white, width,
};
use super::titled::face;
use super::*;
use crate::common::set_text_dir;
use crate::themes::{PARTS, step_offset};

/// Whether names are in ransom letters too (`P5_SET=a`).
fn full() -> bool {
    static A: LazyLock<bool> = LazyLock::new(|| env("P5_SET").as_deref() != Some("b"));
    *A
}
pub fn on() -> bool {
    env("P5_SET").is_some()
}

const SHEET: &str = "#424242";
const SLAB: &str = "#262626";
/// A file that's off: 6.6:1 on black.
fn off_grey() -> Color {
    hex("#9a9792")
}

// ------------------------------------------------------------------ the lettering

/// A piece of a label: Phantom's own words, or a name (kept in its own case).
#[derive(Clone, Copy)]
enum Bit<'a> {
    Own(&'a str),
    Name(&'a str),
}

struct Glyph {
    s: String,
    font: TextStyle,
    boxed: bool,
    turn: f32,
    w: f32,
    space: bool,
}

/// Besley has these.
fn latin(c: char) -> bool {
    c.is_ascii_alphabetic() || ('\u{c0}'..='\u{17f}').contains(&c)
}
fn cyrillic(c: char) -> bool {
    ('\u{400}'..='\u{4ff}').contains(&c)
}
fn vowel(c: char) -> bool {
    "AEIOUYАЕЁИОУЫЭЮЯ".contains(c.to_uppercase().next().unwrap_or(c))
}

/// The letters of `bits` at `size` (a button's is 14). `dense`, for titles and headings: Jost Heavy
/// and Nunito change places, so large letters stay as heavy as the title bar's.
fn glyphs(bits: &[Bit], size: f32, seed: u32, dense: bool) -> Vec<Glyph> {
    let mut chars: Vec<(char, bool)> = vec![];
    for b in bits {
        match b {
            Bit::Own(t) => chars.extend(t.to_uppercase().chars().map(|c| (c, true))),
            Bit::Name(t) => chars.extend(t.chars().map(|c| (c, false))),
        }
    }
    let n = chars.len();
    let letter = |k: usize| latin(chars[k].0) || cyrillic(chars[k].0);
    let first = (0..n).find(|&k| !chars[k].0.is_whitespace()).unwrap_or(0);
    let rnd = |k: usize, salt: u32| noise(seed.wrapping_add(k as u32 * 13).wrapping_add(salt));
    // The slab letters: some vowels of each word, by chance, at most half of the word, and at
    // least one in the label.
    let mut slab: Vec<usize> = vec![];
    let mut k = 0;
    while k < n {
        if !letter(k) {
            k += 1;
            continue;
        }
        let end = (k..n).find(|&j| !letter(j)).unwrap_or(n);
        let mut some: Vec<usize> = (k..end).filter(|&j| j != first && vowel(chars[j].0) && rnd(j, 9) > 0.35).collect();
        some.truncate((end - k) / 2);
        slab.extend(some);
        k = end;
    }
    let after: Vec<usize> = (first + 1..n).filter(|&k| letter(k)).collect();
    if slab.is_empty() && !after.is_empty() {
        slab.push(after[(seed / 7) as usize % after.len()]);
    }
    // The inverted letter: never the first, and not a file's extension or a thin letter where
    // there's another.
    let ext = chars.iter().rposition(|c| c.0 == '.').filter(|&d| n - d <= 6 && n - d > 1 && !chars[d + 1].1).unwrap_or(n);
    let mut pool: Vec<usize> = after.iter().copied().filter(|&k| k < ext && !"iljtfrI".contains(chars[k].0)).collect();
    if pool.len() < 2 {
        pool = after.clone();
    }
    let boxed = (!pool.is_empty()).then(|| pool[(seed / 3) as usize % pool.len()]);
    let rest = if dense { "jost" } else { "nunito" };
    let lh = size * 1.26;
    let styled = |f: TextStyle| TextStyle { line_height: lh, ..f };
    let mut out: Vec<Glyph> = vec![];
    let mut run = false;
    for (k, &(c, own)) in chars.iter().enumerate() {
        if !letter(k) && k != first || !letter(k) && !c.is_ascii_digit() {
            // Digits, marks, and letters none of the three faces has: a run in one face.
            let font = styled(face(rest, size));
            if run && !c.is_whitespace() {
                out.last_mut().unwrap().s.push(c);
            } else {
                out.push(Glyph { s: c.to_string(), font, boxed: false, turn: 0.0, w: 0.0, space: c.is_whitespace() });
            }
            run = !c.is_whitespace();
            continue;
        }
        run = false;
        // Besley has no Cyrillic: Jost takes its part.
        let serif = if cyrillic(c) { "jost" } else { "besley" };
        let cap = size * 0.75;
        let (g, f) = if k == first {
            (c.to_string(), face(serif, size * 18.0 / 14.0))
        } else if slab.contains(&k) {
            (if own { c.to_lowercase().collect() } else { c.to_string() }, face(serif, size * 14.5 / 14.0))
        } else if rnd(k, 0) > 0.6 {
            let pick = (rnd(k, 4) * 3.0) as usize % 3;
            let (f, ratio) = [(if dense { "nunito" } else { "jost" }, 0.70), (serif, 0.72), (rest, 0.72)][pick];
            (c.to_string(), face(f, cap / ratio))
        } else {
            (c.to_string(), face(rest, size))
        };
        let turn = (rnd(k, 2) - 0.5) * if own { 0.12 } else { 0.09 };
        out.push(Glyph { s: g, font: styled(f), boxed: boxed == Some(k), turn, w: 0.0, space: false });
    }
    for g in &mut out {
        g.w = if g.space { size * 0.27 } else { width(&g.s, g.font) + if g.boxed { size * 0.22 } else { 0.0 } };
    }
    out
}

fn total(g: &[Glyph]) -> f32 {
    g.iter().map(|g| g.w).sum()
}

fn drawn(g: Vec<Glyph>, ink: Color, ground: Color) -> El {
    let mut r = row().items_baseline();
    for g in g {
        if g.space {
            r = r.child(el().w(g.w));
            continue;
        }
        let t = text(g.s).font(g.font);
        let e = if g.boxed {
            row().items_baseline().fill(ink).px(g.font.size * 0.11).child(t.color(ground))
        } else {
            row().items_baseline().child(t.color(ink))
        };
        r = r.child(if g.turn == 0.0 { e } else { e.rotate(g.turn).instant_changes() });
    }
    r
}

/// `name` with `keep` characters left round a middle cut.
fn kept(name: &str, keep: usize) -> String {
    let c: Vec<char> = name.chars().collect();
    if c.len() <= keep {
        return name.to_owned();
    }
    let head = keep.div_ceil(2);
    format!("{}…{}", c[..head].iter().collect::<String>().trim_end(), c[c.len() - (keep - head)..].iter().collect::<String>().trim_start())
}

/// One line of ransom letters at most `w` wide, a name too long for it cut in the middle.
fn ransom_line(bit: Bit, size: f32, ink: Color, ground: Color, w: f32, dense: bool) -> (El, f32) {
    let (Bit::Own(t) | Bit::Name(t)) = bit;
    let seed = key_seed(t);
    let mut keep = t.chars().count();
    loop {
        let s = kept(t, keep);
        let g = glyphs(&[if matches!(bit, Bit::Own(_)) { Bit::Own(&s) } else { Bit::Name(&s) }], size, seed, dense);
        let tw = total(&g);
        if tw <= w || keep < 8 {
            return (drawn(g, ink, ground), tw);
        }
        keep -= (((tw - w) / (size * 0.62)) as usize).max(1).min(keep - 7);
    }
}

/// A name in a `w` × `h` box: ransom letters, or Jost Heavy.
fn name(t: &str, size: f32, ink: Color, ground: Color, w: f32, h: f32) -> El {
    if full() {
        row().w(w).h(h).items_center().child(ransom_line(Bit::Name(t), size, ink, ground, w, false).0)
    } else {
        line(t, face("jost", size * 1.03), ink, w, h)
    }
}
/// A setting's name, or an own word where a name could be.
fn label(t: &str, size: f32, ink: Color, ground: Color, w: f32, h: f32) -> El {
    if full() {
        row().w(w).h(h).items_center().child(ransom_line(Bit::Own(t), size, ink, ground, w, false).0)
    } else {
        line(t, face("jost", size * 1.1), ink, w, h)
    }
}

/// A file's path in a list: its folder in the plain face, the file's own name in the names' one.
fn file_name(t: &str, size: f32, ink: Color, ground: Color, w: f32, h: f32) -> El {
    let cut = t.rfind('/').map_or(0, |k| k + 1);
    if cut == 0 {
        return name(t, size, ink, ground, w, h);
    }
    let font = detail_font(size - 0.5);
    let fw = width(&t[..cut], font) + 0.5;
    row().w(w).h(h).items_center().child(row().w(fw).child(text(t[..cut].to_owned()).font(font).color(ink))).child(name(
        &t[cut..],
        size,
        ink,
        ground,
        w - fw,
        h,
    ))
}

/// A dialog's title in ransom letters, at most two lines of `w`, as large as fits; its height.
fn ransom_title(bits: &[Bit], w: f32) -> (El, f32) {
    let all: String = bits.iter().map(|&(Bit::Own(t) | Bit::Name(t))| t).collect();
    let mut size = 21.0;
    loop {
        let mut lines: Vec<Vec<Glyph>> = vec![vec![]];
        let mut word: Vec<Glyph> = vec![];
        let mut g = glyphs(bits, size, key_seed(&all), true).into_iter().peekable();
        while let Some(x) = g.next() {
            let space = x.space;
            word.push(x);
            if space || g.peek().is_none() {
                let ends = word.iter().filter(|g| !g.space).map(|g| g.w).sum::<f32>();
                if total(lines.last().unwrap()) + ends > w {
                    lines.push(vec![]);
                }
                lines.last_mut().unwrap().append(&mut word);
            }
        }
        if lines.len() <= 2 || size < 15.0 {
            let n = lines.len() as f32;
            let mut c = el().size(w, n * 25.0);
            for (k, l) in lines.into_iter().enumerate() {
                c = c.child(at(row().h(25.0).items_center().child(drawn(l, black(), paper())), 0.0, k as f32 * 25.0));
            }
            return (c, n * 25.0);
        }
        size -= 0.5;
    }
}

/// A heading on its own off-white tag; and its height.
fn tag(bit: Bit, size: f32, most: f32, shadow: bool) -> (El, f32) {
    let (words, ww) = ransom_line(bit, size, black(), paper(), most, true);
    let (tw, h) = (ww + 28.0, size * 1.65);
    let q = vec![[0.0, 3.0], [tw + 4.0, -1.0], [tw - 3.0, h], [5.0, h + 2.0]];
    let mut sh = Shape::new();
    if shadow {
        sh = sh.fill(moved(&q, 3.5, 3.5), black());
    }
    let e = el().size(tw, h + 4.0).child(layer(sh.fill(q, paper()), tw, h)).child(at(
        row().h(h).items_center().child(words).rotate(-0.022).instant_changes(),
        14.0,
        0.5,
    ));
    (e, h + 5.0)
}

/// A number, and its unit after it in the plain face; one ink.
fn number(value: &str, unit: &str, size: f32, ink: Color) -> El {
    let r = row().items_baseline().gap(4.0).child(text(value.to_owned()).font(number_font(size)).color(ink));
    if unit.is_empty() { r } else { r.child(text(unit.to_owned()).font(detail_font(11.5)).color(ink)) }
}

fn chevron(ink: Color) -> El {
    el().size(7.0, 12.0).child(layer(Shape::new().fill(vec![[0.0, 1.0], [7.0, 6.0], [1.0, 12.0], [2.6, 6.2]], ink), 7.0, 12.0))
}

// ------------------------------------------------------------------ the icons' cards

/// A card's box, at size 1.
const CARD: (f32, f32) = (58.0, 58.0);
/// How far each half slides along the cut.
const SLIDE: f32 = 2.8;

fn half_plane(mid: [f32; 2], dir: [f32; 2], upper: bool, gap: f32) -> Pts {
    let f = 200.0;
    let n = [-dir[1], dir[0]];
    // `n` points below the cut, to the dark half.
    let s = if upper { -1.0 } else { 1.0 };
    let o = [mid[0] + n[0] * s * gap, mid[1] + n[1] * s * gap];
    let (a, b) = ([o[0] - dir[0] * f, o[1] - dir[1] * f], [o[0] + dir[0] * f, o[1] + dir[1] * f]);
    let far = |p: [f32; 2]| [p[0] + n[0] * s * f, p[1] + n[1] * s * f];
    if upper { vec![b, a, far(a), far(b)] } else { vec![a, b, far(b), far(a)] }
}

/// An icon's card, tilted `angle` radians; with two pictures, cut along the diagonal and its
/// halves slid apart along the cut, the light one at the top left.
fn icon(ids: &[&str], seed: u32, k: f32, angle: f32) -> El {
    let r = |n: u32| noise(seed.wrapping_mul(131).wrapping_add(n));
    let (w, h) = (CARD.0 * k, CARD.1 * k);
    let mid = [28.0f32, 27.5];
    let q = |x: f32, y: f32| turned(&[[mid[0] + x, mid[1] + y]], angle, mid[0], mid[1])[0];
    let pic: Pts = vec![q(-17.0, -19.0), q(17.5, -18.5), q(17.0, 18.5), q(-17.5, 19.0)];
    let card: Pts = vec![q(-20.0 - r(3), -23.0), q(21.0, -21.5 - r(4)), q(19.5 + r(5), 22.5), q(-21.0, 21.5 + r(6))];
    // From the bottom left to the top right, a little steeper or flatter on each card.
    let cut = angle - (47.0 + 9.0 * (r(7) - 0.5)).to_radians();
    let dir = [cut.cos(), cut.sin()];
    let list = |p: &[[f32; 2]]| p.iter().map(|q| format!("{:.2},{:.2}", q[0], q[1])).collect::<Vec<_>>().join(" ");
    let px = (w * 3.0).round();
    let raster = |body: String| {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{px}" height="{px}" viewBox="0 0 {} {}">{body}</svg>"#,
            CARD.0, CARD.1
        );
        rune::image::svg_rgba(svg.as_bytes(), px as u32).expect("an icon")
    };
    let poly = |p: &[[f32; 2]], c: &str| format!(r#"<polygon points="{}" fill="{c}"/>"#, list(p));
    let art = |id: &str| {
        let svg = svg_of(id);
        let open = svg.find('>').expect("an svg") + 1;
        svg[open..svg.rfind("</svg>").expect("its end")].replace(
            r#"<rect x="100" y="100" width="824" height="824" rx="185" ry="185"/>"#,
            r#"<rect x="-400" y="-400" width="1824" height="1824"/>"#,
        )
    };
    let s = 47.0 / 824.0;
    let piece = |id: &str, pic: &Pts, card: &Pts, by: f32| {
        format!(
            r##"<clipPath id="cutq"><polygon points="{}"/></clipPath><g transform="translate({:.3} {:.3})">{}<g clip-path="url(#cutq)"><g transform="translate({} {}) rotate({}) scale({s}) translate(-512 -512)">{}</g></g></g>"##,
            list(pic),
            dir[0] * by,
            dir[1] * by,
            poly(card, "#f4f2ec"),
            mid[0],
            mid[1],
            angle.to_degrees(),
            art(id)
        )
    };
    let split = ids.len() == 2 && ids[0] != ids[1];
    let layers: Vec<String> = if split {
        let half = |upper: bool| {
            let c = clip_convex(&card, &half_plane(mid, dir, upper, 0.55));
            let p = clip_convex(&pic, &half_plane(mid, dir, upper, 1.9));
            (c, p, if upper { SLIDE } else { -SLIDE })
        };
        let (light, dark) = (half(true), half(false));
        let shadow = |(c, _, by): &(Pts, Pts, f32)| poly(&moved(c, dir[0] * by + 3.2, dir[1] * by + 3.2), "#0b0b0b");
        vec![shadow(&light) + &shadow(&dark), piece(ids[0], &light.1, &light.0, light.2), piece(ids[1], &dark.1, &dark.0, dark.2)]
    } else {
        vec![poly(&moved(&card, 3.2, 3.2), "#0b0b0b"), piece(ids[0], &pic, &card, 0.0)]
    };
    let mut e = el().size(w, h);
    for l in layers {
        let (pw, ph, rgba) = raster(l);
        e = e.child(at(el().size(w, h).pixels(&Pixels::from_rgba(pw, ph, rgba)), 0.0, 0.0));
    }
    e
}

/// A card's own lean in the App icon list: 2 to 6.5 degrees, either way, always the same.
fn lean(seed: u32) -> f32 {
    let r = |n: u32| noise(seed.wrapping_mul(131).wrapping_add(n));
    ((2.0 + 4.5 * r(1)) * if noise(seed.wrapping_mul(977).wrapping_add(5)) < 0.5 { -1.0 } else { 1.0 }).to_radians()
}

// ------------------------------------------------------------------ the chips

/// The smallest convex outline round `p`, clockwise as the other cuts are.
fn hull(mut p: Pts) -> Pts {
    p.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let half = |p: &mut dyn Iterator<Item = [f32; 2]>| {
        let mut out: Pts = vec![];
        for q in p {
            while let [.., a, b] = out[..]
                && (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]) <= 0.0
            {
                out.pop();
            }
            out.push(q);
        }
        out.pop();
        out
    };
    let mut out = half(&mut p.iter().copied());
    out.extend(half(&mut p.iter().rev().copied()));
    out
}

const CHIP: (f32, f32) = (32.0, 24.0);

/// An appearance's chip, `k` times its size. The one in use is red in a double frame, larger.
/// ◐'s two halves are slid apart along the cut, as the cards' are.
fn chip(half: Half, st: ChipState, seed: u32, k: f32) -> El {
    let (w, h) = (CHIP.0 * k, CHIP.1 * k);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let r = |n: u32| noise(seed.wrapping_mul(37).wrapping_add(n));
    let q: Pts = vec![[-10.5 + r(1), -9.0 - r(2)], [11.0, -10.0 + 2.0 * r(3)], [9.5 + r(4), 9.0 + r(5)], [-11.0, 10.0 - 1.5 * r(6)]];
    let lift = k * if st.hover { 1.1 } else { 1.0 };
    let turn = (r(9) - 0.5) * 0.24 + if st.hover { 0.09 } else { 0.0 };
    let shape: Pts = turned(&q, turn, 0.0, 0.0).into_iter().map(|p| [cx + p[0] * lift, cy + p[1] * lift]).collect();
    let cut = turn - (41.0f32 + 8.0 * (r(10) - 0.5)).to_radians();
    let dir = [cut.cos(), cut.sin()];
    let slide = 1.4 * lift;
    let both = matches!(half, Half::Both);
    // What's cut, with how far each piece slides and whether it's the light one.
    let pieces: Vec<(Pts, [f32; 2], bool)> = if both {
        [true, false]
            .into_iter()
            .map(|up| {
                let by = if up { slide } else { -slide };
                (half_plane([cx, cy], dir, up, 0.45 * lift), [dir[0] * by, dir[1] * by], up)
            })
            .collect()
    } else {
        vec![(vec![[-99.0, -99.0], [99.0, -99.0], [99.0, 99.0], [-99.0, 99.0]], [0.0, 0.0], half == Half::Light)]
    };
    let faces: Vec<Pts> = pieces.iter().map(|(c, by, _)| moved(&clip_convex(&shape, c), by[0], by[1])).collect();
    let mut sh = Shape::new();
    let all = |mut sh: Shape, d: f32, by: [f32; 2], c: Color| {
        for f in &faces {
            sh = sh.fill(moved(&inflate(f, d * lift), by[0] * lift, by[1] * lift), c);
        }
        sh
    };
    if st.focus {
        sh = all(sh, 1.8, [3.6, 3.4], cyan());
    } else if st.hover {
        sh = all(all(sh, 0.0, [-3.6, -2.4], cyan()), 0.0, [3.8, 2.6], red());
    } else if !st.chosen {
        sh = all(sh, 1.0, [2.6, 2.6], black());
    }
    if st.chosen {
        // One frame round both halves: each half's own would end in long spikes.
        let whole = hull(faces.iter().flatten().copied().collect());
        for (d, c) in [(5.0, paper()), (3.4, black()), (1.7, paper())] {
            sh = sh.fill(inflate(&whole, d * lift), c);
        }
    } else {
        sh = all(sh, 1.4, [0.0, 0.0], paper());
    }
    for ((_, by, light), f) in pieces.iter().zip(&faces) {
        let (ground, ink) = match (st.chosen, light) {
            (true, _) => (red(), white()),
            (_, true) => (paper(), black()),
            _ => (black(), paper()),
        };
        // Inside its own rim, so ◐'s halves keep a line between them.
        sh = sh.fill(if both { inflate(f, -0.35 * lift) } else { f.clone() }, ground);
        if both {
            // Each half disc as its own arc, `gap` off the cut.
            let side = if *light { -1.0 } else { 1.0f32 };
            let disc = |r: f32, gap: f32| -> Pts {
                (0..=24)
                    .map(|i| {
                        let a = std::f32::consts::PI * i as f32 / 24.0;
                        let (u, v) = (a.cos() * r * lift, (a.sin() * r + gap) * side * lift);
                        [cx + dir[0] * u - dir[1] * v + by[0], cy + dir[1] * u + dir[0] * v + by[1]]
                    })
                    .collect()
            };
            sh = sh.fill(disc(5.7, 0.45), ink);
            if st.chosen && !light {
                sh = sh.fill(disc(3.7, 1.8), red());
            }
        } else if *light {
            sh = sun(sh, cx, cy, 7.2 * lift, ink);
        } else {
            sh = moon(sh, cx, cy, 6.0 * lift, ink);
        }
    }
    el().size(w, h).child(layer(sh, w, h))
}

// ------------------------------------------------------------------ Move to Folder…

fn folders(s: &S) -> El {
    let w = 484.0;
    let rh = 28.0;
    let top = 34.0;
    let n = (((room(1.0, w - 38.0) - top) / rh).floor() as usize).min(SEASONS.len());
    let body_h = top + n as f32 * rh;
    let mut body = el().size(w, body_h);
    // Where this list is: larger than the rows and out at their left.
    let here = "The Long Way Home (2011-2018) Complete Series [1080p]";
    let grey = hex(SHEET);
    let sub = if full() {
        ransom_line(Bit::Name(here), 15.5, paper(), grey, w - 4.0, false).0
    } else {
        line(here, face("jost", 16.5).italic(), paper(), w - 4.0, 24.0)
    };
    body = body.child(at(row().h(24.0).items_center().child(sub), 0.0, 2.0));
    for (i, (t, items)) in SEASONS.into_iter().enumerate().take(n) {
        let chosen = i == 2;
        let (ink, ground) = if chosen { (white(), red()) } else { (paper(), grey) };
        let st = if chosen { State::Chosen } else { State::Rest };
        let x = 14.0 + step_offset(i);
        let end =
            row().gap(9.0).items_center().child(number(items, if items == "1" { "item" } else { "items" }, 17.0, ink)).child(chevron(ink));
        let r = el()
            .size(w, rh)
            .child(layer(highlight(st, w, rh, 11 + i as u32 * 7), w, rh))
            .child(at(name(t, 14.0, ink, ground, w - x - 104.0, rh), x, 0.0))
            .child(at(row().w(w - 6.0 + step_offset(i) * 0.5).h(rh).items_center().justify_end().child(end), 0.0, 0.0));
        body = body.child(at(r, 0.0, top + i as f32 * rh));
    }
    let foot = row()
        .w(w)
        .items_center()
        .gap(8.0)
        .child(button(s, &PARTS, "d-use", "NEW FOLDER…", false, |_| {}))
        .child(el().grow(1.0))
        .child(button(s, &PARTS, "d-cancel", "CANCEL", false, |_| {}))
        .child(button(s, &PARTS, "d-move", "MOVE", true, |_| {}));
    let title = ransom_title(&[Bit::Own("Move "), Bit::Name("Series poster.jpg"), Bit::Own(" to")], w - 66.0);
    shell_with(s, 4, w, title, true, body_h, body, foot)
}

// ------------------------------------------------------------------ the App icon window

fn icon_row(r: &IconRow, i: usize, w: f32, h: f32, st: State, chips: [ChipState; 3]) -> El {
    let seed = 5 + i as u32 * 13;
    let (ink, ground) = if st == State::Chosen { (white(), red()) } else { (paper(), hex(SHEET)) };
    let px = 4.0 + if matches!(st, State::Hover | State::Focus) { 6.0 } else { 0.0 };
    let x = px + CARD.0 + 8.0;
    let band_h = h - 2.0;
    let e = el()
        .size(w, h)
        .child(at(el().size(w, band_h).child(layer(highlight(st, w - 6.0, band_h, seed), w, band_h)), 0.0, 1.0))
        .child(at(icon(r.ids, seed, 1.0, lean(seed)), px, (h - CARD.1) / 2.0));
    let nw = w - x - 10.0;
    if !r.chips {
        return e.child(at(name(r.name, 15.5, ink, ground, nw, h - 2.0), x, 0.0));
    }
    let mut strip = row().gap(7.0);
    for (k, half) in [Half::Both, Half::Light, Half::Dark].into_iter().enumerate() {
        strip = strip.child(chip(half, chips[k], seed + k as u32, 1.0));
    }
    e.child(at(name(r.name, 14.0, ink, ground, nw, 22.0), x, 3.0)).child(at(strip, x - 3.0, 28.0))
}

const NO: ChipState = ChipState { hover: false, chosen: false, focus: false };
const HOVER: ChipState = ChipState { hover: true, ..NO };
const USED: ChipState = ChipState { chosen: true, ..NO };
const FOCUS: ChipState = ChipState { focus: true, ..NO };

fn icons(s: &S) -> El {
    let win_w = crate::win().0;
    let w = 600.0f32.min(win_w - 80.0);
    let body_h = room(1.0, w).min(394.0);
    let col_w = (w - 18.0) / 2.0;
    let rh = 58.0;
    let mut lists = el();
    let mut y = 0.0;
    for (which, (t, list)) in [("Pairs", &PAIRS), ("Icons", &ICONS)].into_iter().enumerate() {
        let (heading, hh) = tag(Bit::Own(t), 14.0, w, true);
        lists = lists.child(at(heading, 0.0, y));
        y += hh + 5.0;
        for (i, r) in list.iter().enumerate() {
            // The pair in use, and so the icon each appearance shows.
            let st = if (which, i) == (0, 0) { State::Chosen } else { State::Rest };
            let chips = match (which, i) {
                (1, 2) => [NO, NO, USED],
                (1, 3) => [NO, USED, NO],
                _ => [NO; 3],
            };
            lists =
                lists.child(at(icon_row(r, i + which * 6, col_w, rh, st, chips), (i % 2) as f32 * (col_w + 18.0), y + (i / 2) as f32 * rh));
        }
        y += rh * 3.0 + 8.0;
    }
    let pad = 24.0;
    let view = el().size(w + 2.0 * pad, body_h).clip_rounded(0.0).child(at(lists.size(w, y), pad, 0.0));
    let body = el().size(w, body_h).child(at(view, -pad, 0.0)).child(at(el().size(w, 1.0).fill(hex("#7a7a7a")), 0.0, body_h));
    let foot = row().w(w).items_center().child(el().grow(1.0)).child(button(s, &PARTS, "d-done", "DONE", true, |_| {}));
    shell_with(s, 9, w, ransom_title(&[Bit::Own("App icon")], w - 28.0), false, body_h, body, foot)
}

/// The App icon window's parts in every state.
fn icons_close() -> El {
    let (win_w, win_h) = crate::win();
    let w = win_w - 60.0;
    let col_w = (w - 18.0) / 2.0;
    let rh = 58.0;
    let mut e = el().size(win_w, win_h).fill(hex(SHEET));
    let mut y = 14.0;
    let (heading, hh) = tag(Bit::Own("Pairs"), 14.0, w, true);
    e = e.child(at(heading, 30.0, y));
    y += hh + 8.0;
    let rows: [(&IconRow, usize, State, [ChipState; 3]); 8] = [
        (&PAIRS[0], 0, State::Chosen, [NO; 3]),
        (&PAIRS[1], 1, State::Rest, [NO; 3]),
        (&PAIRS[3], 3, State::Focus, [NO; 3]),
        (&PAIRS[5], 5, State::Hover, [NO; 3]),
        (&ICONS[2], 8, State::Rest, [NO, NO, USED]),
        (&ICONS[1], 7, State::Rest, [NO; 3]),
        (&ICONS[5], 11, State::Chosen, [USED, NO, NO]),
        (&ICONS[4], 10, State::Rest, [NO; 3]),
    ];
    for (k, (r, i, st, chips)) in rows.into_iter().enumerate() {
        let x = 30.0 + (k % 2) as f32 * (col_w + 18.0);
        e = e.child(at(icon_row(r, i, col_w, rh, st, chips), x, y + (k / 2) as f32 * rh));
    }
    y += rh * 4.0 + 14.0;
    for (k, (t, st)) in
        [("Not in use", NO), ("Pointer over it", HOVER), ("In use", USED), ("Keyboard on it", FOCUS)].into_iter().enumerate()
    {
        let x = 34.0 + k as f32 * (w / 4.0);
        e = e.child(at(line(t, detail_font(11.5), paper(), 120.0, 16.0), x, y));
        for (j, half) in [Half::Both, Half::Light, Half::Dark].into_iter().enumerate() {
            e = e.child(at(chip(half, st, 40 + j as u32, 1.0), x - 3.0 + j as f32 * 41.0, y + 25.0));
        }
    }
    e
}

// ------------------------------------------------------------------ the conflict dialog, Show all

fn clash(s: &S) -> El {
    let w = 484.0;
    let rh = 23.0;
    let (top, end) = (32.0, 36.0);
    let title = ransom_title(
        &[
            Bit::Name("S01E01.mkv"),
            Bit::Own(" of "),
            Bit::Name("Planet Earth (2006)"),
            Bit::Own(" is already in "),
            Bit::Name("Series"),
            Bit::Own(" · 1 of 18"),
        ],
        w - 66.0,
    );
    let n = (((room(title.1 / 25.0, w - 38.0) - top - end) / rh).floor() as usize).clamp(2, EPISODES.len());
    let list_h = n as f32 * rh;
    let body_h = top + list_h + end;
    let mut body = el().size(w, body_h);
    let path = line("/Volumes/Archive/Series/Planet Earth (2006)/Season 1/S01E01.mkv", detail_font(13.0), paper(), w - 34.0, 22.0);
    body = body.child(at(path, 0.0, 0.0)).child(at(folder_glyph(paper()), w - 24.0, 3.0));
    for (i, t) in EPISODES.iter().take(n).enumerate() {
        let chosen = i == 0;
        let (ink, ground) = if chosen { (white(), red()) } else { (paper(), hex(SHEET)) };
        let st = if chosen { State::Chosen } else { State::Rest };
        let x = 14.0 + step_offset(i);
        let e = el().size(w, rh).child(layer(highlight(st, w, rh, 31 + i as u32 * 5), w, rh)).child(at(
            file_name(t, 13.0, ink, ground, w - x - 8.0, rh - 1.0),
            x,
            0.0,
        ));
        body = body.child(at(e, 0.0, top + i as f32 * rh));
    }
    let y = top + list_h + 10.0;
    let q = vec![[2.0, 1.0], [18.0, 0.0], [17.0, 17.0], [0.0, 16.0]];
    let check = Shape::new().fill(moved(&q, 3.0, 3.0), black()).fill(inflate(&q, 1.8), black()).fill(q, paper());
    body = body.child(at(el().size(20.0, 20.0).child(layer(check, 20.0, 20.0)), 4.0, y + 4.0));
    let words = text("Apply to the remaining 17").font(detail_font(14.5)).color(paper());
    body = body.child(at(row().h(26.0).items_center().child(words), 34.0, y + 1.0));
    let quiet = lettered("HIDE LIST", paper(), hex(SHEET), key_seed("HIDE LIST")).scale(0.92);
    body = body.child(at(row().w(w - 4.0).h(26.0).items_center().justify_end().child(quiet), 0.0, y));
    let foot = row()
        .w(w)
        .items_center()
        .gap(8.0)
        .child(crate::destructive::live(s, "d-replace", "REPLACE", 4, |_| {}))
        .child(button(s, &PARTS, "d-use", "USE EXISTING", false, |_| {}))
        .child(el().grow(1.0))
        .child(button(s, &PARTS, "d-cancel", "CANCEL", false, |_| {}))
        .child(button(s, &PARTS, "d-rename", "RENAME…", true, |_| {}));
    shell_with(s, 4, w, title, true, body_h, body, foot)
}

// ------------------------------------------------------------------ the main window

/// Today's stills' torrents: name, progress, kind, status, size, down, up, peers, ETA.
fn torrents(hard: bool) -> [Torrent; 6] {
    let t = |name, progress, kind, status, size, down, up, peers, eta| Torrent { name, progress, kind, status, size, down, up, peers, eta };
    let n = |a: &'static str, b: &'static str| if hard { b } else { a };
    [
        t("debian-13.7.0-amd64-netinst.iso", 0.545, Kind::Downloading, "Downloading", "756.0 MiB", "68.0 MiB/s", "–", "32", "5s"),
        t(
            n("ubuntu-24.04.3-desktop-amd64.iso", "The Long Way Home (2011-2018) Complete Series [1080p BluRay x265]"),
            1.0,
            Kind::Seeding,
            "Seeding",
            "6.0 GiB",
            "–",
            "1.5 MiB/s",
            "7",
            "–",
        ),
        t("Big Buck Bunny (2008)", 0.545, Kind::Checking, "Checking", "1.7 GiB", "–", "–", "18", "–"),
        t(n("archlinux-2026.11.01-x86_64.iso", "Сезон 5 - Дорога домой"), 0.25, Kind::Paused, "Paused", "1.2 GiB", "–", "–", "0", "–"),
        t(n("Sintel (4K)", "シーズン6 - 長い道のり"), 0.0, Kind::Fetching, "Fetching info", "–", "–", "–", "–", "–"),
        t("Tears of Steel (2012)", 0.06, Kind::Error, "Error", "3.3 GiB", "–", "–", "0", "–"),
    ]
}

const FILES: [(&str, f32, Kind, &str, &str, &str); 5] = [
    ("Big Buck Bunny (2008) 1080p.mkv", 0.62, Kind::Downloading, "1.4", "GiB", "Normal"),
    ("Making of/Interview with the director.mp4", 0.18, Kind::Downloading, "312.0", "MiB", "High"),
    ("Making of/Storyboards.pdf", 0.435, Kind::Paused, "38.0", "MiB", "Off"),
    ("Subtitles/Русский.srt", 1.0, Kind::Seeding, "51.0", "KiB", "Normal"),
    ("Subtitles/日本語.srt", 1.0, Kind::Seeding, "48.0", "KiB", "Normal"),
];

const TORRENT_H: f32 = 32.0;

/// A torrent's own Pause or Resume: a stand-in for the undesigned part.
fn row_button(play: bool, seed: u32) -> El {
    let q = cut(22.0, 18.0, 4.0, seed);
    let mut sh = Shape::new().fill(inflate(&q, 1.2), hex("#8a8782")).fill(q, black());
    if play {
        sh = sh.fill(vec![[8.0, 4.5], [15.5, 9.0], [7.4, 13.5]], paper());
    } else {
        sh = sh.fill(vec![[7.6, 4.8], [10.2, 4.8], [9.4, 13.2], [6.8, 13.2]], paper());
        sh = sh.fill(vec![[12.6, 4.8], [15.2, 4.8], [14.4, 13.2], [11.8, 13.2]], paper());
    }
    el().size(22.0, 18.0).child(layer(sh, 22.0, 18.0))
}

fn columns() -> &'static [(&'static str, f32)] {
    const ALL: [(&str, f32); 7] =
        [("Progress", 146.0), ("Status", 112.0), ("Size", 78.0), ("Down", 90.0), ("Up", 82.0), ("Peers", 58.0), ("ETA", 42.0)];
    if crate::win().0 < 800.0 { &ALL[..3] } else { &ALL }
}

fn torrent_list(s: &S, w: f32, rows: usize, hard: bool) -> (El, f32) {
    let h = 40.0 + rows as f32 * TORRENT_H + 8.0;
    let (sw, sh_h) = (w - 10.0, h - 6.0);
    let sheet = jagged(0.0, 0.0, sw, sh_h, 1.2, 40.0, 77);
    let y0 = 34.0;
    // The band sticks out past the sheet at both ends, and the sheet's white edge and black
    // shadow go round it, so its red never meets the window's.
    let (by, sel) = (y0 + 2.0 * TORRENT_H, rows > 2);
    let band = vec![
        [-5.0, by + TORRENT_H / 2.0 + 2.0],
        [7.0, by + 1.0],
        [sw + 8.0, by - 1.0],
        [sw + 1.0, by + TORRENT_H - 2.0],
        [4.0, by + TORRENT_H],
    ];
    let mut sh = Shape::new().fill(moved(&sheet, 10.0, 9.0), black());
    if sel {
        sh = sh.fill(moved(&band, 7.0, 7.0), black());
    }
    sh = sh.fill(inflate(&sheet, 3.5), paper());
    if sel {
        sh = sh.fill(inflate(&band, 3.5), paper());
    }
    sh = sh.fill(sheet, black());
    sh = halftone(sh, sw - 8.0, sh_h - 6.0, 6.0, hex("#1e1e1e"), |x, y| ((x / (w - 14.0)) * (y / (h - 10.0)) * 3.4 - 0.6).max(0.0));
    if sel {
        let sliver = moved(&living(sw * 0.36, TORRENT_H - 8.0, 3.0, 1.3, 7), sw * 0.6, by + 5.5);
        sh = sh.fill(sliver, cyan()).fill(band, red());
    }
    let mut e = el().size(w, h).child(layer(sh, w, h));
    let fixed: f32 = columns().iter().map(|c| c.1).sum();
    let (x0, cw) = (10.0, sw - 30.0);
    let name_w = cw - fixed;
    // The headings, on the approved strip.
    e = e.child(at(layer(Shape::new().fill(moved(&cut(sw - 12.0, 24.0, 12.0, 5), 6.0, 0.0), paper()), sw, 24.0), 0.0, 6.0));
    let head = |t: &str| ransom_line(Bit::Own(t), 11.5, black(), paper(), 200.0, false).0;
    e = e.child(at(row().h(24.0).items_center().child(head("Name")), x0 + 34.0, 6.0));
    let mut x = x0 + name_w;
    for (t, c) in columns() {
        let r = row().w(c - 6.0).h(24.0).items_center();
        let r = if matches!(*t, "Progress" | "Status") { r } else { r.justify_end() };
        e = e.child(at(r.child(head(t)), x + 6.0, 6.0));
        x += c;
    }
    for (i, t) in torrents(hard).into_iter().enumerate().take(rows) {
        let on = i == 2;
        let (ink, ground) = if on { (white(), red()) } else { (paper(), black()) };
        let step = step_offset(i);
        let y = y0 + i as f32 * TORRENT_H;
        let mut r = el().size(cw + 8.0, TORRENT_H);
        if !on && i + 1 < rows && i != 1 {
            let rule = Shape::new().line([0.0, TORRENT_H - 0.5], [cw + 6.0, TORRENT_H - 0.5], 1.0, LineCap::Butt, hex("#333333"));
            r = r.child(layer(rule, cw + 8.0, TORRENT_H));
        }
        let play = matches!(t.kind, Kind::Paused | Kind::Error);
        r = r.child(at(row_button(play, 60 + i as u32), 2.0 + step, 7.0));
        r = r.child(at(name(t.name, 14.0, ink, ground, name_w - 44.0 - step, TORRENT_H), 34.0 + step, 0.0));
        let mut x = name_w + step;
        for (c, w) in columns() {
            let value = |v: &str| text(v.to_owned()).font(number_font(13.5)).color(if v == "–" && !on { off_grey() } else { ink });
            let cell = match *c {
                "Progress" => (PARTS.progress)(s, &t, w - 14.0),
                "Status" => {
                    let c = if t.kind == Kind::Error { hex("#ff4a55") } else { ink };
                    text(t.status.to_uppercase()).font(face("jost", 12.5).tracking(0.3)).color(c)
                }
                "Down" if t.down != "–" => speed(t.down, true),
                "Up" if t.up != "–" => speed(t.up, false),
                "Size" => value(t.size),
                "Down" => value(t.down),
                "Up" => value(t.up),
                "Peers" => value(t.peers),
                _ => value(t.eta),
            };
            let b = row().w(w - 6.0).h(TORRENT_H).items_center();
            let b = if matches!(*c, "Progress" | "Status") { b } else { b.justify_end() };
            r = r.child(at(b.child(cell), x + 6.0 - step * 0.6, 0.0));
            x += w;
        }
        e = e.child(at(r, x0, y));
    }
    (e.rotate(-0.008), h)
}

/// The approved speed slab, wide enough for today's figures.
fn speed(v: &str, down: bool) -> El {
    let (dc, uc) = speed_colors();
    let font = number_font(12.0);
    let (pw, ph) = (width(v, font) + 14.0, 18.0);
    let q = moved(&living(pw - 4.0, ph - 3.0, 2.0, 1.3, key_seed(v) ^ down as u32), 2.0, 1.5);
    el().size(pw, ph)
        .center()
        .child(layer(Shape::new().fill(q, if down { dc } else { uc }), pw, ph))
        .child(text(v.to_owned()).font(font).color(black()))
}

fn main_window(s: &S, hard: bool) -> El {
    let (win_w, win_h) = crate::win();
    let inner = win_w - PADL * 2.0;
    let small = win_h < 480.0;
    let mut root = el().size(win_w, win_h).child((PARTS.background)(s, win_w, win_h));
    let burger = (0..3).fold(Shape::new(), |sh, k| {
        let y = 9.0 + k as f32 * 6.0;
        sh.fill(vec![[2.0, y + 0.6], [19.0, y - 0.6], [18.0, y + 2.2], [1.0, y + 2.8]], paper())
    });
    let used = [button_box("ADD"), button_box("ADD FILE…")].iter().sum::<f32>() + 16.0 + 40.0;
    let bar = row()
        .w(inner)
        .h(BAR_H)
        .items_center()
        .gap(8.0)
        .child(el().size(24.0, 30.0).child(layer(burger, 24.0, 30.0)))
        .child((PARTS.field)(s, inner - used, "Paste a magnet link, .torrent URL or info hash"))
        .child((PARTS.button)(s, "add", "ADD", true, Look::Disabled))
        .child((PARTS.button)(s, "open", "ADD FILE…", false, Look::Idle));
    root = root.child(at(bar, PADL, 12.0));
    let (list, list_h) = torrent_list(s, inner, if small { 5 } else { 6 }, hard);
    root = root.child(at(list, PADL, 54.0));

    // The status bar: the approved strip and ghost, today's words.
    let ribbon = cut(inner, 24.0, 12.0, 19);
    let strip = Shape::new().fill(moved(&ribbon, 0.0, 4.0), paper()).fill(ribbon, black());
    let foot = el()
        .size(inner, 28.0)
        .child(layer(strip, inner, 28.0))
        .child(at(ghost(30.0, Some(red())), 8.0, -7.0))
        .child(at(
            row().h(24.0).items_center().child(ransom_line(Bit::Own("Connected"), 13.0, paper(), black(), 200.0, false).0),
            46.0,
            0.0,
        ))
        .child(at(
            row()
                .w(inner - 14.0)
                .h(24.0)
                .items_center()
                .justify_end()
                .child(text("↓ 68.0 MiB/s · ↑ 1.5 MiB/s").font(number_font(13.5)).color(paper())),
            0.0,
            0.0,
        ))
        .rotate(-0.004);
    let foot = at(foot, PADL, win_h - 36.0);
    if small {
        return root.child(foot);
    }

    let y = 54.0 + list_h + 14.0;
    let h = win_h - 46.0 - y;
    let w = inner - 10.0;
    let pane = jagged(0.0, 0.0, w, h, 1.2, 40.0, 31);
    let sh = Shape::new().fill(moved(&pane, 8.0, 7.0), black()).fill(inflate(&pane, 3.0), paper()).fill(pane, black());
    let mut e = el().size(w, h).child(layer(sh, w, h));
    let ink = paper();
    e = e.child(at(tag(Bit::Name("Big Buck Bunny (2008)"), 18.0, w - 260.0, false).0, 0.0, 4.0));
    let sums = row()
        .w(w - 16.0)
        .h(26.0)
        .items_center()
        .justify_end()
        .gap(7.0)
        .child(number("1.7", "GiB", 16.0, ink))
        .child(text("·").font(detail_font(13.0)).color(off_grey()))
        .child(number("38.0", "MiB Off", 16.0, off_grey()));
    e = e.child(at(sums, 0.0, 6.0));
    e = e.child(at(line("~/Downloads/Big Buck Bunny (2008)", detail_font(12.5), ink, w * 0.6, 18.0), 16.0, 40.0));
    let ty = 61.0;
    e = e.child(layer(Shape::new().fill(vec![[12.0, ty + 2.0], [64.0, ty], [60.0, ty + 23.0], [6.0, ty + 25.0]], red()), w, h));
    e = e.child(at(line("Files", face("nunito", 14.0), white(), 50.0, 24.0), 19.0, ty));
    e = e.child(at(line("Info", face("nunito", 14.0), ink, 50.0, 24.0), 80.0, ty));
    let hy = ty + 28.0;
    let (cp, cs, co) = (168.0, 100.0, 84.0);
    let name_w = w - cp - cs - co - 34.0;
    e = e.child(layer(Shape::new().fill(moved(&cut(w - 14.0, 20.0, 9.0, 8), 6.0, hy), paper()), w, h));
    let heads = [
        ("File", 14.0, false),
        ("Progress", 14.0 + name_w, false),
        ("Size", 14.0 + name_w + cp, true),
        ("Priority", 14.0 + name_w + cp + cs + 18.0, false),
    ];
    for (t, x, right) in heads {
        let r = row().w(if right { cs } else { 120.0 }).h(20.0).items_center();
        let r = if right { r.justify_end() } else { r };
        e = e.child(at(r.child(ransom_line(Bit::Own(t), 11.0, black(), paper(), 120.0, false).0), x, hy));
    }
    let rh = 24.0;
    let mut plain = s.clone();
    plain.selected = None;
    let fits = ((h - hy - 23.0) / rh).floor().max(0.0) as usize;
    for (k, (t, progress, kind, v, unit, prio)) in FILES.into_iter().take(fits).enumerate() {
        let off = prio == "Off";
        // Grey is only a file that's off, and then all of its row.
        let ink = if off { off_grey() } else { paper() };
        let torrent = Torrent { name: "", progress, kind, status: "", size: "", down: "", up: "", peers: "", eta: "" };
        let bar = (PARTS.progress)(&plain, &torrent, cp - 26.0).opacity(if off { 0.62 } else { 1.0 });
        let sh = Shape::new().line(
            [0.0, rh - 0.5],
            [w - 24.0, rh - 0.5],
            1.0,
            LineCap::Butt,
            hex(if k + 1 < fits { "#333333" } else { "#0b0b0b" }),
        );
        let r = el()
            .size(w - 20.0, rh)
            .child(layer(sh, w - 20.0, rh))
            .child(at(file_name(t, 13.5, ink, black(), name_w - 24.0, rh), 4.0 + step_offset(k), 0.0))
            .child(at(row().h(rh).items_center().child(bar), name_w + 4.0, 0.0))
            .child(at(row().w(cs).h(rh).items_center().justify_end().child(number(v, unit, 14.5, ink)), name_w + cp + 4.0, 0.0))
            .child(at(line(prio, detail_font(12.5), ink, co, rh), name_w + cp + cs + 22.0, 0.0));
        e = e.child(at(r, 10.0, hy + 22.0 + k as f32 * rh));
    }
    root.child(at(e, PADL, y)).child(foot)
}

// ------------------------------------------------------------------ Settings, Appearance

fn step_button(t: &str, seed: u32) -> El {
    let (w, h) = (34.0, BAR_H - 6.0);
    let q = cut(w, h, h * 0.4, seed);
    let sh = Shape::new().fill(moved(&q, 4.0, 4.0), black()).fill(inflate(&q, 2.0), paper()).fill(q, black());
    el().size(w, h).center().child(layer(sh, w, h)).child(text(t.to_owned()).font(face("jost", 19.0)).color(paper()))
}

/// Settings' two previews, the light one's and the dark one's, leaning `toward` each other or apart.
fn icon_pair(toward: bool) -> El {
    let way = if toward { 1.0 } else { -1.0f32 };
    let one = |id: &'static str, half: Half, deg: f32, seed: u32| {
        el().size(CARD.0, 54.0).child(at(icon(&[id], seed, 0.92, deg.to_radians()), 2.0, 1.0)).child(at(
            chip(half, NO, seed, 0.66),
            34.0,
            36.0,
        ))
    };
    row().gap(6.0).child(one("full-moon", Half::Light, 10.0 * way, 21)).child(one("dark-hour", Half::Dark, -7.5 * way, 22))
}

fn slab_row(w: f32, h: f32, seed: u32, t: El, controls: El) -> El {
    let q = vec![[4.0, 1.0], [w, 2.5 * noise(seed)], [w - 6.0, h - 3.0], [-3.0, h - 2.0 - 2.0 * noise(seed + 1)]];
    el().size(w, h).child(layer(Shape::new().fill(q, hex(SLAB)), w, h)).child(at(t, 16.0, 0.0)).child(at(
        row().w(w - 18.0).h(h - 2.0).items_center().justify_end().child(controls),
        0.0,
        0.0,
    ))
}

fn app_icon_row(s: &S, w: f32, toward: bool, key: &str) -> El {
    let controls = row()
        .gap(14.0)
        .items_center()
        .child(name("Dark Hour", 13.0, paper(), hex(SLAB), 82.0, 24.0))
        .child(icon_pair(toward))
        .child((PARTS.button)(s, key, "CHOOSE…", false, Look::Idle));
    slab_row(w, 64.0, 92, label("App icon", 14.0, paper(), hex(SLAB), 220.0, 61.0), controls)
}

fn settings(s: &S) -> El {
    let (win_w, win_h) = crate::win();
    let w = win_w - 40.0;
    let ground = Shape::new().fill(vec![[0.0, 0.0], [win_w, 0.0], [win_w, win_h], [0.0, win_h]], black());
    let ground = halftone(ground, win_w, win_h, 11.0, hex("#1d1d1d"), |x, y| (6.0 - ((win_w - x) * 0.7).hypot(win_h - y) / 75.0).max(0.0));
    let mut root = el().size(win_w, win_h).child(layer(ground, win_w, win_h));
    let font = face("nunito", 14.5);
    let mut x = win_w / 2.0 - 140.0;
    for t in ["General", "Network", "Appearance"] {
        let tw = width(t, font) + 24.0;
        let on = t == "Appearance";
        if on {
            let q = vec![[6.0, 2.0], [tw + 2.0, 0.0], [tw - 3.0, 26.0], [-1.0, 28.0]];
            root = root.child(at(el().size(tw, 28.0).child(layer(Shape::new().fill(q, red()), tw, 28.0)), x, 10.0));
        }
        root = root.child(at(line(t, font, if on { white() } else { paper() }, tw, 26.0).pl(12.0), x, 10.0));
        x += tw + 8.0;
    }
    let btn = |key: &str, label: &str, look: Look| (PARTS.button)(s, key, label, false, look);
    let strip = |st: &[(Half, ChipState)], seed: u32| {
        st.iter().enumerate().fold(row().gap(8.0), |r, (k, (h, c))| r.child(chip(*h, *c, seed + k as u32, 1.0)))
    };
    let slab = hex(SLAB);
    let mut y = 54.0;
    let (hd, hh) = tag(Bit::Own("Themes"), 15.0, w, false);
    root = root.child(at(hd, 18.0, y));
    y += hh + 7.0;
    let current = row()
        .gap(16.0)
        .items_center()
        .child(strip(&[(Half::Light, NO), (Half::Dark, NO)], 3))
        .child(btn("e1", "EDIT…", Look::Idle))
        .child(btn("sv", "SAVE AS…", Look::Idle));
    root = root.child(at(slab_row(w, 46.0, 90, label("Current theme", 14.0, paper(), slab, 260.0, 43.0), current), 20.0, y));
    y += 49.0;
    let night = row()
        .gap(16.0)
        .items_center()
        .child(strip(&[(Half::Both, NO), (Half::Light, NO), (Half::Dark, USED)], 12))
        .child(btn("e2", "EDIT…", Look::Idle))
        .child(btn("dl", "DELETE", Look::Idle));
    root = root.child(at(slab_row(w, 46.0, 91, name("Night shift", 14.0, paper(), slab, 260.0, 43.0), night), 20.0, y));
    y += 63.0;
    root = root.child(at(app_icon_row(s, w, env("P5_PAIR").as_deref() != Some("apart"), "ch"), 20.0, y));
    y += 81.0;
    let zoom = row()
        .gap(12.0)
        .items_center()
        .child(step_button("−", 5))
        .child(row().w(62.0).justify_center().child(number("100", "%", 19.0, paper())))
        .child(step_button("+", 8))
        .child(btn("mi", "ACTUAL SIZE", Look::Disabled));
    root.child(at(slab_row(w, 46.0, 93, label("Zoom", 14.0, paper(), slab, 260.0, 43.0), zoom), 20.0, y))
}

/// The App icon setting, its pair leaning both ways.
fn pair_close(s: &S) -> El {
    let (win_w, win_h) = crate::win();
    let mut e = el().size(win_w, win_h).fill(black());
    for (k, (t, toward)) in [("1: toward each other", true), ("2: apart", false)].into_iter().enumerate() {
        let y = 16.0 + k as f32 * 106.0;
        e = e.child(at(line(t, detail_font(12.5), paper(), 300.0, 18.0), 26.0, y));
        e = e.child(at(app_icon_row(s, win_w - 48.0, toward, "ch"), 24.0, y + 24.0));
    }
    e
}

pub fn view(s: &S) -> El {
    set_text_dir(1);
    let (w, h) = crate::win();
    let over = |base: El, over: El| el().size(w, h).child(base).child(at(over, 0.0, 0.0));
    match env("P5_SCENE").as_deref() {
        Some("icons") => over(settings(s), icons(s)),
        Some("folders") => over(main_window(s, false), folders(s)),
        Some("clash") => over(main_window(s, false), clash(s)),
        Some("settings") => settings(s),
        Some("icons-close") => icons_close(),
        Some("lists") => main_window(s, true),
        Some("pair") => pair_close(s),
        _ => main_window(s, false),
    }
}
