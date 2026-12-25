//! Segments round 2 (#1012): the segmented choice as the approved switch
//! (`gui/src/style/thieves/toggle.rs`) has it. `P5_OPT` 1, 2, 3 are versions A, B, C:
//!
//! - **A:** the switch's pale bar; the chosen word big and askew, breaking out of it, the others
//!   small on black wedges.
//! - **B:** the same bar; a black knob slides to the chosen part, its word lettered in paper on it,
//!   the others plain black on the bar.
//! - **C:** round 1's black frame in a paper rim; a red knob slides to the chosen part and stands
//!   out of the frame, its word big, lettered in white in a black rim.
//!
//! Everything leans one way: sides like `/`, tops and words falling a little to the right.
//!
//! `P5_KEYS="6.4:f,7.0:1,7.9:0"` is the clip's keyboard (headless frames have none): the focus
//! arrives at `f`, and a number is the part an arrow picked.

use super::*;
use crate::phantom_thieves::{face, grey};

const H: f32 = 26.0;
/// The words' sizes: the small and plain ones', and each version's chosen one.
const SMALL: f32 = 13.5;
const BIG: [f32; 3] = [26.0, 18.0, 21.0];
const NARROW: [f32; 3] = [0.74, 0.84, 0.82];
/// The askew word's turn, clockwise, as the buttons' tops fall.
const ASKEW: f32 = 0.085;
/// The least a part is wide: as round 1's, and more than the app's today.
const CELL: f32 = 57.0;

#[derive(Clone, Copy, Default)]
struct One {
    /// How chosen it is, on the value's spring.
    on: f32,
    hov: f32,
    prs: f32,
}

struct Drawn {
    parts: Vec<One>,
    chosen: usize,
    prev: usize,
    /// Where the knob is, in parts.
    pos: f32,
    foc: f32,
    off: f32,
}

fn jost(size: f32) -> TextStyle {
    face("jost", size, 800.0).lh(size)
}

fn cell_w(v: usize, labels: &[&str]) -> f32 {
    let widest = labels.iter().map(|l| width(l, jost(BIG[v])) * NARROW[v]).fold(0.0, f32::max);
    (widest + 20.0).ceil().max(CELL)
}

/// A word lettered as the switch's: each letter tilted and set off its line a little, all the
/// same way, in `ink`, in a thick `rim`. The spelling and case are the label's own.
fn lettering(word: &str, size: f32, ink: Color, rim: Color) -> El {
    let seed = key_seed(word);
    let mut r = row().items_center();
    for (i, ch) in word.chars().enumerate() {
        let n = seed.wrapping_add(i as u32 * 13);
        let mut letter = text(ch.to_string()).font(jost(size)).color(ink);
        if rim.a > 0.01 {
            letter = letter.text_stroke(size * 0.11, rim);
        }
        let lift = (noise(n + 7) - 0.5) * size * 0.09;
        r = r.child(letter.rotate(noise(n + 2) * 0.07).mt(lift));
    }
    r
}

const BOX: (f32, f32) = (130.0, 52.0);

/// `child` with its middle at (`cx`, `cy`), scaled and turned about it.
fn centred(child: El, (cx, cy): (f32, f32), (sx, sy): (f32, f32), turn: f32, seen: f32) -> El {
    let line = row().size(BOX.0, BOX.1).center().child(child);
    at(line, cx - BOX.0 / 2.0, cy - BOX.1 / 2.0)
        .origin(0.5, 0.5)
        .scale_xy(sx, sy)
        .rotate(turn)
        .pixel_snap(false)
        .opacity(seen)
        .instant_changes()
}

/// A part's pose from its hover and press: a scale and a turn.
fn pose(p: One) -> (f32, f32) {
    let prs = p.prs.clamp(0.0, 1.0);
    let scale = 1.0 + 0.08 * p.hov;
    (scale + (0.92 - scale) * prs, 0.045 * p.hov * (1.0 - 0.5 * prs))
}

/// `pts` in a part's pose about `c`.
fn posed_pts(pts: &[[f32; 2]], (scale, turn): (f32, f32), c: (f32, f32)) -> Vec<[f32; 2]> {
    let grown: Vec<[f32; 2]> = pts.iter().map(|p| [c.0 + (p[0] - c.0) * scale, c.1 + (p[1] - c.1) * scale]).collect();
    turned(&grown, turn, c.0, c.1)
}

/// The hover's cyan and red copies of a shape, slid out from behind it.
fn copies(sh: Shape, pts: &[[f32; 2]], hov: f32) -> Shape {
    if hov <= 0.001 {
        return sh;
    }
    let d = 3.5 * hov.min(1.0);
    sh.fill(moved(pts, -d, -d * 0.7), cyan()).fill(moved(pts, d, d * 0.7), red())
}

/// What's drawn between `x0` and `x1` of the control: `child`, placed in the control's points.
fn window(x0: f32, x1: f32, w: f32, child: El) -> El {
    let (top, h) = (14.0, H + 28.0);
    let shown = (x1 - x0).max(0.0);
    el().pin(Some(x0), Some(-top), None, None)
        .size(shown, h)
        .clip_rounded(0.0)
        .child(el().size(w, h).pin(Some(-x0), Some(0.0), None, None).child(at(el().size(w, H).child(child), 0.0, top)))
        .opacity(if shown < 0.5 { 0.0 } else { 1.0 })
        .instant_changes()
}

fn control(v: usize, labels: &[&str], d: &Drawn) -> (El, f32) {
    let cell = cell_w(v, labels);
    let n = labels.len();
    let w = cell * n as f32;
    let off = d.off.clamp(0.0, 1.0);
    let g = |c: Color| c.mix(grey(c), off);
    let ink_off = |c: Color, to: &str| c.mix(hex(to), off);
    // The bar, and round 1's frame: the buttons' cut, sides like `/`, the top falling to the right.
    let bar = if v == 2 {
        vec![[5.0, 0.5], [w + 1.0, 2.0], [w - 4.0, H - 0.5], [-1.0, H - 2.0]]
    } else {
        vec![[4.0, 3.5], [w + 2.0, 5.0], [w - 3.0, H - 3.0], [-1.0, H - 4.5]]
    };
    let rim = inflate(&bar, if v == 2 { 2.0 } else { 3.0 });
    let under = black().mix(cyan(), d.foc.clamp(0.0, 1.0));
    let mut sh = Shape::new().fill(moved(&rim, 3.5, 3.5), under);
    match v {
        2 => sh = sh.fill(rim.clone(), g(paper())).fill(bar.clone(), g(black())),
        _ => {
            sh = sh.fill(rim.clone(), g(paper())).fill(inflate(&bar, 1.8), g(black())).fill(bar.clone(), g(paper()));
        }
    }
    // Over the bar, under the words.
    let mut top = Shape::new();
    let mid = |i: usize| (i as f32 * cell + cell / 2.0, H / 2.0);
    let knob_x = d.pos * cell;
    match v {
        // A black wedge over every part that isn't chosen, drawn back as it's picked: toward
        // the side away from the part left, and growing from the side away from the part picked.
        0 => {
            for (i, p) in d.parts.iter().enumerate() {
                let x = i as f32 * cell;
                let x0 = if i == 0 { -24.0 } else { x + 1.8 };
                let x1 = if i + 1 == n { w + 24.0 } else { x + cell - 1.8 };
                let open = p.on.clamp(0.0, 1.0);
                let other = if i == d.chosen { d.prev } else { d.chosen };
                let span = (x1.min(w + 3.0) - x0.max(-3.0)) * open;
                let (a, b) = if other < i { (x0.max(-3.0) + span, x1) } else { (x0, x1.min(w + 3.0) - span) };
                if open > 0.985 {
                    continue;
                }
                let lean = 3.0;
                // The bar's own ends stay the bar's cut.
                let side = |x: f32, end: bool| if end { [[x, -2.0], [x, H + 2.0]] } else { [[x + lean, -2.0], [x - lean, H + 2.0]] };
                let l = side(a, a <= -20.0);
                let r = side(b, b >= w + 20.0);
                let wedge = clip_convex(&[l[0], r[0], r[1], l[1]], &bar);
                if wedge.len() < 3 {
                    continue;
                }
                let posed = posed_pts(&wedge, pose(*p), mid(i));
                top = copies(top, &posed, p.hov * (1.0 - open));
                top = top.fill(posed, g(black()));
            }
        }
        // The knob.
        _ => {
            // Under a plain word the pointer is on: a chip of the bar's own colour, the hover's
            // copies sliding out from behind it.
            for (i, p) in d.parts.iter().enumerate().filter(|(i, p)| *i != d.chosen && p.hov > 0.001) {
                let x = i as f32 * cell;
                let chip = vec![[x + 9.0, 5.0], [x + cell - 5.0, 6.0], [x + cell - 9.0, H - 5.0], [x + 5.0, H - 6.0]];
                let chip = posed_pts(&chip, pose(*p), mid(i));
                let ground = g(if v == 1 { paper() } else { black() });
                // Opaque from the first frame: the copies start right behind it.
                top = copies(top, &chip, p.hov).fill(chip, ground);
            }
            let (y0, y1) = if v == 1 { (-1.5, H + 1.0) } else { (-3.5, H + 3.0) };
            let knob = vec![[knob_x + 7.0, y0], [knob_x + cell + 3.0, y0 + 1.6], [knob_x + cell - 5.0, y1], [knob_x - 2.0, y1 - 1.6]];
            let p = d.parts[d.chosen];
            let c = (knob_x + cell / 2.0, H / 2.0);
            let face_pts = posed_pts(&knob, pose(p), c);
            let edge = posed_pts(&inflate(&knob, 1.8), pose(p), c);
            top = top.fill(moved(&edge, 3.5, 3.5), under);
            top = copies(top, &edge, p.hov);
            let fill = if v == 1 { black() } else { red() };
            top = top.fill(edge, g(paper())).fill(face_pts, g(fill));
            if v == 2 {
                // Round 1's cuts between the parts the knob isn't on.
                for i in 1..n {
                    let x = i as f32 * cell;
                    if (x - knob_x).abs() > 8.0 && (x - knob_x - cell).abs() > 8.0 {
                        sh = sh.line([x + 1.9, 1.5], [x - 1.9, H - 1.5], 2.0, LineCap::Butt, g(paper()));
                    }
                }
            }
        }
    }
    let mut e = el().size(w, H).child(layer(sh, w, H)).child(layer(top, w, H));
    for (i, (l, p)) in labels.iter().zip(&d.parts).enumerate() {
        let c = mid(i);
        let (scale, turn) = pose(*p);
        let m = p.on.clamp(0.0, 1.0);
        let plain = |ink: Color| text((*l).to_owned()).font(jost(SMALL)).color(ink);
        match v {
            0 => {
                // The switch's word: grown by scaling type set at its big size.
                let big = if m > 0.06 { 1.0 } else { 0.0 };
                let size = SMALL + (BIG[v] - SMALL) * p.on.max(0.0);
                let k = size / BIG[v] * scale;
                let narrow = 1.0 + (NARROW[v] - 1.0) * m;
                let hov = p.hov.clamp(0.0, 1.0);
                for (ink, dx) in [(cyan(), -1.0), (red(), 1.0)] {
                    // Behind the chosen word only: a part's wedge carries the others' copies.
                    let word = lettering(l, BIG[v], ink, ink);
                    e = e.child(centred(
                        word,
                        (c.0 + dx * 3.5 * hov, c.1 + dx * 2.4 * hov),
                        (narrow * k, k),
                        ASKEW * m + turn,
                        hov * big * m,
                    ));
                }
                let lettered = lettering(l, BIG[v], ink_off(black(), "#343331"), ink_off(paper(), "#959393"));
                e = e.child(centred(lettered, (c.0, c.1 + 0.5 * m), (narrow * k, k), ASKEW * m + turn, big));
                let small = plain(ink_off(paper(), "#d1cfca"));
                e = e.child(centred(small, c, (scale, scale), turn, 1.0 - big));
            }
            _ => {
                let (kl, kr) = (knob_x + 1.0, knob_x + cell - 1.0);
                let (ink, rim_ink) = if v == 1 {
                    (ink_off(paper(), "#d1cfca"), Color::TRANSPARENT)
                } else {
                    (ink_off(white(), "#d1cfca"), ink_off(black(), "#343331"))
                };
                let base = if v == 1 { ink_off(black(), "#343331") } else { ink_off(paper(), "#959393") };
                let on_knob = i == d.chosen;
                // Where the knob isn't: the plain word.
                for (x0, x1) in [(-24.0, kl.min(w + 24.0)), (kr.max(-24.0), w + 24.0)] {
                    e = e.child(window(x0, x1, w, el().size(w, H).child(centred(plain(base), c, (scale, scale), turn, 1.0))));
                }
                let word = lettering(l, BIG[v], ink, rim_ink);
                let turn = ASKEW + if on_knob { turn } else { 0.0 };
                let k = if on_knob { scale } else { 1.0 };
                let shown = centred(word, (c.0, c.1 + 0.5), (NARROW[v] * k, k), turn, 1.0);
                e = e.child(window(kl, kr, w, el().size(w, H).child(shown)));
            }
        }
    }
    if off > 0.001 {
        let strike = Shape::new().line([-9.0, H * 0.98], [w + 9.0, H * 0.02], 5.0, LineCap::Butt, hex("#a8000c").alpha(off));
        e = e.child(layer(strike, w, H));
    }
    (e, w)
}

const KEYS: [&str; 3] = ["seg-0", "seg-1", "seg-2"];

/// The picker's choice as it is now, each part its own click area.
pub(super) fn live(s: &S) -> (El, f32) {
    let v = opt() as usize - 1;
    let labels = ["sRGB", "P3"];
    let mut chosen = s.pop.seg;
    let mut focused = false;
    for one in env("P5_KEYS").unwrap_or_default().split(',') {
        let Some((t, k)) = one.split_once(':') else { continue };
        if s.t + 1e-4 >= t.parse::<f32>().expect("P5_KEYS") {
            focused = true;
            if let Ok(i) = k.parse() {
                chosen = i;
            }
        }
    }
    thread_local! {
        static PREV: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 1)) };
    }
    let (now, mut prev) = PREV.get();
    if now != chosen {
        prev = now;
        PREV.set((chosen, prev));
    }
    let amount = |b: bool| f32::from(u8::from(b));
    let ease = |what: String, goal: f32, spring: (f32, f32)| spring_to(s.t, &format!("seg2/{what}"), goal, spring);
    let parts = (0..labels.len())
        .map(|i| {
            let over = s.hovered.as_deref() == Some(KEYS[i]);
            let down = s.pressed.as_deref() == Some(KEYS[i]);
            let on = i == chosen;
            One {
                on: ease(format!("on{i}"), amount(on), if on { (20.0, 0.55) } else { (30.0, 1.0) }),
                hov: ease(format!("hov{i}"), amount(over || down), if over || down { (17.0, 0.62) } else { (16.0, 1.0) }).max(0.0),
                prs: ease(format!("prs{i}"), amount(down), (24.0, 1.0)),
            }
        })
        .collect();
    let d = Drawn {
        parts,
        chosen,
        prev,
        pos: ease("pos".into(), chosen as f32, (20.0, 0.7)),
        foc: ease("foc".into(), amount(focused), (17.0, 0.62)),
        off: 0.0,
    };
    let (drawn, w) = control(v, &labels, &d);
    let cell = w / labels.len() as f32;
    let mut e = el().size(w, H).child(drawn);
    for i in 0..labels.len() {
        let hit = interactive(el().size(cell, H + 4.0), KEYS[i].to_owned(), move |s: &mut S| s.pop.seg = i);
        e = e.child(at(hit, i as f32 * cell, -2.0));
    }
    (e, w)
}

/// One settled look: `chosen`, the part under the pointer, whether it's held down, the keyboard,
/// off.
#[derive(Clone, Copy, Default)]
struct Still {
    chosen: usize,
    over: Option<usize>,
    down: bool,
    focused: bool,
    off: bool,
}

fn still(v: usize, labels: &[&str], st: Still) -> (El, f32) {
    let amount = |b: bool| f32::from(u8::from(b));
    let parts = (0..labels.len())
        .map(|i| One { on: amount(i == st.chosen), hov: amount(st.over == Some(i)), prs: amount(st.over == Some(i) && st.down) })
        .collect();
    let d = Drawn {
        parts,
        chosen: st.chosen,
        prev: if st.chosen == 0 { 1 } else { 0 },
        pos: st.chosen as f32,
        foc: amount(st.focused),
        off: amount(st.off),
    };
    control(v, labels, &d)
}

/// Every state, of two options and of three.
pub(super) fn states() -> El {
    let v = opt() as usize - 1;
    let (win_w, win_h) = crate::win();
    let mut e = el().size(win_w, win_h).fill(black());
    let of = |chosen, over, down, focused, off| Still { chosen, over, down, focused, off };
    let states = [
        ("At rest", of(0, None, false, false, false)),
        ("Pointer over the other", of(0, Some(1), false, false, false)),
        ("Pressed", of(0, Some(1), true, false, false)),
        ("The other chosen", of(1, None, false, false, false)),
        ("Keyboard", of(0, None, false, true, false)),
        ("Off", of(0, None, false, false, true)),
    ];
    let cw = (win_w - 24.0) / states.len() as f32;
    let rows: [&[&str]; 2] = [&["sRGB", "P3"], &["Light", "Dark", "System"]];
    for (k, (t, st)) in states.into_iter().enumerate() {
        let x = 24.0 + k as f32 * cw;
        e = e.child(at(plain(t, paper(), cw), x, 10.0));
        for (r, labels) in rows.iter().enumerate() {
            let (c, w) = still(v, labels, st);
            println!("cell width, {labels:?}: {}", w / labels.len() as f32);
            e = e.child(at(c, x + 4.0, 48.0 + r as f32 * 56.0));
        }
    }
    e
}

/// Round 1's option 2 (`P5_OPT=2`) and A, B, C, each with either part chosen, on the ground of the
/// app's switch still, whose row goes on top.
pub(super) fn compare() -> El {
    let (win_w, win_h) = crate::win();
    let mut e = el().size(win_w, win_h).fill(hex("#1d1e20"));
    let name = |t: &str, y: f32| at(plain(t, paper(), 150.0), 16.0, y);
    e = e.child(name("The app's switch", 26.0));
    e = e.child(name("Round 1, option 2", 90.0));
    let labels = ["sRGB", "P3"];
    for chosen in 0..2 {
        let x = 170.0 + chosen as f32 * 160.0;
        let st = Segs { chosen, hovered: None, focused: false };
        e = e.child(at(segments(&labels, st, 3).0, x, 88.0));
        for (v, t) in ["A", "B", "C"].into_iter().enumerate() {
            let y = 140.0 + v as f32 * 52.0;
            if chosen == 0 {
                e = e.child(name(t, y + 2.0));
            }
            e = e.child(at(still(v, &labels, Still { chosen, ..Default::default() }).0, x, y));
        }
    }
    e
}
