//! The dialogs of Jose's shop (#1324): signs hung from a moon, whose lemon sheets and stars move without the view.

use rune::{Key, KeyEvent, Mods, Runtime};

use super::asleep::Asleep;
use super::progress::in_style;
use super::{FRAME, app, right_click_row, settle, wait, with_an_album};
use crate::model::Phantom;
use crate::style::jose::JOSE;

fn ask(rt: &mut Runtime<Phantom>) {
    let item = |n: u64| crate::model::opening::Item {
        path: format!("/srv/Season/Episode {n}.mkv").into(),
        of: Some(n),
        unfinished: None,
        how: crate::platform::Show::Open,
    };
    rt.update(move |s, _| {
        s.open_many =
            Some(crate::model::opening::OpenMany { what: crate::model::opening::What::Torrents, items: (1..=12).map(item).collect() })
    });
}

/// The dialog that asks before twelve torrents open, in a window of `size`, its sky held still.
fn open(size: (f32, f32)) -> Runtime<Phantom> {
    let mut rt = app(with_an_album().paused());
    in_style(&mut rt, &JOSE);
    rt.set_viewport(size, 2.0);
    settle(&mut rt);
    rt.state.screen.locals.hold_turning(true);
    ask(&mut rt);
    wait(&mut rt, 1.5);
    rt
}

#[test]
fn a_dialogs_sheets_and_stars_move_without_the_view_and_stand_still_under_reduce_motion() {
    let mut window = Asleep::new(open((960.0, 600.0)), 0.5, |s| &s.screen.locals);
    let built = window.rt.state.screen.locals.views();
    let frames = window.pass(2.0);
    assert!((55..=65).contains(&frames), "thirty a second: {frames} in 2 s");
    assert_eq!(window.rt.state.screen.locals.views(), built, "no view is built for what moves");
    window.rt.set_system_reduced_motion(true);
    window.handle();
    window.pass(2.0);
    assert_eq!(window.pass(5.0), 0, "under Reduce Motion the window sleeps");
}

#[test]
fn a_dialog_and_a_menu_come_without_the_view() {
    let mut rt = app(with_an_album().paused());
    in_style(&mut rt, &JOSE);
    settle(&mut rt);
    let mut comes = |rt: &mut Runtime<Phantom>, frames: u32| {
        // The first builds it, and the one after it what that took the focus for.
        (0..3).for_each(|_| _ = rt.frame(FRAME));
        let built = rt.state.screen.locals.views();
        (0..frames).for_each(|_| _ = rt.frame(FRAME));
        assert_eq!(rt.state.screen.locals.views(), built, "no view is built on the way");
    };
    rt.state.screen.locals.hold_turning(true);
    ask(&mut rt);
    comes(&mut rt, 60);
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    wait(&mut rt, 1.0);
    right_click_row(&mut rt, 1);
    comes(&mut rt, 20);
    assert!(rt.elements().iter().any(|e| e.role == "menu"), "the menu opened");
}

#[test]
fn a_dialog_fits_the_smallest_window() {
    let size = crate::model::zoom::MAIN_MIN;
    let rt = open(size);
    let drawn = rt.elements();
    for key in ["open-many-dialog", "open-many-title", "open-many-body", "open-many-cancel", "open-many-open", "close"] {
        let [x, y, w, h] = drawn.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} drawn")).rect;
        assert!(x >= 0.0 && y >= 0.0 && x + w <= size.0 && y + h <= size.1, "{key} at {x}, {y}, {w} × {h} in {size:?}");
    }
}
