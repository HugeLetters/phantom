//! The Phantom Thieves' icon button ([SPEC: Buttons](../../../../design/persona5/SPEC.md#buttons)): the
//! Button whose content is an icon. A quiet one is only its icon at rest; under the pointer, held or
//! focused, the text button's black slab grows out from behind it. A loud one (zoom − +) keeps the
//! slab at rest, as a text button does. Its hover, press and focus are the text button's own
//! ([`super::button`]); its box in the layout is Phantom's, but for a small one's width.

use rune::{Color, El, LineCap, Shape, el, icon};

use super::button::{self, Amounts, HEIGHT, PAD, RIM};
use super::palette::{black, cyan, grey, off_icon, off_on_red, off_strike, paper, red, white};
use super::shapes::{Leaned, cover, inflate, key_seed, loose, moved};
use crate::ui::{ButtonData, ButtonWiring, Emphasis, Ground, Icon, Size, TOGGLE_BUTTON, Ui};

/// What a button is drawn as: its box in the layout, its slab's box in the middle of it, the slab's
/// scale and its icon's size.
struct Geometry {
    layout: [f32; 2],
    face: [f32; 2],
    k: f32,
    icon: f32,
}

impl Geometry {
    fn of(b: &ButtonData, quiet: bool) -> Geometry {
        // A sign written as text (×, −, +) keeps the box its letter takes.
        let written = !b.label.is_empty();
        if !quiet {
            let (w, h, k, _) = button::measure(b);
            return Geometry { layout: [w + 2.0 * PAD, HEIGHT], face: [w, h], k, icon: 16.0 * k };
        }
        let layout = match b.size {
            _ if written => {
                let (w, h, ..) = button::measure(b);
                [w, h]
            }
            // The row's button, inside its margins.
            Size::InRow => [TOGGLE_BUTTON.0 - 2.0, TOGGLE_BUTTON.1 - 2.0],
            // Wider than Phantom's 20, so the slab stands clear of words beside it (a notice's ‹ ›).
            Size::Small => [28.0, 20.0],
            Size::Regular | Size::Inline => [24.0, 24.0],
        };
        if b.size == Size::Regular && !written {
            Geometry { layout, face: [32.0, 26.0], k: 1.0, icon: 16.0 }
        } else {
            Geometry { layout, face: [24.0, 20.0], k: 0.8, icon: 14.0 }
        }
    }
}

/// The part of the slab's rim out from a small face.
const RIM_SMALL: f32 = 1.5;

/// The button's slot for a button whose content is `glyph`.
pub(super) fn draw(ui: &Ui, b: &ButtonData, wiring: &ButtonWiring, glyph: Icon) -> El {
    let quiet = matches!(b.emphasis, Emphasis::Quiet { .. });
    let Geometry { layout: [bw, bh], face: [w, h], k, icon: size } = Geometry::of(b, quiet);
    let on_red = ui.ground() == Ground::Chosen;

    let (amounts, seed) = button::amounts(ui, b, ui.reduced_motion());
    let Amounts { hov, prs, dis, foc, .. } = amounts;
    let e = hov.max(0.0);
    let m = e.min(1.0);
    // How much of the slab is there: a loud one's always.
    let there = if quiet { e.max(foc.clamp(0.0, 1.0)).max(prs).clamp(0.0, 1.05) } else { 1.0 };

    let origin = [(bw - w) / 2.0, (bh - h) / 2.0];
    let (idle, cover) = area(b.key, [w, h], quiet.then_some([bw, bh]));

    let mut slab = button::living_face(ui, &idle, [w, h], k, amounts, seed);
    let mut back = Shape::new();
    let mut behind = Shape::new();
    let mut face = Shape::new();
    let (rest_fill, rest_edge, ink) = button::rest_colors(b.emphasis);
    if there < 1.0 - f32::EPSILON {
        slab = grown(&slab, [w / 2.0, h / 2.0], there);
    }
    let off = |c: Color| c.mix(grey(c), dis);
    if there > 0.03 {
        let near = if on_red { black() } else { red() };
        back = button::copies(ui, &slab, k, amounts, button::copy_colors(b.emphasis, prs, near));
        let focus_copy = foc.clamp(0.0, 1.0) * (1.0 - m);
        let d = 4.0 * k;
        if focus_copy > 0.001 {
            behind = behind.fill(moved(&slab, d, d), cyan().alpha(focus_copy));
        }
        if !quiet {
            behind = behind.fill(moved(&slab, d, d), black().mix(grey(black()), dis).alpha((1.0 - m) * (1.0 - focus_copy)));
        }
        // Black while it's smaller than the icon: paper would run into the icon's own.
        let small = ((0.85 - there) / 0.25).clamp(0.0, 1.0);
        let edge = if quiet { paper().mix(black(), prs.max(small)) } else { rest_edge.mix(black(), prs) };
        let fill = if quiet { black() } else { rest_fill };
        let rim = inflate(&slab, if k < 1.0 { RIM_SMALL } else { RIM });
        let (press_fill, press_edge, _) = button::press_colors(b.emphasis);
        face = button::wiped(&rim, &slab, [w, h], prs, [off(fill), off(edge)], [off(press_fill), off(press_edge)]);
    }

    // The icon: a loud one's in the slab's ink; a quiet one's in paper, white on the red.
    let ink = if quiet {
        let rest = if on_red { white() } else { paper() };
        rest.mix(if on_red { off_on_red() } else { off_icon() }, dis)
    } else {
        off(ink.mix(button::press_colors(b.emphasis).2, prs))
    };
    let art = |color: Color| {
        el().size(w, h).pin(Some(0.0), Some(0.0), None, None).center().child({
            let drawn = icon(ui.icon(glyph), size).color(color).a11y_hidden();
            if b.size == Size::InRow { drawn.key("toggle-glyph") } else { drawn }
        })
    };
    let mut strike = Shape::new();
    if dis > 0.001 {
        let color = if on_red && quiet { black() } else { off_strike() };
        let width = if k < 1.0 { 1.8 } else { 2.8 };
        strike = strike.line([-1.0, h * 0.94], [w + 1.0, h * 0.06], width, LineCap::Butt, color.alpha(dis));
    }

    let picture = el()
        .size(w, h)
        .child(button::layer(back, w, h))
        .child(button::layer(behind, w, h))
        .child(button::layer(face, w, h))
        .child(art(ink))
        .child(button::layer(strike, w, h));
    // A quiet one at rest takes the pointer over its box in the layout, as Phantom's does: the
    // slab's leaned box would reach under a neighbour, and nothing of the slab shows yet.
    let rest = Leaned { x: -origin[0], y: -origin[1], w: bw, h: bh, angle: 0.0 };
    let hit = if quiet { rest } else { cover };
    let past = if e > 0.001 { cover } else { hit };
    let part = button::wired(ui, b, wiring, amounts, seed, [hit, past], [w, h], picture);
    let root = el().size(bw, bh).child(part.pin(Some(origin[0] + hit.x), Some(origin[1] + hit.y), None, None));
    match b.size {
        Size::InRow => root.mx(ui.spacing().toggle_inset).my(ui.spacing().toggle_inset),
        _ => root,
    }
}

/// The slab's idle shape in its `w` × `h` box, the text button's cut and lean, and the smallest
/// leaned box holding the slab, its rim and, for a quiet one, all of the layout box in the middle of
/// it: what takes the pointer while the slab is out.
fn area(key: &str, [w, h]: [f32; 2], layout: Option<[f32; 2]>) -> (Vec<[f32; 2]>, Leaned) {
    let idle = loose(w, h, h * if layout.is_some() { 0.34 } else { 0.5 }, key_seed(key));
    let mut covered = inflate(&idle, RIM);
    if let Some([bw, bh]) = layout {
        let [x, y] = [(w - bw) / 2.0, (h - bh) / 2.0];
        covered.extend([[x, y], [x + bw, y], [x + bw, y + bh], [x, y + bh]]);
    }
    let hit = cover(&covered);
    (idle, hit)
}

/// `pts` scaled by `by` about `c`.
fn grown(pts: &[[f32; 2]], c: [f32; 2], by: f32) -> Vec<[f32; 2]> {
    pts.iter().map(|p| [c[0] + (p[0] - c[0]) * by, c[1] + (p[1] - c[1]) * by]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::thieves::shapes::inside;

    #[test]
    fn the_slab_out_takes_the_pointer_all_over_the_box_the_button_took_at_rest() {
        // The boxes they take at rest: ☰, a notice's and Show in Files, a row's, an App icon's ×.
        for (layout, face) in
            [([24.0, 24.0], [32.0, 26.0]), ([28.0, 20.0], [24.0, 20.0]), ([22.0, 18.0], [24.0, 20.0]), ([19.2, 26.0], [24.0, 20.0])]
        {
            for i in 0..200 {
                let (_, hit) = area(&format!("toggle-button-{i}"), face, Some(layout));
                let [x, y] = [(face[0] - layout[0]) / 2.0, (face[1] - layout[1]) / 2.0];
                for corner in [[x, y], [x + layout[0], y], [x + layout[0], y + layout[1]], [x, y + layout[1]]] {
                    // Pulled in by a hundredth, past the rounding on the edge itself.
                    let p = [corner[0] + (face[0] / 2.0 - corner[0]) * 0.01, corner[1] + (face[1] / 2.0 - corner[1]) * 0.01];
                    assert!(inside(&hit.corners(), p), "{layout:?}, key {i}: {corner:?} is outside {hit:?}");
                }
            }
        }
    }
}
