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

/// How many pixels round `key` are within a hair of `color`.
fn colored(window: &mut Asleep<Phantom>, key: &str, color: u32) -> usize {
    let suffix = format!("/{key}");
    let e = window.rt.elements().into_iter().find(|e| !e.exiting && e.path.ends_with(&suffix));
    let [x, y, w, h] = e.unwrap_or_else(|| panic!("no {key}")).rect;
    let pixels = window.rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
    let across = pixels.size().0 as usize;
    let scale = across as f32 / window.rt.viewport().0;
    let at = |v: f32| (v * scale) as usize;
    let [_, r, g, b] = color.to_be_bytes();
    let around: Vec<u8> = (at(y - 14.0)..at(y + h + 14.0))
        .flat_map(|row| pixels.rgba()[4 * (row * across + at(x - 14.0))..4 * (row * across + at(x + w + 14.0))].to_vec())
        .collect();
    around.chunks(4).filter(|p| p.iter().zip([r, g, b]).all(|(&p, c)| p.abs_diff(c) <= 6)).count()
}

#[test]
fn a_focused_destructive_button_has_a_blue_rim_and_no_comet() {
    /// The rim's blue, and the comet's cyan.
    const RIM: u32 = 0x3f9dff;
    const COMET: u32 = 0x8ff4ff;
    let mut window = window();
    window.rt.set_system_reduced_motion(true);
    window.rt.update(|s, _| s.replacing = crate::model::replacing::showing_yours(&["Album"], &["Album/Song.flac"]));
    window.handle();
    window.pass(1.0);
    focus(&mut window, "replace-keep");
    assert!(colored(&mut window, "replace-keep", COMET) > 100, "an ordinary button has the comet");
    assert_eq!(colored(&mut window, "replace-replace", RIM), 0, "no rim without the focus");
    focus(&mut window, "replace-replace");
    assert!(colored(&mut window, "replace-replace", RIM) > 500, "the rim");
    assert_eq!(colored(&mut window, "replace-replace", COMET), 0, "and no comet");
}
