//! What floats over a window: a flat panel with a thin edge, its corners all but square, and a dark shadow under it. The
//! parent draws them from these tokens; a menu's edge is this style's ([`super::backdrop`]), and the open notice is its
//! own ([`super::notice`]). It and the command palette come and go by the wipe ([`super::wipe`]). The notice and the command palette come and go by the wipe ([`super::wipe`]).
//!
//! A menu's row under the pointer or the keys is in a modal's slab color, not on the list's white bar, and keeps its
//! ink. A notice's line is white, dark by day, over the rest it says.

use rune::{Color, Shadow};
use rune_kit::Kit;

use super::palette::Palette;
use kit::style::Colors;
use kit::{Grounds, Tokens};

/// How round the corners are.
pub const ROUND: f32 = 2.0;
/// A menu's room over its first row and under its last, and that over and under a line in it.
pub const MENU_PAD: f32 = 4.0;
pub const MENU_RULE: [f32; 2] = [4.0, 0.0];
/// How wide the scroll bar of a menu taller than its window is.
pub const SCROLL_BAR: f32 = 4.0;
/// How opaque a line is.
const RULE: f32 = 0.75;

/// `grounds` with those of what floats, in `pal`, from the window's own `kit` and `colors`.
pub fn grounds(grounds: Grounds, kit: &Kit, colors: &Colors, pal: &Palette) -> Grounds {
    let on = || Tokens { kit: kit.clone(), colors: colors.clone() };
    let mut raised = flat(on(), pal.skin.panel, pal);
    // A thing to pick is in a name's color, as in the list.
    raised.kit.c.text_base = pal.skin.name;
    // What a notice is about isn't.
    raised.kit.c.text_strong = pal.skin.strip_ink;
    Grounds { raised: Some(raised), slip: Some(flat(on(), pal.modal.slip, pal)), ..grounds }
}

/// `tokens` for what lies on a flat panel, `fill`ed.
fn flat(mut tokens: Tokens, fill: Color, pal: &Palette) -> Tokens {
    let m = &pal.modal;
    let (edge, rule, slab) = (m.edge, m.rule.alpha(RULE), m.slab);
    let k = &mut tokens.kit;
    (k.radius.sm, k.radius.md, k.radius.lg) = (ROUND, ROUND, ROUND);
    let c = &mut k.c;
    // The first is what the palette's heading lies on while it's stuck.
    (c.layer_01, c.surface_raised) = (fill, fill);
    (c.hover, c.surface_raised_hover) = (slab, slab);
    (c.border_weak, c.border_muted) = (rule, rule);
    let shadow = vec![Shadow { y: 5.0, blur: 18.0, color: pal.skin.shadow.alpha(pal.shares.shadow), ..Default::default() }];
    let e = &mut k.elevation;
    (e.floating, e.overlay, e.md) = (shadow.clone(), shadow.clone(), shadow);
    let c = &mut tokens.colors;
    (c.border_on_page, c.raised_edge, c.tooltip_edge, c.raised_fill) = (edge, edge, edge, fill);
    tokens
}

#[cfg(test)]
mod tests {
    use super::super::{BOTH, DARK, LIGHT, TONE};
    use super::*;
    use crate::style::ThemeHalf;
    use kit::style::setting::Value;

    #[test]
    fn a_notices_line_is_the_strips_and_what_can_be_picked_is_in_a_names_color() {
        for style in BOTH {
            for tone in [DARK, LIGHT] {
                let mut half = ThemeHalf::defaults(style);
                assert!(half.settings.set(TONE, Value::Choice(tone)));
                let skin = Palette::from_settings(style.look, &half.settings).skin;
                let raised = half.build().grounds.raised.expect("a ground of its own");
                let c = &raised.kit.c;
                assert_eq!((c.text_strong, c.text_base), (skin.strip_ink, skin.name), "{style}, {tone}");
            }
        }
    }
}
