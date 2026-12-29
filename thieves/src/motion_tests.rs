//! Reduce Motion, or the theme's Motion, in the controls: what moves on a spring is where it ends in the first
//! frame.

use kit::{Locals, ToggleKind, Ui};
use rune::{El, TextEdit};

use super::built;

const KINDS: [&str; 6] = ["switch", "two values", "checkbox", "refused field", "button", "dropdown"];

struct One {
    ui: Ui,
    locals: Locals,
    kind: &'static str,
    edit: TextEdit,
    /// What the control shows: on, the second value or refused.
    changed: bool,
}

fn one(s: &One, cx: &mut rune::Cx<One>) -> El {
    s.locals.begin();
    let ui = s.ui.in_window(&s.locals);
    ui.motion(cx);
    let control = match s.kind {
        "switch" => ui.toggle("p", "UPnP", s.changed, ToggleKind::Switch).on_toggle(|_: &mut One| {}).build(),
        "checkbox" => ui.toggle("p", "All", s.changed, ToggleKind::Checkbox).on_toggle(|_: &mut One| {}).build(),
        "two values" => ui.segments("p", "Space", &["sRGB", "P3"], usize::from(s.changed)).on_pick(|_: &mut One, _| {}),
        "refused field" => ui.text_field("p", &s.edit, "Link").width(150.0).refused(s.changed).build(),
        "button" => ui.button("p", "Add").on_press(|_: &mut One| {}).build(),
        _ => ui.button("p", "Square").opens(false).on_press(|_: &mut One| {}).build(),
    };
    rune::el().key("all").w_full().h_full().center().child(control)
}

/// Whether `kind`, changed while the system does or doesn't reduce motion, is drawn in the first frame as it ends.
fn lands_at_once(kind: &'static str, system: bool) -> bool {
    let state = One { ui: Ui::of(built()), locals: Locals::default(), kind, edit: TextEdit::new("link"), changed: false };
    let mut rt = rune::Runtime::new(state, one, (200.0, 100.0), rune::Env { system_dark: true, scale: 2.0 });
    rt.poll = Some(|s, now, tx| s.locals.poll(now, tx));
    rt.state.locals.set_focused(true);
    rt.set_system_reduced_motion(system);
    let frames = |rt: &mut rune::Runtime<One>, n: usize| {
        for _ in 0..n {
            rt.frame(1.0 / 60.0);
        }
        rt.capture_subtree_pixels("all").expect("drawn without a graphics chip").rgba().to_vec()
    };
    let before = frames(&mut rt, 30);
    // A button is hovered; the rest change value. (A button turning off fades its colours, which Reduce Motion keeps.)
    if matches!(kind, "button" | "dropdown") {
        rt.pointer_move(100.0, 50.0);
    } else {
        rt.update(|s, _| s.changed = true);
    }
    let first = frames(&mut rt, 1);
    let ended = frames(&mut rt, 120);
    assert!(before != ended, "{kind}: the change shows");
    first == ended
}

#[test]
fn each_control_moves_unless_motion_is_reduced() {
    for kind in KINDS {
        assert!(!lands_at_once(kind, false), "{kind} moves");
        assert!(lands_at_once(kind, true), "{kind} is there at once under Reduce Motion");
    }
}
