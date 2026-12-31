//! A tile of a grid (an App icon): a pane of blue glass. Under the pointer its edge lights up; the one in use has a lemon edge that glows, and a
//! star pinned on its corner, so it's told by its shape.

use rune::{Color, El, LineCap, Shape as Drawing, canvas_with};

use kit::wiring::Flags;
use kit::{HighlightData, HighlightWiring, Spring, Ui};

use super::backdrop::behind;
use super::button::amounts;
use super::palette::{BLUE_GLASS, LEMON, LEMON_GLOW, PALE_LEMON, SMOKE};
use super::shapes::{halo, moved, rounded, star, turned};

const PIN: Spring = Spring { omega: 17.0, zeta: 0.55 };

pub fn tile(ui: &Ui, d: &HighlightData, content: El, wiring: &HighlightWiring) -> El {
    let a = amounts(ui, d.key, Flags { hovered: d.flags.hovered && !d.flags.off, ..Flags::default() });
    let to = f32::from(u8::from(d.flags.selected));
    let pin = if ui.reduced_motion() { to } else { ui.spring(d.key, "pin", to, PIN).max(0.0) };
    let vacant = d.vacant;
    let pane = canvas_with(move |[w, h], _| {
        let (k, over) = (pin.min(1.0), a.over.min(1.0));
        let lit = k.max(over);
        let lean = (1.2 / w).min(0.006);
        let frame = turned(&moved(&rounded(w - 2.0, h - 2.0, 4.0), 1.0, 1.0), lean, [w / 2.0, h / 2.0]);
        let mut shape = halo(Drawing::new(), &frame, 7.0, Color::srgb(LEMON_GLOW), 0.45 * k + 0.25 * over);
        let glass = if vacant { 0.12 } else { 0.38 };
        shape = shape.fill(frame.clone(), Color::srgb(SMOKE)).fill(frame.clone(), Color::srgb(BLUE_GLASS).alpha(glass + 0.3 * lit));
        let edge = Color::srgb(PALE_LEMON).alpha(0.32).mix(Color::srgb(LEMON), lit);
        shape = shape.stroke_with(frame, true, 1.0 + 1.2 * k + 0.5 * over * (1.0 - k), LineCap::Round, edge);
        if pin > 0.02 {
            let at = [w - 11.0, 7.0];
            shape = shape.fill(star(at, 12.0 * pin, 0.2), Color::srgb(SMOKE)).fill(star(at, 9.8 * pin, 0.2), Color::srgb(LEMON));
        }
        shape
    });
    wiring.attach(content.child(behind(pane)).radius(4.0).focus_ring(2.0, 3.0, ui.tokens().c.border_focus))
}
