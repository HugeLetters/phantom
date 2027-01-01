//! Phantom Thieves' frame goes by what it's told of a surface.

use std::rc::Rc;

use rune::{Cx, Env, KeyEvent, Runtime, Tx, col, el};

use crate::style::{Look, ThemeHalf, thieves::THIEVES};
use crate::ui::surface::{Acts, SurfaceData, SurfaceParts};
use crate::ui::{Level, Locals, Ui};

struct Window {
    ui: Ui,
    locals: Locals,
    level: Level,
    width: Option<f32>,
    closes: bool,
    pad: f32,
}

/// The sides of the body's content and of the buttons, whether there's a ×, and the picture.
fn drawn(level: Level, width: Option<f32>, closes: bool, pad: f32) -> ([[f32; 2]; 2], bool, Vec<u8>) {
    let view = |s: &Window, cx: &mut Cx<Window>| {
        s.locals.begin();
        let ui = s.ui.in_window(&s.locals);
        // As Reduce Motion has it: open at once.
        ui.motion(cx);
        let data = SurfaceData {
            key: "t",
            level: s.level,
            kind: None,
            window: Some((900.0, 500.0)),
            top: 0.0,
            width: s.width,
            closes: s.closes,
            title: "Title",
            name_in_title: None,
            gone: Default::default(),
        };
        let content = el().key("content").w_full().h(60.0).fill(rune::Color::WHITE);
        let body = col().key("body").w_full().px(s.pad).child(content);
        let parts = |_: &Ui| SurfaceParts { body, body_pad: s.pad, buttons: el().key("buttons").w_full().h(28.0) };
        let acts = Acts { on_close: Rc::new(|_: &mut Window| {}), on_key: Rc::new(|_: &mut Window, _: &KeyEvent, _: &mut Tx| false) };
        let mut layer = Vec::new();
        ui.surface(&data, parts, acts, &mut layer);
        ui.root(el().key("page").w_full().h_full(), layer)
    };
    let ui = Look::build(&ThemeHalf::defaults(&THIEVES)).ui;
    let state = Window { ui, locals: Locals::default(), level, width, closes, pad };
    let mut rt = Runtime::new(state, view, (900.0, 500.0), Env { system_dark: true, scale: 1.0 });
    rt.poll = Some(|s, now, tx| s.locals.poll(now, tx));
    rt.set_system_reduced_motion(true);
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
        rt.settle_all();
    }
    let elements = rt.elements();
    let sides = |key: &str| {
        let [x, _, w, _] = elements.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect;
        [x, x + w]
    };
    let found = ([sides("content"), sides("buttons")], elements.iter().any(|e| e.key.as_deref() == Some("close")));
    let root = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU").rgba().to_vec();
    (found.0, found.1, root)
}

/// Phantom Thieves' frame goes by what it's told of a surface, never by which of Phantom's it is (#1552): its
/// width, whether it closes, and its body's padding, each alone.
#[test]
fn a_style_draws_a_surface_by_what_its_told() {
    for (width, closes, pad) in [(None, true, 0.0), (Some(700.0), false, 16.0), (Some(600.0), true, 24.0), (None, false, 9.0)] {
        let what = format!("{width:?} wide, closes: {closes}, padded {pad}");
        let [dialog, sheet] = [Level::Dialog, Level::Sheet].map(|level| drawn(level, width, closes, pad));
        assert!(dialog.2 == sheet.2, "{what}: the same picture");
        let ([content, buttons], has_close, _) = dialog;
        assert_eq!(content, buttons, "{what}: the body's content is in line with the buttons");
        assert_eq!(content[1] - content[0], width.unwrap_or(484.0), "{what}");
        assert_eq!(has_close, closes, "{what}");
    }
}
