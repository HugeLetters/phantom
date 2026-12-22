//! PT's destructive button (#1012): Replace, and any button that takes files away. A round of
//! options, not settled: `destructive_button` draws option 1–4 from the same amounts as every
//! button (ADR 0010), on the normal slab's cut, rim, shadow and pose. Its scenes: the clash and
//! Resume dialogs (`foundation`, `Stage::destructive`), a close-up of the button beside a dialog's
//! default (`<theme>-destructive-<n>`), and the sheets of every state.
//!
//! What the options share, so only the face differs:
//! - the letters are off-white at rest and hovered, black on the press; the boxed letter is their
//!   inverse, so nothing is ever set in a tint;
//! - hovered, red and deep red copies slide out, never the normal button's cyan one: cyan is only
//!   the keyboard's mark;
//! - pressed, an off-white slab wipes in, where a normal button's wipe is red;
//! - off is every slab's off look, with nothing of the red or the stripes left.

use rune::{Color, El, LineCap, Shape, col, el, row, text};

use crate::common::*;
use crate::motion::*;
use crate::noise::*;
use crate::paint::*;
use crate::phantom_thieves::*;
use crate::shapes::*;
use crate::themes::list_font;
use crate::{BAR_H, button_w};

pub const OPTIONS: u8 = 4;

/// A scene of the button outside the dialogs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Board {
    /// Every option in every state, by a normal button and the old off look.
    Sheet,
    /// Rest, hover and press alone, to look at closely.
    Zoom,
    /// Option n beside a dialog's default, to hover and press.
    Close(u8),
}

/// The dialog's front slab (dialog option 11).
fn ground() -> Color {
    hex("#2e2e2e")
}

/// How wide the button's face is: the options with striped ends keep the letters clear of them.
pub fn face_w(label: &str, opt: u8) -> f32 {
    button_w(label) + if matches!(opt, 2 | 4) { 12.0 } else { 0.0 }
}

/// How far a hovered button's stripes have run, in points: they only move while it's hovered, and
/// stop where they are.
fn run(s: &S, key: &str, speed: f32) -> f32 {
    thread_local! {
        static AT: std::cell::RefCell<std::collections::HashMap<String, (f32, f32)>> = Default::default();
    }
    AT.with(|m| {
        let mut m = m.borrow_mut();
        let (x, at) = m.entry(key.to_owned()).or_insert((0.0, s.t));
        *x += (s.t - *at).clamp(0.0, 0.1) * speed;
        *at = s.t;
        *x
    })
}

/// Slanted stripes `width` wide every `pitch`, cut by the convex `clip`; `lean` is how far a
/// stripe runs right per point down, `phase` slides them right.
fn stripes(mut sh: Shape, clip: &[[f32; 2]], lean: f32, pitch: f32, width: f32, phase: f32, c: Color) -> Shape {
    if clip.len() < 3 {
        return sh;
    }
    let fold = |k: usize, f: fn(f32, f32) -> f32, z: f32| clip.iter().map(|p| p[k]).fold(z, f);
    let (x0, x1) = (fold(0, f32::min, f32::MAX), fold(0, f32::max, f32::MIN));
    let (y0, y1) = (fold(1, f32::min, f32::MAX) - 1.0, fold(1, f32::max, f32::MIN) + 1.0);
    let over = lean * (y1 - y0);
    let mut x = x0 - over.max(0.0) - pitch + phase.rem_euclid(pitch) - (x0 - over.max(0.0)).rem_euclid(pitch);
    while x < x1 - over.min(0.0) + pitch {
        let part = clip_convex(&[[x, y0], [x + width, y0], [x + width + over, y1], [x + over, y1]], clip);
        if part.len() >= 3 {
            sh = sh.fill(part, c);
        }
        x += pitch;
    }
    sh
}

/// The point `d` from `a` toward `b`.
fn along(a: [f32; 2], b: [f32; 2], d: f32) -> [f32; 2] {
    let l = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-3);
    [a[0] + (b[0] - a[0]) / l * d, a[1] + (b[1] - a[1]) / l * d]
}

/// The old off look, as it was: for the sheet's "before" only.
fn old_off(label: &str, key: &str) -> El {
    let (w, h) = (button_w(label), BAR_H - 6.0);
    let slab = cut(w, h, 14.0, key_seed(key));
    let sh = Shape::new().fill(inflate(&slab, 2.0), deep()).fill(slab, deep());
    let sh = hatch(sh, w, h, 5.0, 1.2, hex("#8a0a12"), 0.0);
    let label = lettered(label, hex("#d2505a"), deep(), key_seed(label));
    let face = el().size(w, h).center().child(layer(sh, w, h)).child(label);
    el().size(w + 6.0, BAR_H).child(face.pin(Some(0.0), Some(3.0), None, None))
}

/// The amounts a button is drawn from.
#[derive(Clone, Copy, Default)]
pub struct Amounts {
    pub hov: f32,
    pub prs: f32,
    pub dis: f32,
    pub foc: f32,
}

/// Option `opt` of the destructive button. `key` picks its cut, `state` keeps its springs.
pub fn destructive_button(s: &S, key: &str, state: &str, label: &str, opt: u8, a: Amounts) -> El {
    let (w, h) = (face_w(label, opt), BAR_H - 6.0);
    let seed = active_seed(s, key);
    let e = a.hov.max(0.0);
    let m = e.min(1.0);
    let prs = a.prs.clamp(0.0, 1.0);
    let on = 1.0 - a.dis;
    // 3's stripes take the slab's lower edge, 4 points lower than a normal one, so the letters
    // stay on the row's line.
    let drop = if opt == 3 { 4.0 } else { 0.0 };
    let lower = |mut p: Vec<[f32; 2]>| {
        p[2][1] += drop;
        p[3][1] += drop;
        p
    };

    // The shape and the pose: the normal button's.
    let slab = lower(cut(w, h, 14.0, key_seed(key)));
    let tight = lower(moved(&living(w - 8.0, h - 6.0, 2.0, s.t, seed), 4.0, 3.0));
    let face_pts: Vec<[f32; 2]> = slab.iter().zip(tight).map(|(a, b)| [a[0] + (b[0] - a[0]) * m, a[1] + (b[1] - a[1]) * m]).collect();
    let mut scale = 1.0 + 0.08 * e + 0.03 * a.foc * (1.0 - m);
    let mut turn = tilt(seed, 0.04, 0.11) * e;
    scale += (0.92 - scale) * prs;
    turn += (tilt(seed, 0.02, 0.05) - turn) * prs;

    // Behind it: the hover's copies, then the keyboard's cyan copy or the shadow.
    let mut back = Shape::new();
    if e > 0.001 {
        let d = |n: u32| e * (3.0 + 3.0 * (0.5 + 0.5 * (s.t * (2.0 + n as f32) + n as f32).sin()));
        back = back.fill(moved(&face_pts, -d(1), -d(2) * 0.7), red()).fill(moved(&face_pts, d(3), d(4) * 0.7), deep());
    }
    let mark = a.foc.clamp(0.0, 1.0) * (1.0 - m);
    if mark > 0.001 {
        back = back.fill(moved(&slab, 4.0, 4.0), cyan().alpha(mark));
    }
    back = back.fill(moved(&slab, 4.0, 4.0), black().mix(grey(black()), a.dis).alpha((1.0 - m) * (1.0 - mark)));

    // The face. Off, it ends as every slab's off look: the black one's, greyed.
    let off = |c: Color, normal: Color| c.mix(grey(normal), a.dis);
    let face_c = match opt {
        1 | 4 => deep().mix(red(), m),
        2 => red(),
        _ => black(),
    };
    let rim_c = if opt == 3 { red().mix(paper(), m) } else { paper() };
    let rim = inflate(&face_pts, 2.0);
    let mut face = Shape::new().fill(rim.clone(), off(rim_c, paper())).fill(face_pts.clone(), off(face_c, black()));
    let ran = run(s, state, 16.0 * m * (1.0 - prs));
    let [tl, tr, br, bl] = [face_pts[0], face_pts[1], face_pts[2], face_pts[3]];
    let tape = vec![along(bl, tl, 5.5), along(br, tr, 5.5), br, bl];
    match opt {
        // The old hatch, thicker and wholly inside the face.
        1 if on > 0.001 => {
            let c = hex("#6e0008").mix(deep(), m).alpha(on);
            face = stripes(face, &face_pts, -1.0, 7.0, 3.0, ran, c);
        }
        3 if on > 0.001 => {
            face = stripes(face, &tape, -1.0, 9.0, 4.5, ran, red().alpha(on));
            // Hovered, the red rises out of the tape over the whole face.
            if m > 0.001 {
                let y = h + drop + 5.0 - (h + drop + 10.0) * m;
                let up = [[-20.0, y], [w + 20.0, y], [w + 20.0, h + 20.0], [-20.0, h + 20.0]];
                let risen = clip_convex(&up, &face_pts);
                if risen.len() >= 3 {
                    face = face.fill(risen, red().alpha(on));
                }
                face = stripes(face, &clip_convex(&up, &tape), -1.0, 9.0, 4.5, ran, black().alpha(on));
            }
        }
        _ => {}
    }
    // The press's off-white slab, from the right.
    // It starts and ends past the rim, so none of it shows at rest and nothing of the off-white rim
    // is left at the left when pressed.
    let wipe_x = w + 8.0 - (w + 16.0) * prs;
    if prs > 0.001 {
        let side = [[wipe_x, -8.0], [w + 9.0, -8.0], [w + 9.0, h + 12.0], [wipe_x, h + 12.0]];
        for (clip, c) in [(&rim, black()), (&face_pts, paper())] {
            let part = clip_convex(&side, clip);
            if part.len() >= 3 {
                face = face.fill(part, c);
            }
        }
        if opt == 3 {
            face = stripes(face, &clip_convex(&side, &tape), -1.0, 9.0, 4.5, ran, black());
        }
    }
    // The striped ends are black on every face, so they stay through the wipe.
    if matches!(opt, 2 | 4) && on > 0.001 {
        let ends = [vec![tl, along(tl, tr, 7.0), along(bl, br, 7.0), bl], vec![along(tr, tl, 7.0), tr, br, along(br, bl, 7.0)]];
        for end in ends {
            face = stripes(face, &end, 1.0, 9.0, 4.5, ran, black().alpha(on));
        }
    }
    let mut strike = Shape::new();
    if a.dis > 0.001 {
        strike = strike.line([-4.0, h * 0.70], [w + 4.0, h * 0.36], 3.6, LineCap::Butt, red().alpha(a.dis));
    }

    // Both labels are always there, each on its side of the wipe.
    let (ink, box_ink) = (off(paper(), paper()), off(black(), black()));
    let seed_l = key_seed(label);
    let labels = sides(wipe_x.clamp(0.0, w), w, h, lettered(label, ink, box_ink, seed_l), lettered(label, black(), paper(), seed_l));
    let body = el().size(w, h).child(layer(face, w, h)).child(labels).child(layer(strike, w, h));
    let drawn = el()
        .size(w + 6.0, BAR_H)
        .child(layer(back, w, h).pin(Some(0.0), Some(3.0), None, None))
        .child(body.pin(Some(0.0), Some(3.0), None, None));
    posed(s, state, drawn, scale, turn)
}

/// The button in a dialog or the close-up, from the pointer's state.
pub fn live(s: &S, key: &str, label: &str, opt: u8, on_up: impl Fn(&mut S) + 'static) -> El {
    let [hov, prs, _] = button_amounts(s, key, s.look(key, false));
    interactive(destructive_button(s, key, key, label, opt, Amounts { hov, prs, ..Amounts::default() }), key.to_owned(), on_up)
}

/// A dialog's default, with the keyboard's focus on it: the off-white slab over PT's cyan copy.
pub fn default_button(s: &S, key: &str, label: &str, on_up: impl Fn(&mut S) + 'static) -> El {
    let [hov, prs, _] = button_amounts(s, key, s.look(key, false));
    interactive(slab_button(s, key, key, label, true, Amounts { hov, prs, dis: 0.0, foc: 1.0 }), key.to_owned(), on_up)
}

pub fn view(s: &S, board: Board) -> El {
    match board {
        Board::Sheet => sheet(s),
        Board::Zoom => zoom(s),
        Board::Close(n) => close(s, n),
    }
}

/// The close-up, 480 × 200.
fn close(s: &S, n: u8) -> El {
    let buttons = row().gap(16.0).items_center().child(default_button(s, "d-cancel", "CANCEL", |_| {})).child(live(s, "d-replace", "REPLACE", n, |_| {}));
    el().w(480.0)
        .h(200.0)
        .fill(ground())
        .child(el().key("away").size(40.0, 40.0).pin(Some(420.0), Some(150.0), None, None))
        .child(el().w(480.0).h(200.0).center().pin(Some(0.0), Some(0.0), None, None).child(buttons))
}

const STATES: [(&str, Amounts); 5] = [
    ("Rest", Amounts { hov: 0.0, prs: 0.0, dis: 0.0, foc: 0.0 }),
    ("Hover", Amounts { hov: 1.0, prs: 0.0, dis: 0.0, foc: 0.0 }),
    ("Press", Amounts { hov: 1.0, prs: 1.0, dis: 0.0, foc: 0.0 }),
    ("Keyboard focus", Amounts { hov: 0.0, prs: 0.0, dis: 0.0, foc: 1.0 }),
    ("Off", Amounts { hov: 0.0, prs: 0.0, dis: 1.0, foc: 0.0 }),
];
const NAMES: [&str; 4] = ["1  Deep red, hatched", "2  Bright red, striped ends", "3  Black, striped foot", "4  Deep red, striped ends"];

fn caption(t: &str) -> El {
    text(t.to_owned()).font(list_font(13.0, 700.0)).color(paper())
}

fn cell(w: f32, h: f32, e: El) -> El {
    el().w(w).h(h).center().child(e)
}

/// 1160 × 600.
fn sheet(s: &S) -> El {
    let (cw, rh, nw) = (150.0, 70.0, 210.0);
    let mut head = row().h(34.0).items_center().child(el().w(nw));
    for name in STATES.iter().map(|x| x.0).chain(["Longer label"]) {
        head = head.child(cell(cw + if name == "Longer label" { 20.0 } else { 0.0 }, 34.0, caption(name)));
    }
    let line = |name: &str, draw: &dyn Fn(usize, Amounts, &str, &str) -> El| {
        let mut r = row().h(rh).items_center().child(el().w(nw).child(caption(name)));
        for (i, (_, a)) in STATES.iter().enumerate() {
            r = r.child(cell(cw, rh, draw(i, *a, "d-replace", "REPLACE")));
        }
        r.child(cell(cw + 20.0, rh, draw(9, STATES[0].1, "d-delete", "DELETE FILES")))
    };
    let mut page = col().w(1160.0).h(600.0).padding(30.0).fill(ground()).child(head);
    page = page.child(line("Normal", &|i, a, k, l| slab_button(s, k, &format!("n{i}"), l, false, a)));
    page = page.child(line("Dialog's default", &|i, a, k, l| slab_button(s, k, &format!("p{i}"), l, true, a)));
    for n in 1..=OPTIONS {
        page = page.child(line(NAMES[n as usize - 1], &|i, a, k, l| destructive_button(s, k, &format!("{n}-{i}"), l, n, a)));
    }
    page.child(row().h(rh).items_center().child(el().w(nw).child(caption("The old off look"))).child(cell(cw, rh, old_off("REPLACE", "d-replace"))))
}

/// 640 × 460, to render at a larger scale.
fn zoom(s: &S) -> El {
    let (cw, rh) = (170.0, 72.0);
    let mut head = row().h(30.0).items_center().child(el().w(70.0));
    for (name, _) in &STATES[..3] {
        head = head.child(cell(cw, 30.0, caption(name)));
    }
    let mut page = col().w(640.0).h(460.0).padding(30.0).fill(ground()).child(head);
    let line = |name: String, draw: &dyn Fn(usize, Amounts) -> El| {
        let mut r = row().h(rh).items_center().child(el().w(70.0).child(caption(&name)));
        for (i, (_, a)) in STATES[..3].iter().enumerate() {
            r = r.child(cell(cw, rh, draw(i, *a)));
        }
        r
    };
    page = page.child(line("Normal".into(), &|i, a| slab_button(s, "d-replace", &format!("zn{i}"), "REPLACE", false, a)));
    for n in 1..=OPTIONS {
        page = page.child(line(n.to_string(), &|i, a| destructive_button(s, "d-replace", &format!("z{n}-{i}"), "REPLACE", n, a)));
    }
    page
}
