//! Dark Hour's scenery (#12): a green moon over still water, with stars, thin clouds and black feathers on the wind, drawn on
//! the graphics chip from one number, how far through its loop it is. That number is the window's ([`Ui::turning`]): a
//! picture builds no view, and a window that isn't in front draws none.
//!
//! `scene.wgsl` lays a picture together from what's in `night.wgsl` and `moon.wgsl`. Each is worked out whole, and kept until
//! the next: what never changes in it is too little to be worth a picture of its own.
//!
//! The veil a list lies on is part of the picture: the shader dims the scene to one dark green ramp and holds it under a limit
//! ([`Shares::limit`]); by day it fades it to a pale one and holds it over that.
//!
//! Where nothing can run a shader (a machine without a graphics chip), the window is plain dark green.
//!
//! [`Shares::limit`]: super::shades::Shares::limit

use std::rc::Rc;
use std::sync::LazyLock;

use rune::{El, ShaderSpec, ShaderUniforms, el};

use super::palette::{self, Look, Palette};
use super::scenery::{LOOP, SHADING, behind, drawn, moment_at, size};
use kit::Ui;

/// Seconds from one picture to the next.
const PICTURE: f64 = 1.0 / 15.0;
/// How far through the loop a window's first picture is, and the still one: the picture that was approved.
const START: f32 = 20.0 / 512.0;

/// How many values the shader is given before the colors.
pub(super) const BEFORE: usize = 6;

static SHADER: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::new(source()));

fn source() -> String {
    let places = palette::places(Look::DarkHour, BEFORE);
    [SHADING, &places, include_str!("night.wgsl"), include_str!("moon.wgsl"), include_str!("scene.wgsl")].concat()
}

/// The scenery of the window keyed `key`, with the veil if a list lies on it.
pub fn dark_hour(ui: &Ui, key: &str, list: bool, pal: &Rc<Palette>) -> El {
    let (reduced, pal, size) = (ui.reduced_motion(), pal.clone(), size(ui));
    behind(ui.turning(&format!("{key}\u{0}dark hour"), el(), [LOOP, PICTURE], move |at, _| {
        let at = moment_at(START, reduced, at);
        let yes = |is| f32::from(u8::from(is));
        drawn(size, &SHADER, |part| {
            let all = ShaderUniforms::new().f32(at).f32(yes(list)).f32(pal.shares.limit).f32(yes(pal.light)).vec2(part);
            debug_assert_eq!(all.len(), BEFORE);
            pal.given(all)
        })
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_loop_in_the_shader_ends() {
        crate::style::tests::every_loop_ends(&source(), 9, 40);
    }

    #[test]
    fn the_shader_goes_round_in_the_same_time() {
        assert!(source().contains(&format!("const LOOP: f32 = {LOOP:.1};")));
    }
}
