//! Text round 1 (#1012): Phantom Thieves' text as roles, and the App icon sheet's own cut-outs, in
//! three directions, each drawn over whole windows. `P5_DIR` picks the direction, `P5_SCENE` the
//! window:
//! - `P5_DIR`: `1` type alone (size, slant, a number's own face), `2` tags (black sheets, white
//!   cut-out tags), `3` cut-outs (every row its own slab, ransom headings, torn stickers);
//! - `P5_SCENE`: `icons`, `folders`, `clash`, `main`, `settings`; `icons-close` and `folders-close`
//!   show the parts' states; `roles` every role on every ground, the three directions side by side.
//!
//! The dialog's frame, title bar, buttons, highlights, toggles and bars are the settled ones.

use rune::{Path, Pixels, Span, rich};

use super::titled::{CloseMark, Edge, face, one_pose, posed_slabs, title};
use super::*;
use crate::common::{set_text_dir, text_dir as dir};
use crate::slabs::{CLOSE, Content, ROOM, Recipe, slabs};
use crate::themes::{PARTS, step_offset};

pub(super) type Pts = Vec<[f32; 2]>;

// ------------------------------------------------------------------ the roles

/// The inks a row's text takes, by what it lies on.
#[derive(Clone, Copy)]
struct Inks {
    /// Names, headings, numbers.
    main: Color,
    /// Details: counts' words, sizes, the folders of a path.
    quiet: Color,
}

pub(super) fn white() -> Color {
    hex("#ffffff")
}
/// On the near-black sheets and grounds.
fn on_black() -> Inks {
    Inks { main: paper(), quiet: hex("#b4b1ac") }
}
/// On the dialogs' grey.
fn on_grey() -> Inks {
    Inks { main: paper(), quiet: hex("#cbc9c4") }
}
/// On the red band: pure white, since the off-white is only 4.3:1 there.
fn on_red() -> Inks {
    Inks { main: white(), quiet: white() }
}
/// On the off-white tags.
fn on_paper() -> Inks {
    Inks { main: black(), quiet: hex("#55524e") }
}

/// A row's name.
fn name_font(size: f32) -> TextStyle {
    match dir() {
        // Besley has no Cyrillic: those names take Jost.
        3 => TextStyle::new(size, 900.0).family(Family::Named("Besley, Jost*")),
        _ => face("nunito", size),
    }
}
/// A detail beside or under it.
pub(super) fn detail_font(size: f32) -> TextStyle {
    face("nunito", size)
}
/// A number, in every direction: Jost Heavy on the slant, as the game sets its counts.
pub(super) fn number_font(size: f32) -> TextStyle {
    face("jost", size).italic().features("'tnum' 1")
}
/// A label beside a control.
fn label_font() -> TextStyle {
    match dir() {
        3 => face("jost", 15.0),
        _ => face("nunito", 14.5),
    }
}

pub(super) fn at(e: El, x: f32, y: f32) -> El {
    e.pin(Some(x), Some(y), None, None)
}

/// One line of text in a `w` × `h` box, cut in the middle where it doesn't fit.
pub(super) fn line(t: &str, font: TextStyle, ink: Color, w: f32, h: f32) -> El {
    row().w(w).h(h).items_center().child(text(t.to_owned()).font(font).color(ink).truncate_middle().shrink().min_w(0.0))
}

/// A path: its folders quiet, the file's own name in the main ink.
fn path_line(t: &str, font: TextStyle, i: Inks, w: f32, h: f32) -> El {
    let cut = t.rfind('/').map_or(0, |k| k + 1);
    let spans = vec![Span::new(0, cut).color(i.quiet)];
    row().w(w).h(h).items_center().child(rich(t.to_owned(), spans).font(font).color(i.main).truncate_middle().shrink().min_w(0.0))
}

/// A number with its small word or unit after it: the number leads, the word is a detail.
fn number(value: &str, unit: &str, size: f32, i: Inks) -> El {
    let r = row().items_baseline().gap(5.0).child(text(value.to_owned()).font(number_font(size)).color(i.main));
    if unit.is_empty() { r } else { r.child(text(unit.to_owned()).font(detail_font(11.5)).color(i.quiet)) }
}

pub(super) fn width(t: &str, font: TextStyle) -> f32 {
    rune::text::measure(t, &[], font, None).0
}

/// A number on its own slanted off-white tag, as the torrent list's percentages are.
fn pill(value: &str, seed: u32) -> El {
    let font = number_font(14.5);
    let w = (width(value, font) + 18.0).max(32.0);
    let h = 18.0;
    let r = |k: u32| noise(seed.wrapping_mul(71).wrapping_add(k)) * 1.6;
    let q = vec![[6.0 + r(1), 0.0], [w, r(2)], [w - 6.0 + r(3), h], [0.0, h - r(4)]];
    el().size(w, h).center().child(layer(Shape::new().fill(q, paper()), w, h)).child(text(value.to_owned()).font(font).color(black()))
}

/// A section's heading, in a box `w` wide, and the box's height.
fn section(t: &str, w: f32, on_dark: bool) -> (El, f32) {
    match dir() {
        1 => {
            // The words, then a wedge that runs out into a line: a rule cut with a knife.
            let font = number_font(19.0);
            let tw = width(t, font) + 12.0;
            let h = 26.0;
            let wedge = vec![[tw + 3.0, 11.0], [w, 13.6], [w, 14.6], [tw, 18.0]];
            let e = el().size(w, h).child(layer(Shape::new().fill(wedge, paper()), w, h));
            (e.child(line(t, font, paper(), w, h)), h)
        }
        2 => {
            // The title bar's own tag, small.
            let font = face("jost", 15.5);
            let (tw, h) = (width(t, font) + 26.0, 23.0);
            let q = vec![[1.0, 3.0], [tw + 4.0, 0.0], [tw - 2.0, h - 1.0], [5.0, h + 1.0]];
            let sh = Shape::new().fill(moved(&q, 3.5, 3.5), black()).fill(q, paper());
            let words = line(t, font, black(), tw, h).pl(14.0);
            (el().size(w, h + 5.0).child(layer(sh, w, h)).child(at(words.rotate(-0.024).instant_changes(), 0.0, 0.5)), h + 5.0)
        }
        _ => {
            let h = 34.0;
            // Black scraps would vanish on a black ground.
            let dark = if on_dark { (paper(), red()) } else { (black(), paper()) };
            let e = ransom_mix(&t.to_uppercase(), 22.0, key_seed(t) % 97, &[(paper(), black()), (red(), paper()), dark], &[paper()], 0.34);
            (row().w(w).h(h).items_center().child(e), h)
        }
    }
}

/// A row that opens onto another: a sharp little blade where the ›  was.
fn chevron(ink: Color) -> El {
    el().size(7.0, 12.0).child(layer(Shape::new().fill(vec![[0.0, 1.0], [7.0, 6.0], [1.0, 12.0], [2.6, 6.2]], ink), 7.0, 12.0))
}

// ------------------------------------------------------------------ a row's state

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum State {
    Rest,
    Hover,
    /// Chosen, or a pair in use: the red band.
    Chosen,
    /// The keyboard's: the cyan shard.
    Focus,
}

/// The settled highlight round a `w` × `h` row, with 12 points of room past its edges.
pub(super) fn highlight(st: State, w: f32, h: f32, seed: u32) -> Shape {
    let out = 12.0;
    let mut sh = Shape::new();
    match st {
        State::Rest => {}
        State::Chosen => {
            let lean = 3.2 + 4.8 * noise(seed);
            let (left, right) = (4.0 - 1.2 * out, w - 2.0 + 0.8 * out);
            let band = vec![
                [left + 2.0 * noise(seed + 101), h / 2.0 + 2.0 + 5.0 * noise(seed + 211) - 2.5],
                [left + 12.0 + lean, 2.0],
                [right, 0.0],
                [right - 3.0 - lean, h - 3.0],
                [left + 10.0 + 0.3 * lean, h - 1.0],
            ];
            let sliver = moved(&living(w * 0.4 - 2.0 + 0.8 * out - 12.0, h - 10.0, 4.0, 1.3, seed), w * 0.6, 5.0);
            let turn = |p: &[[f32; 2]]| turned(p, tilt(seed, 0.0032, 0.0096), w / 2.0, h / 2.0);
            sh = sh.fill(turn(&sliver), cyan()).fill(turn(&band), red());
        }
        State::Hover | State::Focus => {
            let c = if st == State::Hover { red() } else { cyan() };
            let shard = blade(10.0, h - 16.0, 3.2, seed);
            let left = shard.iter().map(|p| p[0]).fold(f32::MAX, f32::min);
            sh = sh.fill(moved(&shard, 1.0 - 0.8 * out - left, 8.0), c);
            if st == State::Hover {
                sh = sh.stroke(zigzag(0.0, w, h - 4.0, 8.0, 3.0), 2.2, red());
            }
        }
    }
    sh
}

// ------------------------------------------------------------------ the icons' cut-outs

pub(super) fn svg_of(id: &str) -> &'static str {
    macro_rules! pick {
        ($($id:literal),*) => { match id { $($id => include_str!(concat!("../../../icons/picks/", $id, ".svg")),)* _ => panic!("{id}") } };
    }
    pick!(
        "phantom",
        "dark-hour",
        "full-moon",
        "memento-mori",
        "memento-mori-dark-hour",
        "sea-of-souls",
        "sea-of-souls-dark-hour",
        "phantom-thief",
        "phantom-thief-alt",
        "phantom-thief-alt-2",
        "calling-card",
        "black-mask"
    )
}

/// How an icon is cut: a box in points, the outline its picture is cut to, and what's round it.
struct Cut {
    size: (f32, f32),
    pts: Pts,
    /// Off-white round the picture, evenly.
    rim: f32,
    /// Under it, another outline and its colour: an uneven rim, or a shadow.
    under: Vec<(Pts, &'static str)>,
    /// How large the picture is: points per 1024 of the icon's own drawing.
    art: f32,
    /// How the picture itself is turned, in degrees, and its middle.
    turn: f32,
    mid: [f32; 2],
}

/// This direction's cut for the icon at `seed`, `k` times its size in the sheet.
fn icon_cut(seed: u32, k: f32) -> Cut {
    let r = |n: u32| noise(seed.wrapping_mul(131).wrapping_add(n));
    let scaled = |p: Pts| p.into_iter().map(|q| [q[0] * k, q[1] * k]).collect::<Pts>();
    let c = match dir() {
        1 => Cut {
            // A slanted window, its sides leaning as the title bar's and the bands' ends do.
            size: (58.0, 48.0),
            pts: vec![[11.0, 3.0], [56.0, 2.0], [47.0, 45.0], [2.0, 46.0]],
            rim: 1.6,
            under: vec![],
            art: 53.0,
            turn: 0.0,
            mid: [29.0, 23.0],
        },
        2 => {
            // A calling card thrown on the sheet: an uneven white border over a black shadow.
            let a = (3.0 + 3.0 * r(1)).to_radians() * if r(2) < 0.5 { -1.0 } else { 1.0 };
            let q = |x: f32, y: f32| turned(&[[24.0 + x, 26.0 + y]], a, 24.0, 26.0)[0];
            let pic = vec![q(-17.0, -20.0), q(17.5, -19.0), q(17.0, 18.0), q(-17.5, 19.0)];
            let card = vec![q(-20.0 - r(3), -24.0), q(21.5, -22.0 - r(4)), q(19.5 + r(5), 23.0), q(-21.5, 22.0 + r(6))];
            let shadow = moved(&card, 3.5, 3.5);
            Cut {
                size: (50.0, 54.0),
                pts: pic,
                rim: 0.0,
                under: vec![(shadow, "#0b0b0b"), (card, "#f4f2ec")],
                art: 47.0,
                turn: a.to_degrees(),
                mid: [24.0, 25.0],
            }
        }
        _ => {
            // A torn sticker: knocked corners, its foot ripped across.
            let a = (4.0 + 4.0 * r(1)).to_radians() * if r(2) < 0.5 { -1.0 } else { 1.0 };
            let (cx, cy) = (32.0, 29.0);
            let mut p =
                vec![[-23.0 + 3.0 * r(3), -21.0], [-4.0, -23.5 - 1.5 * r(4)], [22.0, -21.0 + 3.0 * r(5)], [25.0, -2.0], [22.5, 17.0]];
            let teeth = 6;
            for i in 0..=teeth {
                let x = 20.0 - 41.0 * i as f32 / teeth as f32;
                let y = if i % 2 == 0 { 22.5 } else { 17.5 } + 2.0 * r(20 + i);
                p.push([x, y]);
            }
            p.push([-25.0, -1.0]);
            let p: Pts = turned(&moved(&p, cx, cy), a, cx, cy);
            let grown = |d: f32| -> Pts {
                p.iter()
                    .map(|q| {
                        let (dx, dy) = (q[0] - cx, q[1] - cy);
                        let l = dx.hypot(dy);
                        [q[0] + dx / l * d, q[1] + dy / l * d]
                    })
                    .collect()
            };
            Cut {
                size: (64.0, 60.0),
                pts: p.clone(),
                rim: 0.0,
                under: vec![(moved(&grown(4.0), 3.0, 3.5), "#0b0b0b"), (grown(5.6), "#0b0b0b"), (grown(3.6), "#f4f2ec")],
                art: 57.0,
                turn: a.to_degrees(),
                mid: [cx, cy - 1.0],
            }
        }
    };
    Cut {
        size: (c.size.0 * k, c.size.1 * k),
        pts: scaled(c.pts),
        rim: c.rim * k,
        under: c.under.into_iter().map(|(p, c)| (scaled(p), c)).collect(),
        art: c.art * k,
        turn: c.turn,
        mid: [c.mid[0] * k, c.mid[1] * k],
    }
}

/// `ids` cut so: one icon, or a light and a dark one split on the diagonal, the light at the top left.
fn icon(ids: &[&str], seed: u32, k: f32) -> El {
    thread_local! {
        static MADE: std::cell::RefCell<std::collections::HashMap<String, Pixels>> = Default::default();
    }
    let c = icon_cut(seed, k);
    let (w, h) = c.size;
    let px = |v: f32| (v * 3.0).round();
    let key = format!("{ids:?}{seed}{k}{}", dir());
    let pixels = MADE.with(|made| {
        made.borrow_mut()
            .entry(key)
            .or_insert_with(|| {
                let list = |p: &[[f32; 2]]| p.iter().map(|q| format!("{:.2},{:.2}", q[0], q[1])).collect::<Vec<_>>().join(" ");
                // The seam runs from the bottom left to the top right of what's cut, as ◐'s.
                let (lo, hi) = c.pts.iter().fold(([f32::MAX; 2], [f32::MIN; 2]), |(l, h), p| {
                    ([l[0].min(p[0]), l[1].min(p[1])], [h[0].max(p[0]), h[1].max(p[1])])
                });
                let (a, b) = ([lo[0], hi[1]], [hi[0], lo[1]]);
                let raster = |id: &str| {
                    let svg = svg_of(id);
                    let open = svg.find('>').expect("an svg") + 1;
                    let inner = svg[open..svg.rfind("</svg>").expect("its end")]
                        .replace(r#"<rect x="100" y="100" width="824" height="824" rx="185" ry="185"/>"#, r#"<rect x="-400" y="-400" width="1824" height="1824"/>"#);
                    let under: String = c.under.iter().map(|(p, col)| format!(r#"<polygon points="{}" fill="{col}"/>"#, list(p))).collect();
                    let rim = format!(
                        r##"<polygon points="{}" fill="#f4f2ec" stroke="#f4f2ec" stroke-width="{}" stroke-linejoin="miter"/>"##,
                        list(&c.pts),
                        c.rim * 2.0
                    );
                    let seam = if ids.len() == 2 {
                        format!(
                            r##"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="#f4f2ec" stroke-width="{}"/>"##,
                            a[0] - 9.0,
                            a[1] + 9.0 * (a[1] - b[1]) / (b[0] - a[0]),
                            b[0] + 9.0,
                            b[1] - 9.0 * (a[1] - b[1]) / (b[0] - a[0]),
                            1.5 * k
                        )
                    } else {
                        String::new()
                    };
                    let s = c.art / 824.0;
                    let svg = format!(
                        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{}" height="{}" viewBox="0 0 {w} {h}"><clipPath id="cutq"><polygon points="{}"/></clipPath>{under}{rim}<g clip-path="url(#cutq)"><g transform="translate({} {}) rotate({}) scale({s}) translate(-512 -512)">{inner}</g>{seam}</g></svg>"#,
                        px(w),
                        px(h),
                        list(&c.pts),
                        c.mid[0],
                        c.mid[1],
                        c.turn
                    );
                    rune::image::svg_rgba(svg.as_bytes(), px(w).max(px(h)) as u32).expect("an icon")
                };
                let (pw, ph, mut rgba) = raster(ids[0]);
                if let Some(dark) = ids.get(1) {
                    let (_, _, other) = raster(dark);
                    let k = pw as f32 / w;
                    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                    let l = dx.hypot(dy);
                    for y in 0..ph {
                        for x in 0..pw {
                            let (fx, fy) = ((x as f32 + 0.5) / k, (y as f32 + 0.5) / k);
                            // Below the seam: the dark one.
                            let d = (dx * (fy - a[1]) - dy * (fx - a[0])) / l * k;
                            let m = (d + 0.5).clamp(0.0, 1.0);
                            let i = ((y * pw + x) * 4) as usize;
                            for j in i..i + 4 {
                                rgba[j] = (rgba[j] as f32 * (1.0 - m) + other[j] as f32 * m).round() as u8;
                            }
                        }
                    }
                }
                Pixels::from_rgba(pw, ph, rgba)
            })
            .clone()
    });
    el().size(w, h).pixels(&pixels)
}

// ------------------------------------------------------------------ the light, both and dark chips

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Half {
    Both,
    Light,
    Dark,
}

#[derive(Clone, Copy, Default)]
pub(super) struct ChipState {
    pub(super) hover: bool,
    pub(super) chosen: bool,
    pub(super) focus: bool,
}

pub(super) fn sun(mut sh: Shape, cx: f32, cy: f32, r: f32, c: Color) -> Shape {
    sh = sh.fill(circle(cx, cy, r * 0.48), c);
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::TAU / 8.0 + 0.2;
        let p = |a: f32, r: f32| [cx + a.cos() * r, cy + a.sin() * r];
        sh = sh.fill(vec![p(a - 0.24, r * 0.62), p(a, r * 1.08), p(a + 0.24, r * 0.62)], c);
    }
    sh
}

pub(super) fn moon(sh: Shape, cx: f32, cy: f32, r: f32, c: Color) -> Shape {
    let p = |x: f32, y: f32| [cx + x * r, cy + y * r];
    let path = Path::new()
        .move_to(p(0.35, -1.0))
        .cubic_to(p(-0.55, -1.0), p(-1.0, -0.4), p(-0.95, 0.15))
        .cubic_to(p(-0.9, 0.75), p(-0.3, 1.1), p(0.25, 1.0))
        .cubic_to(p(0.65, 0.93), p(0.9, 0.7), p(1.0, 0.35))
        .cubic_to(p(0.45, 0.6), p(-0.1, 0.4), p(-0.25, -0.05))
        .cubic_to(p(-0.38, -0.45), p(-0.1, -0.85), p(0.35, -1.0))
        .close();
    sh.fill_path(&path, c)
}

const CHIP: (f32, f32) = (32.0, 24.0);

/// One chip in its [`CHIP`] box, on `band` (the red band) or not.
fn chip(half: Half, st: ChipState, seed: u32, on_band: bool) -> El {
    let (w, h) = CHIP;
    let (cx, cy) = (w / 2.0, h / 2.0);
    let r = |n: u32| noise(seed.wrapping_mul(37).wrapping_add(n));
    let n = match half {
        Half::Both => 0,
        Half::Light => 1,
        Half::Dark => 2,
    };
    // The cut, round the middle.
    let q: Pts = match dir() {
        1 => vec![[-9.0, -9.5], [13.5, -9.5], [9.0, 9.5], [-13.5, 9.5]],
        2 => vec![[-10.5 + r(1), -9.0 - r(2)], [11.5, -10.0 + 2.0 * r(3)], [9.5 + r(4), 9.0 + r(5)], [-11.5, 10.0 - 1.5 * r(6)]],
        _ => match n {
            // Three scraps, each torn its own way.
            0 => vec![[-12.0, -8.0], [0.0, -11.0], [12.0, -9.0], [11.0, 8.0], [-1.0, 10.5], [-11.0, 9.0]],
            1 => vec![[-11.0, -10.0], [10.0, -8.5], [12.5, 1.0], [9.5, 10.0], [-12.0, 8.0]],
            _ => vec![[-10.0, -8.5], [11.5, -10.5], [10.5, 9.0], [-3.0, 10.5], [-12.5, 6.5]],
        },
    };
    let lift = if st.chosen && dir() == 3 {
        1.0
    } else if st.chosen {
        1.16
    } else if st.hover {
        1.1
    } else {
        1.0
    };
    let turn = match dir() {
        1 => 0.0,
        2 => (r(9) - 0.5) * 0.16,
        _ => (r(9) - 0.5) * 0.3,
    } + if st.hover { 0.09 } else { 0.0 };
    let place = |p: &[[f32; 2]]| -> Pts { turned(p, turn, 0.0, 0.0).into_iter().map(|p| [cx + p[0] * lift, cy + p[1] * lift]).collect() };
    let shape = place(&q);
    let mut sh = Shape::new();
    if st.focus {
        sh = sh.fill(inflate(&moved(&shape, 3.6, 3.4), 1.8), cyan());
    } else if st.hover {
        sh = sh.fill(moved(&shape, -3.6, -2.4), cyan()).fill(moved(&shape, 3.8, 2.6), red());
    } else if !st.chosen && dir() > 1 {
        sh = sh.fill(moved(&shape, 2.6, 2.6), black());
    }
    if st.chosen && dir() == 3 {
        // The scrap in use sits on a burst.
        let (rim, c) = if on_band { (black(), paper()) } else { (black(), red()) };
        sh = sh.fill(burst(cx, cy, 15.0, 22.0, 11, 0.2, seed), rim).fill(burst(cx, cy, 13.4, 19.6, 11, 0.2, seed), c);
    }
    // The faces: off-white for light, black in an off-white line for dark, half and half for both.
    // The one in use is red in directions 1 and 2, in a rim no other has.
    let chosen_red = st.chosen && dir() < 3;
    if st.chosen && dir() == 3 {
        sh = sh.fill(inflate(&shape, 2.4), if on_band { black() } else { paper() });
    } else if st.chosen {
        sh = sh.fill(inflate(&shape, 4.2), black()).fill(inflate(&shape, 2.4), paper());
    } else {
        sh = sh.fill(inflate(&shape, 1.4), paper());
    }
    let (light, dark) = if chosen_red { (red(), red()) } else { (paper(), black()) };
    let (ink_l, ink_d) = if chosen_red { (white(), white()) } else { (black(), paper()) };
    match half {
        Half::Light => sh = sun(sh.fill(shape.clone(), light), cx, cy, 7.2 * lift, ink_l),
        Half::Dark => sh = moon(sh.fill(shape.clone(), dark), cx, cy, 6.0 * lift, ink_d),
        Half::Both => {
            let far = 60.0;
            // The seam from the bottom left to the top right.
            let (a, b) = ([cx - far, cy + far * 0.75], [cx + far, cy - far * 0.75]);
            let below = vec![a, b, [cx + far, cy + far], [cx - far, cy + far]];
            sh = sh.fill(shape.clone(), light);
            let under = clip_convex(&shape, &below);
            if under.len() >= 3 && !chosen_red {
                sh = sh.fill(under, dark);
            }
            let disc = circle(cx, cy, 6.0 * lift);
            if chosen_red {
                sh = sh.fill(circle(cx, cy, 6.8 * lift), white());
                let half = clip_convex(&circle(cx, cy, 5.0 * lift), &below);
                sh = sh.fill(half, red());
            } else {
                sh = sh.fill(disc.clone(), ink_l);
                sh = sh.fill(clip_convex(&disc, &below), ink_d);
            }
        }
    }
    if st.chosen && dir() == 2 {
        // A star pinned on its lower corner, clear of the name: the one in use, in shape as well as colour.
        let (sx, sy) = (cx + 13.0, cy + 9.0);
        let star = |r: f32| -> Pts {
            (0..10)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_2 + 0.25 + i as f32 * std::f32::consts::PI / 5.0;
                    let r = if i % 2 == 0 { r } else { r * 0.45 };
                    [sx + a.cos() * r, sy + a.sin() * r]
                })
                .collect()
        };
        sh = sh.fill(star(9.6), black()).fill(star(7.2), paper());
    }
    el().size(w, h).child(layer(sh, w, h))
}

// ------------------------------------------------------------------ the dialog's frame

/// The settled dialog round `body` (`body_h` tall) and `foot`, at rest, its content `w` wide.
#[allow(clippy::too_many_arguments)]
fn shell(s: &S, seed: u32, w: f32, words: (&'static str, &'static str, &'static str), close: bool, body_h: f32, body: El, foot: El) -> El {
    let font = TextStyle { line_height: 25.0, ..face("jost", 23.0) };
    let titled = title(font, words, w - if close { 66.0 } else { 28.0 }, black(), black());
    shell_with(s, seed, w, titled, close, body_h, body, foot)
}

/// The same frame round any title: its lines and their height.
#[allow(clippy::too_many_arguments)]
pub(super) fn shell_with(s: &S, seed: u32, w: f32, (title_el, title_h): (El, f32), close: bool, body_h: f32, body: El, foot: El) -> El {
    let win = crate::win();
    let (win_w, win_h) = win;
    let bar_tilt = 1.6f32;
    let bar_w = if close { w - 38.0 } else { w };
    let (bar_h, head_h) = head(title_h, bar_w);
    let (g1, g2) = gaps();
    let body_y = head_h + g1;
    let foot_y = body_y + body_h + g2;
    let h = foot_y + BAR_H;
    let (x0, y0) = ((win_w - w) / 2.0, (win_h - h) / 2.0);
    let bar_y = (head_h - bar_h) / 2.0 + 1.0;
    let ends = turned(&[[-3.0, 2.0], [bar_w + 5.0, -5.0]], -bar_tilt.to_radians(), bar_w / 2.0, bar_h / 2.0);
    let slope = (ends[1][1] - ends[0][1]) / (ends[1][0] - ends[0][0]);
    let top = [0.0, w].map(|x| bar_y + ends[0][1] + slope * (x - ends[0][0]));
    let quads = slabs(&Recipe::seeded(seed), Content { w, h, top }, &CLOSE, win);
    let quad = vec![[-3.0, 2.0], [bar_w + 5.0, -5.0], [bar_w - 2.0, bar_h + 1.0], [6.0, bar_h + 1.0]];
    let bar = el()
        .size(bar_w, bar_h)
        .child(layer(Shape::new().fill(quad, paper()), bar_w, bar_h))
        .child(at(title_el, 14.0, (bar_h - title_h) / 2.0))
        .rotate(-bar_tilt.to_radians());
    let mut content = el().size(w, h).child(at(bar, 0.0, bar_y)).child(at(body, 0.0, body_y)).child(at(foot, 0.0, foot_y));
    if close {
        content = content.child(CloseMark::of(&quads).draw(s));
    }
    let edge = Edge::of(34, seed).fitted(&quads, (x0, y0), win);
    el().size(win_w, win_h)
        .child(dialog_scrim(s, 21, 1.0))
        .child(posed_slabs(&quads, &one_pose(Ok(9.0)), edge, (x0, y0)))
        .child(at(content, x0, y0))
}

pub(super) fn head(title_h: f32, bar_w: f32) -> (f32, f32) {
    let bar_h = title_h + 14.0;
    (bar_h, bar_h + bar_w * 1.6f32.to_radians().sin() + 4.0)
}
pub(super) fn gaps() -> (f32, f32) {
    if crate::win().1 < 480.0 { (8.0, 6.0) } else { (20.0, 18.0) }
}
/// The body's room in this window under a title `lines` long.
pub(super) fn room(lines: f32, bar_w: f32) -> f32 {
    let (g1, g2) = gaps();
    crate::win().1 - 2.0 * ROOM[1] - head(lines * 25.0, bar_w).1 - g1 - g2 - BAR_H
}

/// The black sheet a list lies on in direction 2, in a `w` × `h` box, reaching a little past it.
fn sheet(w: f32, h: f32) -> Shape {
    // Inside the dialog's own edge where the dialog fills the window.
    let out = if w > crate::win().0 - 100.0 { 10.0 } else { 15.0 };
    Shape::new().fill(vec![[-out, -2.0], [w + 9.0, -9.0], [w + 15.0, h + 2.0], [-8.0, h + 8.0]], black())
}

/// The slab under row `seed` in direction 3: black, both ends cut its own way.
fn slab(w: f32, h: f32, seed: u32) -> Pts {
    let r = |k: u32| noise(seed.wrapping_mul(173).wrapping_add(k));
    let lean = 4.0 + 6.0 * r(1);
    vec![[-8.0 + 5.0 * r(2) + lean, 1.0 + 1.5 * r(3)], [w - 2.0, 1.0], [w - 4.0 - lean, h - 1.0 - 1.5 * r(4)], [-8.0 + 5.0 * r(5), h - 1.0]]
}

// ------------------------------------------------------------------ Move to Folder…

pub(super) const SEASONS: [(&str, &str); 8] = [
    ("Season 1 - The Beginning", "12"),
    ("Season 2 - Into the Dark", "24"),
    ("Season 3 - Crossroads", "3"),
    ("Season 4 - The Winter Campaign (Director's Cut, Extended Edition)", "118"),
    ("Сезон 5 - Дорога домой", "8"),
    ("シーズン6 - 長い道のり", "13"),
    ("Season 7 - Reckoning", "1"),
    ("Season 8 - Endgame", "10"),
];

/// A folder's row in a `w` × `h` box.
fn folder_row(i: usize, w: f32, h: f32, st: State) -> El {
    let (name, items) = SEASONS[i];
    let word = if items == "1" { "item" } else { "items" };
    let seed = 11 + i as u32 * 7;
    let chosen = st == State::Chosen;
    let ground = if dir() == 1 { on_grey() } else { on_black() };
    let inks = if chosen { on_red() } else { ground };
    let step = step_offset(i) + if matches!(st, State::Hover | State::Focus) { 8.0 } else { 0.0 };
    let mut sh = Shape::new();
    if dir() == 2 && !chosen && i + 1 < SEASONS.len() {
        sh = sh.line([0.0, h - 0.5], [w, h - 0.5], 1.0, LineCap::Butt, hex("#383838"));
    }
    let slab_w = w - 10.0 * noise(seed + 3);
    if dir() == 3 && !chosen {
        sh = sh.fill(slab(slab_w, h, seed), black());
    }
    let r = el().size(w, h).child(layer(sh, w, h)).child(layer(highlight(st, w, h, seed), w, h));
    let name_x = 12.0 + step;
    // Three digits need a wider end piece.
    let tag_w = if items.len() > 2 { 102.0 } else { 92.0 };
    let right = if dir() == 1 { 96.0 } else { tag_w + 24.0 };
    let r = r.child(at(line(name, name_font(15.0), inks.main, w - name_x - right, h), name_x, 0.0));
    let end = match dir() {
        1 => row().gap(9.0).items_center().child(number(items, word, 18.0, inks)).child(chevron(inks.main)),
        2 => row()
            .gap(9.0)
            .items_center()
            .child(
                row().gap(5.0).items_center().child(pill(items, seed)).child(text(word).font(detail_font(11.5)).color(inks.quiet).w(32.0)),
            )
            .child(chevron(inks.main)),
        _ => {
            // The number's own off-white end piece, on the slab's cut.
            let (tw, th) = (tag_w, h - 4.0);
            let l = 5.0 + 4.0 * noise(seed + 8);
            let tag = vec![[l + 2.0, 0.0], [tw, 1.0], [tw - l, th], [0.0, th - 1.0]];
            el().size(tw, th).child(layer(Shape::new().fill(tag, paper()), tw, th)).child(
                row()
                    .size(tw - 12.0, th)
                    .justify_end()
                    .items_center()
                    .gap(8.0)
                    .child(number(items, word, 16.0, on_paper()))
                    .child(chevron(black())),
            )
        }
    };
    let back = if dir() == 3 { w - slab_w } else { 6.0 - step_offset(i) * 0.5 };
    r.child(at(row().w(w - back.max(0.0)).h(h).items_center().justify_end().child(end), 0.0, 0.0))
}

fn folders(s: &S) -> El {
    let w = 484.0;
    let here = "The Long Way Home (2011-2018) Complete Series [1080p]";
    let rh = if dir() == 3 { 30.0 } else { 28.0 };
    let top = 30.0;
    let n = (((room(1.0, w - 38.0) - top) / rh).floor() as usize).min(SEASONS.len());
    let body_h = top + n as f32 * rh;
    let mut body = el().size(w, body_h);
    let ground = if dir() == 2 { on_black() } else { on_grey() };
    if dir() == 2 {
        body = body.child(layer(sheet(w, body_h), w, body_h));
    }
    // Where this list is: a label over it, not a row.
    let font = if dir() == 3 { face("jost", 14.0) } else { detail_font(12.5) };
    body = body.child(at(line(here, font, if dir() == 3 { ground.main } else { ground.quiet }, w - 8.0, 20.0), 2.0, 2.0));
    for i in 0..n {
        let st = if i == 2 { State::Chosen } else { State::Rest };
        body = body.child(at(folder_row(i, w, rh, st), 0.0, top + i as f32 * rh));
    }
    let foot = row()
        .w(w)
        .items_center()
        .gap(8.0)
        .child(button(s, &PARTS, "d-use", "NEW FOLDER…", false, |_| {}))
        .child(el().grow(1.0))
        .child(button(s, &PARTS, "d-cancel", "CANCEL", false, |_| {}))
        .child(button(s, &PARTS, "d-move", "MOVE", true, |_| {}));
    shell(s, 4, w, ("Move ", "Series poster.jpg", " to"), true, body_h, body, foot)
}

/// The folder list's states, close up.
fn folders_close() -> El {
    let (win_w, win_h) = crate::win();
    let w = win_w - 60.0;
    let rh = if dir() == 3 { 30.0 } else { 28.0 };
    let h = 30.0 + rh * 7.0;
    let mut body = el().size(w, h);
    if dir() == 2 {
        body = body.child(layer(sheet(w, h), w, h));
    }
    let font = if dir() == 3 { face("jost", 14.0) } else { detail_font(12.5) };
    let ground = if dir() == 2 { on_black() } else { on_grey() };
    body = body.child(at(
        line("The Long Way Home (2011-2018) Complete Series [1080p]", font, if dir() == 3 { ground.main } else { ground.quiet }, w, 20.0),
        2.0,
        2.0,
    ));
    let states = [State::Rest, State::Hover, State::Chosen, State::Rest, State::Focus, State::Rest, State::Rest];
    for (i, st) in states.into_iter().enumerate() {
        body = body.child(at(folder_row(i, w, rh, st), 0.0, 30.0 + i as f32 * rh));
    }
    el().size(win_w, win_h).fill(hex("#424242")).child(at(body, 30.0, (win_h - h) / 2.0))
}

// ------------------------------------------------------------------ the App icon sheet

pub(super) struct IconRow {
    pub(super) ids: &'static [&'static str],
    pub(super) name: &'static str,
    pub(super) chips: bool,
}
const fn pair(ids: &'static [&'static str], name: &'static str) -> IconRow {
    IconRow { ids, name, chips: false }
}
const fn one(ids: &'static [&'static str], name: &'static str) -> IconRow {
    IconRow { ids, name, chips: true }
}
pub(super) const PAIRS: [IconRow; 6] = [
    pair(&["full-moon", "dark-hour"], "Dark Hour"),
    pair(&["memento-mori", "memento-mori-dark-hour"], "Memento Mori"),
    pair(&["sea-of-souls", "sea-of-souls-dark-hour"], "Sea of Souls"),
    pair(&["phantom-thief", "phantom-thief-alt"], "Phantom Thief (Alt)"),
    pair(&["phantom-thief", "phantom-thief-alt-2"], "Phantom Thief (Alt 2)"),
    pair(&["black-mask", "calling-card"], "Calling Card"),
];
pub(super) const ICONS: [IconRow; 6] = [
    one(&["phantom"], "Follow theme"),
    one(&["phantom"], "Phantom"),
    one(&["dark-hour"], "Dark Hour"),
    one(&["full-moon"], "Full Moon"),
    one(&["memento-mori-dark-hour"], "Memento Mori (Dark Hour)"),
    one(&["memento-mori"], "Memento Mori"),
];

/// The sheet's row, 54 high as today: the picture, the name, and an icon's three chips under it.
fn icon_row(r: &IconRow, i: usize, w: f32, h: f32, st: State, chips: [ChipState; 3]) -> El {
    let seed = 5 + i as u32 * 13;
    let chosen = st == State::Chosen;
    let ground = if dir() == 1 { on_grey() } else { on_black() };
    let inks = if chosen { on_red() } else { ground };
    let hover = if matches!(st, State::Hover | State::Focus) { 6.0 } else { 0.0 };
    let mut sh = Shape::new();
    if dir() == 3 && !chosen {
        let inset = if r.chips { 3.0 } else { 6.0 };
        let q = slab(w - 28.0 - 6.0 * noise(seed + 2), h - 2.0 * inset, seed);
        sh = sh.fill(moved(&q, 28.0, inset), black());
        // Its left end is under the sticker.
    }
    let pic = icon(r.ids, seed, 1.0);
    let c = icon_cut(seed, 1.0);
    let (pw, ph) = c.size;
    let px = if dir() == 3 { 3.0 } else { 6.0 } + hover;
    let x = px + pw + if dir() == 3 { 6.0 } else { 12.0 };
    let band_h = h - 2.0;
    let e = el()
        .size(w, h)
        .child(layer(sh, w, h))
        .child(at(el().size(w, band_h).child(layer(highlight(st, w - 6.0, band_h, seed), w, band_h)), 0.0, 1.0))
        .child(at(pic, px, ((h - ph) / 2.0).round()));
    let name_w = w - x - if dir() == 3 { 16.0 } else { 10.0 };
    // Besley runs wider than Nunito.
    let size = if dir() == 3 { 14.5 } else { 15.5 };
    if !r.chips {
        return e.child(at(line(r.name, name_font(size), inks.main, name_w, h - 2.0), x, 0.0));
    }
    let mut strip = row().gap(if dir() == 3 { 10.0 } else { 6.0 });
    for (k, half) in [Half::Both, Half::Light, Half::Dark].into_iter().enumerate() {
        strip = strip.child(chip(half, chips[k], seed + k as u32, chosen));
    }
    e.child(at(line(r.name, name_font(size - 1.0), inks.main, name_w, 20.0), x, if dir() == 3 { 5.0 } else { 4.0 })).child(at(
        strip,
        x - 3.0,
        if dir() == 3 { 32.0 } else { 25.0 },
    ))
}

fn chips_of(i: usize) -> [ChipState; 3] {
    let c = |hover, chosen, focus| ChipState { hover, chosen, focus };
    let no = ChipState::default();
    match i {
        // Dark Hour in the dark, Full Moon in the light; the pointer over one of Phantom's.
        2 => [no, no, c(false, true, false)],
        3 => [no, c(false, true, false), no],
        1 => [no, c(true, false, false), no],
        _ => [no; 3],
    }
}

/// The sheet's two lists, `w` wide, and how tall they are. `scroll` hides that much off the top.
fn icon_lists(w: f32) -> (El, f32) {
    let col_w = (w - 18.0) / 2.0;
    let mut body = el();
    let mut y = 0.0;
    for (which, (t, list)) in [("Pairs", &PAIRS), ("Icons", &ICONS)].into_iter().enumerate() {
        let (heading, hh) = section(t, w, false);
        // Room for a burst under the name.
        let rh = if dir() == 3 && which == 1 { 66.0 } else { 58.0 };
        let rows_h = rh * 3.0;
        if dir() == 2 {
            // The list's black sheet, the tag lying over its top edge.
            let top = y + hh - 8.0;
            body =
                body.child(at(el().size(w, rows_h + 10.0).child(layer(sheet(w - 2.0, rows_h + 10.0), w, rows_h + 10.0)), 0.0, top + 6.0));
        }
        body = body.child(at(heading, 0.0, y));
        y += hh + if dir() == 2 { 8.0 } else { 5.0 };
        for (i, r) in list.iter().enumerate() {
            let st = match (which, i) {
                (0, 0) => State::Chosen,
                (0, 3) => State::Focus,
                _ => State::Rest,
            };
            let chips = if which == 1 { chips_of(i) } else { Default::default() };
            let at_x = (i % 2) as f32 * (col_w + 18.0);
            body = body.child(at(icon_row(r, i + which * 6, col_w, rh, st, chips), at_x, y + (i / 2) as f32 * rh));
        }
        y += rows_h + if dir() == 2 { 16.0 } else { 10.0 };
    }
    (body.size(w, y), y)
}

fn icons(s: &S) -> El {
    let win_w = crate::win().0;
    let w = 600.0f32.min(win_w - 80.0);
    let body_h = room(1.0, w).min(394.0);
    let (lists, _) = icon_lists(w);
    let pad = 24.0;
    let view = el().size(w + 2.0 * pad, body_h).clip_rounded(0.0).child(at(lists, pad, 0.0));
    let body = el().size(w, body_h).child(at(view, -pad, 0.0)).child(at(el().size(w, 1.0).fill(hex("#7a7a7a")), 0.0, body_h));
    let foot = row().w(w).items_center().child(el().grow(1.0)).child(button(s, &PARTS, "d-done", "DONE", true, |_| {}));
    shell(s, 9, w, ("App icon", "", ""), false, body_h, body, foot)
}

/// The sheet's parts in every state, close up.
fn icons_close() -> El {
    let (win_w, win_h) = crate::win();
    let w = win_w - 60.0;
    let col_w = (w - 18.0) / 2.0;
    let rh = if dir() == 3 { 66.0 } else { 58.0 };
    let mut e = el().size(win_w, win_h).fill(hex("#424242"));
    let c = |hover, chosen, focus| ChipState { hover, chosen, focus };
    let no = ChipState::default();
    let mut y = 14.0;
    let (heading, hh) = section("Pairs", w, false);
    if dir() == 2 {
        let sheet_h = rh * 3.0 + 10.0;
        e = e.child(at(el().size(w, sheet_h).child(layer(sheet(w - 2.0, sheet_h), w, sheet_h)), 30.0, y + hh - 2.0));
    }
    e = e.child(at(heading, 30.0, y));
    y += hh + 8.0;
    let rows: [(&IconRow, usize, State, [ChipState; 3]); 6] = [
        (&PAIRS[0], 0, State::Chosen, [no; 3]),
        (&PAIRS[3], 3, State::Focus, [no; 3]),
        (&PAIRS[5], 5, State::Hover, [no; 3]),
        (&ICONS[2], 8, State::Rest, [no, no, c(false, true, false)]),
        (&ICONS[1], 7, State::Rest, [c(true, false, false), no, c(false, false, true)]),
        (&ICONS[5], 11, State::Chosen, [c(false, true, false), no, no]),
    ];
    for (k, (r, i, st, chips)) in rows.into_iter().enumerate() {
        let x = 30.0 + (k % 2) as f32 * (col_w + 18.0);
        e = e.child(at(icon_row(r, i, col_w, rh, st, chips), x, y + (k / 2) as f32 * rh));
    }
    y += rh * 3.0 + if dir() == 2 { 26.0 } else { 16.0 };
    // The chips: a column per state.
    let states = [("Idle", no), ("Hover", c(true, false, false)), ("In use", c(false, true, false)), ("Keyboard", c(false, false, true))];
    for (k, (label, st)) in states.into_iter().enumerate() {
        let x = 34.0 + k as f32 * (w / 4.0);
        e = e.child(at(line(label, detail_font(11.5), on_grey().quiet, 100.0, 16.0), x, y));
        for (j, half) in [Half::Both, Half::Light, Half::Dark].into_iter().enumerate() {
            e = e.child(at(chip(half, st, 40 + j as u32, false), x - 3.0 + j as f32 * 42.0, y + 24.0));
        }
    }
    e
}

// ------------------------------------------------------------------ the conflict dialog, Show all

pub(super) const EPISODES: [&str; 8] = [
    "Planet Earth (2006)/Season 1/S01E01.mkv",
    "Planet Earth (2006)/Season 1/S01E02.mkv",
    "Planet Earth (2006)/Season 1/S01E03.mkv",
    "Planet Earth (2006)/Season 1/S01E04.mkv",
    "Planet Earth (2006)/Season 1/S01E05 - Пустыни.mkv",
    "Planet Earth (2006)/Season 1/S01E06 - 氷の世界.mkv",
    "Planet Earth (2006)/Season 2/S02E01.mkv",
    "Planet Earth (2006)/Season 2/S02E02.mkv",
];

fn clash(s: &S) -> El {
    let w = 484.0;
    let rh = if dir() == 3 { 25.0 } else { 23.0 };
    let (top, end) = (if dir() == 2 { 38.0 } else { 32.0 }, if dir() == 2 { 40.0 } else { 36.0 });
    let n = (((room(2.0, w - 38.0) - top - end) / rh).floor() as usize).clamp(2, EPISODES.len() - usize::from(dir() == 3));
    let list_h = n as f32 * rh;
    let body_h = top + list_h + end;
    let mut body = el().size(w, body_h);
    let path = path_line("/Volumes/Archive/Series/Planet Earth (2006)/Season 1/S01E01.mkv", detail_font(13.0), on_grey(), w - 34.0, 22.0);
    body = body.child(at(path, 0.0, 0.0)).child(at(folder_glyph(paper()), w - 24.0, 3.0));
    let ground = if dir() == 1 { on_grey() } else { on_black() };
    if dir() == 2 {
        body = body.child(at(el().size(w, list_h).child(layer(sheet(w, list_h - 3.0), w, list_h)), 0.0, top));
    }
    for (i, t) in EPISODES.iter().take(n).enumerate() {
        let on = i == 0;
        let seed = 31 + i as u32 * 5;
        let inks = if on { on_red() } else { ground };
        let mut sh = Shape::new();
        if dir() == 3 && !on {
            sh = sh.fill(slab(w - 60.0 * noise(seed + 4), rh - 2.0, seed), black());
        }
        if dir() == 2 && !on && i + 1 < n {
            sh = sh.line([0.0, rh - 0.5], [w, rh - 0.5], 1.0, LineCap::Butt, hex("#383838"));
        }
        let st = if on { State::Chosen } else { State::Rest };
        let e = el().size(w, rh).child(layer(sh, w, rh)).child(layer(highlight(st, w, rh, seed), w, rh));
        let x = 12.0 + step_offset(i);
        let row_el = if dir() == 3 {
            // The file first, in the names' face; its folder after it, as a detail.
            let cut = t.rfind('/').unwrap_or(0);
            row()
                .h(rh)
                .items_baseline()
                .gap(9.0)
                .child(text(t[cut + 1..].to_owned()).font(name_font(14.0)).color(inks.main))
                .child(text(t[..cut].to_owned()).font(detail_font(11.5)).color(inks.quiet))
                .mt(3.0)
        } else {
            path_line(t, detail_font(13.5), inks, w - x - 8.0, rh - 1.0)
        };
        body = body.child(at(e.child(at(row_el, x, 0.0)), 0.0, top + i as f32 * rh));
    }
    // The settled checkbox and quiet button, and the label's number in its own face.
    let y = top + list_h + if dir() == 2 { 14.0 } else { 10.0 };
    let q = vec![[2.0, 1.0], [18.0, 0.0], [17.0, 17.0], [0.0, 16.0]];
    let check = Shape::new().fill(moved(&q, 3.0, 3.0), black()).fill(inflate(&q, 1.8), black()).fill(q, paper());
    body = body.child(at(el().size(20.0, 20.0).child(layer(check, 20.0, 20.0)), 4.0, y + 4.0));
    let words = row()
        .h(26.0)
        .items_baseline()
        .gap(5.0)
        .child(text("Apply to the remaining").font(label_font()).color(paper()))
        .child(text("17").font(number_font(17.0)).color(paper()));
    body = body.child(at(words, 34.0, y + 2.0));
    let quiet = lettered("HIDE LIST", paper(), hex("#424242"), key_seed("HIDE LIST")).scale(0.92);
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
    shell(s, 4, w, ("S01E01.mkv of Planet Earth (2006) is already in Series · 1 of 18", "", ""), true, body_h, body, foot)
}

// ------------------------------------------------------------------ the main window

const FILES: [(&str, f32, Kind, &str, &str, &str); 5] = [
    ("Big Buck Bunny (2008) 1080p.mkv", 0.62, Kind::Downloading, "1.4", "GiB", "Normal"),
    ("Making of/Interview with the director.mp4", 0.18, Kind::Downloading, "312.0", "MiB", "High"),
    ("Making of/Storyboards.pdf", 0.44, Kind::Downloading, "38.0", "MiB", "Off"),
    ("Subtitles/Русский.srt", 1.0, Kind::Seeding, "51.0", "KiB", "Normal"),
    ("Subtitles/日本語.srt", 1.0, Kind::Seeding, "48.0", "KiB", "Normal"),
];

fn main_window(s: &S) -> El {
    let p = &PARTS;
    let (win_w, win_h) = crate::win();
    let inner = win_w - PADL * 2.0;
    let small = win_h < 480.0;
    let mut root = el().size(win_w, win_h).child((p.background)(s, win_w, win_h));
    // The band: the menu, the link field, Add and Add file….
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
        .child((p.field)(s, inner - used, "Paste a magnet link, .torrent URL or info hash"))
        .child((p.button)(s, "add", "ADD", true, Look::Idle))
        .child((p.button)(s, "open", "ADD FILE…", false, Look::Idle));
    root = root.child(at(bar, PADL, 12.0));

    // The torrent list, as the design has it, its text in this direction's roles.
    let rows = if small { 3 } else { 6 };
    let list_h = 30.0 + rows as f32 * crate::ROW_H + 10.0;
    let mut list = col().w(inner - 16.0).child((p.header)(s, inner - 16.0));
    for i in 0..rows {
        list = list.child((p.row)(s, i, Look::Idle, row_selected(s, i), inner - 16.0));
    }
    root = root.child(at((p.panel)(s, inner, list_h, list), PADL, 54.0));
    let foot = at((p.status)(s, inner), PADL, win_h - 36.0);

    // The details pane.
    let y = 54.0 + list_h + 14.0;
    let h = win_h - 46.0 - y;
    let w = inner - 10.0;
    let pane = jagged(0.0, 0.0, w, h, 1.2, 40.0, 31);
    let sh = Shape::new().fill(moved(&pane, 8.0, 7.0), black()).fill(inflate(&pane, 3.0), paper()).fill(pane, black());
    let mut e = el().size(w, h).child(layer(sh, w, h));
    let i = on_black();
    let name = "Big Buck Bunny (2008)";
    // Its heading: this direction's page heading.
    let size = row().w(w - 16.0).h(26.0).items_center().justify_end().child(number("1.7", "GiB", 17.0, i));
    match dir() {
        1 => e = e.child(at(line(name, face("jost", 20.0).italic(), paper(), w - 140.0, 28.0), 16.0, 6.0)),
        2 => {
            let font = face("jost", 18.0);
            let tw = width(name, font) + 32.0;
            let q = vec![[-8.0, 3.0], [tw + 4.0, -5.0], [tw - 3.0, 25.0], [-3.0, 28.0]];
            let tag = el()
                .size(tw, 28.0)
                .child(layer(Shape::new().fill(q, paper()), tw, 28.0))
                .child(line(name, font, black(), tw, 24.0).pl(14.0).rotate(-0.022));
            e = e.child(at(tag, 6.0, 5.0));
        }
        _ => {
            // A name is never set in ransom letters, only Phantom's own words: one letter of it is inverted,
            // as the selected row's is.
            let font = name_font(22.0);
            let r = row()
                .h(30.0)
                .items_center()
                .child(text(name[..4].to_owned()).font(font).color(paper()))
                .child(el().fill(paper()).px(2.0).child(text(name[4..5].to_owned()).font(font).color(black())))
                .child(text(name[5..].to_owned()).font(font).color(paper()));
            e = e.child(at(r, 14.0, 5.0));
        }
    }
    e = e.child(at(size, 0.0, 7.0));
    // Its folder, and the tabs on the same line at the right of it.
    e = e.child(at(path_line("~/Downloads/Big Buck Bunny (2008)", detail_font(12.5), i, w * 0.6, 18.0), 18.0, 38.0));
    let tab_font = if dir() == 3 { face("jost", 14.5) } else { face("nunito", 14.0) };
    let tab_y = 60.0;
    let tab = vec![[12.0, tab_y + 2.0], [64.0, tab_y], [60.0, tab_y + 23.0], [6.0, tab_y + 25.0]];
    e = e.child(layer(Shape::new().fill(tab, red()), w, h));
    e = e.child(at(line("Files", tab_font, white(), 50.0, 24.0), 19.0, tab_y)).child(at(
        line("Info", tab_font, i.quiet, 50.0, 24.0),
        80.0,
        tab_y,
    ));
    // The files: their heads and rows.
    let hy = tab_y + 27.0;
    let (cw_p, cw_s, cw_o) = (168.0, 100.0, 84.0);
    let name_w = w - cw_p - cw_s - cw_o - 34.0;
    let heads = [
        ("FILE", 14.0, false),
        ("PROGRESS", 14.0 + name_w, false),
        ("SIZE", 14.0 + name_w + cw_p, true),
        ("PRIORITY", 14.0 + name_w + cw_p + cw_s + 18.0, false),
    ];
    if dir() > 1 {
        let q = moved(&cut(w - 14.0, 19.0, 9.0, 8), 6.0, hy);
        e = e.child(layer(Shape::new().fill(q, paper()), w, h));
    }
    for (k, (t, x, right)) in heads.into_iter().enumerate() {
        let head = match dir() {
            1 => text(t[..1].to_owned() + &t[1..].to_lowercase()).font(face("nunito", 12.0)).color(i.quiet),
            2 => text(t[..1].to_owned() + &t[1..].to_lowercase()).font(face("jost", 12.5)).color(black()),
            _ => crate::themes::heading(t, 301 + k as u32 * 41),
        };
        let r = row().w(if right { cw_s } else { 120.0 }).h(20.0).items_center();
        let r = if right { r.justify_end() } else { r };
        e = e.child(at(r.child(head), x, hy));
    }
    let rh = 25.0;
    let unsel = {
        let mut u = s.clone();
        u.selected = None;
        u
    };
    let fits = ((h - hy - 24.0) / rh).floor().max(0.0) as usize;
    for (k, (t, pr, kind, v, unit, prio)) in FILES.into_iter().take(fits).enumerate() {
        let ry = hy + 23.0 + k as f32 * rh;
        let step = step_offset(k);
        let mut sh = Shape::new();
        if dir() == 3 {
            sh = sh.fill(slab(w - 30.0 - 14.0 * noise(k as u32 + 60), rh - 2.0, 70 + k as u32), hex("#242424"));
        } else {
            sh = sh.line([0.0, rh - 0.5], [w - 24.0, rh - 0.5], 1.0, LineCap::Butt, hex("#333333"));
        }
        let off = prio == "Off";
        let inks = Inks { main: if off { i.quiet } else { i.main }, ..i };
        let torrent = Torrent { name: "", progress: pr, kind, status: "", size: "", down: "", up: "", peers: "", eta: "" };
        let r = el()
            .size(w - 20.0, rh)
            .child(layer(sh, w - 20.0, rh))
            .child(at(path_line(t, if dir() == 3 { name_font(13.5) } else { name_font(14.0) }, inks, name_w - 20.0, rh), 4.0 + step, 0.0))
            .child(at(row().h(rh).items_center().child((p.progress)(&unsel, &torrent, cw_p - 26.0)), name_w + 4.0, 0.0))
            .child(at(row().w(cw_s).h(rh).items_center().justify_end().child(number(v, unit, 14.5, inks)), name_w + cw_p + 4.0, 0.0))
            .child(at(
                line(prio, detail_font(12.5), if prio == "High" { i.main } else { i.quiet }, cw_o, rh),
                name_w + cw_p + cw_s + 22.0,
                0.0,
            ));
        e = e.child(at(r, 10.0, ry));
    }
    if small { root.child(foot) } else { root.child(at(e, PADL, y)).child(foot) }
}

// ------------------------------------------------------------------ Settings, Appearance

/// Zoom's − and +, on the secondary button's slab.
fn step_button(t: &str, seed: u32) -> El {
    let (w, h) = (34.0, BAR_H - 6.0);
    let q = cut(w, h, h * 0.4, seed);
    let sh = Shape::new().fill(moved(&q, 4.0, 4.0), black()).fill(inflate(&q, 2.0), paper()).fill(q, black());
    el().size(w, h).center().child(layer(sh, w, h)).child(text(t.to_owned()).font(face("jost", 19.0)).color(paper()))
}

fn settings(s: &S) -> El {
    let (win_w, win_h) = crate::win();
    let w = win_w - 40.0;
    let i = on_black();
    let ground = halftone(
        Shape::new().fill(vec![[0.0, 0.0], [win_w, 0.0], [win_w, win_h], [0.0, win_h]], black()),
        win_w,
        win_h,
        11.0,
        hex("#1d1d1d"),
        |x, y| {
            let d = ((win_w - x) * 0.7).hypot(win_h - y);
            (6.0 - d / 75.0).max(0.0)
        },
    );
    let mut root = el().size(win_w, win_h).child(layer(ground, win_w, win_h));
    let tab_font = if dir() == 3 { face("jost", 15.0) } else { face("nunito", 14.5) };
    let mut x = win_w / 2.0 - 140.0;
    for (k, t) in ["General", "Network", "Appearance"].into_iter().enumerate() {
        let tw = width(t, tab_font) + 24.0;
        let on = k == 2;
        if on {
            let q = vec![[6.0, 2.0], [tw + 2.0, 0.0], [tw - 3.0, 26.0], [-1.0, 28.0]];
            root = root.child(at(el().size(tw, 28.0).child(layer(Shape::new().fill(q, red()), tw, 28.0)), x, 10.0));
        }
        root = root.child(at(line(t, tab_font, if on { white() } else { i.quiet }, tw, 26.0).pl(12.0), x, 10.0));
        x += tw + 8.0;
    }
    let btn = |key: &str, label: &str, off: bool| (PARTS.button)(s, key, label, false, if off { Look::Disabled } else { Look::Idle });
    let detail = |t: &str| text(t.to_owned()).font(detail_font(12.5)).color(i.quiet);
    let no = ChipState::default();
    let used = ChipState { chosen: true, ..no };
    let strip = |st: &[(Half, ChipState)], seed: u32| {
        st.iter().enumerate().fold(row().gap(7.0), |r, (k, (h, c))| r.child(chip(*h, *c, seed + k as u32, false)))
    };
    // (label, controls, the row's height)
    let rows: Vec<(&str, El, f32)> = vec![
        (
            "Current theme",
            row()
                .gap(16.0)
                .items_center()
                .child(strip(&[(Half::Light, no), (Half::Dark, no)], 3))
                .child(btn("e1", "EDIT…", false))
                .child(btn("sv", "SAVE AS…", false)),
            46.0,
        ),
        (
            "Night shift",
            row()
                .gap(16.0)
                .items_center()
                .child(strip(&[(Half::Both, no), (Half::Light, no), (Half::Dark, used)], 12))
                .child(btn("e2", "EDIT…", false))
                .child(btn("dl", "DELETE", false)),
            46.0,
        ),
        (
            "App icon",
            row()
                .gap(14.0)
                .items_center()
                .child(detail("Dark Hour"))
                .child(icon(&["full-moon"], 21, 0.84))
                .child(icon(&["dark-hour"], 22, 0.84))
                .child(btn("ch", "CHOOSE…", false)),
            60.0,
        ),
        (
            "Zoom",
            row()
                .gap(12.0)
                .items_center()
                .child(step_button("−", 5))
                .child(row().w(62.0).justify_center().child(number("125", "%", 20.0, i)))
                .child(step_button("+", 8))
                .child(btn("mi", "ACTUAL SIZE", false)),
            46.0,
        ),
    ];
    let mut y = 54.0;
    let headings = [Some("Themes"), None, None, None];
    for (k, (label, controls, rh)) in rows.into_iter().enumerate() {
        if k >= 2 {
            y += 14.0;
        }
        if let Some(t) = headings[k] {
            let (hd, hh) = section(t, w, true);
            root = root.child(at(hd, 20.0, y));
            y += hh + 7.0;
        }
        let seed = 90 + k as u32;
        let mut sh = Shape::new();
        let mut label_x = 14.0;
        let mut ink = i.main;
        match dir() {
            1 => {
                sh = sh.line([0.0, rh - 0.5], [w, rh - 0.5], 1.0, LineCap::Butt, hex("#3a3a3a"));
                label_x = 6.0;
            }
            2 => {
                sh = sh.fill(
                    vec![[2.0, 1.0], [w, 2.5 * noise(seed)], [w - 5.0, rh - 3.0], [-3.0, rh - 2.0 - 2.0 * noise(seed + 1)]],
                    hex("#262626"),
                )
            }
            _ => {
                // The label on its own off-white piece, as the game's settings pair a name and its value.
                sh = sh.fill(slab(w, rh - 4.0, seed), hex("#262626"));
                let lw = width(label, label_font()) + 34.0;
                let l = 6.0 + 5.0 * noise(seed + 7);
                sh = sh.fill(vec![[-8.0 + l, 0.0], [lw + 3.0, 2.0], [lw - l, rh - 5.0], [-9.0, rh - 3.0]], paper());
                ink = black();
                label_x = 12.0;
            }
        }
        let r = el()
            .size(w, rh)
            .child(layer(sh, w, rh))
            .child(at(line(label, label_font(), ink, 260.0, rh - 4.0), label_x, 0.0))
            .child(at(row().w(w - 16.0).h(rh - 4.0).items_center().justify_end().child(controls), 0.0, 0.0));
        root = root.child(at(r, 20.0, y));
        y += rh + 3.0;
    }
    root
}

// ------------------------------------------------------------------ the roles

/// Every role on every ground it can lie on, the three directions side by side.
fn roles() -> El {
    let (win_w, win_h) = crate::win();
    let col_w = win_w / 3.0;
    let mut root = el().size(win_w, win_h).fill(black());
    for d in 1..=3u8 {
        set_text_dir(d);
        let mut e = el().size(col_w, win_h);
        let grounds: [(Color, Inks, &str); 4] = [
            (black(), on_black(), "on black"),
            (hex("#424242"), on_grey(), "on a dialog"),
            (red(), on_red(), "on the red band"),
            (paper(), on_paper(), "on off-white"),
        ];
        let bh = win_h / 4.0;
        for (g, (fill, i, what)) in grounds.into_iter().enumerate() {
            let mut b = el().size(col_w, bh).fill(fill);
            let mut y = 8.0;
            b = b.child(at(line(&format!("{d} · {what}"), detail_font(11.5), i.quiet, col_w - 24.0, 16.0), 14.0, y));
            y += 20.0;
            if g < 2 {
                let (hd, hh) = section("Section", col_w - 40.0, g == 0);
                b = b.child(at(hd, 14.0, y));
                y += hh + 4.0;
            }
            b = b.child(at(line("Season 1 - Начало", name_font(15.0), i.main, 170.0, 22.0), 14.0, y));
            b = b.child(at(row().w(col_w - 30.0).h(22.0).items_center().justify_end().child(number("1.4", "GiB", 17.0, i)), 0.0, y));
            y += 24.0;
            b = b.child(at(path_line("~/Downloads/Season 1/S01E01.mkv", detail_font(12.5), i, col_w - 28.0, 18.0), 14.0, y));
            y += 20.0;
            b = b.child(at(line("Label beside a control", label_font(), i.main, col_w - 28.0, 20.0), 14.0, y));
            y += 22.0;
            if y + 18.0 < bh {
                b = b.child(at(line("Their files stay in the Downloads folder.", detail_font(13.0), i.main, col_w - 28.0, 18.0), 14.0, y));
                y += 20.0;
            }
            if g < 2 && y + 14.0 < bh {
                let bad = if g == 0 { hex("#ff5a62") } else { hex("#ffa3a3") };
                b = b.child(at(line("That name is taken", detail_font(12.5), bad, col_w - 28.0, 16.0), 14.0, y));
            }
            e = e.child(at(b, 0.0, g as f32 * bh));
        }
        root = root.child(at(e, (d - 1) as f32 * col_w, 0.0));
    }
    root
}

/// Which window a dialog lies over.
pub fn view(s: &S) -> El {
    let (w, h) = crate::win();
    let on = |base: El, over: El| el().size(w, h).child(base).child(at(over, 0.0, 0.0));
    match env("P5_SCENE").as_deref() {
        Some("icons") => on(settings(s), icons(s)),
        Some("folders") => on(main_window(s), folders(s)),
        Some("clash") => on(main_window(s), clash(s)),
        Some("settings") => settings(s),
        Some("icons-close") => icons_close(),
        Some("folders-close") => folders_close(),
        Some("roles") => roles(),
        _ => main_window(s),
    }
}

/// The scene: the direction from `P5_DIR`, Big Buck Bunny selected.
pub fn scene(s: &mut S) {
    set_theme(Theme::PhantomThieves);
    set_text_dir(env("P5_DIR").map_or(1, |d| d.parse().expect("P5_DIR: 1-3")));
    s.selected = Some(2);
    s.text_round = true;
}
