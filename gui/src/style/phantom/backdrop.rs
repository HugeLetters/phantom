//! Phantom's backgrounds: plain fills, a panel's and a card's rounded, nothing for a row, a panel at the foot or a list's
//! header, a hairline between two groups, and a raised surface for what floats.

use std::rc::Rc;

use rune::{Color, El};
use rune_kit::popover;

use kit::{Backdrop, BackdropData, Backing, Float, Ground, PanelPlace, Ui, WindowPlace};

pub fn block(table_lines: Color) -> Backdrop {
    Backdrop { draw: Rc::new(backdrop), exit: None, draws_tips: false, table_lines, cuts_scroll: false, scroll_thumb: None }
}

fn backdrop(ui: &Ui, d: &BackdropData, el: El) -> El {
    let c = &ui.tokens().c;
    match d.backing {
        Backing::Window(WindowPlace::Main) => el.fill(c.page),
        Backing::Window(WindowPlace::Settings) => el.fill(c.layer_01),
        Backing::Panel(PanelPlace::Above | PanelPlace::Below) | Backing::Card => {
            let el = el.radius(ui.tokens().radius.md).fill(c.bg_base);
            let el = if d.bleeds { el } else { el.clip_rounded(ui.tokens().radius.md) };
            // A theme's editor's has no edge: in its other form, a light page beside a dark one, no edge suits both.
            if d.backing == Backing::Card && d.beside.is_none() { el.border(1.0, ui.colors().border_on_page) } else { el }
        }
        Backing::Row
        | Backing::Joined { .. }
        | Backing::Panel(PanelPlace::Foot)
        | Backing::Header
        | Backing::Cut { .. }
        | Backing::ScrollThumb => el,
        // A band of the window's color.
        Backing::Heading => el.fill(c.page),
        Backing::Rule => el.fill(match (d.beside, ui.ground()) {
            // Between a light page and a dark one, a tone that reads on both, the same all the way across.
            (Some(beside), _) => c.border_base.mix(beside.tokens().c.border_base, 0.5),
            (None, Ground::Panel) => c.border_weak,
            (None, Ground::Secondary) => c.text_base.alpha(0.2),
            (None, _) => c.border_muted,
        }),
        Backing::Search => {
            // In the last point of the row's height, under the field.
            let rule = rune::el().key("rule").pin(Some(0.0), None, Some(0.0), Some(0.0)).h(1.0);
            el.child(rule.fill(c.border_muted))
        }
        Backing::Float(Float::Popover { tail: Some(at) }) => {
            let (fill, edge) = (ui.colors().raised_fill, ui.colors().raised_edge);
            let el = el.child(tail(at, ui.spacing().tail, fill, edge));
            ui.tokens().elevate(el.radius(ui.tokens().radius.lg).fill(fill).border(1.0, edge), &ui.tokens().elevation.overlay)
        }
        Backing::Float(Float::Menu { .. }) => {
            ui.tokens().elevate(el.radius(ui.tokens().radius.md).fill(c.layer_01), &ui.tokens().elevation.floating)
        }
        Backing::Float(Float::Palette) => {
            let el = el
                .radius(ui.tokens().radius.lg)
                .fill(c.layer_01)
                .border(1.0, ui.colors().border_on_page)
                .token_motion(ui.tokens().motion.overlay);
            ui.tokens().shadow_layers(&ui.tokens().elevation.overlay).fold(el, |el, shadow| el.box_shadow(shadow))
        }
        Backing::Float(Float::Popover { tail: None } | Float::Tip) => {
            popover::raised(ui.tokens(), el, ui.tokens().radius.md).border(1.0, ui.colors().border_on_page)
        }
    }
}

/// The tail under a popover, `depth` long, which starts `at` in from its left edge: a turned square in its fill and border, clipped to its lower half,
/// which covers the panel's own border where they meet.
fn tail(at: f32, depth: f32, fill: rune::Color, border: rune::Color) -> El {
    let side = depth * std::f32::consts::SQRT_2;
    let square = rune::el()
        .size(side, side)
        .fill(fill)
        .border(1.0, border)
        .rotate(std::f32::consts::FRAC_PI_4)
        .absolute(depth - side / 2.0, -side / 2.0);
    rune::el()
        .key("notice-tail")
        .size(2.0 * depth, depth + 1.0)
        .pin(Some(at), None, None, Some(-depth - 1.0))
        .clip_rounded(0.0)
        .child(square)
}
