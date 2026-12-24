//! The Phantom Thieves' Highlight ([SPEC: List](../../../../design/persona5/SPEC.md#list), and the
//! menu's and the tabs' designs on the desk), one design in all four shapes, drawn round the
//! content from amounts that spring toward what it's doing ([ADR 0010]), kept as its local state:
//! - **chosen** (selected, the palette's highlighted item, the segment picked): the red band, cut
//!   fresh each time, slams in from the left with an overshoot and draws back to the left. On a row
//!   and an item it has a wedge at the left edge and a living cyan sliver under its right part,
//!   and tilts a little; on a tab or a segment it's a slanted slab, wiped in from its left end and
//!   out to it (the user, `fc196a2b`: a wipe, not a slide);
//! - **hovered** and not chosen: on a row or an item, a red shard points at it and a red zigzag
//!   runs under it (a list's row steps in 8 points too); on a tab or a segment, a short red zigzag
//!   under the label. The zigzag is the quiet button's ([`Zigzag`]). A press shows nothing of its
//!   own: it stays a hover (desk b78475dc: not every state needs telling);
//! - **focused** (the list's cursor, or the keyboard focus): on a row or an item, a cyan shard
//!   points at it (the user, `61155e8c`); on a tab or a segment, a cyan sliver runs along its foot
//!   (the user chose it for tabs, `4db16bef`; segments have it until the user says whether they
//!   need a mark at all);
//! - **in use**: the cyan sliver alone, still, under its right part;
//! - **off**: no hover.
//!
//! The rows of a list that selects several also step right at random (0–7 points), as the game's
//! lists do: the whole row, its figures too, so its right end gives up the room it steps.
//!
//! Where its list gives it room past its edges, a row's or an item's drawing reaches into it, as the
//! design has it (SPEC: "a wedge past the list's left edge"; the user, `61155e8c`: it may overflow):
//! the band's wedge, its right end and the shards ([`HighlightData::room`]). In a table the room is
//! the row's own ([`HighlightData::bleed`]: the torrent list and the Files list); elsewhere it's
//! outside the box (the palette and the folder browser). Where the list
//! gives none, the list's edges would cut them flat (the user, `131fadb7`: it mustn't look
//! clipped), so they stay inside, but for the slam's overshoot.
//!
//! The content stays where the screen put it, so it takes the pointer at its place whatever is
//! drawn ([ADR 0016]): the step and the nudge are padding inside it, the drawing sits behind it
//! and takes no pointer, and the tilt turns only the drawing.
//!
//! [ADR 0010]: ../../../../docs/adr/0010-component-state-as-eased-amounts.md
//! [ADR 0016]: ../../../../docs/adr/0016-styles-build-input-blocks.md

use rune::{El, Shape as Drawing, canvas_with, el};

use super::palette::{cyan, red};
use super::progress::{Wipe, chosen_look, wipe_key};
use super::shapes::{Zigzag, activation_seed, blade, clip_convex, key_seed, living, moved, noise, tilt};
use crate::ui::{HighlightData, HighlightWiring, Shape, Spring, Ui};

/// The spec's springs: hover, selecting with an overshoot (the slam), deselecting quickly.
const HOVER: Spring = Spring { omega: 22.0, zeta: 1.0 };
const SELECT: Spring = Spring { omega: 20.0, zeta: 0.55 };
const DESELECT: Spring = Spring { omega: 30.0, zeta: 1.0 };
/// Focus and use come and go as the hover does.
const FOCUS: Spring = HOVER;
/// What the sketch moves the step, the nudge and the tilt on, after the amounts: a short spring
/// with a bounce (`Spring::new(0.28, 0.45)` in Rune's terms).
const KICK: Spring = Spring { omega: std::f32::consts::TAU / 0.28, zeta: 0.55 };

/// How far a hovered row steps in.
const NUDGE: f32 = 8.0;
/// How far the steps go: five levels from 0 to this.
const STEP: f32 = 7.0;
/// With no room past the list's edges: how far inside the row's left edge the band's wedge has
/// its point, and how far inside its right edge the band and its sliver end at rest.
const WEDGE: f32 = 4.0;
const EDGE: f32 = 2.0;
/// How far a tab's slab reaches past its label, each side.
pub(super) const TAB_REACH: f32 = 8.0;

/// How many times it was chosen, and hovered, and whether it was last frame: each one lands its
/// shape afresh, and a count repeats it.
#[derive(Default)]
struct Activations {
    choices: u32,
    chosen: bool,
    hovers: u32,
    hovered: bool,
}

/// How far row `i` steps right: one of five levels, never the level of the row above or one next
/// to it, as the sketch steps them.
fn step(i: usize) -> f32 {
    let levels = 5u32;
    let mut prev = noise(11) as u32 % levels;
    for k in 1..=i {
        let r = (noise(1000 + k as u32) * levels as f32) as u32 % levels;
        prev = if r.abs_diff(prev) <= 1 { (prev + 2 + r % 2) % levels } else { r };
    }
    prev as f32 * STEP / (levels - 1) as f32
}

/// Where each part of the drawing is now, 0–1 (the band past 1 on its slam), and what cuts it.
#[derive(Clone, Copy)]
struct Amounts {
    shape: Shape,
    /// The band (or the slab): chosen.
    band: f32,
    /// The shard and the zigzag: hovered and not chosen.
    hover: f32,
    focus: f32,
    in_use: f32,
    band_seed: u32,
    hover_seed: u32,
    focus_seed: u32,
    /// The room past the box's left and right edges that its list gives it ([`HighlightData::bleed`]
    /// and [`HighlightData::room`]).
    room: f32,
    /// The window's clock, for the sliver whose corners never rest; `None` while it doesn't show.
    t: Option<f32>,
}

/// The drawing behind the content, in a box `w` × `h`.
fn draw(a: Amounts, w: f32, h: f32) -> Drawing {
    let mut d = Drawing::new();
    match a.shape {
        Shape::Row | Shape::Item => {
            if a.band > 0.001 {
                // The band: its wedge's point at the left, its right end slanted back, cut fresh
                // each time; it stretches in from the wedge's point as `band` goes, past 1 on the
                // slam, and back. Under its right part, a cyan sliver that never rests, stretched
                // with it from the same point, so it comes and goes with it. Both reach into the room
                // past the list's edges, and the slam's overshoot ends where the room does.
                let (k, out) = (a.band, a.room);
                let room = [[-out, -h], [w - 1.0 + out, -h], [w - 1.0 + out, 2.0 * h], [-out, 2.0 * h]];
                let band = band(w, h, a.band_seed, out);
                let from = band[0][0];
                let stretch = |p: [f32; 2]| [from + (p[0] - from) * k, p[1]];
                let band: Vec<[f32; 2]> = band.into_iter().map(stretch).collect();
                let sliver: Vec<[f32; 2]> = sliver(w, h, a.t.unwrap_or(0.0), a.band_seed, out).into_iter().map(stretch).collect();
                d = d.fill(clip_convex(&sliver, &room), cyan()).fill(clip_convex(&band, &room), red());
            } else if a.in_use > 0.001 {
                // In use: the sliver alone, still, a thin strip along its right part's foot, as a
                // tab's: a tall row (the App icon list's) would make the band's sliver a block.
                let sliver = living(w * 0.35, 5.0, 1.5, 0.0, a.band_seed);
                d = d.fill(moved(&sliver, w * 0.62, h - 7.0), cyan().alpha(a.in_use));
            }
            // The cursor: a cyan shard pointing at it, under the hover's red one.
            if a.focus > 0.001 {
                d = d.fill(shard(h, a.focus_seed, a.room), cyan().alpha(a.focus));
            }
            if a.hover > 0.001 {
                // A red shard points at the row or the item, and a zigzag runs under it, fading with
                // the hover.
                d = d.fill(shard(h, a.hover_seed, a.room), red().alpha(a.hover));
                d = Zigzag { x0: 0.0, x1: w, y: h - 4.0, pitch: 8.0, amp: 3.0 }.draw(d, 2.2, red().alpha(a.hover));
            }
        }
        Shape::Tab | Shape::Segment => {
            // The box reaches past the label by `TAB_REACH` on a tab: the slab covers it, the
            // zigzag stays under the label.
            let (x0, x1) = if a.shape == Shape::Tab { (TAB_REACH, w - TAB_REACH) } else { (4.0, w - 4.0) };
            let lean = 2.4 + 3.2 * noise(a.band_seed);
            if a.band > 0.001 {
                // A red slanted slab, cut fresh each time, wiped in from its left end and out to it.
                d = d.fill(slab(w, h, lean, a.band), red());
            } else if a.in_use > 0.001 {
                let sliver = living((x1 - x0) * 0.35, 5.0, 1.5, 0.0, a.band_seed);
                d = d.fill(moved(&sliver, x0 + (x1 - x0) * 0.65, h - 6.0), cyan().alpha(a.in_use));
            }
            if a.hover > 0.001 {
                // A short red zigzag under the label.
                d = Zigzag { x0, x1, y: h - 6.0, pitch: 6.0, amp: 2.5 }.draw(d, 2.0, red().alpha(a.hover));
            }
            // The keyboard focus: a thin cyan sliver along the foot, from a little past its left
            // end to short of its right, thinning to the right.
            if a.focus > 0.001 {
                d = d.fill(foot(w, h), cyan().alpha(a.focus));
            }
        }
    }
    d
}

/// How much the sides of a row's or an item's band lean, for `seed`.
fn band_lean(seed: u32) -> f32 {
    3.2 + 4.8 * noise(seed)
}

/// Where the band's nose (its left point) is knocked to for `seed`: up to 2 points in from its
/// leftmost place, and up to 2.5 points above or below the middle's line.
fn nose(seed: u32) -> [f32; 2] {
    [2.0 * noise(seed.wrapping_add(101)), 5.0 * noise(seed.wrapping_add(211)) - 2.5]
}

/// A row's or an item's band over the `w` × `h` box at full stretch, cut as `seed` has it (its
/// sides' lean and its nose), with `out` points of room past the box's left and right edges: its wedge's point, the leftmost
/// of its corners, at most 1.2 × `out` points left of [`WEDGE`] (past the left edge where there's
/// room, as the design has it), and its right end 0.8 × `out` right of [`EDGE`], slanted back by 6–11
/// points at its foot, so it still covers what sits at the row's right end (a folder row's ›),
/// which takes the band's ink. Both stay short of the room's end, so the band's small tilt keeps
/// them whole.
fn band(w: f32, h: f32, seed: u32, out: f32) -> [[f32; 2]; 5] {
    let (left, right) = (WEDGE - 1.2 * out, w - EDGE + 0.8 * out);
    let (lean, [dx, dy]) = (band_lean(seed), nose(seed));
    [
        [left + dx, h / 2.0 + 2.0 + dy],
        [left + 12.0 + lean, 2.0],
        [right, 0.0],
        [right - 3.0 - lean, h - 3.0],
        [left + 10.0 + 0.3 * lean, h - 1.0],
    ]
}

/// The band's cyan sliver under its right part at the time `t`, its corners never resting, at full
/// stretch: its rightmost reach (the living quad's: 1.8 + 1.2 times 4 points) as far right as the
/// band's top corner ([`band`]).
fn sliver(w: f32, h: f32, t: f32, seed: u32, out: f32) -> Vec<[f32; 2]> {
    let reach = 4.0;
    moved(&living(w * 0.4 - EDGE + 0.8 * out - 3.0 * reach, h - 10.0, reach, t, seed), w * 0.6, 5.0)
}

/// A shard pointing at a row from its left, `h` tall, with `out` points of room past the row's
/// left edge: its leftmost point 0.8 × `out` past the edge, or a point inside it with no room.
fn shard(h: f32, seed: u32, out: f32) -> Vec<[f32; 2]> {
    let shard = blade(10.0, h - 16.0, 3.2, seed);
    let left = shard.iter().map(|p| p[0]).fold(f32::MAX, f32::min);
    moved(&shard, 1.0 - 0.8 * out - left, 8.0)
}

/// A tab's or a segment's keyboard mark under the `w` × `h` box: a thin cyan sliver along its
/// foot, 4 points tall at its left end and 2 at its right, slanting up a little to the right.
fn foot(w: f32, h: f32) -> Vec<[f32; 2]> {
    vec![[-2.0, h + 0.5], [w - 6.0, h - 1.5], [w - 7.0, h + 2.5], [-3.0, h + 3.0]]
}

/// A tab's or a segment's slab over the `w` × `h` box, its sides leaning by `lean`, wiped in to
/// `k` (0–1, past 1 on the slam, which stretches it): the whole cut shown up to where the wipe is,
/// so however little shows, it keeps its shape and its sides never cross.
fn slab(w: f32, h: f32, lean: f32, k: f32) -> Vec<[f32; 2]> {
    let stretch = k.max(1.0);
    let cut: Vec<[f32; 2]> = [[6.0, 2.0], [w + 4.0 - lean, 0.0], [w - 4.0, h - 3.0], [-4.0 + lean * 0.2, h - 1.0]]
        .into_iter()
        .map(|p| [p[0] * stretch, p[1]])
        .collect();
    // From its leftmost point (-4 + lean / 5, lean at least 2.4) at 0 to past its rightmost (w + 1,
    // stretched on the slam) from 1.
    let edge = -4.0 + (w + 8.0) * k.max(0.0);
    clip_convex(&cut, &[[-8.0, -4.0], [edge, -4.0], [edge, h + 4.0], [-8.0, h + 4.0]])
}

/// Where the block is drawn over, clipped in strips a point tall to the band's slanted right edge as
/// it is in this very frame.
fn wiped(ui: &Ui, m: &mut Wipe, a: Amounts, side: f32) -> Option<El> {
    m.claimed = !ui.reduced_motion();
    m.covered = false;
    if !m.claimed || !m.live() || a.band <= 0.001 {
        return None;
    }
    let ([bx, by, bw, bh], [rx, ry, rw, rh]) = (m.block?, m.row?);
    // The block, in the row drawing's coordinates.
    let (x, y) = (bx - rx, by - ry);
    let b = band(rw, rh, a.band_seed, a.room);
    let stretch = |p: [f32; 2]| b[0][0] + (p[0] - b[0][0]) * a.band;
    let (top, foot) = (stretch(b[2]), stretch(b[3]));
    let edge = |at: f32| (top + (foot - top) * (at - b[2][1]) / (b[3][1] - b[2][1])).min(rw - 1.0 + a.room) - x;
    // Past the block and its sliver.
    let (wide, tall) = (bw + 8.0, bh + 2.0);
    // Pinned from the content's own box, which the drawing's starts `side` points into.
    let over = el().key("wipe").pin(Some(side + x), Some(y), None, None).size(wide, tall).inert().a11y_hidden();
    let strips = tall.ceil() as usize;
    if (0..=strips).all(|i| edge(y + i as f32 - 1.0) >= wide) {
        m.covered = true;
        return Some(over.child(chosen_look(ui, m.label.clone(), None).pin(Some(0.0), Some(0.0), None, None)));
    }
    let at = ui.clock();
    Some((0..strips).fold(over, |over, i| {
        let top = i as f32 - 1.0;
        let shown = edge(y + top + 0.5).clamp(0.0, wide);
        if shown <= 0.0 {
            return over;
        }
        let inner = chosen_look(ui, m.label.clone(), Some(at)).pin(Some(0.0), Some(-top), None, None);
        over.child(el().key(format!("strip{i}")).pin(Some(0.0), Some(top), None, None).size(shown, 1.0).clip_rounded(0.0).child(inner))
    }))
}

/// The Highlight's slot ([`crate::ui::blocks::Highlight`]).
pub fn highlight(ui: &Ui, h: &HighlightData, content: El, _: &HighlightWiring) -> El {
    let f = h.flags;
    let key = h.key;
    // What's chosen: the selected one. A segment whose group slides an indicator leaves its
    // selection to the indicator.
    let chosen = f.selected && !(h.slides && !h.indicator);
    let hovered = f.hovered && !chosen && !f.off && !h.indicator;
    let (band_seed, hover_seed) = {
        let memory = ui.local::<Activations>(&format!("{key}\u{0}thieves-highlight"));
        let mut m = memory.borrow_mut();
        if chosen && !m.chosen {
            m.choices += 1;
        }
        if hovered && !m.hovered {
            m.hovers += 1;
        }
        (m.chosen, m.hovered) = (chosen, hovered);
        (activation_seed(&format!("{key}/band"), m.choices), activation_seed(&format!("{key}/hover"), m.hovers))
    };
    let amount = |b: bool| f32::from(u8::from(b));
    let ha = ui.spring(key, "hovered", amount(hovered), HOVER).clamp(0.0, 1.0);
    let sa = ui.spring(key, "selected", amount(chosen), if chosen { SELECT } else { DESELECT });
    let foc = ui.spring(key, "focused", amount(f.focused && !h.indicator), FOCUS).clamp(0.0, 1.0);
    let used = ui.spring(key, "in use", amount(f.in_use && !chosen), FOCUS).clamp(0.0, 1.0);
    let sk = sa.clamp(0.0, 1.0);
    let sliver_moves = sa > 0.001 && matches!(h.shape, Shape::Row | Shape::Item);
    // A row in a list that gives it room past its edges: its content's first and last `bleed`
    // points are that room, and the drawing is about the box inside them.
    let side = if h.shape == Shape::Row { h.bleed.max(0.0) } else { 0.0 };
    // How far past that box it may draw: into the table's room, or into the room outside the box.
    let reach = if matches!(h.shape, Shape::Row | Shape::Item) { h.room.max(0.0) } else { 0.0 };
    let a = Amounts {
        shape: h.shape,
        band: sa,
        hover: ha,
        focus: foc,
        in_use: used,
        band_seed,
        hover_seed,
        focus_seed: key_seed(key),
        room: reach,
        t: sliver_moves.then(|| ui.clock() as f32),
    };

    // The number block's selected look, shown left of the band's right edge (a demo).
    let wipe = ui.local::<Wipe>(&wipe_key(key));
    let over = if h.shape == Shape::Row { wiped(ui, &mut wipe.borrow_mut(), a, side) } else { None };
    let content = match over {
        Some(over) => content.child(over),
        None => content,
    };

    // Behind the content, and never taking the pointer: the drawing, turned on a row or an item.
    let turn = match h.shape {
        Shape::Row | Shape::Item => ui.spring(key, "turn", tilt(band_seed, 0.0032, 0.0096) * sk, KICK),
        Shape::Tab | Shape::Segment => 0.0,
    };
    // On a tab, from a little under the bar's top: the tab is as tall as the bar.
    let top = if h.shape == Shape::Tab { 4.0 } else { 0.0 };
    let behind = el()
        .pin(Some(side), Some(top), Some(side), Some(0.0))
        .rotate(turn)
        .instant_changes()
        .paint_order(-1)
        .inert()
        .on_layout_any(move |r, _| wipe.borrow_mut().row = Some(r))
        .child(canvas_with(move |[w, h], _| draw(a, w, h)).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)));
    // The keyboard focus is the shard (a segment's and a tab's, the sliver), never Rune's ring.
    let content = if h.indicator { content } else { content.no_focus_ring() };
    match h.shape {
        Shape::Row => {
            // The rows of a list that selects several step right as the game's lists do, and in on
            // the hover. Each follows its amount on a kick, as the sketch's offsets and turns do.
            if h.several {
                // The whole row steps, its right end giving the room back (SPEC: "Rows: step right at
                // random per row"), so its figures step with its name.
                let inset = ui.spring(key, "inset", step(h.index) + NUDGE * ha * (1.0 - sk), KICK).max(0.0);
                content.pl(inset).pr((STEP + NUDGE - inset).max(0.0)).instant_changes().child(behind)
            } else {
                content.child(behind)
            }
        }
        Shape::Item => content.child(behind),
        // The indicator slides between the segments as Phantom's does.
        Shape::Segment if h.indicator => content.token_motion(ui.tokens().motion.control).child(behind),
        Shape::Segment => content.child(behind),
        // A tab's content is its label: the tab is the label over the bar's bottom, the drawing
        // reaching past it each side.
        Shape::Tab => rune::col().h_full().justify_end().pb(ui.spacing().tab_mark_gap + 2.0).px(TAB_REACH).child(behind).child(content),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Twice the polygon's signed area: its sign is its winding, which a cut turned inside out flips.
    fn area(pts: &[[f32; 2]]) -> f32 {
        (0..pts.len()).map(|i| pts[i][0] * pts[(i + 1) % pts.len()][1] - pts[(i + 1) % pts.len()][0] * pts[i][1]).sum()
    }

    /// The wedge's point is the band's leftmost corner, whatever its lean: inside the row where the
    /// list gives no room past its edge, so the edge never cuts it, and past the edge where it does,
    /// as the design has it.
    #[test]
    fn a_bands_wedge_points_left_from_inside_the_row_or_past_its_edge() {
        for seed in 0..64 {
            for out in [0.0, 12.0] {
                let b = band(600.0, 28.0, seed, out);
                assert!(b[1..].iter().all(|p| p[0] > b[0][0] + 1.0), "seed {seed}, room {out}: the point is the leftmost: {b:?}");
                if out == 0.0 {
                    assert!(b[0][0] > 0.0, "seed {seed}: with no room, the point is inside the row");
                } else {
                    assert!(b[0][0] < -out / 2.0, "seed {seed}, room {out}: the point is well past the edge: {b:?}");
                }
            }
        }
    }

    /// What a row draws ends inside the room its list gives it past its edges, so no edge cuts it
    /// flat (the user, `fc196a2b`), and with room it reaches past them (`61155e8c`: it may
    /// overflow): the band's ends, its sliver whatever the time, and the shards' left points.
    #[test]
    fn a_rows_band_sliver_and_shards_stay_inside_the_room_they_have() {
        let (w, h) = (600.0, 28.0);
        for out in [0.0, 12.0] {
            for seed in 0..64 {
                let at = format!("room {out}, seed {seed}");
                let b = band(w, h, seed, out);
                let right = b.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
                assert!(right <= w + out - EDGE + 1e-3, "{at}: the band reaches {right}");
                assert!(b[0][0] >= -out + 1.0, "{at}: the wedge reaches {}", b[0][0]);
                if out > 0.0 {
                    assert!(right > w, "{at}: the band's right end reaches past the edge: {right}");
                }
                for t in [0.0, 0.3, 1.1, 2.7, 9.4] {
                    let right = sliver(w, h, t, seed, out).iter().map(|p| p[0]).fold(f32::MIN, f32::max);
                    assert!(right <= w - EDGE + 0.8 * out + 1e-3, "{at}, t {t}: the sliver reaches {right}");
                }
                let left = shard(h, seed, out).iter().map(|p| p[0]).fold(f32::MAX, f32::min);
                assert!((left - (1.0 - 0.8 * out)).abs() < 1e-3, "{at}: the shard reaches {left}");
            }
        }
    }

    /// The glitch the user saw on Info: the slab drawing back ran past its tab's left edge, turned
    /// inside out, as its corners' offsets didn't shrink with it.
    #[test]
    fn a_slab_wiping_in_or_out_keeps_its_shape_and_never_turns_inside_out() {
        let (w, h) = (56.0, 24.0);
        for lean in [2.4, 4.0, 5.6] {
            let whole = slab(w, h, lean, 1.0);
            assert_eq!(slab(w, h, lean, 1.2).len(), 4, "lean {lean}: the slam stretches it, whole");
            for i in 0..=120 {
                let k = i as f32 / 100.0;
                let shown = slab(w, h, lean, k);
                if shown.len() < 3 {
                    continue;
                }
                assert!(area(&shown) * area(&whole) > 0.0, "lean {lean}, k {k}: turned inside out: {shown:?}");
                let left = shown.iter().map(|p| p[0]).fold(f32::MAX, f32::min);
                let right = shown.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
                assert!(left >= -4.0 * k.max(1.0), "lean {lean}, k {k}: past the tab's left edge at {left}");
                assert!(right <= -4.0 + (w + 8.0) * k + 1e-3, "lean {lean}, k {k}: ahead of the wipe at {right}");
            }
            assert!(slab(w, h, lean, 0.0).len() < 3, "lean {lean}: nothing at 0");
        }
    }
}
