//! The Phantom Thieves' dropdown (desk `dacd5576`, the sketch's option 2): [the button](super::button)'s
//! black slab with the value in the slanted value type and a torn chevron after it, cut with "…"
//! where the room is less than it takes. It moves as a button does, but that it shrinks less when
//! pressed and turns less the wider it is, so its ends don't swing over its neighbours. While its
//! list is open it stays pressed, red, at its own size, the chevron pointing up.
//!
//! The room it's given isn't known until it's laid out, so its shapes are built at paint, to the
//! box's size. The box is what takes the pointer, and it reaches the hover's pose of it.

use rune::{Color, El, LineCap, Shape, canvas_with, el, row, text};

use super::button::{
    Amounts, Kept, RIM, SWELL, amounts, amounts_by, copies, copy_colors, drifting, kicked, living_face, pose, press_colors, rest_colors,
    rests, wiped,
};
use super::icons::chevron_parts;
use super::palette::Palette;
use super::shapes::{inflate, moved, tilt};
use super::sprung::{Springs, sprung};
use super::text::figures;
use kit::wiring::Attach;
use kit::{ButtonData, ButtonWiring, Emphasis, Ui};

/// The slab's height, a button's.
const H: f32 = 26.0;
/// The room either side of the value and its chevron, between them, and the chevron's size.
const SIDE: f32 = 13.0;
const GAP: f32 = 13.0;
const CHEVRON: [f32; 2] = [11.0, 8.0];
/// Where the chevron is in its icon's box.
const CHEVRON_AT: [f32; 2] = [1.5, 3.0];
/// The value's type size.
const SIZE: f32 = 14.0;

pub(super) fn draw(pal: Palette, ui: &Ui, b: &ButtonData, wiring: &ButtonWiring, open: bool) -> El {
    let font = figures(SIZE);
    let w = (rune::text::measure(b.label, &[], font, None).0 + 2.0 * SIDE + GAP + CHEVRON[0]).ceil();
    let whole = |e: El| e.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    let kept = Kept::of(b);
    let picture = sprung(ui, b.key, whole(el()), move |s| drawn(pal, s, &kept.data(), w, open));
    let (landed, seed) = amounts_by(ui, b, |_, to, _| to);
    let (scale, turn) = landed.pose(SWELL, seed);
    let reach = whole(el()).scale(scale).rotate(turn * sway(w)).instant_changes().child(wiring.reach(whole(el())));
    let part = el().w(w).h(H).min_w(0.0).shrink().child(picture).child(reach);
    wiring.attach_with(part, Attach { key: false, ..Attach::ALL }).key(wiring.key().to_owned())
}

/// How much of a button's turn one `w` wide takes.
fn sway(w: f32) -> f32 {
    (110.0 / w).min(1.0)
}

/// The slab `w` wide, or as wide as there's room for, in its pose, with the value and the chevron on it.
fn drawn(pal: Palette, s: &Springs, b: &ButtonData, w: f32, open: bool) -> El {
    let (ui, font) = (s.ui, figures(SIZE));
    let (a, seed) = amounts(s, b);
    let Amounts { hov, prs, dis, foc, at_once } = a;
    let e = hov.clamp(0.0, 1.0);
    let key = b.key.to_owned();
    let off = move |c: Color| c.mix(pal.grey(c), dis);

    // The face, the living one as the hover comes in.
    let faced = move |[w, h]: [f32; 2], t: f32| {
        let slab = rests(&key, w, h);
        let face = living_face(&slab, [w, h], 1.0, a, t, seed);
        (slab, face)
    };
    let outline = faced.clone();
    // Behind it, the copies, the focus's cyan one and the shadow.
    let behind = drifting(ui, a, move |size, t| {
        let (slab, face) = outline(size, t);
        let focus_copy = foc.clamp(0.0, 1.0) * (1.0 - e);
        let mut shape = copies(&face, 1.0, a, t, copy_colors(pal, Emphasis::Secondary, prs, pal.primary));
        if focus_copy > 0.001 {
            shape = shape.fill(moved(&slab, 4.0, 4.0), pal.cyan.alpha(focus_copy));
        }
        shape.fill(moved(&slab, 4.0, 4.0), pal.black.mix(pal.grey(pal.black), dis).alpha((1.0 - e) * (1.0 - focus_copy)))
    });
    let top = drifting(ui, a, move |size, t| {
        let face = faced(size, t).1;
        let (fill, edge, _) = rest_colors(pal, Emphasis::Secondary);
        let (press_fill, press_edge, _) = press_colors(pal, Emphasis::Secondary);
        let (rest, pressed) = ([off(fill), off(edge.mix(pal.black, prs))], [off(press_fill), off(press_edge)]);
        wiped(&inflate(&face, RIM), &face, size, prs, rest, pressed)
    });

    // Both inks are light, so the value takes the press's as a whole, white on its red.
    let ink = off(rest_colors(pal, Emphasis::Secondary).2.mix(pal.white, prs));
    let value = text(b.label.to_owned()).key("value").font(font).color(ink).truncate();
    let words = row().pin(Some(SIDE), Some(0.0), Some(SIDE + CHEVRON[0] + GAP), Some(0.0)).center_y().child(value).instant_changes();
    let arrow =
        canvas_with(move |_, _| chevron(ink, open)).size(CHEVRON[0], CHEVRON[1]).pin(None, Some((H - CHEVRON[1]) / 2.0), Some(SIDE), None);
    // Off, the strike goes through the slab on the slant, past its ends.
    let strike = canvas_with(move |[w, h], _| {
        if dis <= 0.001 {
            return Shape::new();
        }
        Shape::new().line([-4.0, h * 0.70], [w + 4.0, h * 0.36], 3.6, LineCap::Butt, pal.off_strike.alpha(dis))
    });

    // The pose, a button's: swollen and tilted as the hover comes in, a little swollen while
    // focused; pressed it shrinks and tilts less, but open it keeps its size.
    let (mut scale, mut turn) = a.pose(SWELL, seed);
    let small = if open { 1.0 } else { 0.95 };
    scale += (small - scale) * prs;
    turn += (tilt(seed, 0.02, 0.05) - turn) * prs;
    turn *= sway(w);
    if !at_once {
        (scale, turn) = kicked(s, scale, turn);
    }

    let whole = |e: El| e.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    whole(el())
        .transform_matrix(pose(scale, turn))
        .pixel_snap(false)
        .child(whole(behind))
        .child(whole(top))
        .child(words)
        .child(arrow)
        .child(whole(strike))
}

/// The icons' chevron, torn in two, pointing down, or up while the list is open.
fn chevron(ink: Color, up: bool) -> Shape {
    let at = |[x, y]: [f32; 2]| {
        let [x, y] = [x - CHEVRON_AT[0], y - CHEVRON_AT[1]];
        [x, if up { CHEVRON[1] - y } else { y }]
    };
    chevron_parts().into_iter().fold(Shape::new(), |shape, half| shape.fill(half.into_iter().map(at).collect::<Vec<_>>(), ink))
}

#[cfg(test)]
mod tests {
    use rune::{El, Env, Runtime, el};

    use kit::{Locals, Ui};

    struct Window {
        ui: Ui,
        locals: Locals,
    }

    const VALUE: &str = "Persona 5: Phantom Thieves";

    fn view(s: &Window, _: &mut rune::Cx<Window>) -> El {
        s.locals.begin();
        let ui = s.ui.in_window(&s.locals);
        let button = ui.button("p", VALUE).accessible("Style").opens(false).on_press(|_: &mut Window| {}).build();
        el().w_full().h_full().child(button.max_w(120.0))
    }

    /// Where it has less room than its value takes, the value is cut with "…", inside the slab,
    /// and a screen reader still hears all of it.
    #[test]
    fn a_long_value_is_cut_inside_the_slab() {
        let state = Window { ui: Ui::of(super::super::built()), locals: Locals::default() };
        let mut rt = Runtime::new(state, view, (400.0, 100.0), Env { system_dark: true, scale: 1.0 });
        rt.frame(0.0);
        let elements = rt.elements();
        let find = |key: &str| elements.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}"));
        let (part, value) = (find("p"), find("value"));
        assert_eq!(part.rect[2], 120.0);
        assert!(value.text_cut, "cut: {:?} in {:?}", value.rect, part.rect);
        assert!(value.rect[0] >= part.rect[0] && value.rect[0] + value.rect[2] <= part.rect[0] + part.rect[2], "{:?}", value.rect);
        assert_eq!((part.role, part.label.as_deref()), ("combobox", Some("Style")));
    }
}
