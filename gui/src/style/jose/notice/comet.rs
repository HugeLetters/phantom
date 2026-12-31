//! The first: a comet comes in from the window's side, over the connection's words, dives into the tape and cuts it open. The night shows through
//! the gap, in glass; the comet's trail is the gap's lower edge, and where it stops its star holds the count. An error is a star
//! that fell: it comes the other way, burning, and lies at the start of the words with its fire behind it.

use rune::{Color, Shape};

use super::super::palette::{CYAN, LEMON, LEMON_GLOW, PALE_LEMON, TAPE};
use super::super::shapes::{Outline, circle, ease, flat, glow, moved, noise, star, wave};
use super::{GLASS, Kind, PAD, Stage, burning_star, curve, lit_star, part, snap, swell, tail, taped};

/// When the comet has come to its end.
pub const LANDS: f32 = 0.56;
/// When it reaches the tape's cut.
const DIVES: f32 = 0.17;

/// Its way, and how much of it lies before the notice.
fn way(s: &Stage) -> (Vec<[f32; 2]>, f32) {
    let [bx, by] = s.badge();
    // Within the bar's own height: the list's card lies over what's higher.
    let start = [-24.0, s.mid - 2.0];
    let cut = [s.from + 1.0, s.foot(s.from) - 2.0];
    let mut points = vec![start];
    points.extend(curve(start, [s.from * 0.4, s.mid - 13.0], [s.from - 30.0, s.mid - 13.0], cut, 16));
    let before = length(&points);
    let low = [bx - 26.0, s.foot(bx) + 0.5];
    points.extend(curve(cut, [cut[0] + 26.0, cut[1] + 3.0], [low[0] - 40.0, low[1] + 0.5], low, 14));
    points.extend(curve(low, [bx - 12.0, low[1] - 0.5], [bx - 6.0, by + 9.0], [bx, by], 9));
    let all = length(&points);
    (points, before / all)
}

fn length(points: &[[f32; 2]]) -> f32 {
    points.windows(2).map(|two| (two[1][0] - two[0][0]).hypot(two[1][1] - two[0][1])).sum()
}

fn fell(s: &Stage) -> bool {
    s.kind == Kind::Error
}

/// The middle of the fallen star, where the sign before the words is.
fn fallen(s: &Stage) -> [f32; 2] {
    [s.from + PAD + 8.0, s.mid]
}

/// The gap's ends, and the comet's place, while it opens and shuts.
struct Gap {
    from: f32,
    till: f32,
    /// How far along its way the comet is.
    flown: f32,
}

fn gap(s: &Stage) -> Gap {
    let shuts = ease(0.0, 0.85, s.gone);
    let (_, before) = way(s);
    if fell(s) {
        let secs = if s.turned { s.newest } else { s.open };
        let flown = fall(secs);
        // It opens from its end to its start, just ahead of the star.
        let head = s.till + 40.0 + (s.from - s.till - 40.0) * flown;
        let from = if s.turned { s.from } else { head.clamp(s.from, s.till) };
        return Gap { from: from + (s.till - from) * shuts, till: s.till, flown };
    }
    let secs = if s.turned { s.newest } else { s.open };
    let flown = flight(secs, before);
    let ahead = ((flown - before) / (1.0 - before)).clamp(0.0, 1.0);
    let till = if s.turned { s.till } else { s.from + (s.till - s.from) * (ahead * 1.12).min(1.0) };
    Gap { from: s.from, till: till + (s.from - till) * shuts, flown }
}

/// How far along its way it is after `secs`: quick over the bar, then slower as it cuts.
fn flight(secs: f32, before: f32) -> f32 {
    if secs < DIVES {
        before * (secs / DIVES)
    } else {
        let k = ((secs - DIVES) / (LANDS - DIVES)).clamp(0.0, 1.0);
        before + (1.0 - before) * (1.0 - (1.0 - k).powf(2.2))
    }
}

fn fall(secs: f32) -> f32 {
    let k = (secs / 0.44).clamp(0.0, 1.0);
    k * k * (1.6 - 0.6 * k)
}

pub fn under(s: &Stage, shape: Shape) -> Shape {
    let gap = gap(s);
    if gap.till - gap.from < 2.0 {
        return shape;
    }
    let mut shape = pane(s, gap.from - 7.0, gap.till + 7.0, shape);
    if fell(s) {
        shape = embers_trail(s, &gap, shape);
        if landed(s) {
            shape = fallen_star(s, shape);
        }
        // What the count is on, if there are more.
        let grown = if s.turned { 1.0 } else { snap(0.4, 0.26, s.open) };
        return if s.count.is_empty() { shape } else { badge(s, s.badge(), grown * leaving(s), 0.0, shape) };
    }
    let (way, before) = way(s);
    // Its trail: all of the gap's lower edge, thin where it dived in, up to its star.
    let drawn = part(&way, before, gap.flown.max(if s.turned { 1.0 } else { 0.0 }));
    let shows = 1.0 - ease(0.0, 0.5, s.gone);
    shape = trail(&drawn, 5.2, shows, shape);
    if s.turned && s.newest < LANDS {
        shape = pulse(&way, gap.flown, before, shape);
    }
    if landed(s) && s.gone <= 0.0 {
        let hit = swell(LANDS, 0.3, 0.3, if s.turned { s.newest } else { s.open });
        shape = badge(s, s.badge(), hit, 0.0, shape);
        shape = shed(s, shape);
    }
    shape
}

fn landed(s: &Stage) -> bool {
    let secs = if s.turned { s.newest } else { s.open };
    if fell(s) { s.turned || secs >= 0.44 } else { s.turned || secs >= LANDS }
}

fn leaving(s: &Stage) -> f32 {
    1.0 - ease(0.0, 0.4, s.gone)
}

pub fn over(s: &Stage, shape: Shape) -> Shape {
    let gap = gap(s);
    let mut shape = shape;
    if gap.till - gap.from < 2.0 {
        shape = taped(shape, s.whole());
    } else {
        shape = taped(taped(shape, s.left(gap.from - 2.0)), s.right(gap.till + 2.0));
    }
    if s.gone > 0.0 {
        return leaves(s, shape);
    }
    if landed(s) {
        return shape;
    }
    // Still flying, over everything.
    if fell(s) {
        let [x, y] = fallen(s);
        let k = gap.flown;
        let at = [s.till + 70.0 + (x - s.till - 70.0) * k, s.mid - 9.0 + (y - s.mid + 9.0) * k];
        let away = -0.2 * (1.0 - k).powf(0.5);
        return scraps(s, gap.from, shape_at(burning_star(shape, at, 11.0, 5.0 * k, away, s.t, true), at, k));
    }
    let (way, before) = way(s);
    let from = (gap.flown - 0.34).max(0.0);
    let lit = part(&way, from, gap.flown);
    if gap.flown < before + 0.4 {
        // The part that lies over the bar goes out behind it.
        shape = trail(&part(&way, from, gap.flown.min(before)), 5.0, 1.0 - ease(before, before + 0.4, gap.flown), shape);
    }
    let Some(at) = lit.last().copied() else { return shape };
    let size = 0.75 + 0.25 * gap.flown;
    let r = radius(s) * size;
    shape = scraps(s, gap.till, shape);
    if s.bad { burning_star(shape, at, r, 7.0 * gap.flown, 3.3, s.t, true) } else { lit_star(shape, at, r, 7.0 * gap.flown, true) }
}

/// A light where the star is, so it's seen against the lemon heap.
fn shape_at(shape: Shape, [x, y]: [f32; 2], k: f32) -> Shape {
    shape.fill_gradient(circle(x, y, 3.0), flat(Color::srgb(0xfffef0).alpha(0.9 * k)))
}

fn radius(s: &Stage) -> f32 {
    if s.count.is_empty() { 9.0 } else { 14.0 + 1.5 * (s.count.len() as f32 - 1.0) }
}

/// The night, in glass, between the tape's ends: a thin pale edge above, and stars in it.
fn pane(s: &Stage, from: f32, till: f32, mut shape: Shape) -> Shape {
    let mut glass: Outline = s.edge(from, till, false).collect();
    glass.extend(s.edge(from, till, true).rev());
    shape = shape.fill_gradient(glass, flat(Color::srgb(GLASS).alpha(0.9)));
    for k in 0..((till - from) / 17.0) as u32 {
        let r = |n: u32| noise(k * 13 + n);
        let x = from + 8.0 + (till - from - 16.0) * r(1);
        let twinkle = 0.35 + 0.3 * wave(s.t, 0.8 + r(3), 6.0 * r(4));
        let y = s.top(x) + 3.0 + 18.0 * r(2);
        shape = shape.fill_gradient(circle(x, y, 0.5 + 0.55 * r(5)), flat(Color::srgb(0xbfd4ff).alpha(twinkle * 0.8)));
    }
    let edge: Vec<_> = s.edge(from, till, false).collect();
    shape.stroke(edge, 1.3, Color::srgb(PALE_LEMON).alpha(0.9))
}

/// A comet's trail along `points`: lemon, white hot along its middle, with a thin blue one beside it.
fn trail(points: &[[f32; 2]], thick: f32, shows: f32, mut shape: Shape) -> Shape {
    if points.len() < 3 || shows <= 0.0 {
        return shape;
    }
    let wide = |k: f32| 1.2 + (thick - 1.2) * k.powf(0.9);
    for more in [9.0, 6.0, 3.0] {
        shape =
            shape.fill_gradient(tail(points, |k| wide(k) + more * (0.35 + 0.65 * k)), flat(Color::srgb(LEMON_GLOW).alpha(0.13 * shows)));
    }
    let beside: Vec<_> = points.iter().map(|[x, y]| [x - 1.0, y + 3.6]).collect();
    let last = beside.len() * 4 / 5;
    shape
        .fill_gradient(tail(&beside[..last.max(2)], |k| 0.6 + 1.2 * k), flat(Color::srgb(CYAN).alpha(0.75 * shows)))
        .fill_gradient(tail(points, wide), flat(Color::srgb(LEMON).alpha(shows)))
        .fill_gradient(tail(points, |k| (wide(k) - 2.2).max(0.0) * 0.6), flat(Color::srgb(0xfffef0).alpha(shows)))
}

/// A newer notice: a light runs along the trail into the star.
fn pulse(way: &[[f32; 2]], flown: f32, before: f32, shape: Shape) -> Shape {
    if flown <= before {
        return shape;
    }
    let lit = part(way, (flown - 0.25).max(before), flown);
    let Some(at) = lit.last().copied() else { return shape };
    let shape = shape.fill_gradient(tail(&lit, |k| 1.0 + 7.0 * k), flat(Color::srgb(0xfffef0)));
    lit_star(shape, at, 7.0, 7.0 * flown, true)
}

/// The star the count is on: `grown` its size, 1 at rest.
fn badge(s: &Stage, at: [f32; 2], grown: f32, turn: f32, shape: Shape) -> Shape {
    if grown <= 0.02 {
        return shape;
    }
    let r = radius(s) * grown * (1.0 + 0.12 * s.over - 0.14 * s.held);
    let turn = turn + 0.12 * wave(s.t, 0.8, 0.0) + 0.35 * s.over;
    let bare = s.count.is_empty();
    if s.bad { burning_star(shape, at, r, turn, -1.35, s.t, bare) } else { lit_star(shape, at, r, turn, bare) }
}

/// The small stars it shed on its way, floating over the bar.
fn shed(s: &Stage, mut shape: Shape) -> Shape {
    let secs = if s.turned { 9.0 } else { s.open };
    for (k, (along, up, r)) in [(0.3, 2.2, 2.2), (0.62, 3.6, 3.0), (0.86, 1.8, 2.0)].into_iter().enumerate() {
        let k = k as f32;
        let came = snap(LANDS + 0.03 + 0.05 * k, 0.24, secs);
        let x = s.from + (s.till - s.from) * along + wave(s.t, 0.5, k * 2.0) * 1.6;
        let y = s.top(x) - up - wave(s.t, 0.7, k) * 1.3;
        shape = shape.fill_gradient(star([x, y], r * came, k + 0.3 * wave(s.t, 0.6, k)), flat(Color::srgb(PALE_LEMON)));
    }
    shape
}

/// Bits of tape that fly off where it's cut.
fn scraps(s: &Stage, x: f32, mut shape: Shape) -> Shape {
    let opened = if s.turned || x <= s.from + 1.0 && !fell(s) { return shape } else { s.open };
    for k in 0..7u32 {
        let r = |n: u32| noise(k * 17 + n);
        let born = DIVES + 0.055 * k as f32;
        let age = opened - born;
        if !(0.0..0.34).contains(&age) {
            continue;
        }
        let along = ((born - DIVES) / (LANDS - DIVES)).clamp(0.0, 1.0);
        let from = if fell(s) { s.till + (s.from - s.till) * along } else { s.from + (s.till - s.from) * along };
        let at = [from + (r(1) - 0.3) * 90.0 * age, s.mid - 8.0 - 95.0 * age * (0.5 + r(2)) + 260.0 * age * age];
        let big = (3.4 + 2.0 * r(3)) * (1.0 - age / 0.34);
        let turn = 9.0 * age * (r(4) - 0.5);
        let bit: Outline = [[-1.0, -0.6], [0.9, -0.8], [1.1, 0.5], [-0.7, 0.8]]
            .map(|[a, b]: [f32; 2]| [at[0] + big * (a * turn.cos() - b * turn.sin()), at[1] + big * (a * turn.sin() + b * turn.cos())])
            .to_vec();
        shape = shape.fill_gradient(bit, flat(Color::srgb(TAPE)));
    }
    shape
}

/// The comet flies on, up and out, as the tape shuts behind it.
fn leaves(s: &Stage, shape: Shape) -> Shape {
    let k = s.gone;
    let [x, y] = if fell(s) && s.count.is_empty() { fallen(s) } else { s.badge() };
    let reach = 150.0 * k * k + 40.0 * k;
    let at = |k: f32| [x + 150.0 * k * k + 40.0 * k, y - 46.0 * k * k - 4.0 * k];
    let shows = 1.0 - ease(0.45, 1.0, k);
    if fell(s) && s.count.is_empty() {
        // One that burnt goes out where it lies.
        let small = 11.0 * (1.0 - ease(0.0, 0.5, k));
        return if small > 0.5 { burning_star(shape, [x, y], small, k, 0.0, s.t, true) } else { shape };
    }
    let flown: Vec<_> = (0..=10).map(|i| at((k - 0.35 * (1.0 - i as f32 / 10.0)).max(0.0))).collect();
    let r = radius(s) * (1.0 - 0.45 * k);
    let shape = if reach > 6.0 { trail(&flown, 5.0, shows, shape) } else { shape };
    let body = star(at(k), r, 5.0 * k);
    glow(shape, &body, r * 0.6, Color::srgb(LEMON_GLOW), 0.5 * shows).fill_gradient(body, flat(Color::srgb(LEMON).alpha(shows)))
}

/// The fire behind a fallen star: a tail under the words that thins out to the right, licking up.
fn embers_trail(s: &Stage, gap: &Gap, shape: Shape) -> Shape {
    let [x, _] = fallen(s);
    let end = s.badge()[0] - if s.count.is_empty() { -8.0 } else { 20.0 };
    let from = gap.from.max(x);
    let shows = 1.0 - ease(0.0, 0.6, s.gone);
    if end - from < 12.0 || shows <= 0.0 {
        return shape;
    }
    let way: Vec<_> = s.edge(from, end, true).map(|[x, y]| [x, y - 0.6]).collect();
    fire(&way, s.t, shows, shape)
}

/// A comet's trail on fire along `way`, which begins at its star: thick there, and thin where it ends; tongues rise from its first half.
fn fire(way: &[[f32; 2]], t: f64, shows: f32, mut shape: Shape) -> Shape {
    let wide = |k: f32| 6.4 * (1.0 - k).powf(0.75) + 0.8;
    let fine = part_evenly(way, 28);
    for more in [8.0, 4.0] {
        shape = shape.fill_gradient(tail(&fine, |k| wide(k) + more * (1.0 - 0.7 * k)), flat(Color::srgb(0xff2a3a).alpha(0.16 * shows)));
    }
    let red = Color::srgb(0xe8263f).alpha(shows);
    for (n, (along, high)) in [(0.1, 6.5), (0.2, 5.0), (0.31, 5.6), (0.44, 3.8), (0.58, 3.0)].into_iter().enumerate() {
        let lick = high * (0.8 + 0.3 * wave(t, 5.0 + 0.7 * n as f32, n as f32 * 1.7));
        let Some([x, y]) = part(way, 0.0, along).last().copied() else { continue };
        // It leans away from the star, and curls.
        let mut tongue: Outline = vec![[x - 7.0, y]];
        tongue.extend(curve([x - 7.0, y], [x - 1.0, y - 0.5], [x + 2.0, y - lick * 0.7], [x + 9.0, y - lick - 1.0], 6));
        tongue.extend(curve([x + 9.0, y - lick - 1.0], [x + 5.0, y - lick * 0.5], [x + 5.0, y - 1.0], [x + 9.0, y], 6));
        shape = shape.fill_gradient(tongue, flat(red));
    }
    let [x, y] = fine[0];
    shape
        .fill_gradient(circle(x, y, wide(0.0) / 2.0), flat(red))
        .fill_gradient(tail(&fine, wide), flat(red))
        .fill_gradient(tail(&fine, |k| (wide(k) - 2.4).max(0.0) * 0.75), flat(Color::srgb(0xff9a4a).alpha(shows)))
        .fill_gradient(tail(&fine[..fine.len() / 3], |k| 1.8 * (1.0 - k)), flat(Color::srgb(0xfff3c4).alpha(shows)))
}

/// `way` in `n` equal steps.
fn part_evenly(way: &[[f32; 2]], n: usize) -> Vec<[f32; 2]> {
    let first = way.first().copied().unwrap_or_default();
    std::iter::once(first).chain((1..=n).filter_map(|k| part(way, 0.0, k as f32 / n as f32).last().copied())).collect()
}

fn fallen_star(s: &Stage, shape: Shape) -> Shape {
    let secs = if s.turned { s.newest } else { s.open };
    if s.gone > 0.0 {
        return shape;
    }
    let r = 10.5 * swell(0.44, 0.3, 0.32, secs);
    let mut shape = burning_star(shape, fallen(s), r, -0.25 + 0.06 * wave(s.t, 1.1, 0.0), -0.12, s.t, true);
    // Sparks it threw up as it struck, and one now and then.
    for k in 0..4u32 {
        let run = 1.7 + 0.5 * noise(k);
        let age = if secs < 0.9 { ((secs - 0.44) / 0.4).max(0.0) } else { ((s.t / f64::from(run)) as f32 + noise(k + 9)).fract() };
        let [x, y] = fallen(s);
        let at = [x + 6.0 + (10.0 + 14.0 * noise(k + 3)) * age, y - 8.0 - (12.0 + 8.0 * noise(k + 5)) * age];
        let big = 1.5 * (1.0 - age);
        if big > 0.2 && age > 0.0 {
            shape = shape.fill_gradient(circle(at[0], at[1], big), flat(Color::srgb(0xffc46a)));
        }
    }
    shape
}

/// Under a field: the star falls from the field's end, along under the words, and burns at their start.
pub fn note([w, h]: [f32; 2], t: f64, secs: f32, mut shape: Shape) -> Shape {
    let k = fall(secs);
    let end = [w + 30.0, -40.0];
    let home = [9.0, h / 2.0];
    let c = |k: f32| wave(t, 1.3, k) * 0.7;
    // The glass, its ends on the slant, opens from the right behind the star.
    let left = (w + 12.0) * (1.0 - k) - 9.0;
    let plate: Outline =
        vec![[left + 7.0 + c(0.0), -3.0], [w + 11.0 + c(1.0), -2.0 + c(2.0)], [w + 4.0 + c(3.0), h + 4.0], [left, h + 3.0 + c(4.0)]];
    if k > 0.05 {
        shape = shape
            .fill_gradient(moved(&plate, 2.0, 5.0), flat(Color::BLACK.alpha(0.4)))
            .fill_gradient(plate.clone(), flat(Color::srgb(GLASS).alpha(0.95)));
        shape = shape.stroke(vec![plate[0], plate[1], plate[2]], 1.4, Color::srgb(PALE_LEMON).alpha(0.9));
        for i in 0..12u32 {
            let r = |n: u32| noise(i * 11 + n + 400);
            let x = 8.0 + (w - 12.0) * r(1);
            if x > left + 8.0 {
                let shows = 0.4 + 0.3 * wave(t, 0.8 + r(3), 6.0 * r(4));
                shape = shape.fill_gradient(circle(x, 1.0 + (h - 3.0) * r(2), 0.5 + 0.5 * r(5)), flat(Color::srgb(0xbfd4ff).alpha(shows)));
            }
        }
        // Its fire, along the plate's foot.
        let from = (left + 4.0).max(home[0]);
        if w - from > 14.0 {
            shape = fire(&[[from, h + 2.2], [w + 3.0, h + 3.4]], t, 1.0, shape);
        }
    }
    let at = [end[0] + (home[0] - end[0]) * k, end[1] + (home[1] - end[1]) * (k * 1.25).min(1.0).powf(0.8)];
    let r = 11.0 * swell(0.44, 0.3, 0.32, secs);
    let turn = 5.0 * (1.0 - k) - 0.25 + 0.06 * wave(t, 1.1, 0.0);
    burning_star(shape, at, r, turn, -0.12 - 0.35 * (1.0 - k), t, true)
}
