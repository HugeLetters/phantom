//! PT's destructive button (#1012), round 2: the old "off" slab exactly as #1304 drew it before
//! 8138a467 (deep red, no outline, no backing, no shadow, the hatch running past its edges), with
//! only its letters changed. `P5_DESTR` picks the option in the dialogs and the close-up.
//!
//! 0 is the original. 1–3 share its slab; 4 is the only one that changes it (a brighter red).
//!
//! It never had a hover or a press, being off. Here it moves as #1304's slab does: hovered, it
//! swells, tilts and drifts with two copies sliding out behind it; pressed, a slab wipes in from
//! the right and it shrinks. The keyboard's focus is the same cyan copy, off the same grey and
//! red strike.

use rune::{Color, El, LineCap, Shape, col, el, row, text};

use crate::common::*;
use crate::motion::*;
use crate::noise::*;
use crate::paint::layer;
use crate::phantom_thieves::*;
use crate::shapes::*;
use crate::themes::list_font;
use crate::{BAR_H, button_w};

/// A scene of the button outside the dialogs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Board {
    /// Every option at rest, on dark and on light.
    Rest,
    /// Every option in every state.
    States,
    /// The slabs with no letters, and the app's own ADD, to compare pixels.
    Proof,
    /// One option beside a dialog's default, to hover and press.
    Close,
}

/// The option `P5_DESTR` asks for.
pub fn option() -> u8 {
    std::env::var("P5_DESTR").map_or(1, |v| v.parse().expect("P5_DESTR: 0-4"))
}

/// An option's colours: the slab, the letters (the boxed one's box too) and the boxed letter, at
/// rest; then the letters and the boxed letter on the press's off-white.
struct Look {
    slab: Color,
    ink: Color,
    boxed: (Color, Color),
    press_ink: Color,
}

fn look(opt: u8) -> Look {
    // `boxed` is (box, letter).
    match opt {
        0 => Look { slab: deep(), ink: hex("#d2505a"), boxed: (hex("#d2505a"), deep()), press_ink: deep() },
        2 => Look { slab: deep(), ink: paper(), boxed: (black(), paper()), press_ink: black() },
        3 => Look { slab: deep(), ink: black(), boxed: (black(), deep()), press_ink: black() },
        4 => Look { slab: hex("#c8000f"), ink: paper(), boxed: (paper(), hex("#a8000c")), press_ink: deep() },
        _ => Look { slab: deep(), ink: paper(), boxed: (paper(), deep()), press_ink: deep() },
    }
}

/// #1304's `hatch` before 8138a467, as it was: lines at 45° over the `w` × `h` box, `pitch` apart
/// and `width` thick, each cut to the convex `clip`.
fn original_hatch(w: f32, h: f32, pitch: f32, width: f32, clip: &[[f32; 2]]) -> Vec<Vec<[f32; 2]>> {
    let half = width / (2.0 * std::f32::consts::SQRT_2);
    let mut lines = Vec::new();
    let mut x = -h - pitch;
    while x < w + pitch {
        let (a, b) = ([x - pitch, h + pitch], [x + h + pitch, -pitch]);
        let quad = [[a[0] - half, a[1] - half], [b[0] - half, b[1] - half], [b[0] + half, b[1] + half], [a[0] + half, a[1] + half]];
        let piece = clip_convex(&quad, clip);
        if piece.len() >= 3 {
            lines.push(piece);
        }
        x += pitch;
    }
    lines
}

/// The amounts a button is drawn from.
#[derive(Clone, Copy, Default)]
pub struct Amounts {
    pub hov: f32,
    pub prs: f32,
    pub dis: f32,
    pub foc: f32,
}

/// Option `opt` of the destructive button. `key` picks its cut, `state` keeps its springs;
/// `letters` off leaves the bare slab.
pub fn destructive_button(s: &S, key: &str, state: &str, label: &str, opt: u8, a: Amounts, letters: bool) -> El {
    let (w, h) = (button_w(label), BAR_H - 6.0);
    let seed = active_seed(s, key);
    let e = a.hov.max(0.0);
    let m = e.min(1.0);
    let prs = a.prs.clamp(0.0, 1.0);
    let Look { slab: red_c, ink, boxed, press_ink } = look(opt);

    // The shape and the pose: every slab's.
    let slab = cut(w, h, h * 0.5, key_seed(key));
    let tight = moved(&living(w - 8.0, h - 6.0, 2.0, s.t, seed), 4.0, 3.0);
    let face_pts: Vec<[f32; 2]> = slab.iter().zip(tight).map(|(a, b)| [a[0] + (b[0] - a[0]) * m, a[1] + (b[1] - a[1]) * m]).collect();
    let mut scale = 1.0 + 0.08 * e + 0.03 * a.foc * (1.0 - m);
    let mut turn = tilt(seed, 0.04, 0.11) * e;
    scale += (0.92 - scale) * prs;
    turn += (tilt(seed, 0.02, 0.05) - turn) * prs;

    // Behind it, only while it's hovered or focused: at rest there's no shadow and no backing.
    let mut back = Shape::new();
    if e > 0.001 {
        let d = |n: u32| e * (3.0 + 3.0 * (0.5 + 0.5 * (s.t * (2.0 + n as f32) + n as f32).sin()));
        // Off-white and bright red, as Add's are cyan and red: cyan is only the keyboard's here.
        // Pressed, the slab is off-white, so that copy goes deep red.
        let far = paper().mix(deep(), prs);
        back = back.fill(moved(&face_pts, -d(1), -d(2) * 0.7), far).fill(moved(&face_pts, d(3), d(4) * 0.7), red());
    }
    let mark = a.foc.clamp(0.0, 1.0) * (1.0 - m);
    if mark > 0.001 {
        back = back.fill(moved(&slab, 4.0, 4.0), cyan().alpha(mark));
    }

    // The slab as it was: the cut and its rim in one red, then the hatch over the whole box, its
    // corners out past the cut.
    let off = |c: Color| c.mix(grey(c), a.dis);
    let rim = inflate(&face_pts, 2.0);
    let mut face = Shape::new().fill(rim.clone(), off(red_c)).fill(face_pts.clone(), off(red_c));
    let wipe_x = w + 8.0 - (w + 16.0) * prs;
    if prs > 0.001 {
        let side = [[wipe_x, -8.0], [w + 9.0, -8.0], [w + 9.0, h + 8.0], [wipe_x, h + 8.0]];
        let part = clip_convex(&side, &rim);
        if part.len() >= 3 {
            face = face.fill(part, paper());
        }
    }
    let line_box = |x0: f32, x1: f32| [[x0, 0.0], [x1, 0.0], [x1, h], [x0, h]];
    let cut_x = wipe_x.clamp(0.0, w);
    if cut_x > 0.0 {
        for line in original_hatch(w, h, 5.0, 1.2, &line_box(0.0, cut_x)) {
            face = face.fill(line, off(hex("#8a0a12")));
        }
    }
    if cut_x < w {
        // On the press's off-white the hatch goes pale, so it stays off the letters.
        for line in original_hatch(w, h, 5.0, 1.2, &line_box(cut_x, w)) {
            face = face.fill(line, hex("#e3c4bf"));
        }
    }
    let mut strike = Shape::new();
    if a.dis > 0.001 {
        strike = strike.line([-4.0, h * 0.70], [w + 4.0, h * 0.36], 3.6, LineCap::Butt, red().alpha(a.dis));
    }

    let seed_l = key_seed(label);
    let mut body = el().size(w, h).child(layer(face, w, h));
    if letters {
        let rest = lettered_boxed(label, off(ink), (off(boxed.0), off(boxed.1)), seed_l);
        body = body.child(sides(cut_x, w, h, rest, lettered(label, press_ink, paper(), seed_l)));
    }
    let drawn = el()
        .size(w + 6.0, BAR_H)
        .child(layer(back, w, h).pin(Some(0.0), Some(3.0), None, None))
        .child(body.child(layer(strike, w, h)).pin(Some(0.0), Some(3.0), None, None));
    posed(s, state, drawn, scale, turn)
}

/// The button in a dialog or the close-up, from the pointer's state.
pub fn live(s: &S, key: &str, label: &str, opt: u8, on_up: impl Fn(&mut S) + 'static) -> El {
    let [hov, prs, _] = button_amounts(s, key, s.look(key, false));
    interactive(destructive_button(s, key, key, label, opt, Amounts { hov, prs, ..Amounts::default() }, true), key.to_owned(), on_up)
}

/// A dialog's default, with the keyboard's focus on it: the off-white slab over PT's cyan copy.
pub fn default_button(s: &S, key: &str, label: &str, on_up: impl Fn(&mut S) + 'static) -> El {
    let [hov, prs, _] = button_amounts(s, key, s.look(key, false));
    interactive(slab_button(s, key, key, label, true, Amounts { hov, prs, dis: 0.0, foc: 1.0 }), key.to_owned(), on_up)
}

pub fn view(s: &S, board: Board) -> El {
    match board {
        Board::Rest => rest(s),
        Board::States => states(s),
        Board::Proof => proof(s),
        Board::Close => close(s),
    }
}

fn dark() -> Color {
    hex("#141616")
}
fn light() -> Color {
    hex("#eff0f2")
}

fn caption(t: &str, c: Color) -> El {
    text(t.to_owned()).font(list_font(13.0, 700.0)).color(c)
}

fn cell(w: f32, h: f32, e: El) -> El {
    el().w(w).h(h).center().child(e)
}

/// The close-up, 480 × 200, on the dialog's dark grey.
fn close(s: &S) -> El {
    let buttons = row().gap(20.0).items_center().child(live(s, "d-replace", "REPLACE", option(), |_| {})).child(slab_button(
        s,
        "d-use",
        "d-use",
        "USE EXISTING",
        false,
        Amounts::default(),
    ));
    el().w(480.0)
        .h(200.0)
        .fill(hex("#2e2e2e"))
        .child(el().key("away").size(40.0, 40.0).pin(Some(430.0), Some(150.0), None, None))
        .child(el().w(480.0).h(200.0).center().pin(Some(0.0), Some(0.0), None, None).child(buttons))
}

const NAMES: [&str; 5] =
    ["0  The original", "1  Off-white letters", "2  Off-white, black box", "3  Black letters", "4  As 1, a brighter slab"];

/// 600 × 470: 0 to 4 at rest, on dark and on light.
fn rest(s: &S) -> El {
    let half = |ground: Color, ink: Color, side: &str| {
        let mut c = col().w(300.0).h(470.0).px(20.0).pt(15.0).fill(ground);
        for n in 0..5u8 {
            c = c.child(el().h(22.0).child(caption(NAMES[n as usize], ink))).child(cell(
                260.0,
                66.0,
                destructive_button(s, "d-replace", &format!("r{side}{n}"), "REPLACE", n, Amounts::default(), true),
            ));
        }
        c
    };
    row().w(600.0).h(470.0).child(half(dark(), paper(), "d")).child(half(light(), black(), "l"))
}

const STATES: [(&str, Amounts); 5] = [
    ("Rest", Amounts { hov: 0.0, prs: 0.0, dis: 0.0, foc: 0.0 }),
    ("Hover", Amounts { hov: 1.0, prs: 0.0, dis: 0.0, foc: 0.0 }),
    ("Press", Amounts { hov: 1.0, prs: 1.0, dis: 0.0, foc: 0.0 }),
    ("Keyboard focus", Amounts { hov: 0.0, prs: 0.0, dis: 0.0, foc: 1.0 }),
    ("Off", Amounts { hov: 0.0, prs: 0.0, dis: 1.0, foc: 0.0 }),
];

/// 900 × 760: a normal button and 1–4 in every state, on the dialog's dark grey and on light.
fn states(s: &S) -> El {
    let (cw, rh, nw) = (136.0, 62.0, 190.0);
    let half = |ground: Color, ink: Color, side: &str| {
        let mut head = row().h(26.0).items_center().child(el().w(nw));
        for (name, _) in STATES {
            head = head.child(cell(cw, 26.0, caption(name, ink)));
        }
        let mut c = col().w(900.0).h(380.0).px(16.0).pt(18.0).fill(ground).child(head);
        for n in 0..5u8 {
            let name = if n == 0 { "A normal button" } else { NAMES[n as usize] };
            let mut r = row().h(rh).items_center().child(el().w(nw).child(caption(name, ink)));
            for (i, (_, a)) in STATES.iter().enumerate() {
                let state = format!("s{side}{n}-{i}");
                let b = if n == 0 {
                    slab_button(s, "d-replace", &state, "REPLACE", false, *a)
                } else {
                    destructive_button(s, "d-replace", &state, "REPLACE", n, *a, true)
                };
                r = r.child(cell(cw, rh, b));
            }
            c = c.child(r);
        }
        c
    };
    col().w(900.0).h(760.0).child(half(hex("#2e2e2e"), paper(), "d")).child(half(light(), black(), "l"))
}

/// 600 × 480: rows of 80 points, 0–4 each with its letters and bare; last, the app's ADD.
fn proof(s: &S) -> El {
    let at = |e: El, x: f32, y: f32| e.pin(Some(x), Some(y), None, None);
    let mut page = el().w(600.0).h(480.0).fill(dark());
    for n in 0..5u8 {
        for (i, letters) in [true, false].into_iter().enumerate() {
            let b = destructive_button(s, "d-replace", &format!("p{n}{i}"), "REPLACE", n, Amounts::default(), letters);
            page = page.child(at(b, 40.0 + 200.0 * i as f32, 24.0 + 80.0 * f32::from(n)));
        }
    }
    page.child(at(destructive_button(s, "add", "padd", "ADD", 0, Amounts::default(), true), 40.0, 424.0))
}
