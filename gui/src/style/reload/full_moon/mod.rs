//! Full Moon's scenery (#12): the moon seen from under water, drawn on the graphics chip from one number, how far through
//! its loop it is. That number is the window's ([`Ui::turning`]): a picture builds no view, and a window that isn't in
//! front draws none.
//!
//! `scene.wgsl` lays a picture together: the water and the moon (`water.wgsl`), the surface at the top (`surface.wgsl`),
//! then what floats in it (`afloat.wgsl`), in the colors it's given. Each is worked out whole, and kept until
//! the next.
//!
//! The waves and the surface's patches cost a pixel the most, and change slowly from left to right: `helper.wgsl` works them
//! out in columns a few units apart, in a small picture drawn just before ([`helper`]), and says where something floats. The
//! scene reads the light on the water off that, and works out in full only what's on or near an edge (`water.wgsl`).
//!
//! Everything in it steps together, the moon's edge too. How often, and how lively the water is, is the person's
//! ([`Water`]). In Fast and Slow a step can be seen, which is wanted there: the water looks drawn rather than real.
//!
//! Under a list the water has dark tones of its own, below a waterline just under the toolbar, and none is brighter than
//! a limit ([`Shares::limit`]); by day they're pale, and none is darker.
//!
//! Where nothing can run a shader (a machine without a graphics chip, and a window's first pictures on Windows and
//! Linux), the window is plain dark blue.
//!
//! [`Shares::limit`]: super::shades::Shares::limit

mod afloat;

use std::rc::Rc;
use std::sync::LazyLock;

use rune::{El, ShaderSpec, ShaderUniforms};

use super::palette::{self, Look, Palette};
use super::scenery::{LOOP, SHADING, behind, drawn, helper, size, squares, turning, unit};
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

/// How many columns the helper's picture has first, a pixel each, and how many units of the scene they're for: from where
/// the waves begin to the window's right edge (`water.wgsl` has both, the second as REACH less MOON's place across).
const COLUMNS: f32 = 256.0;
const WAVES: f32 = 752.0;

/// How many points of the helper's picture are for columns, in a window of `size` points: the first, and as many again and
/// more for a window wider than the waves (`water.wgsl`), and a point over, so that it's wide enough whichever way a part of a
/// column is rounded. A point for each column: room for them all where a point is a pixel, and spare where it's more. Where
/// it's less, or the window is narrower than all that, the helper's shader leaves its picture empty and the scene does without.
fn columns(size: [f32; 2]) -> f32 {
    let wide = size[0] / unit(size);
    2.0 * COLUMNS + ((wide - WAVES).max(0.0) * COLUMNS / WAVES).ceil() + 1.0
}

pub(super) static SHADER: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::new(source(include_str!("scene.wgsl"))));
/// It has the waves and the surface's patches in columns, and where something floats ([`helper`]).
pub(super) static HELPER: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::new(source(include_str!("helper.wgsl"))));

/// A shader of the scenery's: all that's in it, and `last`, which draws.
fn source(last: &str) -> String {
    [
        SHADING,
        &afloat::places(BEFORE - afloat::COUNT),
        &palette::places(Look::FullMoon, BEFORE),
        // The helper has no colors: where they'd begin it's given the window's size.
        &format!("const HELPED: u32 = {BEFORE}u;\n"),
        include_str!("water.wgsl"),
        include_str!("surface.wgsl"),
        include_str!("afloat.wgsl"),
        last,
    ]
    .concat()
}

/// The scenery of the window keyed `key`, with its dark tones if a list lies on it.
pub fn full_moon(ui: &Ui, key: &str, list: bool, pal: &Rc<Palette>, water: Water) -> El {
    let (pal, size) = (pal.clone(), size(ui));
    let shaders = ui.shaders();
    // The still picture is the same whatever the water does when it moves.
    let quick = water == Water::Fast && !ui.reduced_motion();
    behind(turning(ui, &format!("{key}\u{0}full moon"), [LOOP, water.picture()], START, move |moments| {
        let yes = |is| f32::from(u8::from(is));
        let values = |at: f32, part| {
            let all = ShaderUniforms::new().f32(at).f32(yes(list)).f32(pal.shares.limit).f32(yes(quick)).f32(yes(pal.light));
            let all = afloat::at(at, size).fold(all.vec2(part), ShaderUniforms::f32);
            debug_assert_eq!(all.len(), BEFORE);
            all
        };
        drawn(
            size,
            moments,
            shaders,
            &SHADER,
            |at, part| pal.given(values(at, part)),
            |at, top, strip| {
                let columns = [squares(strip[0]) + columns(size), strip[1]];
                helper(shaders, columns, &HELPER, values(at, [top, size[1]]).vec2(size))
            },
        )
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rune_takes_the_shaders() {
        for last in [include_str!("scene.wgsl"), include_str!("helper.wgsl")] {
            crate::style::tests::rune_takes(&source(last));
        }
    }

    #[test]
    fn no_name_is_given_twice_in_the_shaders() {
        for last in [include_str!("scene.wgsl"), include_str!("helper.wgsl")] {
            crate::style::tests::no_name_is_given_twice(&source(last));
        }
    }

    #[test]
    fn every_loop_in_the_shaders_ends() {
        for last in [include_str!("scene.wgsl"), include_str!("helper.wgsl")] {
            crate::style::tests::every_loop_ends(&source(last), 4, 40);
        }
    }

    /// Windows' compiler goes through a function again for every place that calls it, at every start: called from two places
    /// each, these made Full Moon's shaders take half as long again.
    #[test]
    fn what_costs_the_most_to_compile_is_called_from_one_place() {
        for last in [include_str!("scene.wgsl"), include_str!("helper.wgsl")] {
            let shader = source(last);
            let code: String = shader.lines().filter_map(|l| l.split("//").next()).collect();
            for name in ["waves", "patches", "train_at"] {
                let named = code.matches(&format!(" {name}(")).count();
                assert_eq!(named, 2, "{name}, where it's given and where it's called");
            }
        }
    }

    #[test]
    fn the_helper_is_laid_out_as_its_shaders_read_it() {
        let shader = source("");
        assert!(shader.contains(&format!("const COLUMNS: f32 = {COLUMNS:.1};")));
        assert!(shader.contains("const REACH: f32 = 560.0;") && shader.contains("const MOON: vec3<f32> = vec3<f32>(-192.0, "));
        assert_eq!(WAVES, 560.0 + 192.0);
    }

    /// The helper's shader counts its columns in pixels, as `water.wgsl` has it: those for the waves, those left of them in
    /// a window wider than they are, and one over. A picture cut short of them would put stripes across the water.
    #[test]
    fn the_helper_has_room_for_its_columns_wherever_a_point_is_a_pixel_at_least() {
        let pitch = WAVES / (COLUMNS - 4.0);
        for size in [[640.0, 320.0], [960.0, 600.0], [1013.0, 707.0], [1728.0, 1080.0], [3000.0, 700.0]] {
            let wide = size[0] / unit(size);
            let read = 2.0 * COLUMNS + ((wide - WAVES) / pitch).ceil().max(0.0) + 1.0;
            for scale in [1.0, 1.1, 1.25, 1.5, 2.0, 2.2, 3.0, 4.0] {
                assert!((columns(size) * scale).floor() >= read, "{size:?} at {scale}");
            }
        }
    }
}
