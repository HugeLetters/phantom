//! The night of Jose's shop (#1324): it moves without the view, only in the window that's in front. When a window stands still
//! and why is `power_saving.rs` and `stars.rs`'s, for every style.

use rune::Runtime;

use super::asleep::Asleep;
use super::progress::in_style;
use super::{app_in, desk, settle, torrent};
use crate::model::settings::Tab;
use crate::service::MemoryService;
use crate::style::jose::JOSE;

/// Seconds once through its loop.
const LOOP: f32 = 697.142_9;

/// How far through its loop the heap is, by its light: the night is as far, or up to a fifth of a
/// second less. Both are shaded three times smaller than they show.
fn drawn<S: 'static>(rt: &Runtime<S>) -> f32 {
    // The night is 1,440 points wide in any window.
    let wide = [1440.0, rt.viewport().0].map(|wide| (wide / 3.0_f32).ceil() + 2.0);
    let all: Vec<(f32, f32)> =
        rt.element_shaders().iter().filter(|s| s.params[0][1] == 3.0).map(|s| (s.logical_size[0], s.params[0][0])).collect();
    let &[(night_wide, night), (heap_wide, at)] = &all[..] else { panic!("a night and a heap: {all:?}") };
    assert_eq!([night_wide, heap_wide], wide);
    assert!((-0.01..0.21).contains(&((at - night) * LOOP)), "the night at {night}, the heap at {at}");
    at
}

fn front<S: 'static>(window: &mut Asleep<S>, front: bool) {
    window.rt.window_focus(front);
    window.handle();
    window.pass(0.5);
}

/// `window` in front, then behind another.
fn moves_only_in_front<S: 'static>(window: &mut Asleep<S>, views: impl Fn(&S) -> u64) {
    front(window, true);
    let (built, before) = (views(&window.rt.state), drawn(&window.rt));
    let frames = window.pass(4.0);
    assert!((118..=121).contains(&frames), "{frames} frames in 4 s");
    let moved = (drawn(&window.rt) - before).rem_euclid(1.0) * LOOP;
    assert!((moved - 4.0).abs() < 0.1, "{moved} s of the loop in 4 s");
    assert_eq!(views(&window.rt.state), built, "no view is built for it");

    front(window, false);
    let at = drawn(&window.rt);
    assert_eq!(window.pass(60.0), 0, "behind another window: no frame in a minute");
    assert_eq!(drawn(&window.rt), at);
}

#[test]
fn the_sky_moves_in_the_window_in_front_alone_and_builds_no_view() {
    let mut d = desk(MemoryService::new().with_torrents(vec![torrent(0, "a")]).paused());
    in_style(&mut d.main, &JOSE);
    d.settle();
    crate::model::settings::open(&mut d.settings.state);
    crate::model::settings::show_tab(&mut d.settings.state, Tab::Network);
    d.settle();
    settle(&mut d.main);
    let mut main = Asleep::new(d.main, 3.0, |s| &s.screen.locals);
    let mut settings = Asleep::new(d.settings, 3.0, |s| &s.locals);
    main.rt.state.screen.locals.hold_turning(false);
    settings.rt.state.locals.hold_turning(false);
    moves_only_in_front(&mut main, |s| s.screen.locals.views());
    moves_only_in_front(&mut settings, |s| s.locals.views());
}

/// Under Reduce Motion it's the picture that was approved, and the window sleeps.
#[test]
fn under_reduce_motion_it_is_the_still_picture() {
    let mut rt = app_in(MemoryService::new().with_torrents(vec![torrent(0, "a")]).paused(), true);
    in_style(&mut rt, &JOSE);
    settle(&mut rt);
    let mut main = Asleep::new(rt, 3.0, |s| &s.screen.locals);
    main.rt.state.screen.locals.hold_turning(false);
    main.rt.set_system_reduced_motion(true);
    front(&mut main, true);
    assert!((drawn(&main.rt) * LOOP - 1.5).abs() < 0.001);
    assert_eq!(main.pass(60.0), 0, "no frame in a minute");
}

/// The still picture as it was approved, by two of its pixels: a comet flies over the night, and a lemon moon lies at the
/// window's side. What's enlarged isn't drawn without a graphics chip, so `nebula.rs` has the nebula's color.
#[test]
fn comets_and_the_heap_show() {
    let mut rt = app_in(MemoryService::new().paused(), true);
    // As large as the approved picture.
    rt.set_viewport((960.0, 600.0), 2.0);
    in_style(&mut rt, &JOSE);
    rt.set_system_reduced_motion(true);
    settle(&mut rt);
    let mut main = Asleep::new(rt, 3.0, |s| &s.screen.locals);
    front(&mut main, true);
    let (wide, high) = main.rt.viewport();
    let pixels = main.pixels();
    let scale = ((pixels.len() / 4) as f32 / (wide * high)).sqrt();
    // The mean color of a square two points large.
    let color = |x: f32, y: f32| -> [i32; 3] {
        let (row, side) = ((wide * scale) as usize, (2.0 * scale) as usize);
        let from = [x, y].map(|at| (at * scale) as usize);
        let all = (0..side * side).map(|n| ((from[1] + n / side) * row + from[0] + n % side) * 4);
        let sum = all.fold([0i32; 3], |sum, at| std::array::from_fn(|i| sum[i] + i32::from(pixels[at + i])));
        sum.map(|all| all / (side * side) as i32)
    };
    let moon = color(1.0, 389.0);
    assert!(moon[0] > 200 && moon[0] > moon[2] + 100, "the moon: {moon:?}");
    let comet = (205..=220).map(|y| color(515.0, y as f32)).max_by_key(|c| c[1]).expect("a color");
    assert!(comet[1] > 90 && comet[1] > comet[2] + 20, "the comet: {comet:?}");
}
