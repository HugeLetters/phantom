//! Round 2 of Jose's shop on today's window (#1324): the keyboard's comet on a button's own rim, four ideas for the
//! destructive button, and three dialogs hung as the shop's signs are, on the menu's glass.
//!
//! Drawn by the scene `jose-today` (`jose_today.rs`). `P5_VIEW` also takes `focus` (every kind of button, with round 1's
//! focus beside the new one), `danger` (the destructive idea `P5_DANGER` in every state) and `danger-all` (all four beside
//! Cancel; a button there asks "Sure?" when it's pressed). `P5_GROUND` 3 to 5 are the dialogs. `P5_STILL=1` is Reduce
//! Motion for the comet.

use std::f32::consts::{PI, TAU};

use rune::{Color, El, FillRule, LineCap, Path, Shape, el, row, text};

use crate::common::*;
use crate::jose_shop::jose_shop_sky;
use crate::jose_today::*;
use crate::motion::*;
use crate::noise::*;
use crate::paint::*;
use crate::shapes::*;

fn wine() -> Color {
    hex("#4a0820")
}
fn poly(p: Pts) -> Path {
    Path::new().polygon(p)
}
fn oval(cx: f32, cy: f32, rx: f32, ry: f32, turn: f32) -> Pts {
    let p: Pts = (0..64).map(|k| k as f32 / 64.0 * TAU).map(|a| [cx + a.cos() * rx, cy + a.sin() * ry]).collect();
    turned(&p, turn, cx, cy)
}
fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

// ------------------------------------------------------------------ keyboard focus

/// The keyboard's comet on `track`, the middle of the button's own rim: a cyan line all the way round, dim behind and
/// brightening to the star at its head. Returns its glow and itself. `lit` is how much of a sheet is behind it, where a
/// black line under it keeps it told from the lemon. `still`: the star waits at the top right corner.
pub(crate) fn comet_ring(track: &Pts, t: f32, foc: f32, lit: f32, still: bool) -> (Shape, Shape) {
    let a = foc.min(1.0);
    let pts = walk(track, 1.2);
    let n = pts.len();
    let corner = (0..n).max_by(|&i, &j| (pts[i][0] - pts[i][1]).total_cmp(&(pts[j][0] - pts[j][1]))).unwrap_or(0);
    let head = if still { corner } else { ((t * 0.5 + 0.1).fract() * n as f32) as usize };
    let deep = hex("#2391c4").alpha(a);
    let (mut soft, mut line) = (Shape::new(), Shape::new());
    if lit > 0.01 {
        let under = closed(&inflate(track, -0.6));
        line = line.stroke(under, 4.2, black().alpha(lit.min(1.0) * a));
    }
    let wide = 3.0 - 0.8 * lit.min(1.0);
    line = line.stroke(closed(track), wide, deep);
    let long = (n as f32 * 0.78) as usize;
    // From the tail's end to the head, so the brighter part lies over the dimmer.
    for j in (0..long).rev() {
        let u = 1.0 - j as f32 / long as f32;
        let (p, q) = (pts[(head + 2 * n - j) % n], pts[(head + 2 * n - j - 1) % n]);
        let c = hex("#2391c4").mix(comet_c(), (u * 1.5).min(1.0)).mix(hex("#ffffff"), ((u - 0.8) / 0.2).clamp(0.0, 1.0));
        line = line.line(p, q, wide, LineCap::Round, c.alpha(a));
        soft = soft.line(p, q, 4.0, LineCap::Round, comet_c().alpha(0.75 * u * u * a));
    }
    let [x, y] = pts[head % n];
    soft = soft.fill(circle(x, y, 6.0), hex("#dffcff").alpha(0.9 * a));
    if lit > 0.01 {
        line = sparkle(line, x, y, 9.6 * foc, black().alpha(lit.min(1.0)));
    }
    (soft, sparkle(line, x, y, 7.0 * foc, hex("#ffffff")))
}

// ------------------------------------------------------------------ destructive

pub(crate) const IDEAS: [&str; 4] = ["Falling star", "Black hole", "Cancelled stamp", "Last petal"];

/// The room an idea's own mark takes beside the word.
pub(crate) fn room(idea: u8) -> f32 {
    match idea {
        2 | 4 => 14.0,
        _ => 0.0,
    }
}

/// A destructive button in its idea.
pub(crate) fn danger(s: &S, b: &B) -> El {
    let (e, turn) = match b.idea {
        1 => falling_star(s, b),
        2 => black_hole(s, b),
        4 => last_petal(s, b),
        _ => stamp(s, b),
    };
    // It leans, grows and gives as the approved board does.
    let sway = (s.t * 1.3 + noise(b.seed) * 6.0).sin() * 0.008;
    let (hs, hl) = (1.0 + 0.06 * b.hov, -b.hov);
    let (scale, lift) = (hs + (0.94 - hs) * b.prs, hl + (1.5 - hl) * b.prs);
    e.offset(0.0, lift).scale(scale).rotate(turn + sway).opacity(1.0 - 0.55 * b.dis).instant_changes()
}

fn frame(w: f32) -> Pts {
    moved(&rounded(w - 4.0, FACE - 4.0, 2.5), 2.0, 2.0)
}
/// The approved secondary board's glass.
fn plate_c(b: &B) -> Color {
    if b.dialog { hex("#1d3f96").alpha(0.8) } else { glass().alpha(0.58) }
}
fn word(b: &B, c: Color, dx: f32, dy: f32) -> El {
    let t = text(b.label.replace('…', "...")).font(label_font()).color(ink(c));
    at(el().size(b.w, FACE).center().child(t), dx, dy)
}
/// A color the word changes to only past halfway, so that it's never close to the ground it leaves or comes to.
fn past(k: f32) -> f32 {
    ((k - 0.35) / 0.3).clamp(0.0, 1.0)
}
/// The comet for an idea whose shape is `frame` at rest, and `lit` under it.
fn ringed(s: &S, b: &B, track: &Pts, lit: f32) -> (Shape, Shape) {
    if b.foc > 0.01 { comet_ring(track, s.t, b.foc, lit, b.still) } else { (Shape::new(), Shape::new()) }
}

/// 1: a star falling to its end. At rest a small red one burns along the foot of the plate, as a fuse. Under the pointer
/// it's as big as the button, its head at the left and its tail torn by the fall. Asking, it's white hot.
fn falling_star(s: &S, b: &B) -> (El, f32) {
    let (w, h) = (b.w, FACE);
    let hot = b.hov.max(b.ask).min(1.08);
    let k = hot.min(1.0);
    let t = s.t;
    let mut sh = Shape::new().fill(frame(w), plate_c(b).alpha(plate_c(b).a * (1.0 - k)));
    let mut glow = Shape::new();
    // At rest: the fuse.
    let small = 1.0 - k;
    if small > 0.01 {
        let y = |u: f32| h - 5.6 + 2.6 * u;
        let (x0, x1) = (10.0, w - 7.0);
        let n = 26;
        let at = |j: usize, side: f32| {
            let u = j as f32 / n as f32;
            [x0 + (x1 - x0) * u, y(u) + side * 1.7 * (1.0 - u).powf(0.8)]
        };
        let tail: Pts = (0..=n).map(|j| at(j, -1.0)).chain((0..=n).rev().map(|j| at(j, 1.0))).collect();
        glow = glow.stroke(vec![[x0, y(0.0)], [x0 + (x1 - x0) * 0.6, y(0.6)]], 5.0, alarm().alpha(0.8 * small));
        sh = sh.fill_path(&poly(tail), alarm().alpha(small));
        let r = 3.4 + 0.35 * (t * 6.0).sin();
        sh = sh
            .fill(star_soft(x0, y(0.0), r + 1.3, t * 1.2), alarm().alpha(small))
            .fill(star_soft(x0, y(0.0), r - 0.7, t * 1.2), hex("#fff0b8").alpha(small));
    }
    if k > 0.003 {
        let lick = |i: u32, amp: f32| (t * (7.0 + 3.0 * noise(i)) + noise(i + 9) * 6.0).sin() * amp;
        let head = [h * 0.40, h * 0.5];
        // The fire: round at the head, in tongues at the tail. `d` bigger, `reach` as far as its tongues go.
        let fire = |d: f32, reach: f32| -> Path {
            let r = h * 0.62 + d;
            let mut p: Pts =
                (0..=16).map(|j| -PI / 2.0 - PI * j as f32 / 16.0).map(|a| [head[0] + a.cos() * r, head[1] + a.sin() * r]).collect();
            // Under it, round its end and back over it: tongues that lick out and up, and the notches between them.
            p.extend([
                [w * 0.40, h + 2.0 + d + lick(1, 0.7)],
                [w * 0.60, h + 5.6 + d + lick(2, 1.4)],
                [w * 0.70, h + 2.2 + d * 0.8],
                [w * 0.92 + reach * 0.2 + lick(3, 2.0), h + 6.5 + d * 0.6 + lick(4, 1.6)],
                [w * 0.90 + d, h * 0.90 + d * 0.5],
                [w + reach * 0.75 + lick(5, 3.0), h * 0.82 + lick(6, 1.4)],
                [w * 0.93 + d + lick(7, 1.2), h * 0.62],
                [w + reach + lick(8, 4.0), h * 0.40 + lick(9, 1.8)],
                [w * 0.92 + d + lick(10, 1.2), h * 0.24 - d * 0.3],
                [w + reach * 0.45 + lick(11, 2.6), -4.0 - d * 0.6 + lick(12, 1.6)],
                [w * 0.80, -0.6 - d * 0.8],
                [w * 0.66 + lick(13, 2.0), -5.6 - d * 0.7 + lick(14, 1.4)],
                [w * 0.44, -2.6 - d + lick(15, 0.7)],
            ]);
            let p: Pts = p.into_iter().map(|q| [head[0] - r + (q[0] - head[0] + r) * hot, q[1]]).collect();
            poly(round_poly(&p, 4.0))
        };
        let a = b.ask.min(1.0);
        let outer = hex("#e8203f").mix(hex("#ff3347"), a);
        let body = alarm().mix(hex("#ff7f4d"), 0.35).mix(hex("#ffb53d"), a).mix(hex("#fff27a"), 0.35 * b.prs);
        glow = glow.fill_path(&fire(5.0, 22.0), outer.alpha((0.75 + 0.2 * (t * 5.0).sin() * a) * k));
        sh = sh.fill_path(&fire(2.0, 20.0), outer.alpha(k));
        sh = sh.fill_path(&fire(-0.6, 13.0), body.mix(outer, 0.45).alpha(k)).fill_path(&fire(-3.0, 4.0), body.alpha(k));
        // Its heart, left of the word.
        let r = (6.4 + 0.5 * (t * 8.0).sin()) * k + 3.0 * b.prs;
        sh = sh
            .fill(star_soft(3.6, h * 0.5, r + 1.0, t * 1.4), hex("#ffd23a").alpha(k))
            .fill(star_soft(3.6, h * 0.5, r * 0.62, t * 1.4), hex("#fffef0").alpha(k));
        // Sparks it loses, more of them when it's pressed.
        for i in 0..9u32 {
            let u = (t * (0.9 + 0.5 * noise(i + 30)) + noise(i + 40)).fract();
            let (x, y) =
                (w * (0.55 + 0.5 * u) + 26.0 * u, if i % 2 == 0 { -3.0 - 9.0 * u * noise(i) } else { h + 3.0 + 8.0 * u * noise(i) });
            sh = sh.fill(circle(x, y, (1.5 - u) * (0.9 + 0.8 * b.prs)), hex("#ffd23a").alpha((1.0 - u) * k));
        }
    }
    let (soft, line) = ringed(s, b, &inflate(&frame(w), -1.5 * (1.0 - k)), k);
    let e = el()
        .size(w, h)
        .child(layer(glow, w, h).blur(5.0))
        .child(layer(soft, w, h).blur(2.5))
        .child(layer(sh, w, h))
        .child(word(b, paper().mix(black(), past(k)), 2.0 * k, -1.6 * (1.0 - k)))
        .child(layer(line, w, h));
    (e, -0.035 * k + 0.012 * (1.0 - k))
}

/// 2: a hole in the sky. At rest a small one, its red ring tilted, waits beside the word. Under the pointer it opens to
/// the whole button and the sky's stars go round and in. Asking, its ring burns.
fn black_hole(s: &S, b: &B) -> (El, f32) {
    let (w, h) = (b.w, FACE);
    let hot = b.hov.max(b.ask).min(1.08);
    let k = hot.min(1.0);
    let t = s.t;
    let mix = |x: f32, y: f32| x + (y - x) * hot;
    let squeeze = 1.0 - 0.10 * b.prs;
    let (cx, cy) = (mix(16.0, w / 2.0), h / 2.0);
    let (rx, ry) = (mix(5.0, w / 2.0 - 2.5) * squeeze, mix(5.0, h / 2.0 + 1.5) * squeeze);
    let (gx, gy, tilt) = (mix(9.2, w / 2.0 + 4.5) * squeeze, mix(3.2, h / 2.0 + 4.5) * squeeze, mix(-0.42, -0.10));
    let a = b.ask.min(1.0);
    let mut back = Shape::new().fill(frame(w), plate_c(b).alpha(plate_c(b).a * (1.0 - k)));
    let mut front = Shape::new();
    let mut glow = Shape::new();
    // The ring in short pieces, brightest where it comes toward us; the far half is behind the hole.
    let ring = oval(cx, cy, gx, gy, tilt);
    let n = ring.len();
    for j in 0..n {
        let ang = j as f32 / n as f32 * TAU;
        let shine = 0.5 + 0.5 * (ang - PI * 0.85 - 0.5 * (t * 0.9).sin()).cos();
        let c = hex("#c4193a")
            .mix(alarm(), (shine * 1.6).min(1.0))
            .mix(hex("#ffe2a8"), ((shine - 0.55) / 0.45).clamp(0.0, 1.0) * (0.75 + 0.25 * a));
        let wide = mix(1.5, 2.0 + 3.0 * shine) + 1.3 * a + 0.8 * b.prs;
        let (p, q) = (ring[j], ring[(j + 1) % n]);
        let far = ang > PI;
        let dst = if far { &mut back } else { &mut front };
        *dst = std::mem::take(dst).line(p, q, wide, LineCap::Round, c);
        glow = glow.line(p, q, wide + 3.0, LineCap::Round, alarm().alpha((0.35 + 0.6 * shine) * (0.55 + 0.45 * k)));
    }
    if k > 0.05 {
        // Stars of the sky going round and in, each drawn out along its way.
        for i in 0..16u32 {
            let u = (t * (0.28 + 0.14 * noise(i + 70)) + noise(i + 50)).fract();
            let far = 1.0 + 0.85 * (1.0 - u).powf(1.4);
            let ang = noise(i + 60) * TAU + 4.2 * u * u + t * 0.4;
            let at = |ang: f32, far: f32| {
                turned(&[[cx + ang.cos() * (gx + 9.0 * (far - 1.0)), cy + ang.sin() * (gy + 1.0) * far]], tilt, cx, cy)[0]
            };
            let (p, q) = (at(ang, far), at(ang - 0.10 - 0.25 * u, far + 0.03));
            let c = if i % 3 == 0 { comet_c() } else { jose_shop_yellow() };
            let v = (u * 5.0).min(1.0) * ((1.0 - u) * 4.0).min(1.0) * k;
            back = back.line(p, q, 1.3, LineCap::Round, c.alpha(0.7 * v)).fill(star_soft(p[0], p[1], 3.4 - 1.7 * u, ang), c.alpha(v));
        }
    }
    let hole = oval(cx, cy, rx, ry, tilt * k);
    let mut mid = Shape::new().fill_path(&poly(hole.clone()), hex("#010208"));
    if k > 0.02 {
        // A thin inner light, and embers in the dark while it asks.
        mid = mid.stroke(
            closed(&oval(cx, cy, rx - 2.4, ry - 2.4, tilt * k)),
            0.9,
            alarm().mix(hex("#ffe2a8"), a).alpha((0.35 + 0.55 * a) * k),
        );
        mid = mid.fill_path(&poly(oval(cx, cy, rx - 2.4, ry - 2.4, tilt * k)), hex("#7a0f24").alpha(0.75 * a));
    }
    let edge = inflate(&frame(w), -1.5);
    let track = if k > 0.5 { oval(cx, cy, rx + 1.0, ry + 1.0, tilt * k) } else { edge };
    let (soft, line) = ringed(s, b, &track, if k > 0.5 { 0.01 } else { 0.0 });
    let e = el()
        .size(w, h)
        .child(layer(glow, w, h).blur(3.0 + 2.0 * k))
        .child(layer(soft, w, h).blur(2.5))
        .child(layer(back, w, h))
        .child(layer(mid, w, h))
        .child(layer(front, w, h))
        .child(word(b, paper(), 8.0 * (1.0 - k), 0.0))
        .child(layer(line, w, h));
    (e, 0.0)
}

/// A postage stamp's outline round `w` by `h`: a tooth every `step` points or so.
fn perforated(w: f32, h: f32, step: f32, deep: f32) -> Path {
    let mut p: Pts = Vec::new();
    let mut side = |from: [f32; 2], to: [f32; 2]| {
        let len = (to[0] - from[0]).hypot(to[1] - from[1]);
        let n = (len / step).round().max(3.0) as usize;
        let (ux, uy) = ((to[0] - from[0]) / len, (to[1] - from[1]) / len);
        let one = len / n as f32;
        for k in 0..n {
            let mid = (k as f32 + 0.5) * one;
            let r = one * 0.32;
            for j in 0..=6 {
                let a = PI * j as f32 / 6.0;
                let (along, inn) = (mid - a.cos() * r, a.sin() * deep);
                p.push([from[0] + ux * along - uy * inn, from[1] + uy * along + ux * inn]);
            }
        }
    };
    side([0.0, 0.0], [w, 0.0]);
    side([w, 0.0], [w, h]);
    side([w, h], [0.0, h]);
    side([0.0, h], [0.0, 0.0]);
    poly(p)
}

/// 3: a cancelled stamp. At rest it's one of the shop's counter plates, the word in the red of the line under it. Under the
/// pointer a cream stamp comes down on it, cancelled in red ink. Asking, it's inked through.
fn stamp(s: &S, b: &B) -> (El, f32) {
    let (w, h) = (b.w, FACE);
    let hot = b.hov.max(b.ask);
    let k = hot.min(1.0);
    let a = b.ask.min(1.0);
    let red = hex("#c0102f");
    let pink = hex("#ff97a2");
    let plate = vec![[1.0, 2.4], [w - 2.5, 0.6], [w - 0.4, h - 2.6], [2.6, h - 0.8]];
    let mut sh = Shape::new().fill(plate.clone(), hex("#05081a").alpha(0.88));
    sh = sh.line([11.0, h - 5.6], [w - 10.0, h - 6.6], 1.7, LineCap::Round, alarm().alpha(1.0 - k));
    let mut paper_sh = Shape::new();
    let mut shade = Shape::new();
    let (over, up) = (5.0, 3.6);
    let (pw, ph) = (w + 2.0 * over, h + 2.0 * up);
    if k > 0.003 {
        let edge = perforated(pw, ph, 5.2, 1.7);
        shade = shade.fill(vec![[2.0, 4.0], [pw + 1.0, 4.0], [pw + 1.0, ph + 3.0], [2.0, ph + 3.0]], Color::BLACK.alpha(0.55 * k));
        paper_sh = paper_sh.fill_path(&edge, hex("#fff6cf"));
        // The stamp's own frame, then the ink through it while it asks.
        let inner = moved(&rounded(pw - 9.0, ph - 9.0, 3.0), 4.5, 4.5);
        paper_sh = paper_sh.fill(inner.clone(), red.mix(hex("#9c0c26"), 0.0).alpha(a));
        paper_sh = paper_sh.stroke(closed(&inner), 1.9 + 0.6 * b.prs, red);
        // The postmark over its right end: waves, clear of the word.
        let long = width(&b.label.replace('…', "..."), label_font());
        let from = pw / 2.0 + long / 2.0 + 3.5;
        let c = if a > 0.5 { hex("#fff6cf") } else { red };
        for i in 0..4 {
            let y = 10.0 + 5.8 * i as f32;
            let wave: Pts = (0..=14).map(|j| from + (pw - 6.5 - from) * j as f32 / 14.0).map(|x| [x, y + (x * 0.62).sin() * 1.3]).collect();
            paper_sh = paper_sh.stroke(wave, 1.3, c.alpha(0.85));
        }
        // And the shop's flower at the left, as on its stamps.
        for q in petals(pw / 2.0 - long / 2.0 - 9.0, ph / 2.0, 5.0, 0.2 + 0.1 * (s.t * 0.8).sin(), 5) {
            paper_sh = paper_sh.fill_path(&poly(q), c);
        }
        paper_sh = paper_sh.fill(circle(pw / 2.0 - long / 2.0 - 9.0, ph / 2.0, 1.4), if a > 0.5 { red } else { hex("#fff6cf") });
    }
    // It comes down from above the button.
    let drop = 1.0 + 0.45 * (1.0 - k) + 0.05 * (hot - 1.0).max(0.0);
    let t2 = text(b.label.replace('…', "...")).font(face(15.5, 700.0)).color(ink(red.mix(hex("#fff6cf"), past(a))));
    let sheet = el()
        .size(pw, ph)
        .center()
        .child(layer(shade, pw, ph).blur(4.0))
        .child(layer(paper_sh, pw, ph))
        .child(t2)
        .scale(drop)
        .opacity((k * 1.6).min(1.0))
        .rotate(-0.045 * k)
        .instant_changes();
    let edge = inflate(&round_poly(&plate, 1.5), -1.5);
    let track =
        if k > 0.5 { turned(&moved(&rounded(pw - 9.0, ph - 9.0, 3.0), 4.5 - over, 4.5 - up), -0.045, w / 2.0, h / 2.0) } else { edge };
    let (soft, line) = ringed(s, b, &track, if k > 0.5 { 1.0 } else { 0.0 });
    let e = el()
        .size(w, h)
        .child(layer(soft, w, h).blur(2.5))
        .child(layer(sh, w, h))
        .child(word(b, pink, 0.0, -1.8).opacity(1.0 - past(k)))
        .child(at(sheet, -over, -up))
        .child(layer(line, w, h));
    (e, 0.012)
}

/// The shop's flower: `n` of its five round petals about (`x`, `y`), out to `r`.
fn petals(x: f32, y: f32, r: f32, turn: f32, n: usize) -> Vec<Pts> {
    (0..n).map(|k| petal(x, y, r, turn + k as f32 * TAU / 5.0)).collect()
}
/// One petal, from (`x`, `y`) out to `r` toward `a`: narrow at its foot, a small notch at its end.
fn petal(x: f32, y: f32, r: f32, a: f32) -> Pts {
    let half = [(0.12, 0.05), (0.32, 0.17), (0.55, 0.29), (0.78, 0.32), (0.95, 0.22), (1.0, 0.10), (0.94, 0.0)];
    let (c, s) = (a.cos(), a.sin());
    let p: Pts = half
        .iter()
        .copied()
        .chain(half.iter().rev().skip(1).map(|&(u, v)| (u, -v)))
        .map(|(u, v)| [x + (u * c - v * s) * r, y + (u * s + v * c) * r])
        .collect();
    round_poly(&p, r * 0.12)
}

/// 4: the shop's flower, plucked. At rest it's whole but for one petal, which is falling. Under the pointer it's big and
/// the wind takes its petals across the button. Asking, one is left.
fn last_petal(s: &S, b: &B) -> (El, f32) {
    let (w, h) = (b.w, FACE);
    let hot = b.hov.max(b.ask);
    let k = hot.min(1.0);
    let a = b.ask.min(1.0);
    let t = s.t;
    let red = alarm();
    let mut sh = Shape::new()
        .fill(frame(w), plate_c(b).alpha(plate_c(b).a * (1.0 - k)))
        .fill(frame(w), wine().mix(hex("#ff5a6a"), a).alpha(k * 0.96));
    for q in rim(&frame(w), 3.0) {
        sh = sh.fill(q, paper().alpha(k * (1.0 - b.foc.min(1.0))));
    }
    let (mut fl, mut glow) = (Shape::new(), Shape::new());
    let (x, y) = (16.0 - 9.0 * k, h / 2.0);
    let r = 8.6 + 11.0 * hot;
    let spin = if a > 0.5 { -2.3 + (t * 1.8).sin() * 0.16 } else { 0.25 + t * 0.7 * k + (t * 0.9).sin() * 0.08 };
    let edge = if a > 0.5 { black() } else { wine() };
    let left = if a > 0.5 { 1 } else { 5 };
    let whole = petals(x, y, r + 3.0 * b.prs, spin, left);
    for (i, q) in whole.into_iter().enumerate() {
        // The one that's going hangs a little off the flower at rest.
        let q = if i == 1 && left == 5 { moved(&q, (1.0 - k) * 1.8, (1.0 - k) * 2.6) } else { q };
        glow = glow.fill_path(&poly(q.clone()), red.alpha(0.55));
        if k > 0.02 {
            fl = fl.stroke(closed(&q), 2.4, edge.alpha(k));
        }
        fl = fl.fill_path(&poly(q), if a > 0.5 { hex("#a80d28") } else { red.mix(hex("#ff8a8f"), if i % 2 == 0 { 0.0 } else { 0.35 }) });
    }
    fl = fl.fill(circle(x, y, r * 0.24 + 1.2 * k), edge.alpha(k)).fill(circle(x, y, r * 0.24), jose_shop_yellow());
    // Petals on the wind, over the button's edges and never over its word.
    if k > 0.02 {
        for i in 0..10u32 {
            let u = (t * (0.42 + 0.1 * noise(i + 5)) + i as f32 / 10.0).fract();
            let up = i % 2 == 0;
            let bow = (PI * u).sin();
            let px = 10.0 + u * (w + 22.0);
            let py = if up { 1.0 - 9.0 * bow * (0.4 + 0.9 * noise(i)) } else { h - 1.0 + 8.0 * bow * (0.4 + 0.9 * noise(i)) + 5.0 * u };
            let size = (6.0 + 3.0 * noise(i + 17)) * (1.0 - 0.45 * u) * (1.0 + 0.3 * b.prs);
            let q = petal(px, py, size, t * (2.0 + noise(i)) + i as f32);
            fl = fl
                .stroke(closed(&q), 1.2, wine().alpha((1.0 - u) * k))
                .fill_path(&poly(q), red.mix(hex("#ffb0a8"), noise(i + 3)).alpha(((1.0 - u) * 3.0).min(1.0) * k));
        }
    }
    let (soft, line) = ringed(s, b, &inflate(&frame(w), -1.5 * (1.0 - k)), if a > 0.5 { 1.0 } else { 0.0 });
    let e = el()
        .size(w, h)
        .child(layer(glow, w, h).blur(4.0))
        .child(layer(soft, w, h).blur(2.5))
        .child(layer(sh, w, h))
        .child(layer(line, w, h))
        .child(word(b, paper().mix(black(), past(a)), 8.0, 0.0))
        .child(layer(fl, w, h));
    (e, 0.014)
}

// ------------------------------------------------------------------ the sheets

fn sheet_sky(s: &S, w: f32, h: f32) -> El {
    let sky = S { t: s.t + env("P5_SKY").parse().unwrap_or(0.0), ..s.clone() };
    // The heap mostly below the picture, clear of the buttons.
    el().w(w).h(h).clip_rounded(0.0).child(jose_shop_sky(&sky, w, h + 170.0))
}
fn centred(t: &str, size: f32, x: f32, y: f32) -> El {
    at(caption(t, size), x - width(t, face(size, 600.0)) / 2.0, y)
}

fn held(s: &S, label: &str, role: Role, idea: u8, state: &str, seed: u32) -> (El, f32) {
    let hold = if state.contains("hover") {
        Look::Hover
    } else if state.contains("press") {
        Look::Press
    } else if state.contains("off") {
        Look::Disabled
    } else {
        Look::Idle
    };
    let key = format!("held-{label}-{idea}-{state}-{seed}");
    let [hov, prs, dis] = button_amounts(s, &key, hold);
    let ask = state.contains("ask");
    let b = B {
        label: if ask { "Sure?" } else { label },
        dialog: false,
        role,
        w: wide(label, role, idea),
        seed,
        hov,
        prs,
        dis,
        foc: state.contains("focus") as u8 as f32,
        idea,
        ask: ask as u8 as f32,
        still: state.contains("still"),
        ring: state.contains("ring"),
    };
    (board(s, &b), b.w)
}

/// Every kind of button at rest, with round 1's focus, with the new one running, standing still and while pointed at. The
/// dashed lines are the resting button's own outer edge.
pub(crate) fn focus_sheet(s: &S) -> El {
    let (w, h) = (760.0, 270.0);
    let mut root = sheet_sky(s, w, h);
    let cols = [
        ("rest", "At rest"),
        ("focus ring", "Round 1"),
        ("focus", "New"),
        ("focus still", "New, Reduce Motion"),
        ("focus hover", "New, pointed at"),
    ];
    let (x0, pitch) = (150.0, 132.0);
    for (k, (_, words)) in cols.iter().enumerate() {
        root = root.child(centred(words, 13.0, x0 + pitch * k as f32, 24.0));
    }
    for (j, (label, role, what)) in
        [("Add", Role::Primary, "Primary"), ("Add file…", Role::Secondary, "Secondary"), ("Delete", Role::Destructive, "Destructive")]
            .iter()
            .enumerate()
    {
        let y = 84.0 + 64.0 * j as f32;
        root = root.child(at(caption(what, 13.0), 16.0, y - 8.0));
        for (k, (state, _)) in cols.iter().enumerate() {
            let x = x0 + pitch * k as f32;
            // Round 1's red one in its own column.
            let (e, bw) = held(s, label, *role, if state.contains("ring") { 0 } else { idea() }, state, key_seed(label));
            root = root.child(at(e, x - bw / 2.0, y - FACE / 2.0));
            // The secondary's plate ends 2 points in; the others' rim half a point in.
            let out = if *role == Role::Primary { 0.5 } else { 2.0 };
            let (l, r, t, b) = (x - bw / 2.0 + out, x + bw / 2.0 - out, y - FACE / 2.0 + out, y + FACE / 2.0 - out);
            let mut g = Shape::new();
            for (p, q) in
                [([l - 13.0, t], [l - 5.0, t]), ([l - 13.0, b], [l - 5.0, b]), ([r + 5.0, t], [r + 13.0, t]), ([r + 5.0, b], [r + 13.0, b])]
            {
                g = g.line(p, q, 0.6, LineCap::Butt, hex("#ffffff").alpha(0.75));
            }
            for (p, q) in
                [([l, t - 13.0], [l, t - 6.0]), ([r, t - 13.0], [r, t - 6.0]), ([l, b + 6.0], [l, b + 13.0]), ([r, b + 6.0], [r, b + 13.0])]
            {
                g = g.line(p, q, 0.6, LineCap::Butt, hex("#ffffff").alpha(0.75));
            }
            root = root.child(at(layer(g, w, h), 0.0, 0.0));
        }
    }
    root
}

const DANGER_STATES: [(&str, &str); 8] = [
    ("rest", "At rest"),
    ("hover", "Pointed at"),
    ("press", "Pressed"),
    ("off", "Off"),
    ("focus still", "Keyboard focus"),
    ("focus hover still", "Focus, pointed at"),
    ("ask", "Asking"),
    ("ask hover", "Asking, pointed at"),
];

/// One destructive idea in every state, each beside a plain Cancel.
pub(crate) fn danger_sheet(s: &S) -> El {
    let (w, h) = (900.0, 250.0);
    let n = idea();
    let mut root = sheet_sky(s, w, h);
    root = root.child(at(caption(&format!("{n} · {}", IDEAS[(n as usize - 1).min(3)]), 17.0), 20.0, 16.0));
    for (k, (state, words)) in DANGER_STATES.iter().enumerate() {
        let (x, y) = (120.0 + 220.0 * (k % 4) as f32, 106.0 + 88.0 * (k / 4) as f32);
        root = root.child(centred(words, 12.5, x, y - 46.0));
        let (cancel, cw) = held(s, "Cancel", Role::Secondary, 0, "rest", 77);
        let (e, bw) = held(s, "Delete", Role::Destructive, n, state, key_seed("Delete"));
        let gap = 16.0;
        let left = x - (cw + gap + bw) / 2.0;
        root = root.child(at(cancel, left, y - FACE / 2.0)).child(at(e, left + cw + gap, y - FACE / 2.0));
    }
    root
}

/// The four ideas beside Cancel: at rest, pointed at and asking; with `P5_LIVE=1` one of each, to point at and press.
pub(crate) fn danger_all(s: &S) -> El {
    let live = env("P5_LIVE") == "1";
    let (w, h) = if live { (560.0, 230.0) } else { (980.0, 270.0) };
    let mut root = sheet_sky(s, w, h);
    if live {
        for n in 1..=4u8 {
            let (x, y) = (150.0 + 260.0 * ((n - 1) % 2) as f32, 74.0 + 92.0 * ((n - 1) / 2) as f32);
            root = root.child(centred(&format!("{n} · {}", IDEAS[n as usize - 1]), 13.0, x, y - 46.0));
            let (cw, bw) = (button_w("Cancel"), wide("Delete", Role::Destructive, n));
            let left = x - (cw + 16.0 + bw) / 2.0;
            root = root.child(at(button(s, &format!("cancel-{n}"), "Cancel", Role::Secondary, false), left, y - FACE / 2.0)).child(at(
                button_in(s, &format!("x{n}"), "Delete", Role::Destructive, false, n),
                left + cw + 16.0,
                y - FACE / 2.0,
            ));
        }
        return root;
    }
    for (j, (state, words)) in [("rest", "At rest"), ("hover", "Pointed at"), ("ask", "Asking")].iter().enumerate() {
        let y = 86.0 + 62.0 * j as f32;
        root = root.child(at(caption(words, 12.5), 14.0, y - 8.0));
        for n in 1..=4u8 {
            let x = 200.0 + 222.0 * (n - 1) as f32;
            if j == 0 {
                root = root.child(centred(&format!("{n} · {}", IDEAS[n as usize - 1]), 13.0, x, 22.0));
            }
            let (cancel, cw) = held(s, "Cancel", Role::Secondary, 0, "rest", 77);
            let (e, bw) = held(s, "Delete", Role::Destructive, n, state, key_seed("Delete"));
            let left = x - (cw + 14.0 + bw) / 2.0;
            root = root.child(at(cancel, left, y - FACE / 2.0)).child(at(e, left + cw + 14.0, y - FACE / 2.0));
        }
    }
    root
}

// ------------------------------------------------------------------ the dialogs

const NAME: &str = "ubuntu-24.04.3-desktop-amd64.iso";
const SAYS: &str = "is already in Films";
const WHERE: &str = "/Users/me/Films/ubuntu-24.04.3-desktop-amd64.iso";

/// A ring `wide` thick on `card`'s edge, inward: one outline with its hole, so it has no joints.
fn band(card: &Pts, wide: f32) -> Path {
    Path::new().polygon(card.clone()).polygon(inflate(card, -wide))
}
/// [`rounded`] with corners smooth at a dialog's size.
fn smooth_card(w: f32, h: f32, r: f32) -> Pts {
    let mut p = Vec::new();
    for (cx, cy, q) in [(w - r, r, -0.5), (w - r, h - r, 0.0), (r, h - r, 0.5), (r, r, 1.0)] {
        for k in 0..=14 {
            let a = (q + 0.5 * k as f32 / 14.0) * PI;
            p.push([cx + a.cos() * r, cy + a.sin() * r]);
        }
    }
    p
}

/// The menu's glass at the dialog's size, cut to `r`.
fn pane_of(card_w: f32, card_h: f32, r: f32) -> El {
    let g = glass_now();
    el().size(card_w, card_h).clip_rounded(r).backdrop_blur(g.blur).child(layer(
        Shape::new().fill(vec![[0.0, 0.0], [card_w, 0.0], [card_w, card_h], [0.0, card_h]], g.tint.alpha(g.dark)),
        card_w,
        card_h,
    ))
}

/// A quad whose corners wander as the buttons' sheet does, grown in from its left edge by `far`.
fn wandering(s: &S, c: [[f32; 2]; 4], seed: u32, far: f32, amp: f32) -> Pts {
    let t = s.t * 0.9;
    let x0 = c[0][0].min(c[3][0]);
    let p: Pts = c
        .iter()
        .enumerate()
        .map(|(k, p)| {
            let k = seed + k as u32;
            let (sp, ph) = (0.7 + 0.8 * noise(77 + k), noise(177 + k) * 6.0);
            let o = [(t * sp + ph).sin() * amp, (t * sp * 0.8 + ph * 1.7).cos() * amp * 0.65];
            [x0 + (p[0] - x0) * far + o[0] * far, p[1] + o[1]]
        })
        .collect();
    round_poly(&p, 3.0)
}

struct Hung {
    /// Moons and stars, and the light round them.
    lit: Shape,
    glow: Shape,
}
impl Hung {
    fn new() -> Hung {
        Hung { lit: Shape::new(), glow: Shape::new() }
    }
    fn moon(&mut self, x: f32, y: f32, r: f32, turn: f32, c: &str) {
        if r > 0.6 {
            self.glow = std::mem::take(&mut self.glow).fill_path(&crescent(x, y, r, turn, 3.0), jose_shop_yellow_glow().alpha(0.6));
            self.lit = std::mem::take(&mut self.lit).fill_path(&moon_path(x, y, r, turn), hex(c));
        }
    }
    fn star(&mut self, x: f32, y: f32, r: f32, turn: f32, c: &str) {
        if r > 0.6 {
            let p = star_soft(x, y, r, turn);
            self.glow = std::mem::take(&mut self.glow).fill(inflate(&p, 3.0), jose_shop_yellow_glow().alpha(0.55));
            self.lit = std::mem::take(&mut self.lit).fill(p, hex(c));
        }
    }
    fn put(self, w: f32, h: f32) -> El {
        el().size(w, h).child(layer(self.glow, w, h).blur(8.0)).child(layer(self.lit, w, h))
    }
}

fn cross(s: &S, dark: bool, ground: Color) -> El {
    let ch = amount(s, "d-close", matches!(look(s, "d-close", false), Look::Hover | Look::Press) as u8 as f32, 20.0, 0.7);
    let c = if dark { black() } else { paper() };
    let star = Shape::new().fill(star_soft(13.0, 13.0, 15.0 * ch.max(0.0), ch * 0.6), ground);
    let e = el()
        .size(26.0, 26.0)
        .center()
        .child(layer(star, 26.0, 26.0))
        .child(rune::icon(&CLOSE_I, 14.0).color(ink(c.mix(black(), ch.clamp(0.0, 1.0)))));
    interactive(e.instant_changes(), "d-close".into(), |_| {})
}

fn path_row() -> El {
    let f = face(14.0, 500.0);
    let long = width(WHERE, f) + 34.0;
    el().size(long + 20.0, 24.0).child(at(smoke_band(-12.0, long + 6.0, 24.0, glass_now().smoke * 0.5), 0.0, 0.0)).child(at(
        row()
            .h(24.0)
            .items_center()
            .gap(10.0)
            .child(text(WHERE).font(f).color(ink(paper())))
            .child(rune::icon(&REVEAL_I, 15.0).color(ink(jose_shop_yellow()))),
        0.0,
        0.0,
    ))
}

/// The four answers: what takes something at the left, what doesn't at the right.
fn answers(s: &S, mut e: El, x0: f32, x1: f32, y: f32) -> El {
    let (mut lx, mut rx) = (x0, x1);
    for (key, label, role) in [("d-replace", "Replace", Role::Destructive), ("d-use", "Use existing", Role::Secondary)] {
        e = e.child(at(button(s, key, label, role, false), lx, y));
        lx += wide(label, role, idea()) + 15.0;
    }
    for (key, label, role) in [("d-rename", "Rename…", Role::Primary), ("d-cancel", "Cancel", Role::Secondary)] {
        rx -= button_w(label);
        e = e.child(at(button(s, key, label, role, false), rx, y));
        rx -= 15.0;
    }
    e
}

/// The rim in cream, black wherever `sheet` is behind it.
fn signs_rim(card: &Pts, wide: f32, sheet: Option<&Pts>) -> Shape {
    let mut sh = Shape::new().fill_path_with(&band(card, wide), FillRule::EvenOdd, paper());
    if let Some(sheet) = sheet {
        for q in rim(&inflate(card, -wide / 2.0), wide) {
            let q = clip_convex(&inflate(&q, 0.35), sheet);
            if q.len() >= 3 {
                sh = sh.fill(q, black());
            }
        }
    }
    sh
}

/// Round 2's dialogs: 3, a sign hung from the moon; 4, a window over the heap; 5, a tag, a board and a counter.
pub(crate) fn dialog(s: &S, n: u8, age: f32, left: f32) -> El {
    let (e, w, y) = match n {
        4 => over_the_heap(s, age),
        5 => counter(s, age),
        _ => hung_from_the_moon(s, age),
    };
    let up = snap(age, 0.34);
    let a = (age / 0.1).clamp(0.0, 1.0) * left;
    // It swings on its hook as it's hung, and drops off it as it goes.
    let swing = -0.09 * (-age * 6.5).exp() * (age * 14.0).cos() + 0.05 * (1.0 - left);
    let e = e.origin(if n == 3 { 0.8 } else { 0.5 }, 0.0).rotate(swing).scale(0.92 + 0.08 * up).offset(0.0, 26.0 * (1.0 - left));
    el().size(W, H).child(at(night(s, ease(age / 0.2) * left, 0.5), 0.0, 0.0)).child(at(e.opacity(a).instant_changes(), (W - w) / 2.0, y))
}

/// 3, the shop's signboard, hung from a moon on two cords: its lemon sheet runs through the rim on a slant, as Items'
/// does, and ends before the right edge, the peach one behind it; the title in two sizes, as the signs'.
fn hung_from_the_moon(s: &S, age: f32) -> (El, f32, f32) {
    let (w, h) = (604.0, 222.0);
    let card = moved(&smooth_card(w - 6.0, h - 6.0, 10.0), 3.0, 3.0);
    let pop = |d: f32| snap((age - d).max(0.0), 0.36);
    let far = ease((age - 0.08) / 0.26);
    let (mk, sway) = (pop(0.05), (s.t * 0.5).sin() * 0.03);
    let mut back = Hung::new();
    let (mx, my, mr) = (w - 104.0, -88.0, 62.0);
    // Two cords from the moon's hollow to the board.
    let mut cords = Shape::new();
    let mut nails = Vec::new();
    for (x0, y0, x1) in [(mx - 40.0, my + 46.0, w - 182.0), (mx + 36.0, my + 49.0, w - 26.0)] {
        cords = cords.line([x0, y0], [x1, 5.0], 1.6, LineCap::Round, paper().alpha(mk.min(1.0)));
        nails.push((x1, 6.0));
    }
    back.moon(mx, my, mr * mk, -1.2 + sway, "#ffec1f");
    back.star(mx + 10.0, my - 12.0, 15.0 * pop(0.18), 0.2 + sway * 3.0, "#ffd02e");
    back.star(mx - 92.0, my + 18.0, 8.0 * pop(0.22), -0.2, "#fff27a");
    let sheet = wandering(s, [[-26.0, 14.0], [w * 0.70, -17.0], [w * 0.80, 82.0], [-13.0, 101.0]], 0, far, 4.0);
    let under = wandering(s, [[w * 0.30, 0.0], [w * 0.74, -7.0], [w * 0.865, 90.0], [w * 0.32, 94.0]], 9, far, 4.0);
    let mut sh = Shape::new();
    let mut lemon_glow = Shape::new();
    if far > 0.01 {
        lemon_glow = lemon_glow.fill(inflate(&sheet, 3.0), jose_shop_yellow_glow().alpha(0.45));
        sh = sh.fill(under, hex("#ffc56b")).fill(sheet.clone(), jose_shop_yellow());
    }
    let mut stars = Hung::new();
    for (x, y, r, a, c, d) in [
        (w - 6.0, h - 20.0, 25.0, 0.25, "#ffec1f", 0.2),
        (w - 44.0, h + 6.0, 14.0, -0.3, "#fff27a", 0.26),
        (w + 20.0, h - 58.0, 11.0, 0.6, "#ffd02e", 0.32),
    ] {
        stars.star(x, y, r * pop(d), a + (s.t * 0.6 + d * 20.0).sin() * 0.08, c);
    }
    for (x, y) in nails {
        stars.star(x, y, 8.5 * mk, s.t * 0.3 + x, "#ffd02e");
    }
    let words = el()
        .size(w, 80.0)
        .child(at(text(NAME).font(face(16.5, 600.0)).color(ink(black())), 0.0, 0.0))
        .child(at(text(SAYS).font(face(29.0, 700.0)).color(ink(black())), -1.0, 21.0))
        .rotate(-0.042)
        .opacity(ease((age - 0.14) / 0.2));
    let e = el()
        .size(w, h)
        .child(layer(outside(&card, 4.0, 9.0, 0.6), w, h).blur(12.0))
        .child(layer(cords, w, h))
        .child(at(back.put(w, h), 0.0, 0.0))
        .child(at(pane_of(w - 6.0, h - 6.0, 10.0), 3.0, 3.0))
        .child(layer(lemon_glow, w, h).blur(9.0))
        .child(layer(sh, w, h))
        .child(layer(signs_rim(&card, 5.5, (far > 0.01).then_some(&sheet)), w, h))
        .child(at(stars.put(w, h), 0.0, 0.0))
        .child(at(words, 34.0, 26.0))
        .child(at(cross(s, false, jose_shop_yellow()), w - 46.0, 18.0))
        .child(at(path_row(), 30.0, 114.0));
    (answers(s, e, 28.0, w - 34.0, 162.0).rotate(0.008), w, 226.0)
}

/// 4, a window in the night: the heap of moons has piled up against its foot, in front of the rim, and the lemon sheet is
/// only an edge behind it. The title is lit, a comet running out under it.
fn over_the_heap(s: &S, age: f32) -> (El, f32, f32) {
    let (w, h) = (604.0, 240.0);
    let card = moved(&smooth_card(w - 6.0, h - 6.0, 10.0), 3.0, 3.0);
    let pop = |d: f32| snap((age - d).max(0.0), 0.4);
    let far = ease((age - 0.06) / 0.26);
    // The sheet, with the window cut out of it: it would light the glass.
    let sheet = wandering(s, [[-19.0, -9.0], [w + 9.0, 9.0], [w + 20.0, h + 12.0], [-7.0, h - 7.0]], 4, far, 4.0);
    let hole = |p: &Pts| Path::new().polygon(p.clone()).polygon(inflate(&card, -2.0));
    let edge = Shape::new().fill_path_with(&hole(&sheet), FillRule::EvenOdd, jose_shop_yellow());
    let edge_glow = Shape::new().fill_path_with(&hole(&inflate(&sheet, 4.0)), FillRule::EvenOdd, jose_shop_yellow_glow().alpha(0.5));
    let mut heap = Hung::new();
    let n = 52u32;
    for i in 0..n {
        let q = 640 + i * 7;
        // From the back of the pile to its front, higher at the corners.
        let (x, front) = (-16.0 + (i as f32 * 0.618034).fract() * (w + 32.0), i as f32 / n as f32);
        let side = (2.0 * x / w - 1.0).abs().powf(2.4);
        let k = pop(0.06 + 0.2 * noise(q + 5));
        let moon = i % 3 == 0;
        let r = if moon { 15.0 + 12.0 * noise(q + 2) + 14.0 * side } else { 7.0 + 9.0 * noise(q + 2) + 4.0 * side };
        let y = h + 14.0 - 34.0 * side * (1.0 - front) - 12.0 * (1.0 - front) + 9.0 * noise(q + 3) + 26.0 * (1.0 - k.min(1.0));
        let turn = noise(q + 4) * TAU + (s.t * (0.3 + 0.3 * noise(q)) + i as f32).sin() * 0.12;
        let c = ["#ffec1f", "#ffdf1d", "#fff27a", "#ffd02e", "#ffe94a"][(noise(q + 6) * 4.99) as usize];
        if moon { heap.moon(x, y, r * k, turn, c) } else { heap.star(x, y, r * k, turn, c) }
    }
    let f = face(20.0, 700.0);
    let title = format!("{NAME} {SAYS}");
    let long = width(&title, f).min(w - 110.0);
    let lit =
        |c: Color| at(row().h(28.0).items_center().child(text(title.clone()).font(f).color(c).truncate_middle().w(w - 104.0)), 0.0, 0.0);
    let words = el()
        .size(w - 90.0, 28.0)
        .child(at(smoke_band(-12.0, long + 14.0, 28.0, glass_now().smoke * 0.5), 0.0, 0.0))
        .child(lit(ink(jose_shop_yellow_glow())).blur(6.0).opacity(0.8))
        .child(lit(ink(hex("#fffbd6"))));
    // The comet under it.
    let run = ease((age - 0.12) / 0.5);
    let (y0, x1) = (70.0, 32.0 + (w - 76.0) * run);
    let mut tail: Pts = (0..=30).map(|j| j as f32 / 30.0).map(|u| [32.0 + (x1 - 32.0) * u, y0 - 7.0 * u * u - 1.9 * u.powf(1.4)]).collect();
    tail.extend((0..=30).rev().map(|j| j as f32 / 30.0).map(|u| [32.0 + (x1 - 32.0) * u, y0 - 7.0 * u * u + 1.9 * u.powf(1.4)]));
    let star = star_soft(x1, y0 - 7.0, 7.5, s.t * 0.8);
    let comet_glow = Shape::new().fill(inflate(&star, 4.0), jose_shop_yellow_glow().alpha(0.9)).stroke(
        tail[14..31].to_vec(),
        6.0,
        jose_shop_yellow_glow().alpha(0.5),
    );
    let comet = Shape::new()
        .stroke(tail[..31].to_vec(), 0.8, jose_shop_yellow().alpha(0.8))
        .fill_path(&poly(tail.clone()), jose_shop_yellow())
        .fill(star, hex("#fffcc4"));
    let e = el()
        .size(w, h)
        .child(layer(outside(&card, 4.0, 9.0, 0.6), w, h).blur(12.0))
        .child(layer(edge_glow, w, h).blur(9.0))
        .child(layer(edge, w, h))
        .child(at(pane_of(w - 6.0, h - 6.0, 10.0), 3.0, 3.0))
        .child(layer(signs_rim(&card, 5.5, None), w, h))
        .child(layer(comet_glow, w, h).blur(4.0))
        .child(layer(comet, w, h))
        .child(at(words, 32.0, 28.0))
        .child(at(cross(s, false, jose_shop_yellow()), w - 46.0, 24.0))
        .child(at(path_row(), 32.0, 88.0))
        .child(at(heap.put(w, h), 0.0, 0.0));
    (answers(s, e, 28.0, w - 28.0, 138.0).rotate(-0.006), w, 178.0)
}

/// 5, the shop's counter: the title on the details title's golden tag, pinned over the board's corner; a great moon behind
/// the glass, half of it seen through; the answers on a counter plate of their own that breaks out of the board's foot.
fn counter(s: &S, age: f32) -> (El, f32, f32) {
    let (w, h) = (616.0, 216.0);
    let bh = 158.0;
    let card = moved(&smooth_card(w - 40.0, bh, 10.0), 20.0, 14.0);
    let pop = |d: f32| snap((age - d).max(0.0), 0.36);
    let sway = (s.t * 0.5).sin() * 0.03;
    let mut back = Hung::new();
    back.moon(w - 74.0, 58.0, 104.0 * pop(0.04), 2.75 + sway, "#ffec1f");
    back.star(w + 6.0, 168.0, 17.0 * pop(0.2), 0.3 + sway * 3.0, "#ffd02e");
    back.star(w - 176.0, -14.0, 11.0 * pop(0.24), -0.3, "#fff27a");
    // The tag.
    let far = ease((age - 0.1) / 0.24);
    let [paper_c, under_c] = [hex("#ffe01f"), hex("#fffbe0")];
    let tag = wandering(s, [[-8.0, 5.0], [448.0, -12.0], [441.0, 56.0], [2.0, 70.0]], 20, far, 1.6);
    let under = wandering(s, [[-15.0, 14.0], [458.0, 0.0], [450.0, 65.0], [8.0, 77.0]], 31, far, 1.6);
    let tag_sh = Shape::new().fill(moved(&under, 3.0, 6.0), Color::BLACK.alpha(0.4)).fill(under, under_c).fill(tag, paper_c);
    let words = el()
        .size(440.0, 70.0)
        .child(at(text(NAME).font(face(15.5, 600.0)).color(ink(black())), 0.0, 0.0))
        .child(at(text(SAYS).font(face(25.0, 700.0)).color(ink(black())), -1.0, 18.0))
        .rotate(-0.034)
        .opacity(ease((age - 0.16) / 0.2));
    // The counter plate, navy, its lemon line along the top.
    let drop = snap((age - 0.12).max(0.0), 0.3).max(0.0);
    let plate: Pts =
        living(w - 14.0, 58.0, 2.6, s.t * 0.35, 31).into_iter().map(|p| [p[0] + 7.0, p[1] + h - 64.0 - 10.0 * (1.0 - drop)]).collect();
    let plate_sh = Shape::new().fill(moved(&plate, 4.0, 7.0), Color::BLACK.alpha(0.4)).fill(plate, hex("#0b1f66").alpha(0.97)).line(
        [24.0, h - 57.0],
        [24.0 + (w - 48.0) * drop.min(1.0), h - 59.0],
        1.6,
        LineCap::Round,
        jose_shop_yellow(),
    );
    let e = el()
        .size(w, h)
        .child(layer(outside(&card, 4.0, 9.0, 0.6), w, h).blur(12.0))
        .child(at(back.put(w, h), 0.0, 0.0))
        .child(at(pane_of(w - 40.0, bh, 10.0), 20.0, 14.0))
        .child(layer(signs_rim(&card, 5.5, None), w, h))
        .child(layer(tag_sh, w, h))
        .child(at(words, 24.0, 10.0))
        .child(at(cross(s, false, jose_shop_yellow()), w - 62.0, 30.0))
        .child(at(path_row(), 46.0, 98.0))
        .child(layer(plate_sh, w, h));
    (answers(s, e, 26.0, w - 26.0, h - 49.0).rotate(-0.008), w, 192.0)
}
