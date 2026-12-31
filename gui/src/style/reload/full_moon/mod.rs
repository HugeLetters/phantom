//! Full Moon's scenery (#12): the moon seen from under water, drawn on the graphics chip from one number, how far through
//! its loop it is. That number is the window's ([`Ui::turning`]): a picture builds no view, and a window that isn't in
//! front draws none.
//!
//! `scene.wgsl` lays a picture together: the water and the moon (`water.wgsl`), the surface at the top (`surface.wgsl`),
//! then what floats in it (`afloat.wgsl`), in the colors it's given. Each is worked out whole, and kept until
//! the next.
//!
//! Everything in it steps together, the moon's edge too. How often, and how lively the water is, is the person's
//! ([`Water`]). In Fast and Slow a step can be seen, which is wanted there: the water looks drawn rather than real.
//!
//! Under a list the water has dark tones of its own, below a waterline just under the toolbar, and none is brighter than
//! a limit ([`Shares::limit`]); by day they're pale, and none is darker.
//!
//! Where nothing can run a shader (a machine without a graphics chip), the window is plain dark blue.
//!
//! [`Shares::limit`]: super::shades::Shares::limit

mod afloat;

use std::rc::Rc;
use std::sync::LazyLock;

use rune::{El, ShaderSpec, ShaderUniforms};

use super::palette::{self, Look, Palette};
use super::scenery::{LOOP, SHADING, behind, drawn, moment_at, size, turning};
use kit::Ui;

/// How far through the loop a window's first picture is, and the still one: the picture that was approved.
const START: f32 = 60.0 / 512.0;

/// How the water moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Water {
    /// As calm as [`Water::Slow`], with many small steps in place of few.
    #[default]
    Smooth,
    /// Lively, in steps that can be seen.
    Fast,
    /// Calm, in steps that can be seen.
    Slow,
}

impl Water {
    /// Seconds from one picture to the next.
    fn picture(self) -> f64 {
        match self {
            Water::Smooth => 1.0 / 20.0,
            Water::Fast | Water::Slow => 3.0 / 20.0,
        }
    }
}

/// How many values the shader is given before the colors.
pub(super) const BEFORE: usize = 7 + afloat::COUNT;

static SHADER: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::new(source()));

fn source() -> String {
    [
        SHADING,
        &afloat::places(BEFORE - afloat::COUNT),
        &palette::places(Look::FullMoon, BEFORE),
        include_str!("water.wgsl"),
        include_str!("surface.wgsl"),
        include_str!("afloat.wgsl"),
        include_str!("scene.wgsl"),
    ]
    .concat()
}

/// The scenery of the window keyed `key`, with its dark tones if a list lies on it.
pub fn full_moon(ui: &Ui, key: &str, list: bool, pal: &Rc<Palette>, water: Water) -> El {
    let (reduced, pal, size) = (ui.reduced_motion(), pal.clone(), size(ui));
    // The still picture is the same whatever the water does when it moves.
    let quick = water == Water::Fast && !reduced;
    behind(turning(ui, &format!("{key}\u{0}full moon"), [LOOP, water.picture()], move |at| {
        let at = moment_at(START, reduced, at);
        let yes = |is| f32::from(u8::from(is));
        let values = |part| {
            let all = ShaderUniforms::new().f32(at).f32(yes(list)).f32(pal.shares.limit).f32(yes(quick)).f32(yes(pal.light));
            let all = afloat::at(at, size).fold(all.vec2(part), ShaderUniforms::f32);
            debug_assert_eq!(all.len(), BEFORE);
            pal.given(all)
        };
        drawn(size, &SHADER, values, |_, _| None)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_loop_in_the_shader_ends() {
        crate::style::tests::every_loop_ends(&source(), 2, 40);
    }
}
