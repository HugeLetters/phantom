//! Phantom's dialogs and sheets, and the scrim under them.

use std::rc::Rc;

use rune::{El, col, el, row};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, popover};

use kit::{Cut, Level, Role, Room, ScrimData, Surface, SurfaceData, SurfaceParts, SurfaceWiring, Ui};

pub fn block() -> Surface {
    Surface { draw: Rc::new(surface), scrim: Rc::new(scrim), room: Rc::new(room), exit: None }
}

fn surface(ui: &Ui, data: &SurfaceData, parts: SurfaceParts, wiring: &SurfaceWiring) -> Vec<El> {
    match data.level {
        Level::Dialog => dialog(ui, data, parts, wiring),
        Level::Sheet => sheet(ui, data, parts, wiring),
    }
}

/// The widest a surface gets that asks for no width.
const WIDTH: f32 = 520.0;
/// Two lines of a dialog's title, and its row of buttons.
const TITLE_LINE: f32 = 20.0;
const BUTTONS: f32 = 28.0;
/// The gap under a dialog's header and between its parts.
const GAP: f32 = 14.0;
/// A dialog's dismiss button (×): the side of its square.
const DISMISS: f32 = 20.0;

fn room(ui: &Ui, data: &SurfaceData) -> Room {
    let (s7, width) = (ui.spacing().s7, data.width.unwrap_or(WIDTH));
    Room {
        width: data.window.map_or(width, |(w, _)| width.min(w - 2.0 * s7)) - 2.0 * s7,
        // The margin and the padding, over and under; the title; the gaps round the body.
        taken: 4.0 * s7 + 2.0 * TITLE_LINE + 2.0 * GAP + BUTTONS,
    }
}

/// In Dark it's lighter than the window, with a hairline border, so it stands out from what it covers.
fn dialog(ui: &Ui, data: &SurfaceData, parts: SurfaceParts, wiring: &SurfaceWiring) -> Vec<El> {
    let k = ui.tokens();
    let key = data.key;
    let dismiss = wiring.close(|_| {
        IconButton::new(k.glyph.close)
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Regular)
            .label("Close")
            .build(k)
            .size(DISMISS, DISMISS)
    });
    // Beside the ×, which hangs out by 2 points.
    let title_room = room(ui, data).width - ui.spacing().s6 - (DISMISS - 2.0);
    let title = ui.text(Role::Title, data.title).cut(Cut::Wrap).room(title_room).line(TITLE_LINE).build().key(format!("{key}-title"));
    let head = row()
        .key("header")
        .w_full()
        .gap(ui.spacing().s6)
        .items_start()
        .child(col().grow(1.0).min_w(0.0).child(title))
        .children(dismiss.map(|x| x.mt(-2.0).mr(-2.0)));
    let panel = col()
        .w_full()
        .max_w(data.width.unwrap_or(WIDTH))
        .padding(ui.spacing().s7)
        .gap(GAP)
        .child(head)
        .child(parts.body)
        .child(parts.buttons);
    // Dark: a wash of the text's color over the raised surface, lifting it off the window.
    let panel = match ui.colors().dialog_wash {
        Some(wash) => panel.radius(k.radius.lg).fill(wash),
        None => panel,
    };
    let panel = popover::raised(k, wiring.panel(panel), k.radius.lg);
    let panel = match ui.colors().dialog_fill {
        Some(fill) => panel.fill(fill),
        None => panel,
    };
    let panel = panel.border(1.0, ui.colors().dialog_edge).token_motion(k.motion.overlay);
    vec![el().key(format!("{key}-layer")).absolute(0.0, 0.0).w_full().h_full().padding(ui.spacing().s7).center().child(panel)]
}

fn scrim(ui: &Ui, data: &ScrimData) -> El {
    let scrim = el().fill(ui.tokens().c.scrim);
    match data.level {
        Level::Dialog => scrim,
        Level::Sheet => scrim.token_motion(ui.tokens().motion.overlay),
    }
}

/// What a sheet keeps free under it.
const SHEET_MARGIN: f32 = 20.0;

fn sheet(ui: &Ui, data: &SurfaceData, parts: SurfaceParts, wiring: &SurfaceWiring) -> Vec<El> {
    let k = ui.tokens();
    let key = data.key;
    let header = row()
        .key("header")
        .w_full()
        .px(ui.spacing().s7)
        .pt(ui.spacing().s7)
        .pb(ui.spacing().s4)
        .child(ui.text(Role::Title, data.title).line(16.0).build());
    let panel = col()
        .w_full()
        .shrink()
        .min_h(0.0)
        .max_w(data.width.unwrap_or(WIDTH))
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .box_shadow(rune::Shadow { spread: 0.5, color: k.c.border_base, ..Default::default() })
        .child(header)
        .child(parts.body)
        .child(col().w_full().px(ui.spacing().s7).py(ui.spacing().s5).child(parts.buttons))
        .token_motion(k.motion.overlay);
    let layer = col()
        .key(format!("{key}-layer"))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .px(ui.spacing().s7)
        // Under the title band, so the traffic lights in it never sit on the sheet.
        .pt(data.top)
        .pb(SHEET_MARGIN)
        .justify_center()
        .items_center()
        .child(wiring.panel(panel));
    vec![layer]
}
