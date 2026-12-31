//! The third: the tape falls apart into stars. They fly up from the bar and gather: along the foot of the words, where a thin line makes a constellation
//! of them, and in a ring round the count, one for each notice. An error's constellation has snapped: its last star hangs loose, burning.

use rune::{Color, Shape};

use super::super::palette::{ERROR, LEMON, LEMON_GLOW, PALE_LEMON, TAPE};
use super::super::shapes::{Outline, circle, ease, flat, glow, moved, noise, rounded, star, wave};
use super::{GLASS, Kind, PAD, Stage, burning_star, lit_star, snap, swell, taped};

/// How many stars the tape falls into, and how many of them are the constellation's.
const ALL: u32 = 30;
const NODES: u32 = 6;
/// The most round the count.
const RING: u32 = 8;

fn many(s: &Stage) -> u32 {
    s.count.trim_end_matches('+').parse().unwrap_or(1).clamp(1, RING)
}

/// Where star `k` of the constellation is.
fn node(s: &Stage, k: u32) -> [f32; 2] {
    let end = s.badge()[0] - if s.count.is_empty() { 15.0 } else { 21.0 };
    let along = k as f32 / (NODES - 1) as f32;
    let from = s.from + PAD;
    let x = from + (end - from) * (along + 0.05 * (noise(k + 70) - 0.5));
    let broken = s.kind == Kind::Error;
    let hangs = if broken && k == NODES - 1 { 6.0 } else { 0.0 };
    let up = if k.is_multiple_of(2) { 1.4 } else { -0.8 };
    [x, s.foot(x) + up + hangs + 0.4 * wave(s.t, 0.9, k as f32)]
}

/// Where star `k` round the count is.
fn ringed(s: &Stage, k: u32) -> [f32; 2] {
    let [x, y] = s.badge();
    let n = many(s);
    if n == 1 {
        return [x, y];
    }
    let wide = super::badge_wide(&s.count, s.kind) / 2.0;
    let a = std::f32::consts::TAU * k as f32 / n as f32 + (s.t * 0.35).rem_euclid(std::f64::consts::TAU) as f32 - 1.1;
    [x + a.cos() * orbit(wide), y + a.sin() * ORBIT]
}

/// The way round the count: how high it is, and how wide.
const ORBIT: f32 = 11.0;

fn orbit(wide: f32) -> f32 {
    (wide - 3.0).max(ORBIT)
}

/// The gap: how far the tape has fallen apart, from its middle to both ends.
fn gap(s: &Stage) -> [f32; 2] {
    let k = if s.turned { 1.0 } else { ease(0.0, 0.26, s.open) } * (1.0 - ease(0.35, 1.0, s.gone));
    let middle = (s.from + s.till) / 2.0;
    [middle + (s.from - 3.0 - middle) * k, middle + (s.till + 5.0 - middle) * k]
}

pub fn under(s: &Stage, mut shape: Shape) -> Shape {
    let [from, till] = gap(s);
    if till - from < 2.0 {
        return shape;
    }
    let mut glass: Outline = s.edge(from - 8.0, till + 8.0, false).collect();
    glass.extend(s.edge(from - 8.0, till + 8.0, true).rev());
    shape = shape.fill_gradient(glass, flat(Color::srgb(GLASS).alpha(0.9)));
    for low in [false, true] {
        let edge: Vec<_> = s.edge(from - 8.0, till + 8.0, low).collect();
        shape = shape.stroke(edge, 1.0, Color::srgb(PALE_LEMON).alpha(0.55));
    }
    let broken = s.kind == Kind::Error;
    let secs = if s.turned && s.kind != Kind::Error { 9.0 } else { s.newest };
    let shows = 1.0 - ease(0.0, 0.4, s.gone);
    // The line from star to star.
    let drawn = ease(0.42, 0.72, secs) * (NODES - 1) as f32;
    for k in 0..NODES - 1 {
        let part = (drawn - k as f32).clamp(0.0, 1.0);
        if part <= 0.0 {
            continue;
        }
        // An error's has snapped before its last star.
        let part = if broken && k == NODES - 2 { 0.4 * part } else { part };
        let ([ax, ay], [bx, by]) = (node(s, k), node(s, k + 1));
        let to = [ax + (bx - ax) * part, ay + (by - ay) * part];
        let ink = Color::srgb(if broken { ERROR } else { LEMON });
        shape = shape.line([ax, ay], to, 4.0, rune::LineCap::Round, ink.alpha(0.14 * shows));
        shape = shape.line([ax, ay], to, 1.3, rune::LineCap::Round, ink.alpha(0.95 * shows));
    }
    if shows <= 0.0 || (s.open < GATHERED && !s.turned) {
        return shape;
    }
    for k in 0..NODES {
        shape = small(s, k, node(s, k), 1.0, shape);
    }
    if !s.count.is_empty() {
        let [x, y] = s.badge();
        let wide = orbit(super::badge_wide(&s.count, s.kind) / 2.0);
        let mut ring: Vec<_> = circle(0.0, 0.0, 1.0).iter().map(|[a, b]| [x + a * wide, y + b * ORBIT]).collect();
        ring.push(ring[0]);
        shape = shape.stroke(ring, 1.2, Color::srgb(if s.bad { ERROR } else { LEMON }).alpha(0.8 * shows));
    }
    for k in 0..many(s) {
        shape = round(s, k, ringed(s, k), 1.0, shape);
    }
    shape
}

/// When they've gathered.
const GATHERED: f32 = 0.6;

/// Star `k` of the constellation.
fn small(s: &Stage, k: u32, at: [f32; 2], grown: f32, shape: Shape) -> Shape {
    let r =
        [3.6, 2.6, 3.0, 2.4, 3.2, 3.6][k as usize % 6] * grown * swell(0.08 * k as f32, 0.3, 0.5, if s.turned { s.newest } else { 9.0 });
    if s.kind == Kind::Error && k == NODES - 1 {
        return burning_star(shape, at, 4.4 * grown, 0.4, -1.1, s.t, true);
    }
    let body = star(at, r, k as f32 + 0.2 * wave(s.t, 0.7, k as f32));
    glow(shape, &body, 3.0, Color::srgb(LEMON_GLOW), 0.4).fill_gradient(body, flat(Color::srgb(LEMON)))
}

/// Star `k` of the count's ring; a notice alone has one large star.
fn round(s: &Stage, k: u32, at: [f32; 2], grown: f32, shape: Shape) -> Shape {
    let grown = grown * (1.0 + 0.16 * s.over - 0.16 * s.held);
    if s.count.is_empty() && s.kind == Kind::Error {
        return shape;
    }
    if s.count.is_empty() {
        let r = 8.0 * grown;
        let turn = 0.12 * wave(s.t, 0.8, 0.0) + 0.4 * s.over;
        return lit_star(shape, at, r, turn, true);
    }
    if s.bad && k == 0 {
        return burning_star(shape, at, 5.0 * grown, 0.2, -1.4, s.t, true);
    }
    let came = if s.turned && k + 1 == many(s) { snap(0.25, 0.25, s.newest) } else { 1.0 };
    let body = star(at, 3.6 * grown * came, k as f32);
    glow(shape, &body, 3.0, Color::srgb(LEMON_GLOW), 0.4).fill_gradient(body, flat(Color::srgb(LEMON)))
}

pub fn over(s: &Stage, mut shape: Shape) -> Shape {
    let [from, till] = gap(s);
    if till - from < 2.0 {
        shape = taped(shape, s.whole());
    } else {
        shape = taped(taped(shape, s.cut(from, true)), s.cut(till, false));
    }
    shape = crumbs(s, [from, till], shape);
    if s.gone > 0.0 {
        return scatter(s, shape);
    }
    if s.turned || s.open >= GATHERED {
        return shape;
    }
    // On their way.
    let gap = [s.from - 3.0, s.till + 5.0];
    for k in 0..ALL {
        let r = |n: u32| noise(k * 19 + n + 5);
        let start = [s.from + (s.till - s.from) * (k as f32 + 0.5) / ALL as f32, s.mid - 9.0 + 18.0 * r(1)];
        let away = ((k as f32 + 0.5) / ALL as f32 - 0.5).abs() * 2.0;
        let born = 0.17 * away;
        let u = ((s.open - born) / (GATHERED - 0.17)).clamp(0.0, 1.0);
        if s.open < born {
            continue;
        }
        let end = if k < NODES {
            node(s, k)
        } else if k < NODES + 1 {
            ringed(s, 0)
        } else {
            let [x, y, _] = crumb(s, gap, k);
            [x, y]
        };
        let falls = s.kind == Kind::Error;
        let high = if falls { 12.0 + 22.0 * r(2) } else { 34.0 + 30.0 * r(2) };
        let over = [(start[0] + end[0]) / 2.0 + 70.0 * (r(3) - 0.5), s.mid - high];
        let e = u * u * (3.0 - 2.0 * u);
        let at = [0, 1].map(|i| (1.0 - e) * (1.0 - e) * start[i] + 2.0 * e * (1.0 - e) * over[i] + e * e * end[i]);
        let big = 1.0 + 0.4 * (u * std::f32::consts::PI).sin();
        shape = match k {
            _ if k < NODES => small(s, k, at, big, shape),
            _ if k < NODES + 1 => round(s, 0, at, 0.45 + 0.55 * u + 0.25 * (u * std::f32::consts::PI).sin(), shape),
            _ => {
                let rest = crumb(s, gap, k)[2];
                let ink = Color::srgb(TAPE).mix(Color::srgb(LEMON), (u * std::f32::consts::PI).sin());
                shape.fill_gradient(star(at, ((1.6 + 1.8 * r(4)) * (1.0 - u.powi(4)) + rest * u.powi(4)) * big, 5.0 * u + r(5)), flat(ink))
            }
        };
    }
    shape
}

/// How many stars are the tape's edge, on either side.
const EDGE: u32 = 5;

/// Where crumb `k` of the tape rests, and how large it is: a row of them is the tape's edge. The rest go out as they come down there.
fn crumb(s: &Stage, [from, till]: [f32; 2], k: u32) -> [f32; 3] {
    let r = |n: u32| noise(k * 23 + n + 11);
    let i = k - NODES - 1;
    let x = if (i / EDGE).is_multiple_of(2) { from } else { till };
    let along = (i % EDGE) as f32 / (EDGE - 1) as f32;
    [x + 3.0 * (r(1) - 0.5), s.top(x) + 1.5 + (s.foot(x) - s.top(x) - 3.0) * along, if i < 2 * EDGE { 4.2 + 1.8 * r(2) } else { 0.0 }]
}

fn crumbs(s: &Stage, gap: [f32; 2], mut shape: Shape) -> Shape {
    let secs = if s.turned { 9.0 } else { s.open };
    if secs < GATHERED || s.gone > 0.0 {
        return shape;
    }
    for k in NODES + 1..NODES + 1 + 2 * EDGE {
        let [x, y, r] = crumb(s, gap, k);
        shape = shape.fill_gradient(star([x, y], r, 6.0 * noise(k + 3) + 0.2 * wave(s.t, 0.5, k as f32)), flat(Color::srgb(TAPE)));
    }
    shape
}

/// They leave as they came: each goes back to its place in the tape, which closes over them.
fn scatter(s: &Stage, mut shape: Shape) -> Shape {
    let gap = [s.from - 3.0, s.till + 5.0];
    for k in 0..ALL {
        let r = |n: u32| noise(k * 19 + n + 5);
        let u = ease(0.0, 0.85, s.gone);
        let start = if k < NODES {
            node(s, k)
        } else if k < NODES + 1 {
            ringed(s, 0)
        } else {
            let [x, y, _] = crumb(s, gap, k);
            [x, y]
        };
        let end = [s.from + (s.till - s.from) * (k as f32 + 0.5) / ALL as f32, s.mid - 8.0 + 16.0 * r(1)];
        let up = -26.0 * (u * std::f32::consts::PI).sin() * (0.5 + r(2));
        let at = [start[0] + (end[0] - start[0]) * u, start[1] + (end[1] - start[1]) * u + up];
        let ink = Color::srgb(LEMON).mix(Color::srgb(TAPE), u);
        shape = shape.fill_gradient(star(at, (2.0 + 2.0 * r(4)) * (1.0 - 0.5 * u), 3.0 * u + r(5)), flat(ink));
    }
    shape
}

/// Under a field: stars fall from the tape above and gather to a constellation under the words, whose last one burns, hanging loose.
pub fn note([w, h]: [f32; 2], t: f64, secs: f32, mut shape: Shape) -> Shape {
    let grown = snap(0.0, 0.26, secs).min(1.03);
    let shows = ease(0.0, 0.1, secs);
    let plate = moved(&rounded(w + 14.0, h + 8.0, 9.0), -7.0, -4.0);
    let plate: Outline = plate.iter().map(|[x, y]| [w * 0.1 + (x - w * 0.1) * grown, *y]).collect();
    shape = shape.fill_gradient(moved(&plate, 2.0, 5.0), flat(Color::BLACK.alpha(0.4 * shows)));
    shape = glow(shape, &plate, 7.0, Color::srgb(LEMON_GLOW), 0.22 * shows)
        .fill_gradient(plate.clone(), flat(Color::srgb(GLASS).alpha(0.96 * shows)));
    let mut rim = plate;
    rim.push(rim[0]);
    shape = shape.stroke(rim, 1.2, Color::srgb(PALE_LEMON).alpha(0.85 * shows));
    let place = |k: u32| {
        let x = 2.0 + (w - 6.0) * k as f32 / (NODES - 1) as f32;
        let hangs = if k == NODES - 1 { 7.0 } else { 0.0 };
        [x, h + 3.4 - if k.is_multiple_of(2) { 0.0 } else { 3.0 } + hangs + 0.4 * wave(t, 0.9, k as f32)]
    };
    let drawn = ease(0.36, 0.62, secs) * (NODES - 1) as f32;
    for k in 0..NODES - 2 {
        let part = (drawn - k as f32).clamp(0.0, 1.0);
        if part > 0.0 {
            let ([ax, ay], [bx, by]) = (place(k), place(k + 1));
            let to = [ax + (bx - ax) * part, ay + (by - ay) * part];
            shape = shape.line([ax, ay], to, 1.4, rune::LineCap::Round, Color::srgb(ERROR));
        }
    }
    for k in 0..NODES {
        let r = |n: u32| noise(k * 19 + n + 205);
        let u = ((secs - 0.05 * k as f32) / 0.34).clamp(0.0, 1.0);
        if u <= 0.0 {
            continue;
        }
        let end = place(k);
        let fall = u * u;
        let at = [end[0] + 40.0 * (r(1) - 0.3) * (1.0 - u), -30.0 + (end[1] + 30.0) * fall];
        let hit = swell(0.05 * k as f32 + 0.3, 0.26, 0.6, secs);
        shape = if k == NODES - 1 {
            burning_star(shape, at, 6.4 * hit, 0.4 + 4.0 * (1.0 - u), -1.1, t, true)
        } else {
            let body = star(at, [4.2, 3.0, 3.6, 2.8, 3.8][k as usize] * hit, k as f32 + 4.0 * (1.0 - u));
            glow(shape, &body, 3.0, Color::srgb(LEMON_GLOW), 0.4).fill_gradient(body, flat(Color::srgb(LEMON)))
        };
    }
    shape
}
