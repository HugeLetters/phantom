//! The tokens of a look: every color of the kit's worked out from the look's few, and the faces.

use rune::oklch;
use rune_kit::Kit;

use super::palette::Palette;
use super::{float, fonts};
use kit::style::oklab::{self, ink_over, lerp_oklab};

/// What the kit's shades are of a look's, by night and by day: the parent's own, for its dark tone and its light one.
struct Factors {
    /// How much of the text's ink each of these is: what's under the pointer, pressed, a track, and what's off.
    hover: f32,
    pressed: f32,
    track: f32,
    off: f32,
    /// How far an unset tile is from its panel toward the text, if it is.
    tile: Option<f32>,
    /// How much stronger a hairline is than a border.
    hairline: f32,
    /// What a state's fill and its edge are off the panel in lightness, and how much of the state's chroma they keep.
    state: [[f32; 2]; 2],
}

const NIGHT: Factors = Factors {
    hover: 0.016,
    pressed: 0.03,
    track: 0.05,
    off: 0.085,
    tile: Some(0.274),
    hairline: 1.1,
    state: [[0.068, 0.04 / 0.15], [0.168, 0.08 / 0.15]],
};
const DAY: Factors = Factors {
    hover: 0.07,
    pressed: 0.12,
    track: 0.13,
    off: 0.24,
    tile: None,
    hairline: 1.3,
    state: [[-0.05, 0.04 / 0.15], [-0.15, 0.08 / 0.15]],
};

/// How opaque the line between two rows of a card is.
const ROWS_RULE: f32 = 0.55;

/// `kit`, one of `pal`'s tone, in its colors and faces.
pub fn tokens(mut kit: Kit, pal: &Palette) -> Kit {
    let (skin, f) = (&pal.skin, if pal.light { &DAY } else { &NIGHT });
    let [deep, panel, ink, accent, muted] = [skin.deep, skin.panel, skin.ink, skin.accent, skin.muted];
    let border = ink_over(skin.line, panel);
    let was = kit.c.border_base;
    let c = &mut kit.c;
    (c.page, c.bg_deep, c.layer_01) = (deep, deep, panel);
    for each in [
        &mut c.bg_base,
        &mut c.bg_button_neutral,
        &mut c.surface_raised,
        &mut c.surface_raised_base,
        &mut c.text_inverse,
        &mut c.text_contrast,
        &mut c.icon_inverse,
        &mut c.icon_contrast,
        &mut c.std_icon_invert,
        &mut c.text_invert_strong,
        &mut c.submit_fg,
        &mut c.submit_icon,
    ] {
        *each = panel;
    }
    for each in [
        &mut c.text_base,
        &mut c.text_strong,
        &mut c.icon_base,
        &mut c.bg_inverse,
        &mut c.bg_contrast,
        &mut c.bg_icon_button_contrast,
        &mut c.std_text,
        &mut c.std_icon_strong,
        &mut c.surface_float,
    ] {
        *each = ink;
    }
    for each in [&mut c.bg_accent, &mut c.text_accent, &mut c.icon_accent, &mut c.border_active] {
        *each = accent;
    }
    for each in [&mut c.text_muted, &mut c.icon_muted, &mut c.text_weak, &mut c.std_icon, &mut c.icon_weaker] {
        *each = muted;
    }
    c.text_faint = ink_over(muted, panel);
    c.layer_04 = f.tile.map_or(panel, |tile| lerp_oklab(panel, ink, tile));
    for each in [&mut c.hover, &mut c.surface_hover, &mut c.surface_raised_hover] {
        *each = ink.alpha(f.hover);
    }
    c.pressed = ink.alpha(f.pressed);
    for each in [&mut c.layer_02, &mut c.surface_base, &mut c.surface_weak, &mut c.surface_disabled] {
        *each = ink.alpha(f.track);
    }
    c.layer_03 = ink.alpha(f.off);
    for each in [&mut c.border_base, &mut c.std_border, &mut c.border_hover] {
        *each = border;
    }
    for each in [&mut c.border_weak, &mut c.border_muted, &mut c.border_strong, &mut c.border_disabled] {
        *each = border.alpha((border.a * f.hairline).min(1.0));
    }
    // The ring the kit draws itself round a title that folds is as the controls', and the line between a card's rows as
    // that between the parts of what floats.
    c.border_focus = pal.controls.outline;
    c.border_weak = pal.modal.rule.alpha(ROWS_RULE);
    kit.radius.md = float::ROUND;
    let c = &mut kit.c;
    let lightness = oklab::oklch(panel).0;
    for (state, color) in [(&mut c.danger, skin.danger), (&mut c.warning, skin.warning), (&mut c.success, skin.success)] {
        let (_, chroma, hue) = oklab::oklch(color);
        let tint = |[off, keeps]: [f32; 2]| oklch((lightness + off).clamp(0.0, 1.0), chroma * keeps, hue);
        (state.fg, state.icon) = (color, color);
        [state.bg, state.border] = f.state.map(tint);
    }
    c.scrim = pal.modal.dim.alpha(pal.shares.dim);
    let e = &mut kit.elevation;
    for shadow in [&mut e.raised, &mut e.floating, &mut e.overlay, &mut e.button_neutral].into_iter().flatten() {
        if shadow.color == was {
            shadow.color = border;
        }
    }
    let ty = &mut kit.ty;
    for each in [
        &mut ty.ui,
        &mut ty.ui_medium,
        &mut ty.ui_compact,
        &mut ty.small,
        &mut ty.small_medium,
        &mut ty.body,
        &mut ty.body_medium,
        &mut ty.text_small,
        &mut ty.text_small_medium,
        &mut ty.text_xsmall,
        &mut ty.text_xsmall_medium,
    ] {
        *each = fonts::text(*each);
    }
    kit
}

#[cfg(test)]
mod tests {
    use super::super::palette::tests::LOOKS;
    use super::*;
    use crate::style::phantom;
    use kit::style::setting::{Rgb, Value};

    #[test]
    fn as_phantoms_rules_have_them() {
        for (look, light) in LOOKS.into_iter().flat_map(|look| [(look, false), (look, true)]) {
            let pal = Palette::new(look, light, None, None);
            let skin = &pal.skin;
            let mut settings = phantom::values(!light);
            for (key, color) in [
                ("background", skin.deep),
                ("surface", skin.panel),
                ("text", skin.ink),
                ("accent", skin.accent),
                ("border", skin.line),
                ("danger", skin.danger),
                ("warning", skin.warning),
                ("success", skin.success),
                ("muted_text", skin.muted),
                ("faint_text", skin.muted),
                ("sheet", skin.panel),
                ("focus_ring", pal.controls.outline),
            ] {
                assert!(settings.set(key, Value::Color(Some(Rgb::of(color)))));
            }
            use kit::style::Style;
            let mut theirs = phantom::PHANTOM.build(&settings, phantom::built).tokens;
            theirs.c.scrim = pal.modal.dim.alpha(pal.shares.dim);
            theirs.c.border_weak = pal.modal.rule.alpha(ROWS_RULE);
            let ours = tokens(phantom::built(!light).tokens, &pal);
            let split = |c| format!("{c:?}").replace("}, ", "},\n");
            for (a, b) in split(theirs.c).lines().zip(split(ours.c).lines()) {
                assert_eq!(a, b, "{look:?}, light: {light}");
            }
            assert_eq!(format!("{:?}", theirs.elevation), format!("{:?}", ours.elevation));
        }
    }
}
