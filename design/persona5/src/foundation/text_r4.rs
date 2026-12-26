//! Text rounds 4 and 5 (#1012): every text has a [`Role`], and one table, [`look`], says how
//! each role is set: in ransom letters (mixed faces), one letter inverted; or plain, in one face.
//! Nothing at a call site changes a role's look. `P5_SCENE` as in [`super::text_r1`], plus `lists`
//! (the main window, narrow, with names that stress the lettering), `statuses` (with the longest
//! statuses), `app-states`, `pairs` (a pair's row in every state), `roles`, and `titles` (as
//! round 3's comparison laid them out).

mod ghost;
mod panes;

pub use panes::reach;
use rune::Pixels;

use super::grounds::{self, Dir};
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
/// What's wrong, on black.
fn error_red() -> Color {
    hex("#ff4a55")
}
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
    /// A figure, a priority.
    Value,
    /// What a torrent is doing.
    Status,
    /// What the app is doing: "Connected".
    AppState,
}

/// How letters are set.
#[derive(Clone, Copy, PartialEq)]
enum Set {
    /// Mixed faces and sizes, one letter inverted.
    Ransom,
    Plain,
}

#[derive(Clone, Copy)]
struct Look4 {
    set: Set,
    face: &'static str,
    size: f32,
    /// Set in capitals, whatever the words' own are.
    caps: bool,
}
impl Look4 {
    fn cased(&self, t: &str) -> String {
        if self.caps { t.to_uppercase() } else { t.to_owned() }
    }
}

/// The table: role to look.
fn look(role: Role) -> Look4 {
    let (set, face, size) = match role {
        Role::Title => (Set::Ransom, "jost", 21.0),
        Role::Heading => (Set::Ransom, "jost", 13.5),
        Role::Name => (Set::Ransom, "nunito", 14.0),
        Role::LeadName => (Set::Ransom, "nunito", 17.0),
        Role::Item => (Set::Plain, "nunito", 13.5),
        Role::Path => (Set::Plain, "nunito", 13.0),
        Role::Label => (Set::Plain, "nunito", 14.5),
        Role::Value | Role::Status => (Set::Plain, "jost", 14.0),
        Role::AppState => (Set::Ransom, "nunito", 14.0),
    };
    Look4 { set, face, size, caps: role == Role::Status }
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

/// Which letter is inverted: never the first, not one of a file's extension, and no thin letter or one
/// that hangs below the line where there's another.
fn inverted(chars: &[char], seed: u32) -> Option<usize> {
    let n = chars.len();
    let letter = |k: usize| latin(chars[k]) || cyrillic(chars[k]) || japanese(chars[k]);
    let first = (0..n).find(|&k| !chars[k].is_whitespace()).unwrap_or(0);
    let ext = chars.iter().rposition(|&c| c == '.').filter(|&d| n - d <= 6 && n - d > 1).unwrap_or(n);
    let mut pool: Vec<usize> = (first + 1..ext).filter(|&k| letter(k) && !"iljtfrIgpqyQруфцщ".contains(chars[k])).collect();
    let word = |k: usize| {
        let from = (0..k).rev().find(|&j| !letter(j)).map_or(0, |j| j + 1);
        (k..n).find(|&j| !letter(j)).unwrap_or(n) - from
    };
    if pool.iter().any(|&k| word(k) > 2) && !pool.iter().any(|&k| japanese(chars[k])) {
        pool.retain(|&k| word(k) > 2 || chars[k].is_uppercase());
    }
    if pool.is_empty() {
        pool = (first + 1..n).filter(|&k| letter(k)).collect();
    }
    // The extension of a file named inside a sentence ("S01E01.mkv of …").
    let inner = |k: usize| {
        let dot = (0..k).rev().find(|&j| !chars[j].is_alphanumeric());
        let end = (k..n).find(|&j| !chars[j].is_alphanumeric()).unwrap_or(n);
        dot.is_some_and(|d| d > 0 && chars[d] == '.' && !chars[d - 1].is_whitespace() && end - d <= 6)
    };
    let from = (seed / 3) as usize;
    let nth = |i: usize| pool[(from + i) % pool.len()];
    (0..pool.len()).map(nth).find(|&k| !inner(k)).or((!pool.is_empty()).then(|| nth(0)))
}

/// `t` in `l`'s letters.
fn glyphs(t: &str, l: Look4, seed: u32) -> Vec<Glyph> {
    let size = l.size;
    let chars: Vec<char> = l.cased(t).chars().collect();
    let n = chars.len();
    let letter = |k: usize| latin(chars[k]) || cyrillic(chars[k]);
    let first = (0..n).find(|&k| !chars[k].is_whitespace()).unwrap_or(0);
    let rnd = |k: usize, salt: u32| noise(seed.wrapping_add(k as u32 * 13).wrapping_add(salt));
    let boxed = if l.set == Set::Plain { None } else { inverted(&chars, seed) };
    let mixed = l.set == Set::Ransom;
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
        let inv = boxed == Some(k);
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
        let f = if k == first {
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
fn set_line(t: &str, l: Look4, ink: Color, ground: Color, w: f32) -> (El, f32) {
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
    let mut l = look(Role::Title);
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
    let l = look(role);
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
/// A torrent's status, in the table's capitals; the words are the app's own.
fn status(t: &str, ink: Color) -> El {
    let l = look(Role::Status);
    text(l.cased(t)).font(number_font(l.size)).color(ink)
}
fn status_width(t: &str) -> f32 {
    let l = look(Role::Status);
    width(&l.cased(t), number_font(l.size))
}
fn chevron(ink: Color) -> El {
    el().size(7.0, 12.0).child(layer(Shape::new().fill(vec![[0.0, 1.0], [7.0, 6.0], [1.0, 12.0], [2.6, 6.2]], ink), 7.0, 12.0))
}

// ------------------------------------------------------------------ a row's motion

/// What a row is doing, as eased amounts (ADR 0010): each 0 to 1, past 1 on its overshoot.
#[derive(Clone, Copy, Default)]
struct Amounts {
    hover: f32,
    focus: f32,
    /// The red band.
    band: f32,
    /// How far a pair's halves are apart.
    open: f32,
}
impl Amounts {
    /// `st` with everything settled.
    fn of(st: State) -> Amounts {
        let on = |b: bool| f32::from(u8::from(b));
        Amounts { hover: on(st == State::Hover), focus: on(st == State::Focus), band: on(st == State::Chosen), open: on(st != State::Rest) }
    }
    /// `st` reached from wherever the row at `key` was: the highlight on its own springs, a pair's
    /// halves on the button's hover (`HOVER_IN` and `HOVER_OUT` of `gui/src/style/thieves/button.rs`).
    fn live(s: &S, key: &str, st: State) -> Amounts {
        let to = Amounts::of(st);
        let ease = |what: &str, goal: f32, spring: (f32, f32)| spring_to(s.t, &format!("{key}/{what}"), goal, spring);
        Amounts {
            hover: ease("hover", to.hover, (22.0, 1.0)),
            focus: ease("focus", to.focus, (22.0, 1.0)),
            band: ease("band", to.band, if to.band > 0.0 { (20.0, 0.55) } else { (30.0, 1.0) }),
            open: ease("open", to.open, if to.open > 0.0 { (17.0, 0.62) } else { (16.0, 1.0) }),
        }
    }
}

thread_local! {
    static REDUCED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The value at `key` on its way to `goal` at the time `t`, on a spring (ω, ζ) that keeps its speed
/// when the goal changes; with Reduced Motion, `goal` at once.
fn spring_to(t: f32, key: &str, goal: f32, (w, z): (f32, f32)) -> f32 {
    thread_local! {
        static AT: std::cell::RefCell<std::collections::HashMap<String, [f32; 3]>> = Default::default();
    }
    AT.with(|at| {
        let mut at = at.borrow_mut();
        let [x, v, last] = at.entry(key.to_owned()).or_insert([goal, 0.0, t]);
        if REDUCED.get() {
            (*x, *v) = (goal, 0.0);
        }
        let mut left = (t - *last).clamp(0.0, 1.0);
        *last = t;
        while left > 0.0 {
            let dt = left.min(1.0 / 240.0);
            left -= dt;
            *v += (w * w * (goal - *x) - 2.0 * z * w * *v) * dt;
            *x += *v * dt;
        }
        x.max(0.0)
    })
}

/// [`highlight`] at `a`, as the app's Highlight moves (`gui/src/style/thieves/highlight.rs`): the band
/// slams in from its left point and draws back to it, the shards and the zigzag fade.
fn highlight_at(a: Amounts, w: f32, h: f32, seed: u32) -> Shape {
    let out = 12.0;
    let mut sh = Shape::new();
    if a.band > 0.001 {
        let lean = 3.2 + 4.8 * noise(seed);
        let (left, right) = (4.0 - 1.2 * out, w - 2.0 + 0.8 * out);
        let band = [
            [left + 2.0 * noise(seed + 101), h / 2.0 + 2.0 + 5.0 * noise(seed + 211) - 2.5],
            [left + 12.0 + lean, 2.0],
            [right, 0.0],
            [right - 3.0 - lean, h - 3.0],
            [left + 10.0 + 0.3 * lean, h - 1.0],
        ];
        let sliver = moved(&living(w * 0.4 - 2.0 + 0.8 * out - 12.0, h - 10.0, 4.0, 1.3, seed), w * 0.6, 5.0);
        let from = band[0][0];
        let place = |p: &[[f32; 2]]| {
            let p: Pts = p.iter().map(|p| [from + (p[0] - from) * a.band, p[1]]).collect();
            turned(&p, tilt(seed, 0.0032, 0.0096) * a.band.min(1.0), w / 2.0, h / 2.0)
        };
        // The slam's overshoot ends where the room past the row does.
        let room = [[-out, -h], [w - 1.0 + out, -h], [w - 1.0 + out, 2.0 * h], [-out, 2.0 * h]];
        sh = sh.fill(clip_convex(&place(&sliver), &room), cyan()).fill(clip_convex(&place(&band), &room), red());
    }
    for (k, c) in [(a.focus, cyan()), (a.hover, red())] {
        if k > 0.001 {
            let shard = blade(10.0, h - 16.0, 3.2, seed);
            let left = shard.iter().map(|p| p[0]).fold(f32::MAX, f32::min);
            sh = sh.fill(moved(&shard, 1.0 - 0.8 * out - left, 8.0), c.alpha(k.min(1.0)));
        }
    }
    if a.hover > 0.001 {
        sh = sh.stroke(zigzag(0.0, w, h - 4.0, 8.0, 3.0), 2.2, red().alpha(a.hover.min(1.0)));
    }
    sh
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

/// An icon's card, tilted `angle` radians. One with two pictures, the light one's half at the top left,
/// is one whole card at `open` 0, its halves meeting along the diagonal; at 1 each half has its own
/// white edge along the cut and they've slid apart along it.
fn icon(ids: &[&str], seed: u32, k: f32, angle: f32, open: f32) -> El {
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
        // While they meet, the light half runs on a little under the dark one, and the dark picture a
        // little past its card: soft edges side by side would let what's under them through as a line.
        let meet = (1.0 - open / 0.12).max(0.0);
        let half = |upper: bool| {
            let (under, past) = if upper { (1.6 * meet, 1.6 * meet) } else { (0.0, 0.6 * meet) };
            let c = clip_convex(&card, &half_plane(mid, dir, upper, 0.55 * open - under));
            let p = clip_convex(&pic, &half_plane(mid, dir, upper, 1.9 * open - past));
            (c, p, if upper { SLIDE * open } else { -SLIDE * open })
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

fn icon_row(r: &IconRow, i: usize, w: f32, h: f32, a: Amounts, chips: [ChipState; 3]) -> El {
    let seed = 5 + i as u32 * 13;
    let on = a.band.min(1.0);
    let (ink, ground) = (paper().mix(white(), on), hex(SHEET).mix(red(), on));
    let px = 4.0 + 6.0 * a.hover.max(a.focus).min(1.0) * (1.0 - on);
    let x = px + CARD.0 + 8.0;
    let band_h = h - 2.0;
    let e = el()
        .size(w, h)
        .child(at(el().size(w, band_h).child(layer(highlight_at(a, w - 6.0, band_h, seed), w, band_h)), 0.0, 1.0))
        .child(at(icon(r.ids, seed, 1.0, lean(seed), a.open), px, (h - CARD.1) / 2.0));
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
const USED: ChipState = ChipState { chosen: true, ..NO };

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
            let key = format!("pair-{i}");
            let st = if which == 1 {
                State::Rest
            } else if s.selected == Some(i) {
                State::Chosen
            } else if s.hovered.as_deref() == Some(&key) {
                State::Hover
            } else {
                State::Rest
            };
            let chips = match (which, i) {
                (1, 2) => [NO, NO, USED],
                (1, 3) => [NO, USED, NO],
                _ => [NO; 3],
            };
            let mut e = icon_row(r, i + which * 6, col_w, rh, Amounts::live(s, &format!("{which}/{i}"), st), chips);
            if which == 0 {
                e = interactive(e, key, move |s| s.selected = Some(i));
            }
            lists = lists.child(at(e, (i % 2) as f32 * (col_w + 18.0), y + (i / 2) as f32 * rh));
        }
        y += rh * 3.0 + 8.0;
    }
    let pad = 24.0;
    let view = el().size(w + 2.0 * pad, body_h).clip_rounded(0.0).child(at(lists.size(w, y), pad, 0.0));
    let body = el().size(w, body_h).child(at(view, -pad, 0.0)).child(at(el().size(w, 1.0).fill(hex("#7a7a7a")), 0.0, body_h));
    let foot = row().w(w).items_center().child(el().grow(1.0)).child(button(s, &PARTS, "d-done", "DONE", true, |_| {}));
    shell_with(s, 9, w, title("App icon", w - 28.0), false, body_h, body, foot)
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

/// What the main window shows.
#[derive(Clone, Copy, PartialEq)]
enum Data {
    /// Today's stills' torrents.
    Usual,
    /// Names that stress the lettering.
    Hard,
    /// The app's longest statuses.
    Statuses,
    /// Fourteen torrents and no pane.
    Long,
    /// No torrents.
    Empty,
}

/// The torrents: name, progress, kind, status, size, down, up, peers, ETA.
fn torrents(data: Data) -> [Torrent; 6] {
    let t = |name, progress, kind, status, size, down, up, peers, eta| Torrent { name, progress, kind, status, size, down, up, peers, eta };
    let hard = data == Data::Hard;
    let w = |a: &'static str, b: &'static str| if data == Data::Statuses { b } else { a };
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
        t("Big Buck Bunny (2008)", 0.545, Kind::Checking, w("Checking", "Waiting to move"), "1.7 GiB", "–", "–", "18", "–"),
        t(
            n("archlinux-2026.11.01-x86_64.iso", "Сезон 5 - Дорога домой"),
            0.25,
            if data == Data::Statuses { Kind::Error } else { Kind::Paused },
            w("Paused", "Destination unavailable"),
            "1.2 GiB",
            "–",
            "–",
            "0",
            "–",
        ),
        t(n("Sintel (4K)", "シーズン6 - 長い道のり"), 0.0, Kind::Fetching, "Fetching info", "–", "–", "–", "–", "–"),
        t("Tears of Steel (2012)", 0.06, Kind::Error, w("Error", "Files don't match"), "3.3 GiB", "–", "–", "0", "–"),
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

/// The columns after Name, for a list `cw` wide. As in the app, Status is as wide as its longest word,
/// and columns go from the right end where Name would get too narrow.
fn columns(torrents: &[Torrent], cw: f32) -> Vec<(&'static str, f32)> {
    let status = torrents.iter().map(|t| status_width(t.status)).fold(60.0, f32::max).ceil() + 18.0;
    let mut all =
        vec![("Progress", 146.0), ("Status", status), ("Size", 78.0), ("Down", 90.0), ("Up", 82.0), ("Peers", 58.0), ("ETA", 54.0)];
    if crate::win().0 < 800.0 {
        all.truncate(3);
    }
    while cw - all.iter().map(|c| c.1).sum::<f32>() < 34.0 + 200.0 {
        all.pop();
    }
    all
}

/// `room`: the list's height, where something under it takes some of the rows' room; rows past it are
/// clipped at the sheet's box.
fn torrent_list(s: &S, w: f32, rows: usize, data: Data, room: Option<f32>) -> (El, f32) {
    // `P5_ROWS`: the rows' height, to show the app's 28 points.
    let row_h = env("P5_ROWS").map_or(TORRENT_H, |v| v.parse().expect("points"));
    let h = room.unwrap_or(40.0 + rows as f32 * row_h + 8.0);
    let (sw, sh_h) = (w - 10.0, h - 6.0);
    let d = grounds::dir();
    let y0 = 34.0;
    // The band stays inside the sheet.
    let (by, sel) = (y0 + 2.0 * row_h, rows > 2);
    let band =
        vec![[3.0, by + row_h / 2.0 + 2.0], [11.0, by + 1.0], [sw - 4.0, by - 1.0], [sw - 10.0, by + row_h - 2.0], [9.0, by + row_h]];
    let mut sh = if d == Dir::Today {
        let sheet = jagged(0.0, 0.0, sw, sh_h, 1.2, 40.0, 77);
        Shape::new().fill(moved(&sheet, 10.0, 9.0), black()).fill(inflate(&sheet, 3.5), paper()).fill(sheet, black())
    } else {
        d.sheet(sw, sh_h, 77, 0.74)
    };
    if d.sheet_dots() {
        sh = halftone(sh, sw - 8.0, sh_h - 6.0, 6.0, hex("#1e1e1e"), |x, y| ((x / (w - 14.0)) * (y / (h - 10.0)) * 3.4 - 0.6).max(0.0));
    }
    if sel {
        let sliver = moved(&living(sw * 0.36, row_h - 8.0, 3.0, 1.3, 7), sw * 0.6 - 8.0, by + 5.5);
        sh = sh.fill(sliver, cyan()).fill(band, red());
    }
    let mut e = el().size(w, h).child(layer(sh, w, h));
    let (x0, cw) = (10.0, sw - 30.0);
    let shown: Vec<Torrent> = torrents(data).into_iter().cycle().take(rows).collect();
    let columns = columns(&shown, cw);
    let fixed: f32 = columns.iter().map(|c| c.1).sum();
    let name_w = cw - fixed;
    // The headings, on the approved strip.
    e = e.child(at(layer(Shape::new().fill(moved(&cut(sw - 12.0, 24.0, 12.0, 5), 6.0, 0.0), paper()), sw, 24.0), 0.0, 6.0));
    let head = |t: &str| set_line(t, look(Role::Heading), black(), paper(), 200.0).0;
    // In the strip's middle, whose cut slopes a little against the list's own tilt.
    let head_y = |x: f32| 4.0 + 2.6 * x / sw;
    e = e.child(at(row().h(24.0).items_center().child(head("Name")), x0 + 34.0, head_y(x0)));
    let mut x = x0 + name_w;
    for (t, c) in &columns {
        let r = row().w(c - 6.0).h(24.0).items_center();
        let r = if matches!(*t, "Progress" | "Status") { r } else { r.justify_end() };
        e = e.child(at(r.child(head(t)), x + 6.0, head_y(x)));
        x += c;
    }
    let mut lines = el().size(w, sh_h - 1.0);
    for (i, t) in shown.iter().enumerate() {
        let on = i == 2;
        let (ink, ground) = if on { (white(), red()) } else { (paper(), black()) };
        let step = step_offset(i);
        let y = y0 + i as f32 * row_h;
        let mut r = el().size(cw + 8.0, row_h);
        if !on && i + 1 < rows && i != 1 {
            let rule = Shape::new().line([0.0, row_h - 0.5], [cw + 6.0, row_h - 0.5], 1.0, LineCap::Butt, hex("#333333"));
            r = r.child(layer(rule, cw + 8.0, row_h));
        }
        let play = matches!(t.kind, Kind::Paused | Kind::Error);
        r = r.child(at(row_button(play, 60 + i as u32), 2.0 + step, 7.0));
        r = r.child(at(say(Role::Name, t.name, ink, ground, name_w - 44.0 - step, row_h), 34.0 + step, 0.0));
        let mut x = name_w + step;
        for (c, w) in &columns {
            let value = |v: &str| {
                let (v, unit) = v.split_once(' ').unwrap_or((v, ""));
                value(v, unit, ink)
            };
            let cell = match *c {
                "Progress" => (PARTS.progress)(s, t, w - 14.0),
                "Status" => status(t.status, if t.kind == Kind::Error { error_red() } else { ink }),
                "Down" if t.down != "–" => speed(t.down, true),
                "Up" if t.up != "–" => speed(t.up, false),
                "Size" => value(t.size),
                "Down" => value(t.down),
                "Up" => value(t.up),
                "Peers" => value(t.peers),
                _ => value(t.eta),
            };
            let b = row().w(w - 6.0).h(row_h).items_center();
            let b = if matches!(*c, "Progress" | "Status") { b } else { b.justify_end() };
            r = r.child(at(b.child(cell), x + 6.0 - step * 0.6, 0.0));
            x += w;
        }
        lines = lines.child(at(r, x0, y));
    }
    e = e.child(at(if room.is_some() { lines.clip_rounded(0.0) } else { lines }, 0.0, 0.0));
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

/// The status bar: the approved strip and ghost, the app's state, and the speeds while it's connected.
fn status_bar(inner: f32, state: &str, speeds: bool, wrong: bool) -> El {
    let ribbon = cut(inner, 24.0, 12.0, 19);
    let strip = Shape::new();
    // The new directions run the band out to the window's edges: `Dir::status_band`.
    let strip = if grounds::dir() == Dir::Today { strip.fill(moved(&ribbon, 0.0, 4.0), paper()).fill(ribbon, black()) } else { strip };
    let ink = if wrong { error_red() } else { paper() };
    let mut e = el().size(inner, 28.0).child(layer(strip, inner, 28.0)).child(at(ghost(30.0, Some(red())), 8.0, -7.0)).child(at(
        say(Role::AppState, state, ink, black(), inner - 60.0, 24.0),
        46.0,
        0.0,
    ));
    if speeds {
        let both = row().gap(8.0).child(value("↓ 68.0", "MiB/s", paper())).child(value("↑ 1.5", "MiB/s", paper()));
        e = e.child(at(row().w(inner - 14.0).h(24.0).items_center().justify_end().child(both), 0.0, 0.0));
    }
    e.rotate(-0.004)
}

/// The list with no torrents: the app's words, in the middle of the same sheet.
fn empty_list(w: f32, h: f32) -> (El, f32) {
    let d = grounds::dir();
    let (sw, sh_h) = (w - 10.0, h - 6.0);
    let hint = "Paste a magnet link (⌘V), drop a .torrent file here, or click Add file… (⌘O)";
    let words = col()
        .size(sw, sh_h)
        .items_center()
        .justify_center()
        .gap(12.0)
        .child(set_line("No torrents", look(Role::LeadName), paper(), black(), sw - 40.0).0)
        .child(text(hint).font(face("nunito", 13.5)).color(paper()));
    (el().size(w, h).child(layer(d.quiet_sheet(sw, sh_h, 0.6), w, h)).child(words).rotate(-0.004), h)
}

fn main_window(s: &S, data: Data) -> El {
    let (win_w, win_h) = crate::win();
    // The two agreed differences from round 3's pictures (`P5_FIXES`): equal sides of 18 points to the
    // panels' boxes, and the details' one-line header under a small window's list.
    let fixes = env("P5_FIXES").is_some();
    let pad = if fixes { 18.0 } else { PADL };
    let inner = win_w - pad * 2.0;
    // The list's sheet is 10 narrower than its element.
    let list_w = if fixes { inner + 10.0 } else { inner };
    let small = win_h < 480.0;
    let d = grounds::dir();
    let rows = if small {
        5
    } else if data == Data::Long {
        14
    } else {
        6
    };
    let alone = small || matches!(data, Data::Long | Data::Empty);
    // The pane opens at `P5_OPEN` seconds, or is there from the start.
    let opened = env("P5_OPEN").map_or(-9.0, |v| v.parse::<f32>().expect("seconds"));
    let open = !alone && s.t >= opened;
    let mut root = el().size(win_w, win_h);
    root = root.child(if d == Dir::Today {
        (PARTS.background)(s, win_w, win_h)
    } else {
        let gap = 54.0 + 48.0 + rows as f32 * TORRENT_H + d.gap() / 2.0 - 3.0;
        // Well inside the panes and the status bar, whose edges aren't level.
        let (l, r) = (pad + 8.0, win_w - pad - 16.0);
        let list = [l, 62.0, r, if open { gap - 18.0 } else { gap - 28.0 }];
        let bar = [0.0, win_h - 30.0, win_w, win_h];
        grounds::hide(if open { vec![list, [l, gap + 18.0, r, win_h - 56.0], bar] } else { vec![list, bar] });
        d.window((win_w, win_h), open.then_some(gap), data == Data::Empty, s.t, s.t - opened, REDUCED.get()).instant_changes()
    });
    root = root.child(d.status_band((win_w, win_h)));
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
        .child((PARTS.button)(
            s,
            "open",
            "ADD FILE…",
            false,
            match env("P5_TOOL").as_deref() {
                Some("hover") => Look::Hover,
                Some("press") => Look::Press,
                _ => Look::Idle,
            },
        ));
    root = root.child(at(bar, pad, 12.0));
    // Collapsed, the header is all of the pane: its box, 20 under the list's and 46 off the window's foot.
    const HEADER: f32 = 36.0;
    let header = fixes && small && data == Data::Usual;
    let header_y = win_h - 46.0 - HEADER;
    let room = header.then(|| header_y - 20.0 - 54.0 + 6.0);
    let (list, list_h) =
        if data == Data::Empty { empty_list(list_w, win_h - 54.0 - 46.0) } else { torrent_list(s, list_w, rows, data, room) };
    root = root.child(at(list, pad, 54.0));

    let foot = status_bar(inner, "Connected", data != Data::Empty, false);
    let foot = at(foot, pad, win_h - if d == Dir::Today { 36.0 } else { 29.0 });
    if header {
        root = root.child(at(one_line(inner, HEADER), pad, header_y));
    }
    if !open {
        return root.child(foot);
    }

    let y = 54.0 + list_h + d.gap();
    let h = win_h - 46.0 - y;
    let w = if fixes { inner } else { inner - 10.0 };
    let sh = if d == Dir::Today {
        let pane = jagged(0.0, 0.0, w, h, 1.2, 40.0, 31);
        Shape::new().fill(moved(&pane, 8.0, 7.0), black()).fill(inflate(&pane, 3.0), paper()).fill(pane, black())
    } else {
        d.sheet(w, h, 31, 0.24)
    };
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
        e = e.child(at(r.child(set_line(t, look(Role::Heading), black(), paper(), 120.0).0), x, hy - 1.8 + 3.4 * x / w));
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
    root.child(at(e, pad, y)).child(foot)
}

/// The details pane collapsed to its header's one line, in its own panel: the name on its plate, the
/// size, and where it is, a path too long for the line cut by whole folders.
fn one_line(w: f32, h: f32) -> El {
    let (name, _) = tag(Role::LeadName, "Big Buck Bunny (2008)", w * 0.45, false);
    let path = "~/Downloads/Big Buck Bunny (2008)";
    let line = row()
        .w(w - 12.0)
        .h(h)
        .items_center()
        .gap(8.0)
        .child(name)
        .child(value("1.7", "GiB", paper()))
        .child(text("·").font(detail_font(13.0)).color(off_grey()))
        .child(text(path).font(face("nunito", 13.0)).color(paper()));
    el().size(w, h).child(layer(grounds::dir().sheet(w, h, 31, 0.5), w, h)).child(at(line, 0.0, 1.0))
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
        el().size(CARD.0, 54.0).child(at(icon(&[id], seed, 0.92, deg.to_radians(), 0.0), 2.0, 1.0)).child(at(
            chip(half, NO, seed, 0.66),
            34.0,
            36.0,
        ))
    };
    row().gap(6.0).child(one("full-moon", Half::Light, 10.0, 21)).child(one("dark-hour", Half::Dark, -7.5, 22))
}

fn slab_row(w: f32, h: f32, seed: u32, t: El, controls: El) -> El {
    let q = vec![[4.0, 1.0], [w, 2.5 * noise(seed)], [w - 6.0, h - 3.0], [-3.0, h - 2.0 - 2.0 * noise(seed + 1)]];
    el().size(w, h).child(layer(grounds::dir().settings_row(&q), w, h)).child(at(t, 16.0, 0.0)).child(at(
        row().w(w - 18.0).h(h - 2.0).items_center().justify_end().child(controls),
        0.0,
        0.0,
    ))
}

fn app_icon_row(s: &S, w: f32) -> El {
    let controls = row()
        .gap(14.0)
        .items_center()
        .child(row().h(24.0).items_center().child(set_line("Dark Hour", look(Role::Name), paper(), grounds::dir().row_fill(), 120.0).0))
        .child(icon_pair())
        .child((PARTS.button)(s, "ch", "CHOOSE…", false, Look::Idle));
    slab_row(w, 64.0, 92, say(Role::Label, "App icon", paper(), grounds::dir().row_fill(), 220.0, 61.0), controls)
}

fn settings(s: &S) -> El {
    let (win_w, win_h) = crate::win();
    let d = grounds::dir();
    // Inside the sheet, where there is one.
    let left = if d == Dir::Rays { 30.0 } else { 20.0 };
    let w = win_w - 2.0 * left;
    let ground = Shape::new().fill(vec![[0.0, 0.0], [win_w, 0.0], [win_w, win_h], [0.0, win_h]], black());
    let ground = halftone(ground, win_w, win_h, 11.0, hex("#1d1d1d"), |x, y| (6.0 - ((win_w - x) * 0.7).hypot(win_h - y) / 75.0).max(0.0));
    let scroll: f32 = env("P5_SCROLL").and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let ground =
        if d == Dir::Today { layer(ground, win_w, win_h) } else { d.settings((win_w, win_h), s.t, REDUCED.get()).instant_changes() };
    // What scrolls, clipped to the sheet where there is one.
    let mut root = el().size(win_w, if d == Dir::Rays { win_h - 17.0 } else { win_h }).clip_rounded(0.0);
    let mut tabs = el().size(win_w, 46.0).child(d.tab_band(win_w));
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
    let slab = d.row_fill();
    let mut y = if d == Dir::Today { 54.0 } else { 66.0 } - scroll;
    let (hd, hh) = tag(Role::Heading, "Themes", w, d == Dir::Poster);
    root = root.child(at(hd, left - 2.0, y));
    y += hh + 7.0;
    let current = row()
        .gap(16.0)
        .items_center()
        .child(strip(&[(Half::Light, NO), (Half::Dark, NO)], 3))
        .child(btn("e1", "EDIT…", Look::Idle))
        .child(btn("sv", "SAVE AS…", Look::Idle));
    root = root.child(at(slab_row(w, 46.0, 90, say(Role::Label, "Current theme", paper(), slab, 260.0, 43.0), current), left, y));
    y += if d == Dir::Poster { 55.0 } else { 49.0 };
    let night = row()
        .gap(16.0)
        .items_center()
        .child(strip(&[(Half::Both, NO), (Half::Light, NO), (Half::Dark, USED)], 12))
        .child(btn("e2", "EDIT…", Look::Idle))
        .child(btn("dl", "DELETE", Look::Idle));
    root = root.child(at(slab_row(w, 46.0, 91, say(Role::Label, "Night shift", paper(), slab, 260.0, 43.0), night), left, y));
    y += 63.0;
    root = root.child(at(app_icon_row(s, w), left, y));
    y += 81.0;
    // Room for "200%", so the buttons stay put as it changes.
    let zoom = row()
        .items_center()
        .child(step_button("−", 5))
        .child(row().w(58.0).justify_center().child(value("100", "%", paper())))
        .child(step_button("+", 8))
        .child(el().w(16.0))
        .child(btn("mi", "ACTUAL SIZE", Look::Disabled));
    root = root.child(at(slab_row(w, 46.0, 93, say(Role::Label, "Zoom", paper(), slab, 260.0, 43.0), zoom), left, y));
    el().size(win_w, win_h).child(ground).child(at(root, 0.0, 0.0)).child(at(tabs, 0.0, 0.0))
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
    let table: [(Role, &str, &str, [&str; 5]); 10] = [
        (Role::Title, "Title", "dialogs, sheets", ["", "", "", "App icon", ""]),
        (Role::Heading, "Heading", "sections, columns", ["", "", "", "Progress", ""]),
        (Role::LeadName, "Name, large", "pane, current folder", ["", "Сезон 5 - Дорога", "", "Big Buck Bunny", ""]),
        (Role::Name, "Name", "torrents, app icons", ["Sintel (4K)", "Calling Card", "Dark Hour", "", "Big Buck Bunny"]),
        (Role::Item, "Item", "files, folders", ["Storyboards.pdf", "シーズン6 - 長い道のり", "", "", "Season 3 - Crossroads"]),
        (Role::Path, "Path", "destination, dialogs", ["~/Downloads/Sintel", "/Volumes/Archive/Series", "", "", ""]),
        (Role::Label, "Label", "settings, checkboxes, tabs", ["Network", "Apply to all", "Current theme", "", "Appearance"]),
        (Role::Value, "Value", "figures, priority", ["312.0|MiB", "24|items", "100|%", "", "1.7|GiB"]),
        (Role::Status, "Status", "what a torrent is doing", ["Downloading", "", "", "", "Checking"]),
        (Role::AppState, "App state", "the status bar", ["Connected", "", "", "", ""]),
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
                } else if role == Role::Status {
                    row().h(rh - 3.0).items_center().child(status(t, ink))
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

/// Titles and headings, laid out as the second column of round 3's comparison, to check against it.
fn titles() -> El {
    let (win_w, win_h) = crate::win();
    let cw = (win_w - 16.0) / 4.0;
    let mut e = el().size(win_w, win_h).fill(hex(SHEET));
    let words = ["App icon", "Move Series poster.jpg to", "S01E01.mkv of Planet Earth (2006) is already in Series · 1 of 18"];
    let x = 16.0 + cw;
    let mut y = 44.0;
    for t in words {
        let (words, h) = title(t, cw - 46.0);
        let (bw, bh) = (cw - 18.0, h + 14.0);
        let q = vec![[-3.0, 2.0], [bw + 2.0, -3.0], [bw - 4.0, bh + 1.0], [6.0, bh + 1.0]];
        let bar = el().size(bw, bh).child(layer(Shape::new().fill(q, paper()), bw, bh)).child(at(words, 14.0, 7.0));
        e = e.child(at(bar, x, y));
        y += bh + 14.0;
    }
    for (i, t) in ["Pairs", "Icons", "Themes", "Progress", "Priority", "Status"].into_iter().enumerate() {
        let (one, h) = tag(Role::Heading, t, 200.0, true);
        e = e.child(at(one, x + (i % 2) as f32 * 128.0, y));
        y += if i % 2 == 1 { h + 10.0 } else { 0.0 };
    }
    e
}

/// A pair's row in every state, side by side.
fn pairs() -> El {
    let (win_w, win_h) = crate::win();
    let mut e = el().size(win_w, win_h).fill(hex(SHEET));
    let cw = (win_w - 30.0) / 4.0;
    let states = [("Idle", State::Rest), ("Pointer over it", State::Hover), ("Keyboard on it", State::Focus), ("Selected", State::Chosen)];
    for (k, (t, st)) in states.into_iter().enumerate() {
        let x = 30.0 + k as f32 * cw;
        e = e.child(at(plain(t, paper(), cw), x, 14.0));
        for (j, i) in [0, 1, 5].into_iter().enumerate() {
            let r = icon_row(&PAIRS[i], i, cw - 34.0, 58.0, Amounts::of(st), [NO; 3]);
            e = e.child(at(r, x, 46.0 + j as f32 * 74.0));
        }
    }
    e
}

/// Every state the app's status bar has words for (`client/src/display/connection.rs`), the wrong
/// ones in the error red, as the app sets them.
fn app_states() -> El {
    let (win_w, win_h) = crate::win();
    let mut e = el().size(win_w, win_h).fill(red());
    let states = [
        ("Connected", true, false),
        ("Peers can't connect", true, false),
        ("Connecting…", false, false),
        ("Starting the service…", false, false),
        ("Restarting the service…", false, false),
        ("Disconnected", false, true),
        ("Phantom was updated", false, true),
        ("An older Phantom service won't stop", false, true),
    ];
    for (k, (t, speeds, wrong)) in states.into_iter().enumerate() {
        e = e.child(at(status_bar(win_w - PADL * 2.0, t, speeds, wrong), PADL, 14.0 + k as f32 * 44.0));
    }
    e
}

/// The pointer over `base`, drawn for a clip: headless frames have none. `P5_CURSOR` is the clip's
/// pointer script, one event a line.
fn cursor(s: &S, base: El) -> El {
    thread_local! {
        static PATH: Vec<[f32; 3]> = env("P5_CURSOR").map_or(vec![], |path| {
            let number = |line: &str, key: &str| -> Option<f32> {
                let rest = line.split_once(&format!("\"{key}\":"))?.1;
                rest.split([',', '}']).next()?.trim().parse().ok()
            };
            let script = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
            script.lines().filter_map(|l| Some([number(l, "t")?, number(l, "x")?, number(l, "y")?])).collect()
        });
    }
    let Some([_, x, y]) = PATH.with(|p| p.iter().rev().find(|e| e[0] <= s.t).or(p.first()).copied()) else {
        return base;
    };
    let arrow = |d: f32| {
        let head = inflate(&[[0.0, 0.0], [11.0, 11.0], [0.0, 15.5]], d);
        (head, inflate(&[[3.2, 11.0], [5.8, 9.9], [8.8, 16.9], [6.2, 18.0]], d))
    };
    let ((edge, edge_tail), (head, tail)) = (arrow(1.3), arrow(0.0));
    let sh = Shape::new().fill(edge, white()).fill(edge_tail, white()).fill(head, black()).fill(tail, black());
    let (w, h) = crate::win();
    el().size(w, h).child(base).child(at(el().size(20.0, 20.0).child(layer(sh, 20.0, 20.0)).instant_changes().inert(), x, y))
}
pub fn scene(s: &mut S) {
    super::text_r1::scene(s);
    if env("P5_SCENE").as_deref() == Some("icons") {
        s.selected = Some(0);
    }
    // Which hover of a button it is: each tilts its own way.
    if let Some(n) = env("P5_SEED") {
        s.activations = n.parse().expect("a number");
    }
}

pub fn view(s: &S, reduced: bool) -> El {
    set_text_dir(1);
    REDUCED.set(reduced);
    let (w, h) = crate::win();
    let over = |base: El, over: El| el().size(w, h).child(base).child(at(over, 0.0, 0.0));
    match env("P5_SCENE").as_deref() {
        Some("icons") => cursor(s, over(settings(s), icons(s))),
        Some("folders") => over(main_window(s, Data::Usual), folders(s)),
        Some("clash") => over(main_window(s, Data::Usual), clash(s)),
        Some("settings") => settings(s),
        Some("lists") => main_window(s, Data::Hard),
        Some("long") => main_window(s, Data::Long),
        Some("empty") => main_window(s, Data::Empty),
        Some("stars") => grounds::stars_alone(reduced),
        Some("compare") => grounds::compare(|| main_window(s, Data::Usual), || settings(s)),
        Some("ghost-sheet") => ghost::sheet(s),
        Some("ghost-compare") => ghost::compare(s),
        Some("ghost-film") => ghost::film(s),
        Some("panes") => panes::window(s),
        Some("panes-compare") => panes::compare(s),
        Some("panes-resize") => panes::resizing(s),
        Some("statuses") => main_window(s, Data::Statuses),
        Some("roles") => roles(),
        Some("titles") => titles(),
        Some("pairs") => pairs(),
        Some("app-states") => app_states(),
        _ => main_window(s, Data::Usual),
    }
}
