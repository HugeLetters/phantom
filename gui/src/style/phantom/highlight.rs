//! Phantom's highlight. Its lists, menus, tabs and segments show theirs in six colors and four shapes ([the kit's
//! doc](../../../../design/ui-kit.md) §3), which it tells apart by what every slot is told: the shape, what it
//! sits on ([`Ui::ground`]) and what kind of a list it's in.

use rune::{El, el};

use kit::{Ground, HighlightAttach, HighlightData, HighlightWiring, Shape, Ui};

/// How opaque the accent is over a grid's row with anything in use, and under the pointer.
const LIT: f32 = 0.16;
const LIT_OVER: f32 = 0.24;

/// Rune paints its hover, and a menu's light, with no view built; only a grid's row is told of the pointer, for the
/// picture in it.
pub fn highlight(ui: &Ui, h: &HighlightData, content: El, wiring: &HighlightWiring) -> El {
    let k = ui.tokens();
    let c = &k.c;
    let f = h.flags;
    // The one hover every row, item and segment has, eased in and out.
    let hover = |r: El| {
        let r = r.hover(ui.colors().row_hover);
        match k.motion.hover {
            Some((enter, exit)) => r.token_hover_motion(enter, exit),
            None => r,
        }
    };
    let drawn = match h.shape {
        // A table's, from side to side of its panel.
        Shape::Row if ui.ground() == Ground::Panel => {
            let style = ui.table_style();
            let mut r = if f.selected { content.fill(style.selected) } else { hover(content) };
            if h.several && f.focused {
                r = r.outline(1.0, -1.0, c.border_focus);
            }
            r
        }
        Shape::Item if h.lit_by_focus => {
            let r = content.radius(k.radius.sm);
            match (f.in_use, f.off) {
                // At once, as the focus's it takes over from when its submenu opens under the pointer.
                (true, _) => r.fill(c.hover).motion(rune::Spring::NONE),
                (false, true) => r,
                (false, false) => r.focus_highlight(c.hover),
            }
        }
        Shape::Row if h.vacant => content.radius(k.radius.md).hover(c.hover).focus_ring(2.0, 1.0, c.border_focus),
        // A grid's.
        Shape::Row if h.index.is_none() => {
            // Every row is a quiet tile, so a chip the color of the sheet still stands off it; what's
            // in use is the accent over the tile, under the row's picture and words.
            let lit = f.in_use.then(|| {
                el().key("lit")
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .radius(k.radius.md)
                    .fill(c.border_focus.alpha(LIT))
                    .paint_order(-1)
                    .a11y_hidden()
            });
            let r = content.radius(k.radius.md).focus_ring(2.0, 1.0, c.border_focus).fill(ui.colors().tile_fill).children(lit);
            if f.selected {
                r
            } else {
                // Over a filled row the hover stays the accent, a little stronger, so what's in use
                // still reads under the pointer.
                let over = if f.in_use { c.border_focus.alpha(LIT_OVER - LIT) } else { ui.colors().tile_hover };
                let r = r.hover(over).press(ui.colors().row_pressed_over);
                match k.motion.hover {
                    Some((enter, exit)) => r.token_hover_motion(enter, exit),
                    None => r,
                }
            }
        }
        // One of a list only to read.
        Shape::Row if f.off => {
            let r = content.radius(k.radius.sm);
            // The text's own color, faint: the band shows on a dialog in Dark too.
            if f.selected { r.fill(c.text_base.alpha(0.09)) } else { r }
        }
        // The pointer shows what a click picks or runs; the keys move the pick.
        Shape::Row | Shape::Item => {
            let r = content.radius(k.radius.sm);
            if f.selected { r.fill(ui.selected_fill()) } else { hover(r) }
        }
        Shape::Segment if h.indicator => content
            .radius(k.radius.md)
            .fill(c.bg_base)
            .box_shadow(rune::Shadow { spread: 0.5, color: c.border_strong, ..Default::default() })
            .token_motion(k.motion.control),
        Shape::Segment => {
            let r = content.radius(k.radius.md).focus_ring(2.0, 1.0, c.border_focus);
            match (f.selected, h.slides) {
                (false, _) => hover(r).press(ui.colors().row_pressed_over),
                (true, true) => r,
                (true, false) => r.fill(c.bg_base).box_shadow(rune::Shadow { spread: 0.5, color: c.border_strong, ..Default::default() }),
            }
        }
        Shape::Tab => {
            let mark = el().h(2.0).w_full().radius(1.0).fill(if f.selected { c.text_accent } else { rune::Color::TRANSPARENT });
            rune::col().h_full().justify_end().gap(ui.spacing().tab_mark_gap).child(content).child(mark)
        }
    };
    wiring.attach_highlight(drawn, HighlightAttach { hover: h.shape == Shape::Row && h.index.is_none(), ..HighlightAttach::ALL })
}
