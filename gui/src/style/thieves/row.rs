//! The Phantom Thieves' torrent row ([SPEC: List](../../../../design/persona5/SPEC.md#list)),
//! drawn round the row's cells from amounts that spring toward what the row is doing ([ADR 0010]),
//! kept as its local state:
//! - **at rest:** the row steps right of the one above, at random (0–7 points);
//! - **hovered** (a press counts): a red shard points at the row, a red zigzag runs under it, and
//!   it steps in 8 points, all fading with the hover;
//! - **selected:** a red band, cut fresh each selection, with a wedge at the list's left edge,
//!   slams in from the left with an overshoot over a living cyan sliver under its right part, and
//!   tilts a little; deselected, it draws back to the left, the sliver with it;
//! - **focused** (the list's cursor; the spec has none): a cyan shard points at it, the hover's
//!   red one over it.
//!
//! The cells stay where the list put them, so the row takes the pointer at its place whatever it
//! draws ([ADR 0016]): the step and the nudge are padding inside them, the band and the shards
//! are drawn behind them and take no pointer, and the tilt turns only the drawing.
//!
//! [ADR 0010]: ../../../../docs/adr/0010-component-state-as-eased-amounts.md
//! [ADR 0016]: ../../../../docs/adr/0016-styles-build-input-blocks.md

use rune::{Color, El, Shape, canvas, el};

use super::shapes::{activation_seed, blade, key_seed, living, moved, noise, tilt};
use crate::ui::{RowData, RowWiring, Spring, Ui};

/// The spec's springs: hover, selecting with an overshoot (the slam), deselecting quickly.
const HOVER: Spring = Spring { omega: 22.0, zeta: 1.0 };
const SELECT: Spring = Spring { omega: 20.0, zeta: 0.55 };
const DESELECT: Spring = Spring { omega: 30.0, zeta: 1.0 };
/// Focus comes and goes as the hover does.
const FOCUS: Spring = HOVER;
/// What the sketch moves the step, the nudge and the tilt on, after the amounts: a short spring
/// with a bounce (`Spring::new(0.28, 0.45)` in Rune's terms).
const KICK: Spring = Spring { omega: std::f32::consts::TAU / 0.28, zeta: 0.55 };

/// How far a hovered row steps in.
const NUDGE: f32 = 8.0;
/// How far the steps go: five levels from 0 to this.
const STEP: f32 = 7.0;

fn hex(s: &str) -> Color {
    rune::color::hex(s).expect("a hex color")
}
fn red() -> Color {
    hex("#e60012")
}
fn cyan() -> Color {
    hex("#3fe0f0")
}

/// How many times the row was selected, and hovered, and whether it was last frame: each one
/// lands its shape afresh, and a count repeats it.
#[derive(Default)]
struct Activations {
    selections: u32,
    selected: bool,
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

/// The row's slot ([`crate::ui::blocks::Row`]).
pub fn row(ui: &Ui, r: &RowData, cells: El, _: &RowWiring) -> El {
    let f = r.flags;
    let (w, h) = r.size;
    let key = r.key;
    let (band_seed, hover_seed) = {
        let memory = ui.local::<Activations>(&format!("{key}\u{0}thieves-row"));
        let mut m = memory.borrow_mut();
        if f.selected && !m.selected {
            m.selections += 1;
        }
        if f.hovered && !m.hovered {
            m.hovers += 1;
        }
        (m.selected, m.hovered) = (f.selected, f.hovered);
        (activation_seed(&format!("{key}/band"), m.selections), activation_seed(&format!("{key}/hover"), m.hovers))
    };
    let ha = ui.spring(key, "hovered", f32::from(u8::from(f.hovered)), HOVER).clamp(0.0, 1.2);
    let sa = ui.spring(key, "selected", f32::from(u8::from(f.selected)), if f.selected { SELECT } else { DESELECT });
    let foc = ui.spring(key, "focused", f32::from(u8::from(f.focused)), FOCUS).clamp(0.0, 1.0);
    let come = ha.min(1.0);
    let sk = sa.clamp(0.0, 1.0);

    let mut drawn = Shape::new();
    if sa > 0.001 {
        // The band: its wedge's point on the list's left edge, its right end past the row's, cut
        // fresh each selection; it stretches in from the wedge's point as `sa` goes, past 1 on the
        // slam, and back.
        let lean = 4.0 + 6.0 * noise(band_seed);
        let band = [[0.0, h / 2.0 + 2.0], [16.0 + lean, 2.0], [w + 10.0 + lean, 0.0], [w + 4.0 - lean, h - 3.0], [14.0 - lean, h - 1.0]];
        let band: Vec<[f32; 2]> = band.into_iter().map(|p| [p[0] * sa, p[1]]).collect();
        // Under its right part, a cyan sliver that never rests, stretched with it from the same
        // point, so it comes and goes with it.
        let t = ui.clock();
        let sliver: Vec<[f32; 2]> =
            living(w * 0.4, h - 10.0, 4.0, t, band_seed).into_iter().map(|p| [(w * 0.6 + p[0]) * sa, p[1] + 5.0]).collect();
        drawn = drawn.fill(sliver, cyan()).fill(band, red());
    }
    // The list's cursor: a cyan shard pointing at the row, under the hover's red one.
    if foc > 0.001 {
        let shard = blade(10.0, h - 16.0, 4.0, key_seed(key));
        drawn = drawn.fill(moved(&shard, 2.0, 8.0), cyan().alpha(foc));
    }
    if come > 0.001 && !f.selected {
        // A red shard points at the row, and a zigzag runs under it, fading with the hover.
        let shard = blade(10.0, h - 16.0, 4.0, hover_seed);
        drawn = drawn.fill(moved(&shard, 2.0, 8.0), red().alpha(come));
        let zig: Vec<[f32; 2]> = (0..=(w / 8.0) as usize).map(|k| [k as f32 * 8.0, h - 4.0 + if k % 2 == 0 { 0.0 } else { 3.0 }]).collect();
        drawn = drawn.stroke(zig, 2.2, red().alpha(come));
    }

    // The row steps right as the game's lists do, and in on the hover; the band tilts it a little.
    // Each follows its amount on a kick, as the sketch's offsets and turns do.
    let inset = ui.spring(key, "inset", step(r.index) + NUDGE * come * (1.0 - sk), KICK).max(0.0);
    let turn = ui.spring(key, "turn", tilt(band_seed, 0.004, 0.012) * sk, KICK);
    // Behind the cells, and never taking the pointer: the drawing, turned.
    let behind = el()
        .pin(Some(0.0), Some(0.0), None, None)
        .size(w, h)
        .rotate(turn)
        .instant_changes()
        .paint_order(-1)
        .inert()
        .child(canvas(drawn).size(w, h));
    // Phantom attaches the wiring to all of it: the cells, at the row's place.
    cells.pl(inset).instant_changes().child(behind)
}
