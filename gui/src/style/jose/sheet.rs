//! A Settings sheet (a theme's editor, the App icons): the menus' dark glass in a cream rim, its title on a lemon sheet that hangs over the
//! rim, a moon on its corner with the shop's floating stars. A dialog is [`super::dialog`]'s.

use std::rc::Rc;

use rune::{Color, El, LineCap, Shape, canvas_with, col, el, row, text};

use kit::{Level, Surface, SurfaceData, SurfaceParts, SurfaceWiring, Ui};

use super::backdrop::behind;
use super::dialog::halo as round;
use super::fonts::face;
use super::menu::glass;
use super::palette::{CREAM, INK, LEMON, LEMON_GLOW, MILK, NIGHT};
use super::shapes::{Outline, circle, halo, horned, moved, rounded};
use super::stars::over;
use super::sway::swaying;

const RIM: f32 = 3.2;
/// What a sheet keeps free under it.
const UNDER: f32 = 18.0;

pub fn slot(parent: &Surface) -> Surface {
    let draw = parent.draw.clone();
    Surface {
        draw: Rc::new(move |ui, data, parts, wiring| match data.level {
            Level::Sheet => sheet(ui, data, parts, wiring),
            Level::Dialog => draw(ui, data, parts, wiring),
        }),
        ..parent.clone()
    }
}

fn sheet(ui: &Ui, data: &SurfaceData, parts: SurfaceParts, wiring: &SurfaceWiring) -> Vec<El> {
    let s = ui.spacing();
    let title = text(data.title.to_owned()).font(face(17.0)).color(Color::srgb(INK)).truncate_middle();
    let title = row().h(32.0).pl(20.0).pr(26.0).center_y().child(behind(canvas_with(|size, _| paper(size)))).child(title);
    // Over the rim at its left, and a little over the top.
    let header = row().key("header").w_full().pr(60.0).pb(s.s5).child(title.min_w(0.0).shrink().ml(-9.0).mt(-7.0));
    let panel = col()
        .w_full()
        .shrink()
        .min_h(0.0)
        .max_w(data.width.unwrap_or(520.0))
        .child(behind(glass(ui, 5300)))
        .child(behind(canvas_with(|size, _| rim(size))))
        .child(header)
        .child(parts.body)
        .child(col().w_full().px(s.s7).pt(s.s5).pb(s.s6).child(parts.buttons))
        .child(corner(ui))
        .token_motion(ui.tokens().motion.overlay);
    let layer = col().key(format!("{}-layer", data.key)).absolute(0.0, 0.0).w_full().h_full().px(s.s7);
    vec![layer.pt(data.top).pb(UNDER).justify_center().items_center().child(wiring.panel(panel))]
}

/// The pane's rim and the glow outside it.
fn rim([w, h]: [f32; 2]) -> Shape {
    let frame = rounded(w, h, 9.0);
    round(Shape::new(), &frame).stroke_with(frame, true, RIM, LineCap::Round, Color::srgb(CREAM))
}

/// The title's sheet, cut on a slant at its right, over a cream one.
fn paper([w, h]: [f32; 2]) -> Shape {
    let sheet: Outline = vec![[0.0, 2.5], [w - 12.0, -1.0], [w, h - 1.5], [3.0, h + 1.0]];
    Shape::new().fill(moved(&sheet, 4.0, 4.0), Color::srgb(MILK)).fill(sheet, Color::srgb(LEMON))
}

/// The moon that hangs on the pane's upper right corner, with the shop's floating stars, small.
fn corner(ui: &Ui) -> El {
    let drawn = swaying(
        ui,
        || true,
        |_, t, shape| {
            let gold = Color::srgb(LEMON);
            let shape = halo(shape, &circle(24.0, 22.0, 16.0), 7.0, Color::srgb(LEMON_GLOW), 0.5);
            // Its dark side covers the rim's corner.
            let shape = shape.fill(circle(24.0, 22.0, 15.6), Color::srgb(NIGHT)).fill(horned([24.0, 22.0], 16.0, 2.45), gold);
            over(f32::MAX, [18.0, 25.0], 0.4, t, shape)
        },
    );
    el().size(48.0, 48.0).pin(None, Some(-14.0), Some(-15.0), None).child(behind(drawn)).inert().a11y_hidden()
}
