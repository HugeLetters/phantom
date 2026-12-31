//! The command palette of Jose's shop (#1324): its stars float without the view, and under Reduce Motion nothing in it moves.

use super::asleep::Asleep;
use super::progress::in_style;
use super::{app, settle, wait, with_an_album};
use crate::style::jose::JOSE;

#[test]
fn its_stars_float_without_the_view_and_stand_still_under_reduce_motion() {
    let mut rt = app(with_an_album().paused());
    in_style(&mut rt, &JOSE);
    settle(&mut rt);
    rt.state.screen.locals.hold_turning(true);
    rt.key(crate::shortcuts::keys(crate::commands::InApp::Palette)[0].event());
    settle(&mut rt);
    wait(&mut rt, 1.5);
    let mut window = Asleep::new(rt, 0.5, |s| &s.screen.locals);
    let built = window.rt.state.screen.locals.views();
    let frames = window.pass(2.0);
    assert!(frames > 30, "the stars drift: {frames} frames in 2 s");
    assert_eq!(window.rt.state.screen.locals.views(), built, "no view is built for them");
    window.rt.set_system_reduced_motion(true);
    window.handle();
    window.pass(2.0);
    // The field's caret still blinks.
    let still = window.pass(4.0);
    assert!(still <= 10, "under Reduce Motion nothing but the caret draws: {still} frames in 4 s");
}
