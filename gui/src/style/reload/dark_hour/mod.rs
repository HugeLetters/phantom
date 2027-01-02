//! Dark Hour's scenery (#12): a green moon over still water, with stars, thin clouds and black feathers on the wind, drawn on
//! the graphics chip from one number, how far through its loop it is. That number is the window's ([`Ui::turning`]): a
//! picture builds no view, and a window that isn't in front draws none.
//!
//! `scene.wgsl` lays a picture together from what's in `night.wgsl` and `moon.wgsl`. Each is worked out whole, and kept until
//! the next: what never changes in it is too little to be worth a picture of its own. Feathers, flakes and stars are in few
//! places and cost a pixel much to look for: `helper.wgsl` finds where they may be, once for each square of pixels, in a small
//! picture drawn just before ([`helper`]), and a pixel looks only for those its square may have.
//!
//! The veil a list lies on is part of the picture: the shader dims the scene to one dark green ramp and holds it under a limit
//! ([`Shares::limit`]); by day it fades it to a pale one and holds it over that.
//!
//! Where nothing can run a shader (a machine without a graphics chip, and a window's first pictures on Windows and
//! Linux), the window is plain dark green.
//!
//! [`Shares::limit`]: super::shades::Shares::limit

use std::rc::Rc;
use std::sync::LazyLock;

use rune::{El, ShaderSpec, ShaderUniforms};

use super::palette::{self, Look, Palette};
use super::scenery::{LOOP, SHADING, behind, drawn, helper, size, squares, turning};
use kit::Ui;

/// Seconds from one picture to the next.
const PICTURE: f64 = 1.0 / 15.0;
/// How far through the loop a window's first picture is, and the still one: the picture that was approved.
const START: f32 = 20.0 / 512.0;

/// How many values the shader is given before the colors.
pub(super) const BEFORE: usize = 6;

pub(super) static SHADER: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::new(source(include_str!("scene.wgsl"))));
/// It says where feathers, flakes and stars may be ([`helper`]).
pub(super) static HELPER: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::new(source(include_str!("helper.wgsl"))));

/// A shader of the scenery's: all that's in it, and `last`, which draws.
fn source(last: &str) -> String {
    let places = palette::places(Look::DarkHour, BEFORE);
    [SHADING, &places, include_str!("night.wgsl"), include_str!("moon.wgsl"), last].concat()
}

/// The scenery of the window keyed `key`, with the veil if a list lies on it.
pub fn dark_hour(ui: &Ui, key: &str, list: bool, pal: &Rc<Palette>) -> El {
    let (pal, size) = (pal.clone(), size(ui));
    let shaders = ui.shaders();
    behind(turning(ui, &format!("{key}\u{0}dark hour"), [LOOP, PICTURE], START, move |at| {
        let at = at.get();
        let yes = |is| f32::from(u8::from(is));
        let values = |part| {
            let all = ShaderUniforms::new().f32(at).f32(yes(list)).f32(pal.shares.limit).f32(yes(pal.light)).vec2(part);
            debug_assert_eq!(all.len(), BEFORE);
            pal.given(all)
        };
        drawn(size, shaders, &SHADER, values, |top, strip| {
            Some(helper(shaders, strip.map(squares), &HELPER, ShaderUniforms::new().f32(at).f32(top).vec2(size)))
        })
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
            crate::style::tests::every_loop_ends(&source(last), 15, 40);
        }
    }

    #[test]
    fn the_shader_goes_round_in_the_same_time() {
        assert!(source("").contains(&format!("const LOOP: f32 = {LOOP:.1};")));
    }
}
