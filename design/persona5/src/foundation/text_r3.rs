//! Text round 3 (#1012): every text has a [`Role`], and one table, [`look`], says how each role is
//! set: in ransom letters (mixed faces, some letters inverted) or in one face with some letters
//! inverted. Nothing at a call site changes a role's look. `P5_SCENE` as in [`super::text_r1`],
//! plus `lists` (the main window, narrow, with names that stress the lettering), `roles`, `counts`
//! and `titles` (the comparison sheets).

use rune::Pixels;

use super::text_r1::{
    ChipState, EPISODES, Half, ICONS, IconRow, PAIRS, Pts, SEASONS, State, at, detail_font, highlight, line, moon, number_font, room,
    shell_with, sun, svg_of, white, width,
};
use super::titled::face;
use super::*;
use crate::common::set_text_dir;
use crate::themes::{PARTS, step_offset};

pub fn on() -> bool {
    env("P5_SCENE").is_some() && env("P5_DIR").is_none()
}

const SHEET: &str = "#424242";
const SLAB: &str = "#262626";
/// A file that's off: 6.6:1 on black.
fn off_grey() -> Color {
    hex("#9a9792")
}

// ------------------------------------------------------------------ the roles

/// What a text is. Every text in these windows has one, and [`look`] is the only place that says
/// how one is drawn.
#[derive(Clone, Copy, PartialEq)]
enum Role {
    /// A dialog's or sheet's title.
    Title,
    /// A section's or a column's heading.
    Heading,
    /// The name of a torrent or an app icon.
    Name,
    /// The one name what's below belongs to: the torrent in the details pane, the current folder.
    LeadName,
    /// An entry of a list of files or folders.
    Item,
    Path,
    /// A setting's name, a checkbox's line.
    Label,
    /// A figure, a status, a priority.
    Value,
}

/// How letters are set.
#[derive(Clone, Copy, PartialEq)]
enum Set {
    /// Mixed faces and sizes, some letters inverted.
    Ransom,
    /// The heavy faces only, nearly one size.
    Calm,
    /// One face, some letters inverted.
    Inverted,
    Plain,
}

/// How many letters are inverted, of a label's `n`.
#[derive(Clone, Copy, PartialEq)]
enum Count {
    One,
    Third,
    Capped,
}
impl Count {
    fn of(self, n: usize) -> usize {
        match self {
            Count::One => 1,
            Count::Third => (n / 3).max(1),
            Count::Capped => (n / 3).clamp(1, env("P5_CAP").and_then(|c| c.parse().ok()).unwrap_or(2)),
        }
    }
}

#[derive(Clone, Copy)]
struct Look3 {
    set: Set,
    face: &'static str,
    size: f32,
    count: Count,
}

/// The table: role to look. `P5_T=1|2` sets titles and headings inverted or in calm ransom, and
/// `P5_N=one|third|capped` how many letters are inverted, for comparison.
fn look(role: Role) -> Look3 {
    let count = match env("P5_N").as_deref() {
        Some("one") => Count::One,
        Some("third") => Count::Third,
        _ => Count::Capped,
    };
    let head = if env("P5_T").as_deref() == Some("2") { Set::Calm } else { Set::Inverted };
    let (set, face, size) = match role {
        Role::Title => (head, "jost", 21.0),
        Role::Heading => (head, "jost", 13.5),
        Role::Name => (Set::Ransom, "nunito", 14.0),
        Role::LeadName => (Set::Ransom, "nunito", 17.0),
        Role::Item => (Set::Inverted, "nunito", 13.5),
        Role::Path => (Set::Inverted, "nunito", 13.0),
        Role::Label => (Set::Inverted, "nunito", 14.5),
        Role::Value => (Set::Plain, "jost", 14.0),
    };
    Look3 { set, face, size, count }
}

// ------------------------------------------------------------------ the lettering

struct Glyph {
    s: String,
    font: TextStyle,
    boxed: bool,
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
/// Kana and ideographs, but for the long-vowel dash and the small kana.
fn japanese(c: char) -> bool {
    (('\u{3041}'..='\u{30fa}').contains(&c) || ('\u{4e00}'..='\u{9fff}').contains(&c))
        && !"ぁぃぅぇぉっゃゅょァィゥェォッャュョ".contains(c)
}
fn vowel(c: char) -> bool {
    "AEIOUYАЕЁИОУЫЭЮЯ".contains(c.to_uppercase().next().unwrap_or(c))
}

/// Which letters are inverted: never the first, not a file's extension, and no thin letter or one
/// that hangs below the line where there's another; spread over the label, never two in a row.
fn inverted(chars: &[char], seed: u32, count: Count) -> Vec<usize> {
    let n = chars.len();
    let letter = |k: usize| latin(chars[k]) || cyrillic(chars[k]) || japanese(chars[k]);
    let first = (0..n).find(|&k| !chars[k].is_whitespace()).unwrap_or(0);
    let ext = chars.iter().rposition(|&c| c == '.').filter(|&d| n - d <= 6 && n - d > 1).unwrap_or(n);
    let all = (0..ext).filter(|&k| letter(k)).count();
    let mut pool: Vec<usize> = (first + 1..ext).filter(|&k| letter(k) && !"iljtfrIgpqyQруфцщ".contains(chars[k])).collect();
    let word = |k: usize| {
        let from = (0..k).rev().find(|&j| !letter(j)).map_or(0, |j| j + 1);
        (k..n).find(|&j| !letter(j)).unwrap_or(n) - from
    };
    // Two in "of" and "of" look like a mistake.
    if pool.iter().any(|&k| word(k) > 2) && !pool.iter().any(|&k| japanese(chars[k])) {
        pool.retain(|&k| word(k) > 2 || chars[k].is_uppercase());
    }
    if pool.is_empty() {
        pool = (first + 1..n).filter(|&k| letter(k)).collect();
    }
    let want = count.of(all).min(pool.len());
    if want == 0 {
        return vec![];
    }
    if count == Count::One {
        return vec![pool[(seed / 3) as usize % pool.len()]];
    }
    let gap = if count == Count::Third { 2 } else { 3 };
    let mut out: Vec<usize> = vec![];
    for i in 0..want {
        let part = &pool[i * pool.len() / want..(i + 1) * pool.len() / want];
        let free: Vec<usize> = part.iter().copied().filter(|&k| out.last().is_none_or(|&l| k >= l + gap)).collect();
        if !free.is_empty() {
            out.push(free[(noise(seed.wrapping_add(i as u32 * 31 + 7)) * free.len() as f32) as usize % free.len()]);
        }
    }
    out
}

/// `t` in `l`'s letters.
fn glyphs(t: &str, l: Look3, seed: u32) -> Vec<Glyph> {
    let size = l.size;
    let chars: Vec<char> = t.chars().collect();
    let n = chars.len();
    let letter = |k: usize| latin(chars[k]) || cyrillic(chars[k]);
    let first = (0..n).find(|&k| !chars[k].is_whitespace()).unwrap_or(0);
    let rnd = |k: usize, salt: u32| noise(seed.wrapping_add(k as u32 * 13).wrapping_add(salt));
    let boxed = if l.set == Set::Plain { vec![] } else { inverted(&chars, seed, l.count) };
    let mixed = matches!(l.set, Set::Ransom | Set::Calm);
    // The slab letters: some vowels of each word, by chance, at most half of the word, and at
    // least one in the label.
    let mut slab: Vec<usize> = vec![];
    let mut k = 0;
    while mixed && k < n {
        if !letter(k) {
            k += 1;
            continue;
        }
        let end = (k..n).find(|&j| !letter(j)).unwrap_or(n);
        let mut some: Vec<usize> = (k..end).filter(|&j| j != first && vowel(chars[j]) && rnd(j, 9) > 0.35).collect();
        some.truncate((end - k) / 2);
        slab.extend(some);
        k = end;
    }
    let after: Vec<usize> = (first + 1..n).filter(|&k| letter(k)).collect();
    if mixed && slab.is_empty() && !after.is_empty() {
        slab.push(after[(seed / 7) as usize % after.len()]);
    }
    let lh = size * 1.26;
    let styled = |f: TextStyle| TextStyle { line_height: lh, ..f };
    let base = styled(face(l.face, size));
    let mut out: Vec<Glyph> = vec![];
    let mut run = false;
    for (k, &c) in chars.iter().enumerate() {
        let inv = boxed.contains(&k);
        if c.is_whitespace() {
            out.push(Glyph { s: c.to_string(), font: base, boxed: false, w: 0.0, space: true });
            run = false;
            continue;
        }
        let single = mixed && (letter(k) || k == first && c.is_ascii_digit());
        if !single {
            // One face: a run, cut only at an inverted letter.
            if run && !inv {
                out.last_mut().unwrap().s.push(c);
            } else {
                out.push(Glyph { s: c.to_string(), font: base, boxed: inv, w: 0.0, space: false });
            }
            run = !inv;
            continue;
        }
        run = false;
        // Besley has no Cyrillic: Jost takes its part.
        let serif = if cyrillic(c) { "jost" } else { "besley" };
        let cap = size * 0.75;
        let f = if l.set == Set::Calm {
            if k == first {
                face(serif, size * 1.1)
            } else if slab.contains(&k) {
                face(serif, size)
            } else {
                base
            }
        } else if k == first {
            face(serif, size * 18.0 / 14.0)
        } else if slab.contains(&k) {
            face(serif, size * 14.5 / 14.0)
        } else if rnd(k, 0) > 0.6 {
            let (f, ratio) = [("jost", 0.70), (serif, 0.72), (l.face, 0.72)][(rnd(k, 4) * 3.0) as usize % 3];
            face(f, cap / ratio)
        } else {
            base
        };
        out.push(Glyph { s: c.to_string(), font: styled(f), boxed: inv, w: 0.0, space: false });
    }
    for g in &mut out {
        g.w = if g.space { size * 0.27 } else { width(&g.s, g.font) + if g.boxed { size * 0.22 } else { 0.0 } };
    }
    out
}

fn total(g: &[Glyph]) -> f32 {
    g.iter().map(|g| g.w).sum()
}

/// The letters stand upright: the app sets a text as one text, which can mix faces and put a box
/// behind a letter, but can't turn one.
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
        r = r.child(e);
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
    format!(
        "{}…{}",
        c[..head].iter().collect::<String>().trim_end_matches([' ', '.', '-']),
        c[c.len() - (keep - head)..].iter().collect::<String>().trim_start_matches([' ', '.', '-'])
    )
}

/// One line in `l`'s letters at most `w` wide, cut in the middle if it's too long; and its width.
fn set_line(t: &str, l: Look3, ink: Color, ground: Color, w: f32) -> (El, f32) {
    let seed = key_seed(t);
    let mut keep = t.chars().count();
    loop {
        let g = glyphs(&kept(t, keep), l, seed);
        let tw = total(&g);
        if tw <= w || keep < 8 {
            return (drawn(g, ink, ground), tw);
        }
        keep -= (((tw - w) / (l.size * 0.62)) as usize).max(1).min(keep - 7);
    }
}

/// A text of `role` in a `w` × `h` box.
fn say(role: Role, t: &str, ink: Color, ground: Color, w: f32, h: f32) -> El {
    row().w(w).h(h).items_center().child(set_line(t, look(role), ink, ground, w).0)
}

/// A dialog's title, at most two lines of `w`, as large as fits; its height.
fn title(t: &str, w: f32) -> (El, f32) {
    title_as(t, look(Role::Title), w)
}
fn title_as(t: &str, mut l: Look3, w: f32) -> (El, f32) {
    loop {
        let mut lines: Vec<Vec<Glyph>> = vec![vec![]];
        let mut word: Vec<Glyph> = vec![];
        let mut g = glyphs(t, l, key_seed(t)).into_iter().peekable();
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
        if lines.len() <= 2 || l.size < 15.0 {
            let n = lines.len() as f32;
            let mut c = el().size(w, n * 25.0);
            for (k, l) in lines.into_iter().enumerate() {
                c = c.child(at(row().h(25.0).items_center().child(drawn(l, black(), paper())), 0.0, k as f32 * 25.0));
            }
            return (c, n * 25.0);
        }
        l.size -= 0.5;
    }
}

/// A text on its own off-white tag; and its height.
fn tag(role: Role, t: &str, most: f32, shadow: bool) -> (El, f32) {
    tag_as(t, look(role), most, shadow)
}
fn tag_as(t: &str, l: Look3, most: f32, shadow: bool) -> (El, f32) {
    let (words, ww) = set_line(t, l, black(), paper(), most);
    let (tw, h) = (ww + 28.0, l.size * 1.7);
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

/// A value, and its unit after it, small, in the plain face; one ink.
fn value(v: &str, unit: &str, ink: Color) -> El {
    let l = look(Role::Value);
    let r = row().items_baseline().child(text(v.to_owned()).font(number_font(l.size)).color(ink));
    if unit.is_empty() {
        return r;
    }
    r.gap(if unit == "%" { 1.5 } else { 4.0 }).child(text(unit.to_owned()).font(detail_font(l.size * 0.82)).color(ink))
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

const CHIP: (f32, f32) = (32.0, 24.0);

/// An appearance's chip, `k` times its size. The one in use is red in a double frame, larger.
/// None is cut: ◐ is a half-filled disc on the light one's ground.
fn chip(half: Half, st: ChipState, seed: u32, k: f32) -> El {
    let (w, h) = (CHIP.0 * k, CHIP.1 * k);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let r = |n: u32| noise(seed.wrapping_mul(37).wrapping_add(n));
    let q: Pts = vec![[-10.5 + r(1), -9.0 - r(2)], [11.0, -10.0 + 2.0 * r(3)], [9.5 + r(4), 9.0 + r(5)], [-11.0, 10.0 - 1.5 * r(6)]];
    let lift = k * if st.hover { 1.1 } else { 1.0 };
    let turn = (r(9) - 0.5) * 0.24 + if st.hover { 0.09 } else { 0.0 };
    let shape: Pts = turned(&q, turn, 0.0, 0.0).into_iter().map(|p| [cx + p[0] * lift, cy + p[1] * lift]).collect();
    let mut sh = Shape::new();
    if st.focus {
        sh = sh.fill(moved(&inflate(&shape, 1.8 * lift), 3.6 * lift, 3.4 * lift), cyan());
    } else if st.hover {
        sh = sh.fill(moved(&shape, -3.6 * lift, -2.4 * lift), cyan()).fill(moved(&shape, 3.8 * lift, 2.6 * lift), red());
    } else if !st.chosen {
        sh = sh.fill(moved(&inflate(&shape, lift), 2.6 * lift, 2.6 * lift), black());
    }
    if st.chosen {
        for (d, c) in [(5.0, paper()), (3.4, black()), (1.7, paper())] {
            sh = sh.fill(inflate(&shape, d * lift), c);
        }
    } else {
        sh = sh.fill(inflate(&shape, 1.4 * lift), paper());
    }
    let (ground, ink) = match (st.chosen, half) {
        (true, _) => (red(), white()),
        (_, Half::Dark) => (black(), paper()),
        _ => (paper(), black()),
    };
    sh = sh.fill(shape, ground);
    sh = match half {
        Half::Light => sun(sh, cx, cy, 7.2 * lift, ink),
        Half::Dark => moon(sh, cx, cy, 6.0 * lift, ink),
        Half::Both => {
            let disc = |r: f32, from: f32, by: f32| -> Pts {
                (0..=32).map(|i| from + by * i as f32 / 32.0).map(|a| [cx + a.cos() * r * lift, cy + a.sin() * r * lift]).collect()
            };
            let tau = std::f32::consts::TAU;
            sh.fill(disc(6.4, 0.0, tau), ink).fill(disc(4.7, 0.0, tau), ground).fill(disc(5.2, tau / 4.0, tau / 2.0), ink)
        }
    };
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
    body = body.child(at(say(Role::LeadName, here, paper(), grey, w - 4.0, 24.0), 0.0, 2.0));
    for (i, (t, items)) in SEASONS.into_iter().enumerate().take(n) {
        let chosen = i == 2;
        let (ink, ground) = if chosen { (white(), red()) } else { (paper(), grey) };
        let st = if chosen { State::Chosen } else { State::Rest };
        let x = 14.0 + step_offset(i);
        let end = row().gap(9.0).items_center().child(value(items, if items == "1" { "item" } else { "items" }, ink)).child(chevron(ink));
        let r = el()
            .size(w, rh)
            .child(layer(highlight(st, w, rh, 11 + i as u32 * 7), w, rh))
            .child(at(say(Role::Item, t, ink, ground, w - x - 104.0, rh), x, 0.0))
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
    let title = title("Move Series poster.jpg to", w - 66.0);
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
        return e.child(at(say(Role::Name, r.name, ink, ground, nw, h - 2.0), x, 0.0));
    }
    let mut strip = row().gap(7.0);
    for (k, half) in [Half::Both, Half::Light, Half::Dark].into_iter().enumerate() {
        strip = strip.child(chip(half, chips[k], seed + k as u32, 1.0));
    }
    e.child(at(say(Role::Name, r.name, ink, ground, nw, 22.0), x, 3.0)).child(at(strip, x - 3.0, 28.0))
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
        let (heading, hh) = tag(Role::Heading, t, w, true);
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
    shell_with(s, 9, w, title("App icon", w - 28.0), false, body_h, body, foot)
}

/// The App icon window's parts in every state.
fn icons_close() -> El {
    let (win_w, win_h) = crate::win();
    let w = win_w - 60.0;
    let col_w = (w - 18.0) / 2.0;
    let rh = 58.0;
    let mut e = el().size(win_w, win_h).fill(hex(SHEET));
    let mut y = 14.0;
    let (heading, hh) = tag(Role::Heading, "Pairs", w, true);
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

/// The approved text button at rest on the dialog's grey: its letters in a thin black outline.
fn text_button(t: &str) -> El {
    let seed = key_seed(t);
    let mut e = el();
    for k in 0..12 {
        let a = k as f32 * std::f32::consts::TAU / 12.0;
        e = e.child(lettered(t, black(), black(), seed).pin(Some(a.cos() * 1.5), Some(a.sin() * 1.5), None, None));
    }
    e.child(lettered(t, paper(), hex(SHEET), seed)).scale(0.92)
}

fn clash(s: &S) -> El {
    let w = 484.0;
    let rh = 23.0;
    let (top, end) = (32.0, 36.0);
    let title = title("S01E01.mkv of Planet Earth (2006) is already in Series · 1 of 18", w - 66.0);
    let n = (((room(title.1 / 25.0, w - 38.0) - top - end) / rh).floor() as usize).clamp(2, EPISODES.len());
    let list_h = n as f32 * rh;
    let body_h = top + list_h + end;
    let mut body = el().size(w, body_h);
    let path = say(Role::Path, "/Volumes/Archive/Series/Planet Earth (2006)/Season 1/S01E01.mkv", paper(), hex(SHEET), w - 34.0, 22.0);
    body = body.child(at(path, 0.0, 0.0)).child(at(folder_glyph(paper()), w - 24.0, 3.0));
    for (i, t) in EPISODES.iter().take(n).enumerate() {
        let chosen = i == 0;
        let (ink, ground) = if chosen { (white(), red()) } else { (paper(), hex(SHEET)) };
        let st = if chosen { State::Chosen } else { State::Rest };
        let x = 14.0 + step_offset(i);
        let e = el().size(w, rh).child(layer(highlight(st, w, rh, 31 + i as u32 * 5), w, rh)).child(at(
            say(Role::Item, t, ink, ground, w - x - 8.0, rh - 1.0),
            x,
            0.0,
        ));
        body = body.child(at(e, 0.0, top + i as f32 * rh));
    }
    let y = top + list_h + 10.0;
    let q = vec![[2.0, 1.0], [18.0, 0.0], [17.0, 17.0], [0.0, 16.0]];
    let check = Shape::new().fill(moved(&q, 3.0, 3.0), black()).fill(inflate(&q, 1.8), black()).fill(q, paper());
    body = body.child(at(el().size(20.0, 20.0).child(layer(check, 20.0, 20.0)), 4.0, y + 4.0));
    body = body.child(at(say(Role::Label, "Apply to the remaining 17", paper(), hex(SHEET), 260.0, 26.0), 34.0, y + 1.0));
    body = body.child(at(row().w(w - 4.0).h(26.0).items_center().justify_end().child(text_button("HIDE LIST")), 0.0, y));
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
    // The band stays inside the sheet.
    let (by, sel) = (y0 + 2.0 * TORRENT_H, rows > 2);
    let band = vec![
        [3.0, by + TORRENT_H / 2.0 + 2.0],
        [11.0, by + 1.0],
        [sw - 4.0, by - 1.0],
        [sw - 10.0, by + TORRENT_H - 2.0],
        [9.0, by + TORRENT_H],
    ];
    let mut sh = Shape::new().fill(moved(&sheet, 10.0, 9.0), black());
    sh = sh.fill(inflate(&sheet, 3.5), paper());
    sh = sh.fill(sheet, black());
    sh = halftone(sh, sw - 8.0, sh_h - 6.0, 6.0, hex("#1e1e1e"), |x, y| ((x / (w - 14.0)) * (y / (h - 10.0)) * 3.4 - 0.6).max(0.0));
    if sel {
        let sliver = moved(&living(sw * 0.36, TORRENT_H - 8.0, 3.0, 1.3, 7), sw * 0.6 - 8.0, by + 5.5);
        sh = sh.fill(sliver, cyan()).fill(band, red());
    }
    let mut e = el().size(w, h).child(layer(sh, w, h));
    let fixed: f32 = columns().iter().map(|c| c.1).sum();
    let (x0, cw) = (10.0, sw - 30.0);
    let name_w = cw - fixed;
    // The headings, on the approved strip.
    e = e.child(at(layer(Shape::new().fill(moved(&cut(sw - 12.0, 24.0, 12.0, 5), 6.0, 0.0), paper()), sw, 24.0), 0.0, 6.0));
    let head = |t: &str| set_line(t, look(Role::Heading), black(), paper(), 200.0).0;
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
        r = r.child(at(say(Role::Name, t.name, ink, ground, name_w - 44.0 - step, TORRENT_H), 34.0 + step, 0.0));
        let mut x = name_w + step;
        for (c, w) in columns() {
            let value = |v: &str| {
                let (v, unit) = v.split_once(' ').unwrap_or((v, ""));
                value(v, unit, ink)
            };
            let cell = match *c {
                "Progress" => (PARTS.progress)(s, &t, w - 14.0),
                "Status" => {
                    let c = if t.kind == Kind::Error { hex("#ff4a55") } else { ink };
                    self::value(t.status, "", c)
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
        .child(at(row().h(24.0).items_center().child(value("Connected", "", paper())), 46.0, 0.0))
        .child(at(
            row().w(inner - 14.0).h(24.0).items_center().justify_end().gap(8.0).child(value("↓ 68.0", "MiB/s", paper())).child(value(
                "↑ 1.5",
                "MiB/s",
                paper(),
            )),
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
    e = e.child(at(say(Role::Path, "~/Downloads/Big Buck Bunny (2008)", ink, black(), w * 0.6, 18.0), 16.0, 40.0));
    let ty = 61.0;
    e = e.child(layer(Shape::new().fill(vec![[12.0, ty + 2.0], [67.0, ty], [63.0, ty + 23.0], [6.0, ty + 25.0]], red()), w, h));
    e = e.child(at(say(Role::Label, "Files", white(), red(), 50.0, 24.0), 18.0, ty));
    e = e.child(at(say(Role::Label, "Info", ink, black(), 50.0, 24.0), 80.0, ty));
    let hy = ty + 28.0;
    let (cp, cs, co) = (168.0, 100.0, 84.0);
    let name_w = w - cp - cs - co - 34.0;
    e = e.child(layer(Shape::new().fill(moved(&cut(w - 14.0, 24.0, 12.0, 8), 6.0, hy), paper()), w, h));
    let heads = [
        ("File", 14.0, false),
        ("Progress", 14.0 + name_w, false),
        ("Size", 14.0 + name_w + cp, true),
        ("Priority", 14.0 + name_w + cp + cs + 18.0, false),
    ];
    for (t, x, right) in heads {
        let r = row().w(if right { cs } else { 120.0 }).h(24.0).items_center();
        let r = if right { r.justify_end() } else { r };
        e = e.child(at(r.child(set_line(t, look(Role::Heading), black(), paper(), 120.0).0), x, hy));
    }
    let rh = 24.0;
    let mut plain = s.clone();
    plain.selected = None;
    let fits = ((h - hy - 27.0) / rh).floor().max(0.0) as usize;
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
            .child(at(say(Role::Item, t, ink, black(), name_w - 24.0, rh), 4.0 + step_offset(k), 0.0))
            .child(at(row().h(rh).items_center().child(bar), name_w + 4.0, 0.0))
            .child(at(row().w(cs).h(rh).items_center().justify_end().child(value(v, unit, ink)), name_w + cp + 4.0, 0.0))
            .child(at(row().h(rh).items_center().child(value(prio, "", ink)), name_w + cp + cs + 22.0, 0.0));
        e = e.child(at(r, 10.0, hy + 26.0 + k as f32 * rh));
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

/// Settings' two previews, the light one's and the dark one's, leaning toward each other.
fn icon_pair() -> El {
    let one = |id: &'static str, half: Half, deg: f32, seed: u32| {
        el().size(CARD.0, 54.0).child(at(icon(&[id], seed, 0.92, deg.to_radians()), 2.0, 1.0)).child(at(
            chip(half, NO, seed, 0.66),
            34.0,
            36.0,
        ))
    };
    row().gap(6.0).child(one("full-moon", Half::Light, 10.0, 21)).child(one("dark-hour", Half::Dark, -7.5, 22))
}

fn slab_row(w: f32, h: f32, seed: u32, t: El, controls: El) -> El {
    let q = vec![[4.0, 1.0], [w, 2.5 * noise(seed)], [w - 6.0, h - 3.0], [-3.0, h - 2.0 - 2.0 * noise(seed + 1)]];
    el().size(w, h).child(layer(Shape::new().fill(q, hex(SLAB)), w, h)).child(at(t, 16.0, 0.0)).child(at(
        row().w(w - 18.0).h(h - 2.0).items_center().justify_end().child(controls),
        0.0,
        0.0,
    ))
}

fn app_icon_row(s: &S, w: f32) -> El {
    let controls = row()
        .gap(14.0)
        .items_center()
        .child(row().h(24.0).items_center().child(set_line("Dark Hour", look(Role::Name), paper(), hex(SLAB), 120.0).0))
        .child(icon_pair())
        .child((PARTS.button)(s, "ch", "CHOOSE…", false, Look::Idle));
    slab_row(w, 64.0, 92, say(Role::Label, "App icon", paper(), hex(SLAB), 220.0, 61.0), controls)
}

fn settings(s: &S) -> El {
    let (win_w, win_h) = crate::win();
    let w = win_w - 40.0;
    let ground = Shape::new().fill(vec![[0.0, 0.0], [win_w, 0.0], [win_w, win_h], [0.0, win_h]], black());
    let ground = halftone(ground, win_w, win_h, 11.0, hex("#1d1d1d"), |x, y| (6.0 - ((win_w - x) * 0.7).hypot(win_h - y) / 75.0).max(0.0));
    let scroll: f32 = env("P5_SCROLL").and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let mut root = el().size(win_w, win_h).child(layer(ground, win_w, win_h));
    let mut tabs = el().size(win_w, 46.0).fill(black());
    let mut x = win_w / 2.0 - 140.0;
    for t in ["General", "Network", "Appearance"] {
        let tw = set_line(t, look(Role::Label), white(), red(), 200.0).1 + 24.0;
        let on = t == "Appearance";
        if on {
            let q = vec![[6.0, 2.0], [tw + 2.0, 0.0], [tw - 3.0, 26.0], [-1.0, 28.0]];
            tabs = tabs.child(at(el().size(tw, 28.0).child(layer(Shape::new().fill(q, red()), tw, 28.0)), x, 10.0));
        }
        let (ink, ground) = if on { (white(), red()) } else { (paper(), black()) };
        tabs = tabs.child(at(say(Role::Label, t, ink, ground, tw, 26.0).pl(12.0), x, 10.0));
        x += tw + 8.0;
    }
    let btn = |key: &str, label: &str, look: Look| (PARTS.button)(s, key, label, false, look);
    let strip = |st: &[(Half, ChipState)], seed: u32| {
        st.iter().enumerate().fold(row().gap(8.0), |r, (k, (h, c))| r.child(chip(*h, *c, seed + k as u32, 1.0)))
    };
    let slab = hex(SLAB);
    let mut y = 54.0 - scroll;
    let (hd, hh) = tag(Role::Heading, "Themes", w, false);
    root = root.child(at(hd, 18.0, y));
    y += hh + 7.0;
    let current = row()
        .gap(16.0)
        .items_center()
        .child(strip(&[(Half::Light, NO), (Half::Dark, NO)], 3))
        .child(btn("e1", "EDIT…", Look::Idle))
        .child(btn("sv", "SAVE AS…", Look::Idle));
    root = root.child(at(slab_row(w, 46.0, 90, say(Role::Label, "Current theme", paper(), slab, 260.0, 43.0), current), 20.0, y));
    y += 49.0;
    let night = row()
        .gap(16.0)
        .items_center()
        .child(strip(&[(Half::Both, NO), (Half::Light, NO), (Half::Dark, USED)], 12))
        .child(btn("e2", "EDIT…", Look::Idle))
        .child(btn("dl", "DELETE", Look::Idle));
    root = root.child(at(slab_row(w, 46.0, 91, say(Role::Label, "Night shift", paper(), slab, 260.0, 43.0), night), 20.0, y));
    y += 63.0;
    root = root.child(at(app_icon_row(s, w), 20.0, y));
    y += 81.0;
    // Room for "200%", so the buttons stay put as it changes.
    let zoom = row()
        .items_center()
        .child(step_button("−", 5))
        .child(row().w(58.0).justify_center().child(value("100", "%", paper())))
        .child(step_button("+", 8))
        .child(el().w(16.0))
        .child(btn("mi", "ACTUAL SIZE", Look::Disabled));
    root.child(at(slab_row(w, 46.0, 93, say(Role::Label, "Zoom", paper(), slab, 260.0, 43.0), zoom), 20.0, y)).child(tabs)
}

// ------------------------------------------------------------------ the comparison sheets

fn plain(t: &str, ink: Color, w: f32) -> El {
    line(t, detail_font(12.0), ink, w, 18.0)
}

/// One sample per role, on every ground it occurs on.
fn roles() -> El {
    let (win_w, win_h) = crate::win();
    let (x0, top, rh) = (232.0, 40.0, 58.0);
    let cw = (win_w - x0) / 5.0;
    let mut e = el().size(win_w, win_h).fill(hex("#5a5a5a"));
    let slab = hex(SLAB);
    let grounds =
        [("Black", black()), ("Dialog grey", hex(SHEET)), ("Settings' strips", slab), ("White band", paper()), ("Red (selected)", red())];
    for (k, (t, _)) in grounds.iter().enumerate() {
        e = e.child(at(plain(t, white(), cw), x0 + k as f32 * cw + 14.0, 12.0));
    }
    let table: [(Role, &str, &str, [&str; 5]); 8] = [
        (Role::Title, "Title", "dialogs, sheets", ["", "", "", "App icon", ""]),
        (Role::Heading, "Heading", "sections, columns", ["", "", "", "Progress", ""]),
        (Role::LeadName, "Name, large", "pane, current folder", ["", "Сезон 5 - Дорога", "", "Big Buck Bunny", ""]),
        (Role::Name, "Name", "torrents, app icons", ["Sintel (4K)", "Calling Card", "Dark Hour", "", "Big Buck Bunny"]),
        (Role::Item, "Item", "files, folders", ["Storyboards.pdf", "シーズン6 - 長い道のり", "", "", "Season 3 - Crossroads"]),
        (Role::Path, "Path", "destination, dialogs", ["~/Downloads/Sintel", "/Volumes/Archive/Series", "", "", ""]),
        (Role::Label, "Label", "settings, checkboxes, tabs", ["Network", "Apply to all", "Current theme", "", "Appearance"]),
        (Role::Value, "Value", "figures, status, priority", ["312.0|MiB", "24|items", "100|%", "", "Checking"]),
    ];
    for (i, (role, name, place, cells)) in table.into_iter().enumerate() {
        let y = top + i as f32 * rh;
        e = e.child(at(line(name, face("nunito", 15.0), white(), 200.0, 20.0), 18.0, y + 9.0));
        e = e.child(at(plain(place, white(), 210.0), 18.0, y + 29.0));
        for (k, t) in cells.into_iter().enumerate() {
            let (gx, g) = (x0 + k as f32 * cw, grounds[k].1);
            let mut cell = el().size(cw - 3.0, rh - 3.0).fill(if t.is_empty() { hex("#525252") } else { g });
            if !t.is_empty() {
                let ink = if k == 3 {
                    black()
                } else if k == 4 {
                    white()
                } else {
                    paper()
                };
                let words = if role == Role::Value {
                    let (v, u) = t.split_once('|').unwrap_or((t, ""));
                    row().h(rh - 3.0).items_center().child(value(v, u, ink))
                } else {
                    say(role, t, ink, g, cw - 24.0, rh - 3.0)
                };
                cell = cell.child(at(words, 14.0, 0.0));
            }
            e = e.child(at(cell, gx, y));
        }
    }
    e
}

/// How many letters are inverted: the three rules side by side, in ransom letters and in one face.
fn counts() -> El {
    let (win_w, win_h) = crate::win();
    let cw = (win_w - 20.0) / 3.0;
    let mut e = el().size(win_w, win_h).fill(black());
    let rules = [
        ("A: exactly one (the original design)", Count::One),
        ("B: a third of the letters, no limit", Count::Third),
        ("C: a third, at most two", Count::Capped),
    ];
    let blocks: [(Role, &str, &[&str]); 2] = [
        (
            Role::Name,
            "Ransom",
            &[
                "Sintel (4K)",
                "Dark Hour",
                "Big Buck Bunny (2008)",
                "ubuntu-24.04.3-desktop-amd64.iso",
                "The Long Way Home (2011-2018) Complete Series [1080p]",
                "Сезон 5 - Дорога домой",
                "シーズン6 - 長い道のり",
            ],
        ),
        (
            Role::Item,
            "Inverted",
            &[
                "S01E01.mkv",
                "Storyboards.pdf",
                "Season 1 - The Beginning",
                "Planet Earth (2006)/Season 1/S01E05 - Пустыни.mkv",
                "Season 4 - The Winter Campaign (Extended Edition)",
                "Сезон 5 - Дорога домой",
                "シーズン6 - 長い道のり",
            ],
        ),
    ];
    for (k, (t, count)) in rules.into_iter().enumerate() {
        let x = 18.0 + k as f32 * cw;
        e = e.child(at(line(t, face("nunito", 14.0), white(), cw, 20.0), x, 12.0));
        let mut y = 44.0;
        for (role, what, names) in blocks {
            e = e.child(at(plain(what, hex("#b5b2ab"), cw), x, y));
            y += 22.0;
            for t in names {
                let l = Look3 { count, ..look(role) };
                e = e.child(at(row().h(27.0).items_center().child(set_line(t, l, paper(), black(), cw - 22.0).0), x, y));
                y += 27.0;
            }
            y += 14.0;
        }
    }
    e
}

/// Titles and headings: round 2's, round 2's with its capitals as written, and the two versions.
fn titles() -> El {
    let (win_w, win_h) = crate::win();
    let cw = (win_w - 16.0) / 4.0;
    let mut e = el().size(win_w, win_h).fill(hex(SHEET));
    let words = ["App icon", "Move Series poster.jpg to", "S01E01.mkv of Planet Earth (2006) is already in Series · 1 of 18"];
    let heads = ["Pairs", "Icons", "Themes", "Progress", "Priority", "Status"];
    for (k, t) in
        ["Round 2's lettering", "The same, normal capitals", "Version 1: inverted", "Version 2: calm ransom"].into_iter().enumerate()
    {
        let x = 16.0 + k as f32 * cw;
        e = e.child(at(line(t, face("nunito", 14.0), white(), cw, 20.0), x, 12.0));
        let mut y = 44.0;
        let w = cw - 46.0;
        let of = |l: Look3| match k {
            0 | 1 => Look3 { set: Set::Ransom, count: Count::One, ..l },
            2 => Look3 { set: Set::Inverted, ..l },
            _ => Look3 { set: Set::Calm, ..l },
        };
        for t in words {
            let t = if k == 0 { old_caps(t) } else { t.to_owned() };
            let (words, h) = title_as(&t, of(look(Role::Title)), w);
            let (bw, bh) = (cw - 18.0, h + 14.0);
            let q = vec![[-3.0, 2.0], [bw + 2.0, -3.0], [bw - 4.0, bh + 1.0], [6.0, bh + 1.0]];
            let bar = el().size(bw, bh).child(layer(Shape::new().fill(q, paper()), bw, bh)).child(at(words, 14.0, 7.0));
            e = e.child(at(bar, x, y));
            y += bh + 14.0;
        }
        for (i, t) in heads.into_iter().enumerate() {
            let t = if k == 0 { old_caps(t) } else { t.to_owned() };
            let (one, h) = tag_as(&t, of(look(Role::Heading)), 200.0, true);
            e = e.child(at(one, x + (i % 2) as f32 * 128.0, y));
            y += if i % 2 == 1 { h + 10.0 } else { 0.0 };
        }
    }
    e
}

/// Round 2's capitals: Phantom's own words in capitals with some vowels lowered.
fn old_caps(t: &str) -> String {
    let own = t.replace("Series poster.jpg", "").replace("S01E01.mkv", "").replace("Planet Earth (2006)", "").replace("Series", "");
    let seed = key_seed(t);
    t.split_inclusive(' ')
        .map(|w| {
            if !own.contains(w.trim()) {
                return w.to_owned();
            }
            w.chars()
                .enumerate()
                .map(
                    |(k, c)| {
                        if k > 0 && vowel(c) && noise(seed.wrapping_add(k as u32 * 13) + 9) > 0.35 { c } else { c.to_ascii_uppercase() }
                    },
                )
                .collect()
        })
        .collect()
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
        Some("roles") => roles(),
        Some("counts") => counts(),
        Some("titles") => titles(),
        _ => main_window(s, false),
    }
}
