//! The stars on Phantom Thieves' poster: they move without the view, a few pictures a second, only while Phantom is
//! in front, and Phantom's own look has none.

use rune::Runtime;

use super::asleep::Asleep;
use super::progress::in_style;
use super::{FRAME, desk, settle, torrent};
use crate::model::Phantom;
use crate::model::settings::{SettingsWindow, Tab};
use crate::platform::front::Front;
use crate::platform::power::Power;
use crate::service::MemoryService;
use crate::style::AppStyle;
use crate::style::phantom::PHANTOM;
use crate::style::thieves::THIEVES;
use crate::windows::Which;

/// Both windows in `style`, at rest and in front: paused torrents, and Settings on Network.
fn windows(style: &'static dyn AppStyle) -> (Asleep<Phantom>, Asleep<SettingsWindow>) {
    let mut d = desk(MemoryService::new().with_torrents(vec![torrent(0, "a"), torrent(1, "b")]).paused());
    in_style(&mut d.main, style);
    d.settle();
    crate::model::settings::open(&mut d.settings.state);
    crate::model::settings::show_tab(&mut d.settings.state, Tab::Network);
    d.settle();
    settle(&mut d.main);
    let mut both = (Asleep::new(d.main, 3.0, |s| &s.screen.locals), Asleep::new(d.settings, 3.0, |s| &s.locals));
    both.0.rt.state.screen.locals.hold_turning(false);
    both.1.rt.state.locals.hold_turning(false);
    front(&mut both.0, true);
    front(&mut both.1, true);
    both
}

fn front<S: 'static>(window: &mut Asleep<S>, front: bool) {
    window.rt.window_focus(front);
    window.handle();
    window.pass(0.5);
}

/// How far the stars are through their cycle: every strip of them the same.
fn turn<S: 'static>(rt: &Runtime<S>) -> f32 {
    let at: Vec<f32> = rt.element_shaders().iter().map(|s| s.params[0][0]).collect();
    assert!(!at.is_empty() && at.iter().all(|a| *a == at[0]), "{at:?}");
    at[0]
}

/// Fifteen pictures a second and no view built for one; a cycle takes as long as decided.
#[test]
fn the_stars_move_fifteen_times_a_second_without_the_view() {
    fn moves<S: 'static>(mut window: Asleep<S>, views: impl Fn(&S) -> u64) {
        let (built, before) = (views(&window.rt.state), turn(&window.rt));
        let frames = window.pass(4.0);
        assert!((58..=61).contains(&frames), "{frames} frames in 4 s");
        let moved = (turn(&window.rt) - before).rem_euclid(1.0);
        assert!((moved - 4.0 / (356.0 / 60.0)).abs() < 0.02, "{moved} of a cycle in 4 s");
        assert_eq!(views(&window.rt.state), built, "no view is built for them");
    }
    let (main, settings) = windows(&THIEVES);
    moves(main, |s| s.screen.locals.views());
    moves(settings, |s| s.locals.views());
}

/// Each reason to stand still leaves the window asleep, at the picture it was at; without it they go on from there.
#[test]
fn the_stars_stand_still_and_the_window_sleeps() {
    let (mut main, _) = windows(&THIEVES);
    let power = Power::default();
    main.rt.state.screen.locals.follow_power({
        let power = power.clone();
        move || power.state()
    });
    let set_power = |w: &mut Asleep<Phantom>, saving| {
        power.set(|p| p.saving = saving);
        w.handle();
    };
    type Set<'a> = Box<dyn Fn(&mut Asleep<Phantom>, bool) + 'a>;
    let reasons: [(&str, Set<'_>); 3] = [
        ("another app is in front", Box::new(|w, on| front(w, !on))),
        (
            "it's hidden or covered",
            Box::new(|w, on| {
                w.rt.set_live_visible(!on);
                w.handle();
            }),
        ),
        ("the system saves power", Box::new(set_power)),
    ];
    for (why, set) in reasons {
        assert!(main.pass(1.0) >= 14, "moving before {why}");
        set(&mut main, true);
        main.pass(0.2);
        let at = turn(&main.rt);
        assert_eq!(main.pass(60.0), 0, "{why}: no frame in a minute");
        assert_eq!(turn(&main.rt), at, "{why}: they stand");
        set(&mut main, false);
        main.pass(0.2);
        let gone = (turn(&main.rt) - at).rem_euclid(1.0);
        assert!(gone < 0.2, "after {why} they go on from where they were, not {gone} of a cycle on");
        assert!(main.pass(1.0) >= 14, "moving after {why}");
    }
}

/// Under Reduce Motion the stars are the still picture and the window sleeps.
#[test]
fn under_reduce_motion_the_stars_are_the_still_picture() {
    let (mut main, _) = windows(&THIEVES);
    main.rt.set_system_reduced_motion(true);
    main.handle();
    main.pass(1.0);
    assert!(turn(&main.rt) < 0.0);
    assert_eq!(main.pass(60.0), 0, "no frame in a minute");
}

/// The app in front counts, not which window has the keys: they go on in the one behind the other.
#[test]
fn the_stars_move_in_both_windows_while_either_has_the_keys() {
    let (mut main, mut settings) = windows(&THIEVES);
    let shared = Front::default();
    let in_front = shared.clone();
    main.rt.state.screen.locals.follow_front(move |keys| in_front.is_with(Which::Main, keys));
    settings.rt.state.locals.follow_front(move |keys| shared.is_with(Which::Settings, keys));
    front(&mut settings, true);
    front(&mut main, false);
    assert!(main.pass(1.0) >= 14 && settings.pass(1.0) >= 14, "Settings has the keys");
    front(&mut settings, false);
    main.handle();
    main.pass(0.5);
    assert_eq!((main.pass(30.0), settings.pass(30.0)), (0, 0), "another app is in front");
}

/// Phantom's own look has no stars, and at rest draws nothing.
#[test]
fn phantoms_own_window_sleeps_in_front() {
    let (mut main, mut settings) = windows(&PHANTOM);
    assert!(main.rt.element_shaders().is_empty() && settings.rt.element_shaders().is_empty());
    assert_eq!((main.pass(10.0), settings.pass(10.0)), (0, 0));
}

/// They're drawn only where the panes and the status bar leave them open, a pane once it stands still: resized, or
/// with a pane opening, the window has them everywhere until then.
#[test]
fn nothing_is_drawn_under_the_panes() {
    fn area(rt: &Runtime<Phantom>) -> f32 {
        rt.element_shaders().iter().map(|s| s.logical_size[0] * s.logical_size[1]).sum()
    }
    let (mut main, _) = windows(&THIEVES);
    let (w, h) = (960.0, 600.0);
    main.rt.set_viewport((w, h), 1.0);
    main.handle();
    main.pass(0.1);
    let whole = area(&main.rt);
    assert!(whole > 0.5 * w * h, "{whole}: from the shard's edge to the window's side");
    main.pass(1.0);
    let open = area(&main.rt);
    assert!(open < 0.25 * whole, "{open} of {whole}");
    // From the first frame at another size on: the panes' old places say nothing of the new window.
    main.rt.set_viewport((w, h + 40.0), 1.0);
    main.rt.frame(FRAME);
    assert!(area(&main.rt) > whole, "in a resize");
    main.pass(1.0);
    assert!(area(&main.rt) < 0.25 * whole, "after it");
    // From the first frame a pane opens in on: it takes its place from the list, which hid the stars there.
    main.rt.update(|s, _| s.table.select("1"));
    let opened = (0..60).any(|_| {
        main.rt.frame(FRAME);
        main.rt.find("details").is_some()
    });
    assert!(opened && area(&main.rt) > whole, "as the details open");
    main.pass(1.0);
    assert!(area(&main.rt) < 0.25 * whole, "once they're open");
}

/// They're under everything: what's drawn before them is the window's own black, and nothing else.
#[test]
fn the_stars_are_under_all_the_window_draws() {
    let (mut main, mut settings) = windows(&THIEVES);
    main.rt.frame(FRAME);
    settings.rt.frame(FRAME);
    for (which, at) in
        [("main", main.rt.element_shaders()[0].layer_instance), ("Settings", settings.rt.element_shaders()[0].layer_instance)]
    {
        assert!(at <= 2, "{which}: {at} drawn before the stars");
    }
}
