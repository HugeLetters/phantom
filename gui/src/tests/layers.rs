//! What floats over a window's page, in its order ([`crate::ui::layer`]).

use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, el};

use crate::ui::{Asks, DialogButtons, Locals, Ui};

/// The scrim's key, in every window.
const SCRIM: &str = "modal-scrim";

const KEYS: [&str; 2] = ["lower", "upper"];

#[derive(Default)]
struct Window {
    locals: Locals,
    open: [bool; 2],
    note: bool,
}

fn view(s: &Window, _: &mut Cx<Window>) -> El {
    s.locals.begin();
    let ui = crate::style::Look::phantom(true).ui.in_window(&s.locals);
    let mut layer = vec![el().key("under").absolute(0.0, 0.0).size(10.0, 10.0)];
    for (i, key) in KEYS.into_iter().enumerate().filter(|(i, _)| s.open[*i]) {
        let asks = Asks { key, title: key, name: None, kind: None, window: Some((600.0, 400.0)) };
        let content = |ui: &Ui| {
            let verb = ui.button(format!("{key}-verb"), "OK").first_focus(true).on_press(|_: &mut Window| {}).build();
            (el().h(20.0), DialogButtons::new(verb))
        };
        let close = move |s: &mut Window| s.open[i] = false;
        ui.dialog(asks, content, close, |_, _, _| false, &mut layer);
    }
    layer.extend(s.note.then(|| el().key("over").absolute(0.0, 0.0).size(10.0, 10.0)));
    ui.root(el().key("page").w_full().h_full(), layer)
}

/// The scrim is under both, once; the topmost has the focus and Escape, and the one under it next.
#[test]
fn one_scrim_under_all_and_the_keys_are_the_topmost_ones() {
    let state = Window { open: [true, false], note: true, ..Default::default() };
    let mut rt = Runtime::new(state, view, (600.0, 400.0), Env { system_dark: true, scale: 1.0 });
    rt.poll = Some(|s, now, tx| s.locals.poll(now, tx));
    let settle = |rt: &mut Runtime<Window>| {
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
    };
    let order = |rt: &Runtime<Window>| {
        let keys = ["page", "under", SCRIM, "lower-dialog", "upper-dialog", "over"];
        let elements = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key);
        elements.filter(|k| keys.contains(&k.as_str())).collect::<Vec<_>>()
    };
    let focus = |rt: &Runtime<Window>| rt.elements().into_iter().find(|e| e.focused && !e.exiting).map(|e| e.path).unwrap_or_default();
    settle(&mut rt);
    assert_eq!(order(&rt), ["page", "under", SCRIM, "lower-dialog", "over"]);
    rt.update(|s, _| s.open[1] = true);
    settle(&mut rt);
    assert_eq!(order(&rt), ["page", "under", SCRIM, "lower-dialog", "upper-dialog", "over"]);
    assert!(focus(&rt).contains("upper-dialog"), "{}", focus(&rt));
    for (open, focused) in [([true, false], "lower-dialog"), ([false, false], "")] {
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        settle(&mut rt);
        assert_eq!(rt.state.open, open);
        assert!(focus(&rt).contains(focused), "{}", focus(&rt));
    }
    assert_eq!(order(&rt), ["page", "under", "over"]);
}
