//! The keyboard's comet on a button of Jose's shop (#1324): it runs without the view, in the window in front alone, on the button
//! with the focus alone, and stands still under Reduce Motion.

use super::asleep::Asleep;
use super::progress::in_style;
use super::{app, settle, wait};
use crate::model::Phantom;
use crate::style::jose::JOSE;

/// The shop's window with its sky held still, so that what's drawn again is the comet's; nothing in its list moves.
fn window() -> Asleep<Phantom> {
    let mut rt = app(crate::service::MemoryService::new().paused());
    in_style(&mut rt, &JOSE);
    settle(&mut rt);
    wait(&mut rt, 1.0);
    Asleep::new(rt, 2.0, |s| &s.screen.locals)
}

fn focus(window: &mut Asleep<Phantom>, key: &'static str) {
    window.rt.update(move |_, tx| tx.focus(key, true));
    window.handle();
    window.pass(1.5);
}

#[test]
fn the_comet_runs_only_where_the_focus_is_and_builds_no_view() {
    let mut window = window();
    assert_eq!(window.pass(5.0), 0, "no focus, no comet");
    let rest = window.pixels();
    focus(&mut window, "add-file");
    let built = window.rt.state.screen.locals.views();
    let frames = window.pass(2.0);
    assert!((55..=65).contains(&frames), "thirty a second: {frames} in 2 s");
    assert_eq!(window.rt.state.screen.locals.views(), built, "no view is built for it");
    let lit = window.pixels();
    assert!(lit != rest, "the focused button has its comet");

    window.rt.window_focus(false);
    window.handle();
    window.pass(1.0);
    assert!(window.pixels() == rest, "none in a window behind another");
    assert_eq!(window.pass(5.0), 0, "and nothing runs there");
}

#[test]
fn under_reduce_motion_the_comet_is_there_at_once_and_stands_still() {
    let mut window = window();
    window.rt.set_system_reduced_motion(true);
    window.handle();
    window.pass(1.0);
    let rest = window.pixels();
    focus(&mut window, "add-file");
    let lit = window.pixels();
    assert!(lit != rest, "it's there");
    assert_eq!(window.pass(5.0), 0, "the window sleeps");
    assert!(window.pixels() == lit);
}
