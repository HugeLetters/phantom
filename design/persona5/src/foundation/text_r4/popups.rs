//! Popups round 1 (#1012): the command palette, Settings' pop-ups, segmented choices and rename in
//! place, drawn from the approved parts: the menu panel and its rows, the dialogs' slabs, the
//! notices' torn sheet, the red band, the button, the field, and [`look`]'s roles. `P5_SCENE` is one
//! of [`draws`]'s names; `P5_OPT` the option; `P5_AT` the palette's highlighted row.
//!
//! `P5_PLAY=keys` opens the palette at [`OPENS`], moves its band by [`MOVES`], as ↓ and ↑ would, and
//! closes it at [`CLOSES`]: headless frames have no keyboard.
//!
//! Palette round 2: `P5_SHEET=A|B|C` is the shape of option 3's sheet ([`Sheet`]); unset, round 1's.
//! With it, `P5_PLAY=keys` moves down the list and then types "appe" ([`DOWN`], [`TYPED`]).

use super::*;
use crate::destructive::Amounts as Press;
use crate::foundation::titled::{Edge, one_pose, posed_slabs};
use crate::slabs::{CLOSE, Content, Recipe, slabs};

/// A setting's pop-up in the sketch's state.
#[derive(Clone, Default)]
pub struct Pop {
    pub open: bool,
    /// When it last opened or closed.
    pub since: f32,
    pub chosen: usize,
}

pub fn draws(scene: &str) -> bool {
    ["palette", "popup", "popup-motion", "segments", "rename-file", "rename-name", "popup-states", "segment-states"].contains(&scene)
}

/// Whether one of these scenes is drawn, and its ink on the red band.
pub fn on() -> bool {
    env("P5_SCENE").is_some_and(|n| draws(&n))
}
pub fn on_band() -> Color {
    white()
}

fn opt() -> u8 {
    env("P5_OPT").map_or(1, |v| v.parse().expect("P5_OPT"))
}

// ------------------------------------------------------------------ the palette's content

macro_rules! lucide {
    ($static:ident, $name:literal, [$($d:literal),+ $(,)?]) => {
        /// Phantom's own icon, a stand-in.
        static $static: rune::Icon = rune::Icon {
            name: $name,
            view: 24.0,
            body: concat!($(
                r#"<path fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" d=""#,
                $d,
                r#""/>"#
            ),+),
        };
    };
}
lucide!(
    I_PAUSE,
    "p-pause",
    [
        "M15 4h2a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1h-2a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1Z",
        "M7 4h2a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H7a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1Z"
    ]
);
lucide!(I_CANCEL, "p-cancel", ["M2 12a10 10 0 1 0 20 0a10 10 0 1 0-20 0", "m15 9-6 6", "m9 9 6 6"]);
lucide!(I_OPEN, "p-open", ["M15 3h6v6", "M10 14 21 3", "M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"]);
lucide!(
    I_REVEAL,
    "p-reveal",
    [
        "M10.7 20H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H20a2 2 0 0 1 2 2v4.1",
        "m21 21-1.9-1.9",
        "M14 17a3 3 0 1 0 6 0a3 3 0 1 0-6 0"
    ]
);
lucide!(
    I_MOVE,
    "p-move",
    [
        "M2 9V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H20a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2v-1",
        "M2 13h10",
        "m9 16 3-3-3-3"
    ]
);
lucide!(
    I_RENAME,
    "p-rename",
    [
        "M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z",
        "m15 5 4 4"
    ]
);
lucide!(I_SEARCH, "p-search", ["M3 11a8 8 0 1 0 16 0a8 8 0 1 0-16 0", "m21 21-4.3-4.3"]);

struct Entry {
    heading: Option<&'static str>,
    icon: Option<&'static rune::Icon>,
    label: &'static str,
    place: &'static str,
    value: &'static str,
    keys: &'static str,
}

/// What the app lists (`gui/src/model/palette.rs`): with nothing typed, Recent, then the selected
/// torrent's commands, as many as show without scrolling; for "appe", what matches.
fn entries(query: &str) -> Vec<Entry> {
    let e = |icon, label, place, value, keys| Entry { heading: None, icon, label, place, value, keys };
    let head = |h, e: Entry| Entry { heading: Some(h), ..e };
    match query {
        "" => vec![
            head("Recent", e(None, "Keep awake", "General", "Off", "")),
            e(None, "Edit…", "Appearance ▸ Current theme", "", ""),
            head("Big Buck Bunny (2008)", e(Some(&I_PAUSE), "Pause", "", "", "")),
            e(Some(&I_CANCEL), "Cancel check", "", "", ""),
            e(Some(&I_OPEN), "Open", "", "", "⌘O"),
            e(Some(&I_REVEAL), "Reveal in Finder", "", "", "⇧⌘O"),
            e(Some(&I_MOVE), "Move to…", "", "", ""),
            e(Some(&I_RENAME), "Rename…", "", "", ""),
        ],
        "a" => vec![
            head("Settings", e(None, "Appearance", "Settings", "", "")),
            e(None, "Keep awake", "General", "Off", ""),
            e(None, "Edit…", "Appearance ▸ Current theme", "", ""),
            e(None, "Themes", "Appearance", "", ""),
            e(None, "App icon…", "Appearance", "", ""),
            head("Big Buck Bunny (2008)", e(Some(&I_PAUSE), "Pause", "", "", "")),
            e(Some(&I_CANCEL), "Cancel check", "", "", ""),
        ],
        "ap" => vec![
            head("Settings", e(None, "Appearance", "Settings", "", "")),
            e(None, "Edit…", "Appearance ▸ Current theme", "", ""),
            e(None, "Themes", "Appearance", "", ""),
            e(None, "App icon…", "Appearance", "", ""),
            e(None, "Keep awake", "General", "Off", ""),
        ],
        "app" | "appe" => vec![
            head("Settings", e(None, "Appearance", "Settings", "", "")),
            e(None, "Edit…", "Appearance ▸ Current theme", "", ""),
            e(None, "Themes", "Appearance", "", ""),
            e(None, "App icon…", "Appearance", "", ""),
        ],
        _ => vec![],
    }
}

// ------------------------------------------------------------------ the palette's timeline

const OPENS: f32 = 2.0;
/// ↓ three times, a held ↓ that repeats 20 times a second, then ↑ twice.
const MOVES: [(f32, i32); 9] = [(2.9, 1), (3.15, 1), (3.4, 1), (3.95, 1), (4.0, 1), (4.05, 1), (4.1, 1), (4.75, -1), (5.0, -1)];
const CLOSES: f32 = 5.6;

/// Round 2's clip: ↓ down the list, then "appe" typed, then ↓ once.
const DOWN: [f32; 7] = [2.7, 2.95, 3.2, 3.45, 3.7, 3.95, 6.25];
const TYPED: [(f32, &str); 4] = [(4.55, "a"), (4.95, "ap"), (5.35, "app"), (5.75, "appe")];
const CLOSES_TYPED: f32 = 6.8;

/// Where the palette is in its life, the row highlighted, how long the keys have had it there, and
/// what's typed.
fn timeline(t: f32) -> (Result<f32, f32>, usize, f32, String) {
    let query = env("P5_QUERY").unwrap_or_default();
    if env("P5_PLAY").is_none() {
        return (Ok(9.0), env("P5_AT").map_or(0, |v| v.parse().expect("P5_AT")), 9.0, query);
    }
    let round2 = env("P5_SHEET").is_some();
    let closes = if round2 { CLOSES_TYPED } else { CLOSES };
    let life = if t < OPENS {
        Err(99.0)
    } else if t < closes {
        Ok(t - OPENS)
    } else {
        Err(t - closes)
    };
    let moves: Vec<(f32, i32)> = if round2 { DOWN.iter().map(|&t| (t, 1)).collect() } else { MOVES.to_vec() };
    // A keystroke puts the band back on the first row.
    let typed = TYPED.iter().rfind(|k| round2 && k.0 <= t + 1e-4);
    let from = typed.map_or(0.0, |k| k.0);
    let done = moves.iter().filter(|m| m.0 > from && m.0 <= t + 1e-4);
    let at = done.clone().map(|m| m.1).sum::<i32>() as usize;
    let since = done.last().map_or(typed.map_or(9.0, |k| t - k.0), |m| t - m.0);
    (life, at, since, typed.map_or(query, |k| k.1.to_owned()))
}

// ------------------------------------------------------------------ round 2: the sheet's shape

/// A: straight sides, each at its own angle. B: the notices popover's wandering edge. C: both.
#[derive(Clone, Copy, PartialEq)]
enum Sheet {
    A,
    B,
    C,
}

fn sheet_kind() -> Option<Sheet> {
    env("P5_SHEET").map(|v| match v.as_str() {
        "A" => Sheet::A,
        "B" => Sheet::B,
        "C" => Sheet::C,
        _ => panic!("P5_SHEET"),
    })
}

/// A wandering edge: at each place along it, how far out it bends and how thick the outline is,
/// straight in between. The places are fixed, never spread over the sheet's height, so a sheet that
/// grows or shrinks only uncovers or hides bends: none moves.
type Bends = [(f32, f32, f32)];
/// Down the left side, from the sheet's top. It starts straight, under the field.
const LEFT: [(f32, f32, f32); 10] = [
    (0.0, 0.0, 3.2),
    (18.0, 0.0, 3.2),
    (52.0, 4.5, 6.5),
    (98.0, -2.0, 3.0),
    (158.0, 3.5, 8.0),
    (204.0, -2.5, 4.0),
    (262.0, 5.0, 6.0),
    (318.0, -1.0, 3.0),
    (372.0, 3.0, 7.0),
    (480.0, 0.0, 3.5),
];
const RIGHT: [(f32, f32, f32); 10] = [
    (0.0, 0.0, 3.2),
    (18.0, 0.0, 3.2),
    (44.0, -1.5, 3.0),
    (82.0, 4.5, 7.0),
    (140.0, -2.0, 3.5),
    (226.0, 4.0, 8.0),
    (276.0, -2.5, 3.0),
    (340.0, 3.5, 6.0),
    (398.0, -1.0, 3.5),
    (480.0, 0.0, 3.5),
];
/// Along the bottom, from the left; it moves up and down with the sheet's end.
const BOTTOM: [(f32, f32, f32); 9] = [
    (-80.0, 0.0, 4.0),
    (24.0, 3.5, 8.0),
    (92.0, -3.0, 3.0),
    (178.0, 2.5, 4.5),
    (236.0, -2.0, 8.0),
    (322.0, 4.0, 3.5),
    (388.0, -2.5, 6.0),
    (440.0, 2.0, 3.0),
    (540.0, 0.0, 4.0),
];

fn along(bends: &Bends, at: f32) -> (f32, f32) {
    let i = bends.iter().position(|b| b.0 >= at).unwrap_or(bends.len() - 1).max(1);
    let (a, b) = (bends[i - 1], bends[i]);
    let k = ((at - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
    (a.1 + (b.1 - a.1) * k, a.2 + (b.2 - a.2) * k)
}

/// The sheet of a `w`-wide content box ending at `end`: its black face, or with `rim` the outline's
/// outer edge.
fn sheet_points(kind: Sheet, w: f32, end: f32, rim: bool) -> Vec<[f32; 2]> {
    // Each side's x at the top and how much further out it is per point down; the bottom's
    // clearance under the last row at the right end, and its rise per point to the right.
    let (left, right, bottom) = match kind {
        Sheet::A => ((-3.0, 0.085), (6.0, 0.035), (7.0, 0.05)),
        Sheet::B => ((-9.0, 0.0), (9.0, 0.0), (11.0, 0.0)),
        Sheet::C => ((-7.0, 0.075), (7.0, 0.03), (10.0, 0.045)),
    };
    let torn = kind != Sheet::A;
    let off = |bends: &Bends, at: f32| {
        let (out, thick) = if torn { along(bends, at) } else { (0.0, 3.6) };
        out + if rim { thick } else { 0.0 }
    };
    let fl = |y: f32| left.0 - left.1 * y - off(&LEFT, y);
    let fr = |y: f32| w + right.0 + right.1 * y + off(&RIGHT, y);
    let g = |x: f32| end + bottom.0 + bottom.1 * (w + 8.0 - x) + off(&BOTTOM, x);
    let corner = |f: &dyn Fn(f32) -> f32, from: f32| {
        let mut x = from;
        for _ in 0..6 {
            x = f(g(x));
        }
        [x, g(x)]
    };
    let (bl, br) = (corner(&fl, 0.0), corner(&fr, w));
    let top = if rim { -3.2 } else { 0.0 };
    let mut pts = vec![[fl(0.0), top], [fr(0.0), top]];
    if torn {
        pts.extend(RIGHT.iter().filter(|b| b.0 > 0.0 && b.0 < br[1] - 1.0).map(|b| [fr(b.0), b.0]));
    }
    pts.push(br);
    if torn {
        pts.extend(BOTTOM.iter().rev().filter(|b| b.0 > bl[0] + 1.0 && b.0 < br[0] - 1.0).map(|b| [b.0, g(b.0)]));
    }
    pts.push(bl);
    if torn {
        pts.extend(LEFT.iter().rev().filter(|b| b.0 > 0.0 && b.0 < bl[1] - 1.0).map(|b| [fl(b.0), b.0]));
    }
    pts
}

/// Round 2's sheet under a `w`-wide card whose rows end at `end`, drawn past the card's box.
fn sheet_el(kind: Sheet, w: f32, end: f32) -> El {
    const PAD: f32 = 60.0;
    let m = |p: Vec<[f32; 2]>| moved(&p, PAD, PAD);
    let (face, rim) = (m(sheet_points(kind, w, end, false)), m(sheet_points(kind, w, end, true)));
    let sh = Shape::new().fill(moved(&rim, 7.0, 6.0), black().alpha(0.8)).fill(rim, paper()).fill(face, black());
    let (cw, ch) = (w + 2.0 * PAD, end + 2.0 * PAD);
    at(el().size(cw, ch).child(layer(sh, cw, ch)), -PAD, -PAD)
}

// ------------------------------------------------------------------ shared

/// The approved field with the keyboard in it, `w` × `h`: the off-white slab, its black rim, and
/// cyan where the shadow was.
fn field_slab(w: f32, h: f32) -> Shape {
    let slab = cut(w, h, 7.0, 41);
    Shape::new().fill(moved(&slab, 6.0, 5.0), cyan()).fill(inflate(&slab, 2.5), black()).fill(slab, paper())
}
fn caret(h: f32, c: Color) -> El {
    el().size(1.6, h).fill(c)
}
/// What's typed, or the hint, with the caret, in the plain face.
fn typed(query: &str, hint: &str, size: f32, h: f32) -> El {
    let font = detail_font(size);
    let r = row().h(h).items_center();
    if query.is_empty() {
        r.child(caret(size * 1.3, black())).child(text(hint.to_owned()).font(font).color(hex("#555555")).ml(1.5))
    } else {
        r.child(text(query.to_owned()).font(font).color(black())).child(caret(size * 1.3, black()))
    }
}

/// How far the band is out `u` seconds after a key put it on a row: all but its last points in the
/// very first frame, then a small knock past its end and back. The row left is bare at once.
fn landed(u: f32) -> f32 {
    if REDUCED.get() { 1.0 } else { 0.965 + 0.035 * snap(u, 0.1) }
}

const ROW: f32 = 28.0;

/// A palette row in a `w`-wide box; the band has 12 points past it each side.
fn palette_row(e: &Entry, i: usize, w: f32, chosen: Option<f32>) -> El {
    let ink = if chosen.is_some() { white() } else { paper() };
    let small = detail_font(12.0);
    let mut r = row().w(w).h(ROW).items_center().pl(10.0).pr(8.0).gap(10.0);
    r = r.child(match e.icon {
        Some(i) => el().size(15.0, 15.0).child(rune::icon(i, 15.0).color(ink)),
        None => el().size(15.0, 15.0),
    });
    r = r.child(text(e.label).font(detail_font(13.5)).color(ink));
    if !e.place.is_empty() {
        r = r.child(text(e.place).font(small).color(ink).mt(1.0));
    }
    r = r.child(el().grow(1.0));
    if !e.value.is_empty() {
        r = r.child(text(e.value).font(number_font(look(Role::Value).size)).color(ink));
    }
    if !e.keys.is_empty() {
        r = r.child(text(e.keys).font(small).color(ink));
    }
    let band = Amounts { band: chosen.unwrap_or(0.0), ..Default::default() };
    el().size(w, ROW).child(layer(highlight_at(band, w, ROW, 23 + i as u32 * 11), w, ROW)).child(at(r, 0.0, 0.0))
}

/// The rows under their headings, `w` wide; and their height.
fn rows(query: &str, w: f32, now: usize, since: f32, max_h: f32) -> (El, f32) {
    let list = entries(query);
    let mut e = el();
    let mut y = 0.0;
    if list.is_empty() {
        let line = row().w(w).h(ROW).items_center().pl(10.0).child(text("No command matches").font(detail_font(13.5)).color(paper()));
        return (e.child(at(line, 0.0, 0.0)).size(w, ROW), ROW);
    }
    for (i, one) in list.iter().enumerate() {
        // The app scrolls what doesn't fit; here the list ends at the last whole row.
        if y + ROW + if one.heading.is_some() { 31.0 } else { 0.0 } > max_h {
            break;
        }
        if let Some(h) = one.heading {
            let l = look(Role::Heading);
            match opt() {
                // On the panel's own black, a menu's rule over each but the first.
                1 => {
                    if i > 0 {
                        let rule = Shape::new().line([2.0, 5.5], [w - 2.0, 3.5], 1.2, LineCap::Butt, paper().alpha(0.3));
                        e = e.child(at(layer(rule, w, 9.0), 0.0, y));
                        y += 8.0;
                    }
                    e = e.child(at(row().h(26.0).items_center().child(set_line(h, l, paper(), black(), w - 20.0).0), 8.0, y));
                    y += 27.0;
                }
                // The dialogs' own heading tag.
                2 => {
                    y += if i > 0 { 5.0 } else { 0.0 };
                    let (t, th) = tag(Role::Heading, h, w - 60.0, true);
                    e = e.child(at(t, -4.0, y));
                    y += th + 2.0;
                }
                // The lists' heading strip, the panel's width.
                _ => {
                    y += if i > 0 { 5.0 } else { 0.0 };
                    let strip = moved(&cut(w + 14.0, 23.0, 11.0, 5 + i as u32), -7.0, 0.0);
                    e = e.child(at(layer(Shape::new().fill(strip, paper()), w, 23.0), 0.0, y));
                    e = e.child(at(row().h(23.0).items_center().child(set_line(h, l, black(), paper(), w - 40.0).0), 14.0, y - 0.5));
                    y += 26.0;
                }
            }
        }
        e = e.child(at(palette_row(one, i, w, (i == now).then(|| landed(since))), 0.0, y));
        y += ROW;
    }
    (e.size(w, y), y)
}

// ------------------------------------------------------------------ the palette

/// As in the app: 440 wide, in the window's middle, 48 from its top, with no scrim.
const PALETTE_W: f32 = 440.0;
const PALETTE_Y: f32 = 48.0;
const HINT: &str = "Type a command or a setting";

fn palette(s: &S) -> El {
    let (win_w, win_h) = crate::win();
    let (life, now, since, query) = timeline(s.t);
    if life.is_err_and(|v| v > 1.0) {
        return el();
    }
    let life = if REDUCED.get() { life.map(|_| 9.0).map_err(|_| 9.0) } else { life };
    let w = PALETTE_W;
    let x = (win_w - w) / 2.0;
    let mag = |c: Color| rune::icon(&I_SEARCH, 16.0).color(c);
    match opt() {
        // 1: the menu's panel, its field in it.
        1 => {
            let (list, lh) = rows(&query, w - 24.0, now, since, f32::MAX);
            let h = 52.0 + lh + 9.0;
            let fw = w - 48.0 - 18.0;
            let field =
                el().size(fw, 28.0).child(layer(field_slab(fw, 26.0), fw, 26.0)).child(at(typed(&query, HINT, 13.5, 26.0), 13.0, 0.0));
            let panel = el()
                .size(w, h)
                .child(menu_back(s, 1, w, h))
                .child(at(mag(paper()), 19.0, 17.0))
                .child(at(field, 46.0, 12.0))
                .child(at(list, 12.0, 50.0));
            let (a, k) = match life {
                Ok(u) => (ease_out(u / 0.08), 0.86 + 0.14 * snap(u, 0.18)),
                Err(v) => (1.0 - ease_out(v / 0.1), 1.0),
            };
            el().size(win_w, win_h).child(at(panel, x, PALETTE_Y).origin(0.5, 0.0).scale(k).opacity(a).instant_changes())
        }
        // 2: the dialogs' stepped slabs, the field where a dialog has its title's bar.
        2 => {
            let (list, lh) = rows(&query, w - 12.0, now, since, f32::MAX);
            let head = 47.0;
            let h = head + lh;
            let y = PALETTE_Y + 14.0;
            let fw = w - 30.0;
            let field =
                el().size(fw, 30.0).child(layer(field_slab(fw, 28.0), fw, 28.0)).child(at(typed(&query, HINT, 13.5, 28.0), 13.0, 0.0));
            let content =
                el().size(w, h).child(at(mag(paper()), 3.0, 8.0)).child(at(field.rotate(-0.008), 28.0, 0.0)).child(at(list, 6.0, head));
            let win = (win_w, h + 2.0 * y);
            let quads = slabs(&Recipe::seeded(4), Content { w, h, top: [0.0, -4.0] }, &CLOSE, win);
            let edge = Edge::of(34, 4).fitted(&quads, (x, y), (win_w, win_h));
            let (k, a) = match life {
                Ok(u) => (0.7 + 0.3 * snap(u, 0.17), 1.0),
                Err(v) => (1.0 - 0.3 * (v / 0.11).clamp(0.0, 1.0).powi(2), 1.0),
            };
            let pose = one_pose(life);
            el().size(win_w, win_h)
                .child(posed_slabs(&quads, &pose, edge, (x, y)))
                .child(at(content, x, y).opacity(pose.content).instant_changes())
                .origin(0.5, (y + 40.0) / win_h)
                .scale(k)
                .opacity(a)
                .instant_changes()
        }
        // 3: the field on its own, wider than the lists' torn sheet that drops from behind it.
        _ => {
            let kind = sheet_kind();
            // Round 2's sheet must end inside the window, its lowest corner and shadow too.
            let max_h = if kind.is_some() { win_h - 141.0 } else { f32::MAX };
            let (list, lh) = rows(&query, w - 24.0, now, since, max_h);
            let (top, h) = (31.0, lh + 40.0);
            let sheet = match kind {
                Some(k) => sheet_el(k, w, 30.0 + lh),
                None => {
                    let p = jagged(0.0, 0.0, w, h, 1.2, 40.0, 77);
                    let sh = Shape::new().fill(moved(&p, 9.0, 8.0), black().alpha(0.8)).fill(inflate(&p, 3.2), paper()).fill(p, black());
                    layer(sh, w, h)
                }
            };
            let drop = match life {
                Ok(u) => (1.0 - snap((u - 0.02).max(0.0), 0.17), ease_out((u - 0.02) / 0.05)),
                Err(v) => ((v / 0.09).clamp(0.0, 1.0).powi(2), 1.0 - (v / 0.09).clamp(0.0, 1.0)),
            };
            let card = el().size(w, h).child(sheet).child(at(list, 12.0, 30.0));
            // It comes from behind the field: nothing of it shows over the field's middle.
            // Round 2's sheet gets wider than the field, so it starts just above the field's foot.
            let from = PALETTE_Y + if kind.is_some() { 26.0 } else { 12.0 };
            let behind = el()
                .size(win_w, win_h - from)
                .clip_rounded(0.0)
                .child(at(card, x, PALETTE_Y + 12.0 - from + top - 26.0).offset(0.0, -0.3 * h * drop.0).opacity(drop.1).instant_changes());
            let (fw, fh) = (w + 34.0, 36.0);
            let field = el()
                .size(fw, fh)
                .child(layer(field_slab(fw, fh), fw, fh))
                .child(at(mag(black()), 15.0, 10.0))
                .child(at(typed(&query, HINT, 15.5, fh), 42.0, 0.0))
                .rotate(-0.012);
            let (a, k, dx) = match life {
                Ok(u) => (ease_out(u / 0.04), 1.0, -46.0 * (1.0 - snap(u, 0.13))),
                Err(v) => (1.0 - ease_out((v - 0.04).max(0.0) / 0.07), 1.0, -30.0 * (v / 0.11).clamp(0.0, 1.0).powi(2)),
            };
            el().size(win_w, win_h)
                .child(at(behind, 0.0, from))
                .child(at(field, x - 17.0, PALETTE_Y - 4.0).offset(dx, 0.0).scale(k).opacity(a).instant_changes())
        }
    }
}

// ------------------------------------------------------------------ a setting's pop-up

/// The stand-in chevron, pointing down, or up while its list is open.
fn chevron_down(ink: Color, up: bool) -> El {
    let q = [[0.0, 0.0], [5.6, 2.6], [11.0, 0.6], [5.8, 7.6]];
    let q: Pts = q.iter().map(|p| [p[0], if up { 8.0 - p[1] } else { p[1] }]).collect();
    el().size(11.0, 8.0).child(layer(Shape::new().fill(vec![q[0], q[1], q[3]], ink).fill(vec![q[1], q[2], q[3]], ink), 11.0, 8.0))
}

/// How wide a pop-up's control is for `value`.
fn control_w(value: &str) -> f32 {
    if opt() == 1 { crate::button_w(&value.to_uppercase()) + 32.0 } else { width(value, number_font(14.0)) + 28.0 + 22.0 }
}

/// A pop-up's control: the approved black button, its value and a chevron on it. While its list is
/// open it stays as a pressed button is, red. Option 1's value is in a button's ransom letters,
/// option 2's in a value's.
fn control(s: &S, key: &str, value: &str, a: Press, open: bool) -> El {
    let w = control_w(value);
    let words = value.to_owned();
    // A wide slab turns less, so its ends don't swing over its neighbours.
    slab_with(s, key, key, w, false, a, (if open { 1.0 } else { 0.95 }, (110.0 / w).min(1.0)), &move |ink, bg| {
        let ink = if a.prs > 0.5 && ink == paper() && bg == red() { white() } else { ink };
        let v = if opt() == 1 {
            lettered(&words.to_uppercase(), ink, bg, key_seed(&words))
        } else {
            text(words.clone()).font(number_font(14.0)).color(ink)
        };
        row().w(w - 26.0).items_center().child(v).child(el().grow(1.0)).child(chevron_down(ink, open))
    })
}

fn live_control(s: &S, key: &'static str, value: &str) -> El {
    let open = s.pop.open;
    let look = if open { crate::common::Look::Press } else { s.look(key, false) };
    let [hov, prs, dis] = button_amounts(s, key, look);
    let foc = env("P5_FOCUS").map_or(0.0, |_| 1.0);
    let e = control(s, key, value, Press { hov, prs, dis: dis.clamp(0.0, 1.0), foc }, open);
    interactive(e, key.to_owned(), |s: &mut S| {
        s.pop.open = !s.pop.open;
        s.pop.since = s.t;
    })
}

const ITEMS: [&str; 4] = ["pop-0", "pop-1", "pop-2", "pop-3"];

/// An option was picked in the open list: [`super::super::pick`] hands it over.
pub fn chose(s: &mut S) {
    if let Some(i) = ITEMS.iter().position(|k| s.hovered.as_deref() == Some(k)) {
        s.pop.chosen = i;
    }
    s.pop.open = false;
    s.pop.since = s.t;
}

/// The list: the approved menu panel and rows, a ✓ at the one in use.
fn pop_list(s: &S, options: &[&'static str], x: f32, y: f32) -> El {
    let u = s.t - s.pop.since;
    let gone = !s.pop.open && (s.pop.since == 0.0 || u > 0.4);
    let (a, k) = match (s.pop.open, REDUCED.get()) {
        (open, true) => (f32::from(u8::from(open)), 1.0),
        (true, _) => (ease_out(u / 0.1), 0.86 + 0.14 * snap(u, 0.22)),
        (false, _) => (1.0 - ease_out(u / 0.1), 1.0),
    };
    let w = options.iter().map(|o| width(o, list_font(13.5, 800.0))).fold(0.0, f32::max).ceil() + 26.0 + 12.0 + 26.0;
    let h = M_PAD * 2.0 + options.len() as f32 * M_ROW;
    let mut list = col().w(w);
    for (i, o) in options.iter().enumerate() {
        list = list.child(menu_row(s, 4, w, ITEMS[i], "", o, "", false, i == s.pop.chosen, false, false, true));
    }
    let e = el().size(w, h).child(menu_back(s, 1, w, h)).child(at(list, 0.0, M_PAD));
    let e = at(e, x, y).origin(0.0, 0.0).scale(k).opacity(if gone { 0.0 } else { a }).instant_changes();
    if s.pop.open { e } else { e.inert() }
}

const STYLES: [&str; 2] = ["Phantom", "Persona 5: Phantom Thieves"];
const MOTIONS: [&str; 3] = ["Follow Reduce Motion", "On", "Off"];
const SHEET_W: f32 = 580.0;
const CONTROL_X: f32 = 120.0;

/// The theme's editor over Settings' Appearance page. `motion` adds a Motion row, which Phantom's
/// own style has and this one doesn't: a list with something to choose.
fn theme_sheet(s: &S, motion: bool) -> El {
    let (win_w, win_h) = crate::win();
    let w = SHEET_W;
    let slab = hex(SLAB);
    let half = |t: &str, h: Half, seed: u32| {
        row().gap(6.0).items_center().child(chip(h, NO, seed, 0.8)).child(say(Role::Label, t, paper(), hex(SHEET), 60.0, 24.0))
    };
    let rh = 48.0;
    let body_h = 32.0 + rh + if motion { rh + 3.0 } else { 0.0 };
    let line = |t: &str, seed: u32, control: El| {
        slab_row(
            w,
            46.0,
            seed,
            say(Role::Label, t, paper(), slab, 100.0, 43.0),
            button(s, &PARTS, &format!("sp{seed}"), "SPLIT", false, |_| {}),
        )
        .child(at(control, CONTROL_X, 6.0))
    };
    let still = |v: &str| control(s, "style-rest", v, Press { hov: 0.0, prs: 0.0, dis: 0.0, foc: 0.0 }, false);
    let mut body =
        el().size(w, body_h).child(at(half("Light", Half::Light, 3), CONTROL_X, 0.0)).child(at(half("Dark", Half::Dark, 4), 350.0, 0.0));
    let styles = if motion { still(STYLES[1]) } else { live_control(s, "style", STYLES[1]) };
    body = body.child(at(line("Style", 90, styles), 0.0, 32.0));
    if motion {
        body = body.child(at(line("Motion", 92, live_control(s, "motion", MOTIONS[s.pop.chosen.min(2)])), 0.0, 32.0 + rh + 3.0));
    }
    let foot = row()
        .w(w)
        .items_center()
        .gap(8.0)
        .child(button(s, &PARTS, "d-restore", "RESTORE DEFAULTS", false, |_| {}))
        .child(el().grow(1.0))
        .child(button(s, &PARTS, "d-cancel", "CANCEL", false, |_| {}))
        .child(button(s, &PARTS, "d-done", "DONE", true, |_| {}));
    let the_title = title("Current theme", w - 28.0);
    let (bar_h, head_h) = super::super::text_r1::head(the_title.1, w);
    let _ = bar_h;
    let (g1, g2) = super::super::text_r1::gaps();
    let h = head_h + g1 + body_h + g2 + BAR_H;
    let (x0, y0) = ((win_w - w) / 2.0, (win_h - h) / 2.0);
    let options: &[&'static str] = if motion { &MOTIONS } else { &STYLES };
    let y = y0 + head_h + g1 + 32.0 + if motion { rh + 3.0 } else { 0.0 } + 6.0 + BAR_H + 3.0;
    let dialog = shell_with(s, 9, w, the_title, false, body_h, body, foot);
    el().size(win_w, win_h).child(dialog).child(pop_list(s, options, x0 + CONTROL_X, y))
}

// ------------------------------------------------------------------ a segmented choice

#[derive(Clone, Copy, Default)]
struct Segs {
    chosen: usize,
    hovered: Option<usize>,
    focused: bool,
}

const SEG_H: f32 = 26.0;

/// The choices side by side. Option 1 is the tabs' look; option 2 a button's black slab, the part
/// that's chosen red.
fn segments(labels: &[&str], st: Segs, seed: u32) -> (El, f32) {
    let font = detail_font(13.5);
    let cell = labels.iter().map(|l| width(l, font)).fold(0.0, f32::max).ceil() + 26.0;
    let (w, h) = (cell * labels.len() as f32, SEG_H);
    let x0 = st.chosen as f32 * cell;
    let mut sh = Shape::new();
    let mut line = Shape::new();
    if opt() == 1 {
        sh = sh.fill(moved(&[[6.0, 1.0], [cell + 2.0, -1.0], [cell - 4.0, h - 1.0], [-1.0, h]], x0, 0.0), red());
        if st.focused {
            line = line.fill(moved(&[[-2.0, h + 1.0], [cell - 5.0, h], [cell - 6.0, h + 3.8], [-3.0, h + 4.4]], x0, 0.0), cyan());
        }
    } else {
        let slab = vec![[5.0, 0.0], [w + 1.0, 1.0], [w - 4.0, h], [-1.0, h - 1.0]];
        let under = if st.focused { cyan() } else { black() };
        sh = sh.fill(moved(&slab, 4.0, 4.0), under).fill(inflate(&slab, 2.0), paper()).fill(slab.clone(), black());
        // The cut between two choices leans as the slab's ends do.
        let edge = |x: f32| [[x + 2.5, -4.0], [x - 2.5, h + 4.0]];
        let l = if st.chosen == 0 { [[-20.0, -4.0], [-20.0, h + 4.0]] } else { edge(x0) };
        let r = if st.chosen + 1 == labels.len() { [[w + 20.0, -4.0], [w + 20.0, h + 4.0]] } else { edge(x0 + cell) };
        sh = sh.fill(clip_convex(&slab, &[l[0], r[0], r[1], l[1]]), red());
        for i in 1..labels.len() {
            let x = i as f32 * cell;
            sh = sh.line([x + 1.9, 0.0], [x - 1.9, h], 2.0, LineCap::Butt, paper());
        }
    }
    let _ = seed;
    let mut e = el().size(w, h).child(layer(sh, w, h)).child(layer(line, w, h));
    for (i, l) in labels.iter().enumerate() {
        let x = i as f32 * cell;
        if st.hovered == Some(i) && i != st.chosen {
            let lw = width(l, font);
            let from = x + (cell - lw) / 2.0 - 2.0;
            let zig = zigzag(from, from + lw + 6.0, h - 6.0, 5.0, 2.4);
            e = e.child(layer(Shape::new().stroke(zig, 1.9, red()), w, h));
        }
        let ink = if i == st.chosen { white() } else { paper() };
        e = e.child(at(row().size(cell, h - 1.0).center().child(text((*l).to_owned()).font(font).color(ink)), x, 0.0));
    }
    (e, w)
}

/// The app icon's editor over Settings, its Tile's colour picker open: the one place this style shows
/// segments today, on a wide-colour screen.
fn icon_editor(s: &S) -> El {
    let (win_w, win_h) = crate::win();
    let w = 560.0;
    let slab = hex(SLAB);
    let body_h = 32.0 + 68.0 + 48.0;
    let half = |t: &str, h: Half, seed: u32| {
        row().gap(6.0).items_center().child(chip(h, NO, seed, 0.8)).child(say(Role::Label, t, paper(), hex(SHEET), 60.0, 24.0))
    };
    let swatch = |c: &str| {
        let q = vec![[1.0, 0.0], [23.0, 1.0], [22.0, 22.0], [0.0, 23.0]];
        el().size(24.0, 24.0).child(layer(Shape::new().fill(inflate(&q, 1.6), paper()).fill(q, hex(c)), 24.0, 24.0))
    };
    let icons = slab_row(w, 66.0, 90, say(Role::Label, "Icon", paper(), slab, 80.0, 62.0), el())
        .child(at(icon(&["phantom"], 21, 0.95, 0.06, 0.0), 86.0, 4.0))
        .child(at(icon(&["phantom"], 22, 0.95, -0.07, 0.0), 316.0, 4.0));
    let tile = slab_row(w, 46.0, 91, say(Role::Label, "Tile", paper(), slab, 80.0, 43.0), button(s, &PARTS, "join", "JOIN", false, |_| {}))
        .child(at(swatch("#2b3a8f"), 100.0, 10.0))
        .child(at(swatch("#1d1f22"), 330.0, 10.0));
    let body = el()
        .size(w, body_h)
        .child(at(half("Light", Half::Light, 3), 96.0, 0.0))
        .child(at(half("Dark", Half::Dark, 4), 326.0, 0.0))
        .child(at(icons, 0.0, 32.0))
        .child(at(tile, 0.0, 101.0));
    let foot = row()
        .w(w)
        .items_center()
        .gap(8.0)
        .child(button(s, &PARTS, "d-restore", "RESTORE DEFAULTS", false, |_| {}))
        .child(el().grow(1.0))
        .child(button(s, &PARTS, "d-cancel", "CANCEL", false, |_| {}))
        .child(button(s, &PARTS, "d-done", "DONE", true, |_| {}));
    let the_title = title("Edit App icon", w - 28.0);
    let head_h = super::super::text_r1::head(the_title.1, w).1;
    let (g1, g2) = super::super::text_r1::gaps();
    let h = head_h + g1 + body_h + g2 + BAR_H;
    let (x0, y0) = ((win_w - w) / 2.0, (win_h - h) / 2.0);
    let dialog = shell_with(s, 9, w, the_title, false, body_h, body, foot);
    // The picker, 360 wide, beside the swatch, its bottom level with the swatch's.
    let (pw, ph) = (360.0, 12.0 * 2.0 + 168.0 + 10.0 + 28.0 + 12.0 + BAR_H);
    let picture = |w: u32, h: u32, f: &dyn Fn(f32, f32) -> [f32; 4]| {
        let mut px = vec![];
        for y in 0..h {
            for x in 0..w {
                let c = f(x as f32 / w as f32, y as f32 / h as f32);
                px.extend(c.map(|v| (v * 255.0).round() as u8));
            }
        }
        Pixels::from_rgba(w, h, px)
    };
    let hue = |h: f32, l: f32, s: f32| {
        let c = s * (1.0 - (2.0 * l - 1.0).abs());
        let f = |n: f32| {
            let k = ((h * 6.0 + n) % 6.0 - 3.0).abs() - 1.0;
            l + c * (k.clamp(0.0, 1.0) - 0.5)
        };
        [f(0.0), f(4.0), f(2.0), 1.0]
    };
    let square = picture(304, 168, &|x, y| hue(x, 1.0 - y, 0.54));
    let bar = picture(16, 168, &|_, y| hue(0.64, 0.37, 1.0 - y));
    let mark = |w: f32, h: f32, r: f32| el().size(w, h).radius(r).border(2.0, white());
    let st = Segs { chosen: 0, hovered: env("P5_HOVER").map(|_| 1), focused: env("P5_FOCUS").is_some() };
    let (seg, sw) = segments(&["sRGB", "P3"], st, 3);
    let fw = pw - 24.0 - sw - 22.0;
    let slab = cut(fw, 26.0, 7.0, 41);
    let field = Shape::new().fill(moved(&slab, 5.0, 4.0), hex("#3a3a3a")).fill(slab, paper());
    let popup = el()
        .size(pw, ph)
        .child(menu_back(s, 1, pw, ph))
        .child(at(el().size(304.0, 168.0).pixels(&square).child(at(mark(12.0, 12.0, 6.0), 190.0, 100.0)), 12.0, 12.0))
        .child(at(el().size(16.0, 168.0).pixels(&bar).child(at(mark(12.0, 6.0, 3.0), 2.0, 75.0)), 332.0, 12.0))
        .child(at(
            el().size(fw, 26.0).child(layer(field, fw, 26.0)).child(at(
                row().h(26.0).items_center().child(text("#2b3a8f").font(detail_font(13.5)).color(black())),
                12.0,
                0.0,
            )),
            14.0,
            191.0,
        ))
        .child(at(seg, pw - 16.0 - sw, 191.0))
        .child(at(
            row().gap(10.0).child(button(s, &PARTS, "original", "ORIGINAL", false, |_| {})).child(button(
                s,
                &PARTS,
                "follow",
                "FOLLOW THEME",
                false,
                |_| {},
            )),
            14.0,
            228.0,
        ));
    let swatch_y = y0 + head_h + g1 + 101.0 + 10.0;
    let y = (swatch_y + 24.0 - ph).min(win_h - ph - 8.0).max(8.0);
    el().size(win_w, win_h).child(dialog).child(at(popup, x0 + 100.0 + 24.0 + 10.0, y))
}

// ------------------------------------------------------------------ rename in place

/// Which name of the main window is being edited.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Editing {
    File,
    Name,
}
pub(super) fn editing() -> Option<Editing> {
    match env("P5_SCENE").as_deref() {
        Some("rename-file") => Some(Editing::File),
        Some("rename-name") => Some(Editing::Name),
        _ => None,
    }
}

/// A text being edited: `before`, which isn't (a file's folder), the part selected, the rest, and
/// the caret after it when nothing is selected. In the plain face, whatever the name's letters were.
fn edited(font: TextStyle, h: f32, before: (&str, Color), picked: &str, rest: &str, ink: Color, over: (Color, Color)) -> El {
    let mut r = row().h(h).items_center();
    if !before.0.is_empty() {
        r = r.child(text(before.0.to_owned()).font(font).color(before.1));
    }
    if picked.is_empty() {
        return r.child(text(rest.to_owned()).font(font).color(ink)).child(caret(font.size * 1.3, ink));
    }
    let block = el().child(text(picked.to_owned()).font(font).color(over.1)).fill(over.0);
    r.child(block).child(text(rest.to_owned()).font(font).color(ink))
}

/// The details pane's name, `w` at most, at the same place its text starts at rest (14 in, and the
/// tag's own height).
pub(super) fn name_field(w: f32) -> El {
    let font = detail_font(look(Role::LeadName).size);
    let h = look(Role::LeadName).size * 1.7;
    let now = "Big Buck Bunny (2008) 4K";
    if opt() == 1 {
        // The approved field, as wide as the name may be.
        let words = edited(font, h, ("", black()), "", now, black(), (cyan(), black()));
        return el().size(w, h).child(at(layer(field_slab(w - 8.0, h - 2.0), w, h), 5.0, 0.0)).child(at(words, 14.0, -0.5));
    }
    // The name's own tag, as wide as what's typed, on a cyan foot.
    let tw = width(now, font) + 34.0;
    let q = vec![[0.0, 3.0], [tw + 4.0, -1.0], [tw - 3.0, h], [5.0, h + 2.0]];
    let foot = vec![[3.0, h + 3.6], [tw - 5.0, h + 1.6], [tw - 7.0, h + 5.4], [2.0, h + 8.2]];
    let words = edited(font, h, ("", black()), "", now, black(), (black(), paper()));
    el().size(tw, h).child(layer(Shape::new().fill(foot, cyan()).fill(q, paper()), tw, h)).child(at(words, 14.0, 0.5))
}

/// The second file's row with its name open for editing: the red band, the field over the name at
/// `x`, the row's `w` × `h`, and `name_w` for the name.
pub(super) fn file_field(w: f32, h: f32, x: f32, name_w: f32) -> El {
    let font = detail_font(look(Role::Item).size);
    let band = Amounts { band: 1.0, ..Default::default() };
    // Inside the pane: the row's box less the room the band reaches past it.
    let (inset, e) = (2.0, el().size(w, h));
    let e = e.child(at(layer(highlight_at(band, w - 2.0 * inset, h, 36), w, h), inset, 0.0));
    let (folder, name, ext) = ("Making of/", "Interview with the director", ".mp4");
    if opt() == 1 {
        // Clear of the band all round, so its point still shows.
        let (fw, fh) = (name_w - 4.0, h - 8.0);
        let slab = cut(fw, fh, 6.0, 41);
        let sh = Shape::new().fill(moved(&slab, 4.0, 3.6), cyan()).fill(inflate(&slab, 1.8), black()).fill(slab, paper());
        let words = edited(font, h, (folder, hex("#555555")), name, ext, black(), (hex("#8ceaf4"), black()));
        return e.child(at(layer(sh, fw, fh), x - 6.0, 3.6)).child(at(words, x, -0.5));
    }
    let end = width(&format!("{folder}{name}{ext}"), font);
    let from = width(folder, font);
    let foot = vec![[from - 1.0, h - 4.4], [end + 14.0, h - 5.4], [end + 12.0, h - 2.6], [from - 3.0, h - 1.4]];
    let words = edited(font, h, (folder, white()), name, ext, white(), (paper(), black()));
    e.child(at(layer(Shape::new().fill(foot, cyan()), w, h), x, 0.0)).child(at(words, x, -1.0))
}

// ------------------------------------------------------------------ every state, side by side

fn popup_states(s: &S) -> El {
    let (win_w, win_h) = crate::win();
    let mut e = el().size(win_w, win_h).fill(hex(SLAB));
    let states = [
        ("At rest", [0.0, 0.0, 0.0, 0.0], false),
        ("Pointer over it", [1.0, 0.0, 0.0, 0.0], false),
        ("Keyboard on it", [0.0, 0.0, 0.0, 1.0], false),
        ("Its list is open", [1.0, 1.0, 0.0, 0.0], true),
        ("Off", [0.0, 0.0, 1.0, 0.0], false),
    ];
    let cw = (win_w - 30.0) / 5.0;
    for (k, (t, [hov, prs, dis, foc], open)) in states.into_iter().enumerate() {
        let x = 24.0 + k as f32 * cw;
        e = e.child(at(plain(t, paper(), cw), x, 14.0));
        e = e.child(at(control(s, &format!("st{k}"), "Phantom", Press { hov, prs, dis, foc }, open), x, 48.0));
    }
    e
}

fn segment_states() -> El {
    let (win_w, win_h) = crate::win();
    let mut e = el().size(win_w, win_h).fill(black());
    let of = |chosen, hovered, focused| Segs { chosen, hovered, focused };
    let states = [
        ("At rest", of(0, None, false)),
        ("Pointer over P3", of(0, Some(1), false)),
        ("P3 chosen", of(1, None, false)),
        ("Keyboard on it", of(1, None, true)),
    ];
    let cw = (win_w - 30.0) / 4.0;
    for (k, (t, st)) in states.into_iter().enumerate() {
        let x = 28.0 + k as f32 * cw;
        e = e.child(at(plain(t, paper(), cw), x, 14.0)).child(at(segments(&["sRGB", "P3"], st, 3).0, x, 50.0));
    }
    e
}

pub fn scene(s: &mut S) {
    if env("P5_OPEN").is_some() {
        s.pop.open = true;
        s.hovered = Some("pop-0".into());
    }
    s.pop.chosen = if env("P5_SCENE").as_deref() == Some("popup") { 1 } else { 0 };
}

pub fn view(s: &S, scene: &str) -> El {
    let (w, h) = crate::win();
    // Reduced Motion: nothing moves by itself either.
    let base = if REDUCED.get() { S { t: 1.6, ..s.clone() } } else { s.clone() };
    let over = |under: El, top: El| el().size(w, h).child(under).child(at(top, 0.0, 0.0));
    match scene {
        "palette" => over(main_window(&base, Data::Usual), palette(s)),
        "popup" => cursor(s, over(settings(&base), theme_sheet(s, false))),
        "popup-motion" => cursor(s, over(settings(&base), theme_sheet(s, true))),
        "segments" => over(settings(&base), icon_editor(s)),
        "popup-states" => popup_states(s),
        "segment-states" => segment_states(),
        _ => main_window(&base, Data::Usual),
    }
}
