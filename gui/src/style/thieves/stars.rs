//! The stars on the poster's black shard ([SPEC: Ground and window](../../../../design/persona5/SPEC.md#ground-and-window)),
//! after the game's menu. `stars.wgsl` draws them on the graphics chip from one number, how far through its
//! cycle each star's outlines have travelled, out from its middle or in to it. That number is the window's
//! ([`Ui::turning`]): a frame of theirs builds no view, and a window that isn't in front draws none.
//!
//! Where nothing can run a shader (a machine without a graphics chip), the shard is plain black.

use std::sync::LazyLock;

use rune::{El, ElementShader, ShaderSpec, ShaderUniforms, el};

use super::backdrop::behind;
use super::palette::{bare_shard, star_lines};
use crate::ui::Ui;

/// Seconds for a star's outlines to travel as far as from one to the next: twice the game's 178 frames (the
/// user, 2026-12-25: half its speed).
const CYCLE: f64 = 2.0 * 178.0 / 60.0;
/// Seconds from one picture to the next (the user, 2026-12-25).
const PICTURE: f64 = 1.0 / 15.0;

/// Each cell's brightness times two, plus one where the outlines travel in, repeated every twelve cells: spread
/// so that next to no neighbours share a brightness, and the two ways don't clump.
const SPREAD: [&[u8; 12]; 12] = [
    b"121530704725",
    b"646074372512",
    b"531430605126",
    b"063075372413",
    b"525652604726",
    b"712061471412",
    b"025753614275",
    b"502061431407",
    b"437535616372",
    b"742063434041",
    b"421751616373",
    b"752063430506",
];

static SHADER: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::new(include_str!("stars.wgsl")));

/// The stars of the window keyed `key`, on black: `edge` is where the off-white shard ends at the window's top
/// and at its foot, in its widths from the left.
pub(super) fn stars(ui: &Ui, key: &str, edge: [f32; 2]) -> El {
    let [top, foot] = edge.map(|x| 1.0 - x);
    let wide = top.max(foot);
    let all = ShaderUniforms::new();
    // Under Reduce Motion, the still picture: every star solid in the middle.
    let all = if ui.reduced_motion() { all.f32(-1.0) } else { all.live_f32(&ui.turning(&format!("{key}\u{0}stars"), CYCLE, PICTURE)) };
    let mut all = all.vec2([top / wide, foot / wide]);
    for c in star_lines().into_iter().flatten() {
        all = all.f32(f32::from(c) / 255.0);
    }
    let cells: Vec<u32> = SPREAD.iter().flat_map(|row| row.iter().map(|c| u32::from(c - b'0'))).collect();
    for eight in cells.chunks(8) {
        all = all.f32(eight.iter().rev().fold(0, |v, c| v << 3 | c) as f32);
    }
    let field = el().w_frac(wide).pin(None, Some(0.0), Some(0.0), Some(0.0)).fill(bare_shard());
    behind(field.shader(ElementShader::new(&*SHADER).uniforms(all)))
}
