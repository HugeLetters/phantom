//! Persona 3 Reload's sceneries (#12): they move without the view, a few pictures a second, only in the window that's in
//! front, and only a list dims them. When a window stands still and why is `power_saving.rs` and `stars.rs`'s, for every style.

use rune::Runtime;

use super::asleep::Asleep;
use super::{app_in, desk, settle, torrent};
use crate::model::Phantom;
use crate::model::settings::Tab;
use crate::service::MemoryService;
use crate::style::ThemeHalf;
use crate::style::reload::{DARK_HOUR, FAST, FULL_MOON, Reload, SLOW, SMOOTH, WATER};
use crate::style::setting::Value;
use crate::style::theme::Appearance;

fn in_look(rt: &mut Runtime<Phantom>, look: &'static Reload, water: Option<&'static str>) {
    let mut half = ThemeHalf::defaults(look);
    if let Some(water) = water {
        assert!(half.settings.set(WATER, Value::Choice(water)));
    }
    rt.update(|s, _| s.looks.borrow_mut().set(Appearance::Dark, half));
}

/// What the scenery is drawn from: how far through its loop it is, and whether a list lies on it.
pub(super) fn drawn<S: 'static>(rt: &Runtime<S>) -> [f32; 2] {
    // The window's; letters that shutter have one of their own.
    let window = rt.viewport();
    let all: Vec<_> = rt.element_shaders().iter().filter(|s| s.logical_size == [window.0, window.1]).collect();
    assert_eq!(all.len(), 1, "one picture as large as the window");
    [all[0].params[0][0], all[0].params[0][1]]
}

fn front<S: 'static>(window: &mut Asleep<S>, front: bool) {
    window.rt.window_focus(front);
    window.handle();
    window.pass(0.5);
}

#[test]
fn dark_hour_moves_in_the_window_in_front_alone_and_builds_no_view() {
    moves_in_the_window_in_front_alone(&DARK_HOUR, None, 15.0);
}

/// A window wakes no more often than its water steps, and Smooth is what it does unless told otherwise.
#[test]
fn full_moon_moves_in_the_window_in_front_alone_and_builds_no_view() {
    for (water, pictures) in [(None, 20.0), (Some(SLOW), 20.0 / 3.0), (Some(FAST), 20.0 / 3.0), (Some(SMOOTH), 20.0)] {
        moves_in_the_window_in_front_alone(&FULL_MOON, water, pictures);
    }
}

/// Only Fast water is quick; Smooth's is Slow's in more steps.
#[test]
fn only_fast_water_is_quick() {
    let mut rt = app_in(MemoryService::new().with_torrents(vec![torrent(0, "a")]).paused(), true);
    for (water, quick) in [(None, 0.0), (Some(FAST), 1.0), (Some(SMOOTH), 0.0), (Some(SLOW), 0.0)] {
        in_look(&mut rt, &FULL_MOON, water);
        settle(&mut rt);
        assert_eq!(rt.element_shaders()[0].params[0][3], quick, "{water:?}");
    }
}

/// `pictures` a second, of `look` with its `water` if that's set.
fn moves_in_the_window_in_front_alone(look: &'static Reload, water: Option<&'static str>, pictures: f64) {
    let mut d = desk(MemoryService::new().with_torrents(vec![torrent(0, "a")]).paused());
    in_look(&mut d.main, look, water);
    d.settle();
    crate::model::settings::open(&mut d.settings.state);
    crate::model::settings::show_tab(&mut d.settings.state, Tab::Network);
    d.settle();
    settle(&mut d.main);
    let settings = drawn(&d.settings);
    assert_eq!(settings[1], 0.0, "Settings has its text on cards");

    let mut main = Asleep::new(d.main, 3.0, |s| &s.screen.locals);
    main.rt.state.screen.locals.hold_turning(false);
    front(&mut main, true);
    let (built, [before, list]) = (main.rt.state.screen.locals.views(), drawn(&main.rt));
    assert_eq!(list, 1.0, "the list lies on it");
    let frames = main.pass(4.0);
    assert!((-2.0..=1.0).contains(&(frames as f64 - 4.0 * pictures)), "{water:?}: {frames} frames in 4 s");
    let moved = (drawn(&main.rt)[0] - before).rem_euclid(1.0) * 512.0;
    assert!((moved - 4.0).abs() < 0.16, "{water:?}: {moved} s of the loop in 4 s");
    assert_eq!(main.rt.state.screen.locals.views(), built, "no view is built for it");

    front(&mut main, false);
    let at = drawn(&main.rt);
    assert_eq!(main.pass(60.0), 0, "behind another window: no frame in a minute");
    assert_eq!(drawn(&main.rt), at);
}

/// Each strip of a scenery has a helper, a small picture drawn just before it at the same moment of the loop, so that few
/// pixels work out what costs most. Dark Hour's says where feathers, flakes and stars may be, a pixel for every 16 of the
/// strip's each way. Full Moon's says so of what floats, and has the waves and the surface's patches in columns beside that,
/// as high as the strip. Without them the pictures are the same, and at 1728 by 1080 points cost the graphics chip a fifth
/// and a quarter more.
#[test]
fn each_strip_of_a_scenery_has_its_helper() {
    let squares = |points: f32| (points / 16.0).ceil() + 1.0;
    for (w, h, strips, columns) in [(960.0, 600.0, 1, 513.0), (1728.0, 1080.0, 3, 650.0), (1728.0, 2000.0, 2, 650.0)] {
        for look in [&DARK_HOUR, &FULL_MOON] {
            let mut rt = app_in(MemoryService::new().with_torrents(vec![torrent(0, "a")]).paused(), true);
            in_look(&mut rt, look, None);
            rt.set_viewport((w, h), 2.0);
            (0..3).for_each(|_| settle(&mut rt));
            let (scenes, helpers): (Vec<_>, Vec<_>) = rt.element_shaders().iter().partition(|s| s.logical_size[0] == w);
            assert_eq!([scenes.len(), helpers.len()], [strips; 2], "{look} at {w} by {h}");
            let mut top = 0.0;
            for (scene, helper) in scenes.iter().zip(&helpers) {
                let high = scene.logical_size[1];
                let moment = scene.params[0][0];
                if std::ptr::eq(look, &DARK_HOUR) {
                    assert_eq!(helper.logical_size, [squares(w), squares(high)], "{w} by {h}");
                    assert_eq!(helper.params[0], [moment, top, w, h], "the same moment, and where the strip is");
                } else {
                    // 512 points of columns for the 752 units with waves, and more for a window that shows more.
                    assert_eq!(helper.logical_size, [squares(w) + columns, high], "{w} by {h}");
                    assert_eq!([helper.params[0][0], helper.params[1][1]], [moment, top], "the same moment, and where the strip is");
                    assert_eq!([helper.params[6][3], helper.params[7][0]], [w, h]);
                }
                top += high;
            }
        }
    }
}

/// Each picture of the scenery drawn in the next `frames`, `each` run before every one: the window's clock, and how many seconds
/// through its loop it is.
fn pictures(main: &mut Asleep<Phantom>, frames: usize, mut each: impl FnMut(&mut Runtime<Phantom>)) -> Vec<[f64; 2]> {
    let mut all: Vec<[f64; 2]> = Vec::new();
    for _ in 0..frames {
        each(&mut main.rt);
        main.handle();
        let size = main.rt.viewport();
        let Some(at) = main.rt.element_shaders().iter().find(|s| s.logical_size == [size.0, size.1]).map(|s| s.params[0][0]) else {
            continue;
        };
        let at = f64::from(at) * 512.0;
        if all.last().is_none_or(|[_, last]| *last != at) {
            all.push([main.rt.clock(), at]);
        }
    }
    all
}

/// While a dialog or the pane comes or goes, or the list scrolls, its pictures are further apart, so that fewer frames of that
/// are late; they never stop, and each is the moment it would have been.
#[test]
fn it_draws_fewer_pictures_while_something_else_moves() {
    for (look, water, rest) in [(&FULL_MOON, Some(SMOOTH), 20.0), (&DARK_HOUR, None, 15.0)] {
        let paused = MemoryService::new().with_torrents((0..80).map(|i| torrent(i, "a")).collect()).paused().holding("/Films");
        let mut rt = app_in(paused, true);
        in_look(&mut rt, look, water);
        settle(&mut rt);
        let mut main = Asleep::new(rt, 3.0, |s| &s.screen.locals);
        main.rt.state.screen.locals.hold_turning(false);
        front(&mut main, true);
        let own_pace = |main: &mut Asleep<Phantom>, when: &str| {
            pictures(main, 180, |_| {});
            let many = pictures(main, 120, |_| {}).len() as f64;
            assert!((many - 2.0 * rest).abs() <= 1.5, "{look}: {many} pictures in 2 s {when}");
        };
        own_pace(&mut main, "at rest");
        type Sets = fn(&mut Runtime<Phantom>);
        let films = |rt: &mut Runtime<Phantom>| {
            rt.update(|s, _| crate::model::moving::start(s, vec![0], proto::platform::test_path("/Films")));
        };
        let moves: [(&str, usize, Sets, Sets); 4] = [
            ("the pane opens", 30, |rt| rt.update(|s, _| s.table.select("0")), |_| {}),
            ("the pane closes", 18, |rt| rt.update(|s, _| s.table.clear_selection()), |_| {}),
            ("the list scrolls", 60, |_| {}, |rt| rt.wheel(400.0, 300.0, -4.0)),
            ("a dialog opens", 60, films, |_| {}),
        ];
        for (what, frames, sets_off, each) in moves {
            sets_off(&mut main.rt);
            // It's on its way from the second frame on.
            (0..2).for_each(|_| {
                each(&mut main.rt);
                main.handle();
            });
            let seen = pictures(&mut main, frames, each);
            assert!(seen.len() >= 2, "{look}: it goes on as {what}");
            for two in seen[1..].windows(2) {
                let [clock, at] = [0, 1].map(|i| two[1][i] - two[0][i]);
                assert!((0.13..0.18).contains(&clock), "{look}: {clock} s apart as {what}");
                assert!((clock - at).abs() < 0.01, "{look}: {at} s of the loop in {clock} s as {what}");
            }
            own_pace(&mut main, &format!("after {what}"));
        }
    }
}

/// While the list scrolls in a large window, each frame has at most one new piece of the scenery, and what shows is one moment of
/// it from top to bottom. At rest a picture is one frame's.
#[test]
fn a_large_window_makes_its_scenery_piece_by_piece_while_something_else_moves() {
    const SIZE: (f32, f32) = (1728.0, 1080.0);
    for look in [&FULL_MOON, &DARK_HOUR] {
        let paused = MemoryService::new().with_torrents((0..200).map(|i| torrent(i, "a")).collect()).paused();
        let mut rt = app_in(paused, true);
        in_look(&mut rt, look, None);
        rt.set_viewport(SIZE, 2.0);
        (0..3).for_each(|_| settle(&mut rt));
        let mut main = Asleep::new(rt, 3.0, |s| &s.screen.locals);
        main.rt.state.screen.locals.hold_turning(false);
        front(&mut main, true);
        // The moments of the strips there are, from the back: first those of the picture that's being made.
        let moments = |main: &Asleep<Phantom>| -> Vec<f32> {
            main.rt.element_shaders().iter().filter(|s| s.logical_size[0] == SIZE.0).map(|s| s.params[0][0]).collect()
        };
        for _ in 0..60 {
            main.handle();
            let all = moments(&main);
            assert!(all.len() == 3 && all.iter().all(|at| *at == all[0]), "{look}: whole at rest, {all:?}");
        }
        let (mut last, mut made) = (vec![], [0_usize; 3]);
        for frame in 0..90 {
            main.rt.wheel(400.0, 300.0, -24.0);
            main.handle();
            let all = moments(&main);
            let (coming, shows) = all.split_at(all.len() - 3);
            assert!(shows.iter().all(|at| *at == shows[0]), "{look}: one moment shows, {all:?}");
            assert!(coming.len() < 3 && coming.iter().all(|at| *at == coming[0]), "{look}: {all:?}");
            // The first frames still have the pace of rest.
            if frame > 20 && all != last {
                made[coming.len()] += 1;
            }
            last = all;
        }
        let [shown, one, two] = made;
        assert!(shown >= 6 && one.abs_diff(shown) <= 1 && two.abs_diff(shown) <= 1, "{look}: a frame for each piece, {made:?}");
    }
}

/// Under Reduce Motion it's the picture that was approved, and the window sleeps.
#[test]
fn under_reduce_motion_it_is_the_still_picture() {
    for (look, water, still) in
        [(&DARK_HOUR, None, 20.0), (&FULL_MOON, Some(SLOW), 60.0), (&FULL_MOON, Some(FAST), 60.0), (&FULL_MOON, Some(SMOOTH), 60.0)]
    {
        stands_still(look, water, still);
    }
}

fn stands_still(look: &'static Reload, water: Option<&'static str>, still: f32) {
    let mut rt = app_in(MemoryService::new().with_torrents(vec![torrent(0, "a")]).paused(), true);
    in_look(&mut rt, look, water);
    settle(&mut rt);
    let mut main = Asleep::new(rt, 3.0, |s| &s.screen.locals);
    main.rt.state.screen.locals.hold_turning(false);
    main.rt.set_system_reduced_motion(true);
    front(&mut main, true);
    assert_eq!(drawn(&main.rt), [still / 512.0, 1.0]);
    assert_eq!(main.pass(60.0), 0, "no frame in a minute");
}
