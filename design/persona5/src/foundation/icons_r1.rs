//! Icons and icon buttons, round 1 (#1012). The icons are `icon_shapes.rs`, made by `tools/icons.py`,
//! in the style `P5_ICONS` asks for: 1 cut-outs, 2 blades, 3 scraps. An icon button is the Button part
//! with an icon as its content, in the system `P5_BTN` asks for:
//! - 1 slab: the text button's own slab, copies and red wipe; a quiet one is bare until it's touched,
//!   then the slab grows out from behind its icon;
//! - 2 tile: the light and dark chips' tile, and the ransom letters' inversion: an off-white tile opens
//!   over a quiet one, its icon turning black;
//! - 3 sticker: no box; a black and off-white edge cut along the icon's own outline.
//!
//! A button knows what it's on ([`On`]), loud or quiet, and its size; nothing knows which screen it's on.
//! `P5_SCENE`: `set`, `styles` (the three in a menu), `states`, `film`; and text_r4's own windows, with
//! `notices` and `added` besides.

use rune::Path;
use rune::shape::FillRule;

use super::icon_shapes::{ALL, Icon, Rings, STEP, rings, sticker};
use super::text_r1::{Pts, at, detail_font, line, number_font, white};
use super::titled::face;
use super::*;
use crate::destructive::Amounts;

pub fn system() -> u8 {
    env("P5_BTN").map_or(1, |v| v.parse().expect("P5_BTN: 1-3"))
}
fn style() -> u8 {
    env("P5_ICONS").map_or(1, |v| v.parse().expect("P5_ICONS: 1-3"))
}

/// What a button lies on.
#[derive(Clone, Copy, PartialEq)]
pub enum On {
    /// The window's red.
    Main,
    /// The black lists and the popovers.
    Black,
    /// A dialog's grey.
    Sheet,
    /// Settings' strips.
    Strip,
    /// A selected row.
    Chosen,
}
impl On {
    pub fn fill(self) -> Color {
        match self {
            On::Main | On::Chosen => red(),
            On::Black => black(),
            On::Sheet => hex("#424242"),
            On::Strip => hex("#262626"),
        }
    }
    fn is_red(self) -> bool {
        matches!(self, On::Main | On::Chosen)
    }
    pub fn ink(self) -> Color {
        if self.is_red() { white() } else { paper() }
    }
    /// An icon that's off, bare on this ground: 3:1 at least.
    fn off(self) -> Color {
        if self.is_red() { hex("#d9d6d1") } else { hex("#a8a5a0") }
    }
    /// The strike over what's off: black where red wouldn't show.
    fn strike(self) -> Color {
        if self.is_red() { black() } else { red() }
    }
    /// The hover's second copy, beside the cyan one: likewise.
    fn copy(self) -> Color {
        if self.is_red() { black() } else { red() }
    }
    /// A quiet tile at rest (system 2): a step off the ground.
    fn tile(self) -> Color {
        match self {
            On::Main | On::Chosen | On::Strip => black(),
            On::Black => hex("#303030"),
            On::Sheet => hex("#262626"),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Btn {
    pub icon: Icon,
    pub loud: bool,
    pub small: bool,
    pub on: On,
}
impl Btn {
    pub fn quiet(icon: Icon, on: On) -> Btn {
        Btn { icon, loud: false, small: true, on }
    }
    /// What it draws in at rest or hovered: the slab's or the tile's box.
    fn face(self) -> (f32, f32) {
        match (self.loud, self.small) {
            (true, false) => (38.0, 26.0),
            (true, true) => (30.0, 21.0),
            (false, false) => (32.0, 26.0),
            (false, true) => (24.0, 20.0),
        }
    }
    /// What takes the pointer: today's areas are 24 x 24 (☰), 20 x 20 (× ‹ ›, Show in Files), 22 x 18 (a
    /// row's), 19 x 26 (an added icon's ×) and 39 x 26 (zoom's).
    pub fn hit(self) -> (f32, f32) {
        match (self.loud, self.small) {
            (true, false) => (46.0, 34.0),
            (true, true) => (34.0, 25.0),
            (false, false) => (34.0, 30.0),
            (false, true) => (26.0, 26.0),
        }
    }
    fn icon_size(self) -> f32 {
        if self.small { 14.0 } else { 16.0 }
    }
}

// ------------------------------------------------------------------ drawing an icon

/// `r` at `size`, its middle at `c`, turned `a` radians.
fn placed(r: Rings, size: f32, c: [f32; 2], a: f32) -> Vec<Pts> {
    let k = size / 24.0;
    r.iter()
        .map(|p| {
            let p: Pts = p.iter().map(|q| [c[0] + (q[0] - 12.0) * k, c[1] + (q[1] - 12.0) * k]).collect();
            turned(&p, a, c[0], c[1])
        })
        .collect()
}
fn fill_rings(sh: Shape, r: &[Pts], c: Color) -> Shape {
    let mut path = Path::new();
    for p in r.iter().filter(|p| p.len() >= 3) {
        path = path.move_to(p[0]);
        for q in &p[1..] {
            path = path.line_to(*q);
        }
        path = path.close();
    }
    sh.fill_path_with(&path, FillRule::EvenOdd, c)
}
fn shifted(r: &[Pts], dx: f32, dy: f32) -> Vec<Pts> {
    r.iter().map(|p| moved(p, dx, dy)).collect()
}
fn clipped(r: &[Pts], clip: &[[f32; 2]]) -> Vec<Pts> {
    r.iter().map(|p| clip_convex(p, clip)).collect()
}

/// An icon alone, `size` points.
pub fn glyph(icon: Icon, size: f32, ink: Color) -> El {
    glyph_in(icon, style(), size, ink)
}
fn glyph_in(icon: Icon, style: u8, size: f32, ink: Color) -> El {
    let sh = fill_rings(Shape::new(), &placed(rings(icon, style), size, [size / 2.0; 2], 0.0), ink);
    el().size(size, size).child(layer(sh, size, size))
}
/// The notices' star, its "!" in `ink`: a filled mark, so it keeps its colours on any ground.
pub fn star(size: f32, face: Color, ink: Color, turn: f32) -> El {
    let c = [size / 2.0; 2];
    let r = placed(rings(Icon::Warning, 1), size, c, 0.0);
    let body = turned(&r[0], turn, c[0], c[1]);
    let mut sh = Shape::new().fill_path_with(&path_of(&body), FillRule::EvenOdd, face);
    sh = fill_rings(sh, &r[1..], ink);
    el().size(size, size).child(layer(sh, size, size))
}
fn path_of(p: &[[f32; 2]]) -> Path {
    p[1..].iter().fold(Path::new().move_to(p[0]), |path, q| path.line_to(*q)).close()
}

// ------------------------------------------------------------------ the three systems

fn no_amounts() -> Amounts {
    Amounts { hov: 0.0, prs: 0.0, dis: 0.0, foc: 0.0 }
}

/// The button in its `hit` box. `key` picks its cut; `state` keeps its springs.
pub fn draw(s: &S, sys: u8, key: &str, state: &str, b: Btn, a: Amounts) -> El {
    let (w, h) = b.face();
    let (shape, over) = match sys {
        1 => slab(s, key, b, a, w, h),
        2 => tile(key, b, a, w, h),
        _ => cut_round(s, key, b, a, w, h),
    };
    let seed = active_seed(s, key);
    let e = a.hov.max(0.0);
    let p = a.prs.clamp(0.0, 1.0);
    // The approved button's pose, larger for what's smaller.
    let swell = match (sys, b.small) {
        (3, _) => 0.14,
        (_, true) => 0.12,
        _ => 0.08,
    };
    let mut scale = 1.0 + swell * e;
    let mut turn = tilt(seed, 0.05, 0.12) * e;
    scale += (0.9 - scale) * p;
    turn += (tilt(seed, 0.02, 0.05) - turn) * p;
    let drawn = posed(s, state, el().size(w, h).child(layer(shape, w, h)).child(layer(over, w, h)), scale, turn);
    let (hw, hh) = b.hit();
    el().size(hw, hh).child(at(drawn.inert(), (hw - w) / 2.0, (hh - h) / 2.0))
}

/// How far a hover's copy `n` is out now, as the approved button's.
fn drift(s: &S, n: u32, k: f32) -> f32 {
    k * (3.0 + 3.0 * (0.5 + 0.5 * (s.t * (2.0 + n as f32) + n as f32).sin()))
}
/// Off's strike, on the slant and past the ends of a `w` x `h` box.
fn struck(sh: Shape, w: f32, h: f32, width: f32, c: Color, dis: f32) -> Shape {
    if dis <= 0.001 {
        return sh;
    }
    sh.line([-1.0, h * 0.94], [w + 1.0, h * 0.06], width, LineCap::Butt, c.alpha(dis))
}

/// 1: the text button's slab.
fn slab(s: &S, key: &str, b: Btn, a: Amounts, w: f32, h: f32) -> (Shape, Shape) {
    let k = if b.small { 0.85 } else { 1.0 };
    let e = a.hov.max(0.0);
    let m = e.min(1.0);
    let p = a.prs.clamp(0.0, 1.0);
    let c = [w / 2.0, h / 2.0];
    // How much of the slab is there: a loud one's always.
    let there = if b.loud { 1.0 } else { e.max(a.foc).max(p) };
    let seed = active_seed(s, key);
    let idle = cut(w, h, h * 0.34, key_seed(key));
    let tight = moved(&living(w - 4.0 * k, h - 3.0 * k, 1.8 * k, s.t, seed), 2.0 * k, 1.5 * k);
    let shape: Pts = idle.iter().zip(tight).map(|(a, b)| [a[0] + (b[0] - a[0]) * m, a[1] + (b[1] - a[1]) * m]).collect();
    let shape = grown(&shape, c[0], c[1], there);
    let mut sh = Shape::new();
    let ink = b.on.ink().mix(b.on.off(), a.dis);
    let art = placed(rings(b.icon, style()), b.icon_size(), c, 0.0);
    if b.on == On::Main && there < 0.98 {
        // Bare on the window's own colour, whatever that is: a black copy under it.
        sh = fill_rings(sh, &shifted(&art, 1.8, 1.8), black().alpha(1.0 - there.max(0.0)));
    }
    if there > 0.03 {
        let off = |c: Color| if b.loud { c.mix(grey(c), a.dis) } else { c };
        if e > 0.001 {
            sh = sh
                .fill(moved(&shape, -drift(s, 1, e * k), -drift(s, 2, e * k) * 0.7), cyan())
                .fill(moved(&shape, drift(s, 3, e * k), drift(s, 4, e * k) * 0.7), b.on.copy());
        }
        let focus = a.foc.clamp(0.0, 1.0) * (1.0 - m);
        let d = 4.0 * k.max(0.8);
        if b.loud {
            sh = sh.fill(moved(&shape, d, d), off(black()).alpha((1.0 - m) * (1.0 - focus)));
        }
        if focus > 0.001 {
            sh = sh.fill(moved(&inflate(&shape, 1.0), d, d), cyan().alpha(focus));
        }
        let rim = inflate(&shape, if b.small { 1.5 } else { 2.0 });
        // Black while it is smaller than the icon: off-white would run into the icon's own.
        let small = ((0.85 - there) / 0.25).clamp(0.0, 1.0);
        sh = sh.fill(rim.clone(), off(paper().mix(black(), p.max(small)))).fill(shape.clone(), off(black()));
        let x = w + 5.0 - (w + 10.0) * p;
        if p > 0.001 {
            let side = [[x, -8.0], [w + 8.0, -8.0], [w + 8.0, h + 8.0], [x, h + 8.0]];
            for (clip, c) in [(&rim, black()), (&shape, red())] {
                let r = clip_convex(&side, clip);
                if r.len() >= 3 {
                    sh = sh.fill(r, c);
                }
            }
        }
    }
    let ink = if b.loud { paper().mix(grey(paper()), a.dis) } else { ink };
    (fill_rings(sh, &art, ink), struck(Shape::new(), w, h, if b.small { 1.8 } else { 2.8 }, b.on.strike(), a.dis))
}

/// 2: the chips' tile, inverting.
fn tile(key: &str, b: Btn, a: Amounts, w: f32, h: f32) -> (Shape, Shape) {
    let r = |n: u32| noise(key_seed(key).wrapping_mul(37).wrapping_add(n));
    let k = if b.small { 0.8 } else { 1.0 };
    let e = a.hov.max(0.0);
    let p = a.prs.clamp(0.0, 1.0);
    let c = [w / 2.0, h / 2.0];
    let quad: Pts = vec![
        [1.0 + 1.4 * r(1), 1.4 * r(2)],
        [w - 1.2 * r(3), 0.8 + 1.4 * r(4)],
        [w - 0.6 - 1.4 * r(5), h - 1.2 * r(6)],
        [1.4 * r(7), h - 1.4 * r(8)],
    ];
    let art = placed(rings(b.icon, style()), b.icon_size() - if b.small { 1.0 } else { 0.0 }, c, 0.0);
    let mut sh = Shape::new();
    // Hovered, the chips' own two copies.
    if e > 0.001 {
        let d = e * k * (1.0 - 0.6 * p);
        sh = sh.fill(moved(&quad, -3.6 * d, -2.4 * d), cyan()).fill(moved(&quad, 3.8 * d, 2.6 * d), b.on.copy());
    }
    // A tile opening over another from its middle line, the icon on it in its own ink.
    // It is shut before its spring settles: the last sliver would strike the icon through.
    let open = |sh: Shape, u: f32, face: Color, ink: Color| {
        let u = (u - 0.25) / 0.75;
        if u <= 0.0 {
            return sh;
        }
        let half = (h / 2.0 + 1.0) * u.min(1.0);
        let lean = 2.0 * (1.0 - u.min(1.0));
        let band = [[-4.0, c[1] - half + lean], [w + 4.0, c[1] - half - lean], [w + 4.0, c[1] + half - lean], [-4.0, c[1] + half + lean]];
        fill_rings(sh.fill(clip_convex(&quad, &band), face), &clipped(&art, &band), ink)
    };
    let foc = a.foc.clamp(0.0, 1.0);
    if b.loud {
        let off = |c: Color| c.mix(grey(c), a.dis);
        let rest = (1.0 - e.min(1.0)) * (1.0 - foc);
        sh = sh.fill(moved(&inflate(&quad, 1.0), 2.8 * k, 2.8 * k), off(black()).alpha(rest));
        if foc > 0.001 {
            sh = sh.fill(moved(&inflate(&quad, 1.6), 3.4 * k, 3.4 * k), cyan().alpha(foc * (1.0 - e.min(1.0))));
        }
        sh = fill_rings(sh.fill(quad.clone(), off(paper())), &art, off(black()));
    } else {
        sh = fill_rings(sh.fill(quad.clone(), b.on.tile()), &art, b.on.ink().mix(b.on.off(), a.dis));
        sh = open(sh, foc, cyan(), black());
        sh = open(sh, e, paper(), black());
    }
    if p > 0.25 {
        // The chip in use: red in an off-white edge.
        sh = sh.fill(inflate(&quad, 1.6 * p), paper());
        sh = fill_rings(sh.fill(quad.clone(), paper()), &art, black());
        sh = open(sh, p, red(), white());
    }
    (sh, struck(Shape::new(), w, h, if b.small { 1.8 } else { 2.8 }, red(), a.dis))
}
/// 3: a sticker, cut along the icon's outline.
fn cut_round(s: &S, key: &str, b: Btn, a: Amounts, w: f32, h: f32) -> (Shape, Shape) {
    let e = a.hov.max(0.0);
    let m = e.min(1.0);
    let p = a.prs.clamp(0.0, 1.0);
    let foc = a.foc.clamp(0.0, 1.0);
    let c = [w / 2.0, h / 2.0];
    let size = if b.loud && !b.small { 20.0 } else { b.icon_size() };
    // Each lies a little askew, as a sticker does.
    let lean = (noise(key_seed(key).wrapping_mul(37)) - 0.5) * 0.2;
    let art = placed(rings(b.icon, 1), size, c, lean);
    let mut sh = Shape::new();
    // How far the black and the off-white edges reach past the icon, in points.
    let there = if b.loud { 1.0 } else { e.max(foc).max(p) };
    let grown = |by: f32| {
        let step = (by * 24.0 / size / STEP).round() as usize;
        (step > 0).then(|| placed(sticker(b.icon, step - 1), size, c, lean))
    };
    let (inner, outer) = if b.small { (1.7, 3.0) } else { (2.0, 3.6) };
    if b.on == On::Main && there < 0.98 {
        sh = fill_rings(sh, &shifted(&art, 1.8, 1.8), black().alpha(1.0 - there));
    }
    let off = |c: Color| if b.loud { c.mix(grey(c), a.dis) } else { c };
    if let Some(edge) = grown(outer * there) {
        let k = if b.small { 0.55 } else { 0.8 };
        if e > 0.001 {
            sh = fill_rings(sh, &shifted(&edge, -drift(s, 1, e * k), -drift(s, 2, e * k) * 0.7), cyan());
            sh = fill_rings(sh, &shifted(&edge, drift(s, 3, e * k), drift(s, 4, e * k) * 0.7), b.on.copy());
        }
        if b.loud {
            sh = fill_rings(sh, &shifted(&edge, 2.6, 2.6), off(black()).alpha(1.0 - m));
        }
        sh = fill_rings(sh, &edge, off(paper()).mix(cyan(), foc * (1.0 - m)));
    }
    if let Some(edge) = grown(inner * there) {
        sh = fill_rings(sh, &edge, off(black()));
        // Pressed, the red wipes in from the right.
        if p > 0.001 {
            let x = w + 6.0 - (w + 12.0) * p;
            let side = [[x + 2.0, -8.0], [w + 8.0, -8.0], [w + 8.0, h + 8.0], [x - 2.0, h + 8.0]];
            sh = fill_rings(sh, &clipped(&edge, &side), red());
        }
    }
    let ink = if b.loud { off(paper()) } else { b.on.ink().mix(b.on.off(), a.dis) };
    (fill_rings(sh, &art, ink), struck(Shape::new(), w, h, if b.small { 1.8 } else { 2.8 }, b.on.strike(), a.dis))
}

/// The button under `key`, live. `P5_HOVER`, `P5_HELD` and `P5_FOCUS` name one to hold in that state.
pub fn live(s: &S, key: &str, b: Btn, off: bool, on_up: impl Fn(&mut S) + 'static) -> El {
    let is = |name: &str| env(name).as_deref() == Some(key);
    let (hov, prs) = hp(s, key);
    let a = Amounts {
        hov: if is("P5_HOVER") || is("P5_HELD") { 1.0 } else { hov },
        prs: if is("P5_HELD") { 1.0 } else { prs },
        foc: f32::from(u8::from(is("P5_FOCUS"))),
        dis: eased(s, &format!("{key}#off"), f32::from(u8::from(off)), (13.0, 1.0), (13.0, 1.0)).clamp(0.0, 1.0),
    };
    let a = if off { Amounts { hov: 0.0, prs: 0.0, foc: 0.0, ..a } } else { a };
    interactive(draw(s, system(), key, key, b, a), key.to_owned(), move |s| {
        if !off {
            on_up(s);
        }
    })
}

thread_local! {
    /// The rows whose Pause or Resume was pressed.
    static PRESSED: std::cell::RefCell<std::collections::HashSet<usize>> = Default::default();
}
thread_local! {
    /// The notice shown, of three, and the zoom, for the presses to change.
    static SHOWN: std::cell::Cell<[i32; 2]> = const { std::cell::Cell::new([1, 100]) };
}
pub fn shown() -> [i32; 2] {
    SHOWN.get()
}
pub fn step(notice: i32, zoom: i32) {
    let [n, z] = SHOWN.get();
    SHOWN.set([(n + notice).clamp(1, 3), z + zoom]);
}
pub fn toggled(i: usize) -> bool {
    PRESSED.with(|p| p.borrow().contains(&i))
}
/// Row `i`'s Pause or Resume, its box's top left at the row's own.
pub fn row_toggle(s: &S, i: usize, play: bool, on: On) -> El {
    let icon = if play { Icon::ResumeSolid } else { Icon::PauseSolid };
    live(s, &format!("tog-{i}"), Btn::quiet(icon, on), false, move |_| {
        PRESSED.with(|p| {
            let mut p = p.borrow_mut();
            if !p.remove(&i) {
                p.insert(i);
            }
        })
    })
}

// ------------------------------------------------------------------ the sheets

fn small(t: &str, ink: Color, w: f32) -> El {
    line(t, detail_font(11.5), ink, w, 16.0)
}

/// Every icon in this style, large and at its real sizes, under the approved lettering.
pub fn set() -> El {
    let (win_w, win_h) = crate::win();
    let mut e = el().size(win_w, win_h).fill(black());
    let title = ["1  Cut-outs", "2  Blades", "3  Scraps"][style() as usize - 1];
    let what = [
        "solid shapes, their one sign cut through",
        "an uneven outline, thick on one side, its sign in it",
        "each on its own scrap, as the ransom letters' inverted one",
    ][style() as usize - 1];
    e = e.child(at(line(title, face("jost", 20.0), paper(), 300.0, 28.0), 24.0, 14.0)).child(at(small(what, paper(), 400.0), 24.0, 42.0));
    // Beside the lettering, at the sizes they have there.
    let item = |icon: Icon, size: f32, t: El| row().gap(7.0).items_center().child(glyph(icon, size, paper())).child(t);
    let name = |t: &str| super::text_r4::name(t, paper(), black());
    let text_line = |t: &str| line(t, detail_font(13.5), paper(), rune::text::measure(t, &[], detail_font(13.5), None).0 + 2.0, 20.0);
    let beside = row()
        .h(40.0)
        .gap(26.0)
        .items_center()
        .child(item(Icon::PauseSolid, 14.0, name("Big Buck Bunny (2008)")))
        .child(item(Icon::Folder, 16.0, text_line("~/Downloads/Sintel")))
        .child(item(Icon::Trash, 16.0, text_line("Move to Trash")))
        .child(row().gap(6.0).items_center().child(text("DOWNLOADING").font(number_font(14.0)).color(hex("#ffd21f"))).child(star(
            17.0,
            hex("#ffd21f"),
            black(),
            0.0,
        )))
        .child(item(Icon::Check, 14.0, text_line("Normal")));
    e = e.child(at(beside, 400.0, 14.0));
    let (cols, top) = (8, 74.0);
    let (cw, ch) = ((win_w - 40.0) / cols as f32, (win_h - top - 8.0) / 5.0);
    for (k, icon) in ALL.into_iter().enumerate() {
        let (x, y) = (24.0 + (k % cols) as f32 * cw, top + (k / cols) as f32 * ch);
        e = e
            .child(at(glyph(icon, 48.0, paper()), x, y + 6.0))
            .child(at(glyph(icon, 16.0, paper()), x + 62.0, y + 8.0))
            .child(at(glyph(icon, 14.0, paper()), x + 63.0, y + 36.0))
            .child(at(small(words(icon), paper(), cw - 8.0), x, y + 62.0));
    }
    e
}
/// What an icon is for, in the app's words.
fn words(icon: Icon) -> &'static str {
    match icon {
        Icon::Copy => "Copy",
        Icon::Warning => "Warning",
        Icon::Check => "Checkmark",
        Icon::Light => "Light (approved)",
        Icon::Dark => "Dark (approved)",
        Icon::Both => "Both (approved)",
        Icon::Resume => "Resume",
        Icon::Pause => "Pause",
        Icon::Verify => "Check files",
        Icon::CancelCheck => "Cancel check",
        Icon::CancelMove => "Cancel move",
        Icon::Open => "Open",
        Icon::Folder => "Folder",
        Icon::Drive => "Drive",
        Icon::Reveal => "Show in Files",
        Icon::MoveTo => "Move to…",
        Icon::Rename => "Rename…",
        Icon::Remove => "Remove",
        Icon::Trash => "Delete, Trash",
        Icon::AddFile => "Add file…",
        Icon::Undo => "Undo",
        Icon::Search => "Search",
        Icon::ZoomIn => "Zoom In",
        Icon::ZoomOut => "Zoom Out",
        Icon::ActualSize => "Actual Size",
        Icon::Done => "Done",
        Icon::Info => "Info",
        Icon::Error => "Error",
        Icon::Close => "Close",
        Icon::Previous => "Newer",
        Icon::Next => "Older",
        Icon::ResumeSolid => "Resume, in a row",
        Icon::PauseSolid => "Pause, in a row",
        Icon::Menu => "Menu",
        Icon::SortUp => "Sorted, rising",
        Icon::SortDown => "Sorted, falling",
        Icon::ChevronRight => "Submenu, folded",
        Icon::ChevronDown => "Pop-up, unfolded",
        Icon::Minus => "Minus (zoom)",
        Icon::Plus => "Plus (zoom)",
    }
}

/// The three styles at their real size, each in the approved menu, its headings and marks above.
pub fn styles() -> El {
    let (win_w, win_h) = crate::win();
    let mut e = el().size(win_w, win_h).fill(red());
    let items: [Option<(Icon, &str, &str, bool)>; 12] = [
        Some((Icon::Pause, "Pause", "", false)),
        Some((Icon::Verify, "Check", "", false)),
        None,
        Some((Icon::Open, "Open", "Ctrl+O", false)),
        Some((Icon::Reveal, "Show in Files", "Ctrl+Shift+O", false)),
        Some((Icon::MoveTo, "Move to", "", true)),
        Some((Icon::Rename, "Rename…", "", false)),
        None,
        Some((Icon::Copy, "Copy", "", true)),
        None,
        Some((Icon::Remove, "Remove (keep files)", "Delete", false)),
        Some((Icon::Trash, "Delete (files to the Trash)", "Ctrl+Delete", false)),
    ];
    let w = (win_w - 100.0) / 3.0;
    for st in 1..=3u8 {
        let x = 26.0 + (st - 1) as f32 * (w + 24.0);
        let name = ["1  Cut-outs", "2  Blades", "3  Scraps"][st as usize - 1];
        e = e.child(at(line(name, face("jost", 17.0), white(), w, 24.0), x + 4.0, 12.0));
        // The list's header strip, with the sort arrow, as in the window.
        let strip = moved(&cut(w, 24.0, 10.0, 5), 0.0, 0.0);
        let mut head = el().size(w, 24.0).child(layer(Shape::new().fill(inflate(&strip, 2.0), black()).fill(strip, paper()), w, 24.0));
        head = head.child(at(
            row().h(24.0).gap(6.0).items_center().child(super::text_r4::heading("Name")).child(glyph_in(Icon::SortUp, st, 13.0, black())),
            18.0,
            -0.5,
        ));
        head = head.child(at(
            row().h(24.0).gap(6.0).items_center().child(super::text_r4::heading("Size")).child(glyph_in(Icon::SortDown, st, 13.0, black())),
            w - 92.0,
            0.5,
        ));
        e = e.child(at(head, x, 44.0));
        let (rh, sep) = (28.0, 9.0);
        let h = 12.0 + items.iter().map(|i| if i.is_some() { rh } else { sep }).sum::<f32>();
        let card = cut_corners(w, h, 10.0);
        let sh = Shape::new().fill(moved(&card, 7.0, 6.0), black().alpha(0.7)).fill(inflate(&card, 2.5), paper()).fill(card, black());
        let mut menu = el().size(w, h).child(layer(sh, w, h));
        let mut y = 6.0;
        for (k, item) in items.iter().enumerate() {
            let Some((icon, label, key, opens)) = *item else {
                menu = menu.child(at(menu_sep(1, w), 0.0, y));
                y += sep;
                continue;
            };
            let lit = k == 5;
            let ink = if lit { white() } else { paper() };
            let mut r = el().size(w, rh);
            if lit {
                let band = vec![[-16.0, rh / 2.0 + 1.0], [-4.0, 1.0], [w + 8.0, 0.0], [w - 2.0, rh - 2.0], [-6.0, rh - 1.0]];
                r = r.child(layer(Shape::new().fill(band, red()), w, rh));
            }
            r = r.child(at(glyph_in(icon, st, 16.0, ink), 12.0, 6.0)).child(at(line(label, detail_font(13.5), ink, 200.0, rh), 38.0, 0.0));
            if opens {
                r = r.child(at(glyph_in(Icon::ChevronRight, st, 14.0, ink), w - 26.0, 7.0));
            } else if !key.is_empty() {
                r = r.child(at(
                    row().w(w - 14.0).h(rh).items_center().justify_end().child(text(key).font(detail_font(12.0)).color(hex("#a9a9a9"))),
                    0.0,
                    0.0,
                ));
            }
            menu = menu.child(at(r, 0.0, y));
            y += rh;
        }
        e = e.child(at(menu, x, 84.0));
        // The notices' marks, a path and a folding heading.
        let mark = |icon: Icon, c: Color, t: &str| {
            row().h(22.0).gap(8.0).items_center().child(glyph_in(icon, st, 16.0, c)).child(line(t, detail_font(13.0), paper(), 200.0, 20.0))
        };
        let marks = col()
            .child(mark(Icon::Done, hex("#7fe08a"), "Moved to Films"))
            .child(mark(Icon::Info, hex("#a9a9a9"), "Nothing was moved"))
            .child(mark(Icon::Warning, hex("#ffd21f"), "Short of space"))
            .child(mark(Icon::Error, hex("#ff4a55"), "Couldn't read the torrent list"))
            .child(mark(Icon::Folder, paper(), "~/Downloads/Sintel"))
            .child(mark(Icon::Drive, paper(), "Archive"))
            .child(mark(Icon::ChevronDown, paper(), "Every color"));
        let mh = 7.0 * 22.0 + 16.0;
        let card = jagged(0.0, 0.0, w, mh, 1.2, 40.0, 30 + st as u32);
        let sh = Shape::new().fill(inflate(&card, 2.5), paper()).fill(card, black());
        e = e.child(at(el().size(w, mh).child(layer(sh, w, mh)).child(at(marks, 14.0, 8.0)), x, 84.0 + h + 22.0));
    }
    e
}

/// This system's every use in every state.
pub fn states(s: &S) -> El {
    let (win_w, win_h) = crate::win();
    let sys = system();
    let mut e = el().size(win_w, win_h).fill(hex("#5a5a5a"));
    let name = ["1  Slab", "2  Tile", "3  Sticker"][sys as usize - 1];
    e = e.child(at(line(name, face("jost", 18.0), white(), 200.0, 26.0), 16.0, 8.0));
    let heads = ["At rest", "Pointer over it", "Pressed", "Keyboard on it", "Off"];
    let (x0, top, rh) = (218.0, 42.0, 50.0);
    let cw = (win_w - x0 - 8.0) / heads.len() as f32;
    for (k, t) in heads.into_iter().enumerate() {
        e = e.child(at(line(t, detail_font(12.5), white(), cw, 20.0), x0 + k as f32 * cw + 12.0, 12.0));
    }
    let q = |icon, on| Btn::quiet(icon, on);
    let uses: Vec<(&str, &str, On, Vec<Btn>)> = vec![
        ("Menu", "quiet, regular", On::Main, vec![Btn { icon: Icon::Menu, loud: false, small: false, on: On::Main }]),
        (
            "Notices: newer, older, dismiss",
            "quiet, small",
            On::Black,
            vec![q(Icon::Previous, On::Black), q(Icon::Next, On::Black), q(Icon::Close, On::Black)],
        ),
        ("A row's Pause and Resume", "quiet, small", On::Black, vec![q(Icon::PauseSolid, On::Black), q(Icon::ResumeSolid, On::Black)]),
        (
            "The same, on a selected row",
            "quiet, small",
            On::Chosen,
            vec![q(Icon::PauseSolid, On::Chosen), q(Icon::ResumeSolid, On::Chosen)],
        ),
        ("Remove an added app icon", "quiet, small", On::Sheet, vec![q(Icon::Close, On::Sheet)]),
        ("Show in Files", "quiet, small", On::Sheet, vec![q(Icon::Reveal, On::Sheet)]),
        (
            "Zoom",
            "loud, regular",
            On::Strip,
            vec![
                Btn { icon: Icon::Minus, loud: true, small: false, on: On::Strip },
                Btn { icon: Icon::Plus, loud: true, small: false, on: On::Strip },
            ],
        ),
        ("No use yet", "loud, small", On::Black, vec![Btn { icon: Icon::Close, loud: true, small: true, on: On::Black }]),
    ];
    for (i, (t, what, on, btns)) in uses.into_iter().enumerate() {
        let y = top + i as f32 * rh;
        e = e.child(at(line(t, detail_font(12.5), white(), 200.0, 18.0), 16.0, y + 6.0)).child(at(
            small(what, white(), 200.0),
            16.0,
            y + 24.0,
        ));
        let gw = win_w - x0 - 8.0;
        let mut g = Shape::new()
            .fill(vec![[0.0, 0.0], [gw, 0.0], [gw, rh - 2.0], [0.0, rh - 2.0]], if on == On::Chosen { black() } else { on.fill() });
        if on == On::Chosen {
            g = g.fill(vec![[4.0, 25.0], [14.0, 6.0], [gw - 4.0, 5.0], [gw - 12.0, 42.0], [12.0, 43.0]], red());
        }
        e = e.child(at(el().size(gw, rh - 2.0).child(layer(g, gw, rh - 2.0)), x0, y));
        for k in 0..heads.len() {
            let z = no_amounts();
            let a = match k {
                0 => z,
                1 => Amounts { hov: 1.0, ..z },
                2 => Amounts { hov: 1.0, prs: 1.0, ..z },
                3 => Amounts { foc: 1.0, ..z },
                _ => Amounts { dis: 1.0, ..z },
            };
            let mut r = row().h(rh - 2.0).gap(if btns.len() > 2 { 12.0 } else { 14.0 }).items_center();
            for (n, b) in btns.iter().enumerate() {
                r = r.child(draw(s, sys, &format!("u{i}-{n}"), &format!("u{i}-{n}-{k}"), *b, a));
            }
            e = e.child(at(r, x0 + k as f32 * cw + 14.0, y));
        }
    }
    e
}
