//! The shop's colors, each named here once, and the kit's tokens made of them.

use rune::{Color, oklch};
use rune_kit::Kit;

use kit::style::oklab::{ink_over, lerp_oklab, oklch as parts_of};

/// The glass of a tile.
pub const BLUE_GLASS: u32 = 0x1d3f96;
pub const LEMON_GLOW: u32 = 0xefe02a;
pub const PALE_LEMON: u32 = 0xfbf7a6;
/// Under all of the sky, where no shader runs.
pub const NIGHT: u32 = 0x02123a;
/// The smoke of a card, and of a pressed board's glass.
pub const SMOKE: u32 = 0x020a2c;
pub const LEMON: u32 = 0xfbf25a;
/// Plain text.
pub const CREAM: u32 = 0xfff3c4;
/// Sizes and what else is beside what matters.
pub const PALE: u32 = 0xf3eeb6;
/// What floats, a dialog, and the fill of a control.
pub const NAVY: u32 = 0x0b1f5c;
pub const ERROR: u32 = 0xff5a6a;
pub const CYAN: u32 = 0x7fe3ff;
/// Letters on lemon.
pub const INK: u32 = 0x0b0b0b;
/// Tape: the link field, the status bar's flag.
pub const TAPE: u32 = 0xfff6c8;
/// What's wrong, on lemon or tape.
pub const BLOOD: u32 = 0xa3001a;
/// The plate a speed is on, and its figure coming in.
pub const PLATE: u32 = 0x05081a;
pub const DOWN: u32 = 0x7fe7ff;
/// A number no one knows yet.
pub const UNKNOWN: u32 = 0xa2a6b4;
/// What's off, read on a card over the heap too.
pub const OFF: u32 = 0xc0c4d2;
/// The track of a bar on a chosen row, and the sheen of the row's flag.
pub const MILK: u32 = 0xfffbe6;
pub const SHEEN: u32 = 0xfffcc4;

/// `kit`, a dark one, in the shop's colors.
pub fn tokens(mut kit: Kit) -> Kit {
    let [night, navy, smoke, ink, lemon, muted] = [NIGHT, NAVY, SMOKE, CREAM, LEMON, PALE].map(Color::srgb);
    let border = ink_over(lerp_oklab(navy, lemon, 0.3), navy);
    let was = kit.c.border_base;
    let c = &mut kit.c;
    (c.page, c.bg_deep, c.layer_01, c.bg_base) = (night, night, navy, smoke);
    for each in [&mut c.bg_button_neutral, &mut c.surface_raised, &mut c.surface_raised_base] {
        *each = navy;
    }
    // What's on a fill of ink or lemon.
    for each in [
        &mut c.text_inverse,
        &mut c.text_contrast,
        &mut c.icon_inverse,
        &mut c.icon_contrast,
        &mut c.std_icon_invert,
        &mut c.text_invert_strong,
        &mut c.submit_fg,
        &mut c.submit_icon,
    ] {
        *each = smoke;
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
    for each in [&mut c.bg_accent, &mut c.text_accent, &mut c.icon_accent, &mut c.border_focus, &mut c.border_active] {
        *each = lemon;
    }
    for each in [&mut c.text_muted, &mut c.icon_muted, &mut c.text_weak, &mut c.std_icon, &mut c.icon_weaker] {
        *each = muted;
    }
    c.text_faint = lerp_oklab(muted, navy, 0.25);
    c.layer_04 = lerp_oklab(navy, ink, 0.2);
    for each in [&mut c.hover, &mut c.surface_hover, &mut c.surface_raised_hover] {
        *each = lemon.alpha(0.1);
    }
    c.pressed = lemon.alpha(0.16);
    for each in [&mut c.layer_02, &mut c.surface_base, &mut c.surface_weak, &mut c.surface_disabled] {
        *each = ink.alpha(0.08);
    }
    c.layer_03 = ink.alpha(0.12);
    for each in [&mut c.border_base, &mut c.std_border, &mut c.border_hover] {
        *each = border;
    }
    for each in [&mut c.border_weak, &mut c.border_muted, &mut c.border_strong, &mut c.border_disabled] {
        *each = border.alpha(border.a * 0.8);
    }
    let lightness = parts_of(navy).0;
    for (state, color) in [(&mut c.danger, ERROR), (&mut c.warning, LEMON), (&mut c.success, CYAN)] {
        let color = Color::srgb(color);
        let (_, chroma, hue) = parts_of(color);
        (state.fg, state.icon) = (color, color);
        [state.bg, state.border] = [[0.07, 0.3], [0.17, 0.5]].map(|[off, keeps]| oklch(lightness + off, chroma * keeps, hue));
    }
    c.scrim = smoke.alpha(0.6);
    let e = &mut kit.elevation;
    for shadow in [&mut e.raised, &mut e.floating, &mut e.overlay, &mut e.button_neutral].into_iter().flatten() {
        if shadow.color == was {
            shadow.color = border;
        }
    }
    kit
}

/// `kit`, one of [`tokens`], for what's on the status bar's tape: navy, and what's wrong in a red that reads there.
pub fn on_tape(mut kit: Kit) -> Kit {
    let navy = Color::srgb(NAVY);
    kit::inked(&mut kit, navy);
    kit.c.text_muted = navy.alpha(0.8);
    for (state, color) in [(&mut kit.c.danger, Color::srgb(BLOOD)), (&mut kit.c.warning, Color::srgb(0x8a4b00))] {
        (state.fg, state.icon) = (color, color);
    }
    kit.c.border_focus = navy;
    // The notice's words, set in it.
    kit.ty.text_small = super::fonts::face(13.6).lh(kit.ty.text_small.line_height);
    kit
}
