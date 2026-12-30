//! Persona 3 Reload's Motion and Power saving (#12): the settings Phantom Thieves has, and what each value does to the
//! scenery, the letters that shutter, and what a dialog and the details pane open with.

use rune::{Key, KeyEvent, Mods};

use super::asleep::Asleep;
use super::reload_scenery::drawn;
use super::{FRAME, app_in, on_screen, settle, torrent};
use crate::commands::InApp;
use crate::model::Phantom;
use crate::platform::power::{Power, State};
use crate::service::MemoryService;
use crate::style::reload::{BOTH, FAST, FULL_MOON, Reload, SLOW, WATER};
use crate::style::setting::{Setting, Value};
use crate::style::theme::Appearance;
use crate::style::thieves::THIEVES;
use crate::style::{Motion, PowerSaving, Style, ThemeHalf};

const CHARGER: State = State { on_battery: false, saving: false };
const BATTERY: State = State { on_battery: true, saving: false };
/// The system's own power saving, on the charger.
const SYSTEM: State = State { on_battery: false, saving: true };

/// Seconds from one shutter of the name over the details to its next.
const ROUND: f64 = 6.0 * 2.4;

type Set = [(&'static str, &'static str)];

fn set(window: &mut Asleep<Phantom>, style: &'static Reload, values: &Set) {
    window.rt.update(|s, _| s.looks.borrow_mut().set(Appearance::Dark, half(style, values)));
    window.handle();
}

fn half(style: &'static Reload, values: &Set) -> ThemeHalf {
    let mut half = ThemeHalf::defaults(style);
    for &(key, value) in values {
        assert!(half.settings.set(key, Value::Choice(value)), "{style}: {key}");
    }
    half
}

/// The main window in `style`, `values` set, one torrent in the list and in the pane if `selected`; its scenery moves if it may.
fn window(style: &'static Reload, values: &Set, reduced: bool, selected: bool) -> (Asleep<Phantom>, Power) {
    let paused = proto::TorrentInfo { status: proto::Status::Paused, ..torrent(0, "Sintel (4K).mkv") };
    let mut rt = app_in(MemoryService::new().with_torrents(vec![paused]).holding("/Films"), true);
    rt.set_system_reduced_motion(reduced);
    rt.update(|s, _| {
        s.looks.borrow_mut().set(Appearance::Dark, half(style, values));
        if selected {
            s.table.select("0");
        }
    });
    settle(&mut rt);
    let mut window = Asleep::new(rt, 1.0, |s| &s.screen.locals);
    window.rt.state.screen.locals.hold_turning(false);
    let power = Power::default();
    window.rt.state.screen.locals.follow_power({
        let power = power.clone();
        move || power.state()
    });
    window.handle();
    window.pass(1.5);
    (window, power)
}

/// The system says `now`, and wakes the window as `main` wires it.
fn says(window: &mut Asleep<Phantom>, power: &Power, now: State) {
    if power.set(|p| *p = now) {
        window.handle();
    }
}

/// How far through its loop the scenery is.
fn scenery(window: &Asleep<Phantom>) -> f32 {
    drawn(&window.rt)[0]
}

/// Where the stripes' front is in each text that can shutter, and whether it's filled.
fn letters(window: &Asleep<Phantom>) -> Vec<f32> {
    window.rt.element_shaders().iter().filter(|s| s.param_count == 7).map(|s| s.params[0][0]).collect()
}

fn filled(window: &Asleep<Phantom>) -> bool {
    letters(window).into_iter().all(|front| front < -1e4)
}

fn has(window: &Asleep<Phantom>, art: [&str; 2]) -> bool {
    window.rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| art.iter().any(|art| k.contains(art))))
}

/// A dialog is asked for, and drawn for as long as it takes to open: the most frames its foam or feathers are there, and whether
/// its title or its mark shutters.
fn opens_a_dialog(window: &mut Asleep<Phantom>) -> (usize, bool) {
    window.rt.update(|s, _| crate::model::moving::start(s, vec![0], proto::AbsolutePath::new("/Films").expect("a path")));
    let (mut art, mut shutters) = (0, false);
    for _ in 0..220 {
        window.handle();
        art += usize::from(has(window, ["foam", "feathers"]));
        shutters |= !filled(window);
    }
    assert!(on_screen(&window.rt, "clash-dialog"), "it's open");
    (art, shutters)
}

/// The torrent is picked: in how many of six pictures, 0.1 s apart, there's something of the splash over the window, foam or the gust's edge.
fn opens_the_pane(window: &mut Asleep<Phantom>, style: &'static Reload) -> usize {
    let splash = if style.id() == FULL_MOON.id() { [0xb4, 0xfd, 0xff] } else { [0xcd, 0xf0, 0x62] };
    window.rt.update(|s, _| s.table.select("0"));
    let mut seen = 0;
    for _ in 0..6 {
        (0..6).for_each(|_| _ = window.rt.frame(FRAME));
        seen += usize::from(window.pixels().chunks(4).any(|p| p[..3] == splash));
    }
    assert!(on_screen(&window.rt, "details"), "it's open");
    seen
}
#[test]
fn both_settings_are_phantom_thieves_own() {
    let of = |style: &dyn Style| -> Vec<&'static Setting> { style.settings().iter().collect() };
    for style in BOTH {
        let (own, thieves) = (of(style), of(&THIEVES));
        for (own, theirs) in own[own.len() - 2..].iter().zip(&thieves[thieves.len() - 2..]) {
            assert_eq!(format!("{own:?}"), format!("{theirs:?}"), "{style}");
        }
        let built = |values: &Set| {
            let built = half(style, values).build();
            (built.motion, built.power_saving)
        };
        assert_eq!(built(&[]), (Motion::Follow, PowerSaving::OnBattery), "{style}");
        for (value, motion) in [("follow", Motion::Follow), ("on", Motion::On), ("off", Motion::Off)] {
            assert_eq!(built(&[(Motion::KEY, value)]).0, motion, "{style}");
        }
        for (value, saving) in [("on-battery", PowerSaving::OnBattery), ("always", PowerSaving::Always), ("never", PowerSaving::Never)] {
            assert_eq!(built(&[(PowerSaving::KEY, value)]).1, saving, "{style}");
        }
    }
}

/// Follow goes by the system, On moves whatever it says, and Off lands everything at once.
#[test]
fn each_value_of_motion_moves_all_of_it_or_none() {
    for style in BOTH {
        for (value, reduced, moves) in [("follow", false, true), ("follow", true, false), ("on", true, true), ("off", false, false)] {
            let at = format!("{style}, {value}, the system reduces: {reduced}");
            let values = [(Motion::KEY, value)];
            let (mut one, _) = window(style, &values, reduced, false);
            let before = scenery(&one);
            let frames = one.pass(4.0);
            assert_eq!((frames > 0, scenery(&one) != before), (moves, moves), "{at}: the scenery");
            let pictures = opens_the_pane(&mut one, style);
            assert!(if moves { pictures >= 2 } else { pictures == 0 }, "{at}: the pane opens with {pictures} frames of splash");

            let (mut one, _) = window(style, &values, reduced, false);
            let (art, shutters) = opens_a_dialog(&mut one);
            assert_eq!((art > 20, shutters), (moves, moves), "{at}: a dialog opens, {art} frames of it");
            assert!(moves || art == 0, "{at}");
        }
    }
}

/// Each value of Power saving against each thing the system says, switched over while the window shows.
#[test]
fn what_never_stops_stands_exactly_while_it_saves() {
    for style in BOTH {
        for (value, saves) in [("on-battery", [false, true, true]), ("always", [true; 3]), ("never", [false; 3])] {
            let (mut window, power) = window(style, &[(PowerSaving::KEY, value)], false, true);
            for (now, saves) in [CHARGER, BATTERY, SYSTEM].into_iter().zip(saves).cycle().take(6) {
                let at = format!("{style}, {value}, {now:?}");
                let before = scenery(&window);
                says(&mut window, &power, now);
                // As it switches over, the scenery is the picture it was, or the next.
                let step = (scenery(&window) - before).rem_euclid(1.0) * 512.0;
                assert!(step < 0.31, "{at}: it leaps {step} s");
                // The name may be on its way, and the frame it had asked for its next turn still comes.
                window.pass(ROUND);
                let stood = scenery(&window);
                let frames = window.pass(2.0 * ROUND);
                if saves {
                    assert_eq!((frames, scenery(&window)), (0, stood), "{at}: asleep");
                    assert!(filled(&window), "{at}");
                } else {
                    assert!(frames > 100 && scenery(&window) != stood, "{at}: {frames} frames");
                }
            }
        }
    }
}

/// Saved or not from the middle of a shutter, each frame's letters go on from the last one's.
#[test]
fn the_letters_do_not_jump_as_it_begins_or_ends() {
    for style in BOTH {
        let (mut window, power) = window(style, &[], false, true);
        for midway in [0.4, 1.2, 1.7] {
            let start = ((window.rt.clock() + 0.5) / ROUND).ceil() * ROUND;
            window.pass(start + midway - window.rt.clock());
            assert!(!filled(&window), "{style}: {midway} s in");
            let before = letters(&window);
            says(&mut window, &power, BATTERY);
            assert_eq!(letters(&window).len(), before.len(), "{style}: {midway} s in");
            assert!(!filled(&window), "{style}: {midway} s in, it goes on");
            window.pass(2.0);
            assert!(filled(&window), "{style}: and ends");
            // Over in the middle of the next one's time.
            window.pass(start + ROUND + midway - window.rt.clock());
            window.handle();
            while window.rt.clock() < start + ROUND + midway {
                window.rt.frame(FRAME);
            }
            assert!(filled(&window), "{style}: none begins while it saves");
            says(&mut window, &power, CHARGER);
            for _ in 0..120 {
                assert!(filled(&window), "{style}: nor from its middle once it's over");
                window.handle();
            }
            window.pass(start + 2.0 * ROUND + 0.4 - window.rt.clock());
            assert!(!filled(&window), "{style}: it goes on with the next");
        }
    }
}

/// What a person sets off plays in full: the splash of the pane, a dialog's foam or feathers and its first shutter. Then all of
/// it sleeps.
#[test]
fn what_a_person_sets_off_plays_while_it_saves() {
    for style in BOTH {
        let mut seen = [(0, (0, false)); 2];
        for (seen, value) in seen.iter_mut().zip(["always", "never"]) {
            let (mut one, _) = window(style, &[(PowerSaving::KEY, value)], false, false);
            one.rt.state.screen.locals.hold_turning(true);
            let pane = opens_the_pane(&mut one, style);
            let (mut one, _) = window(style, &[(PowerSaving::KEY, value)], false, false);
            one.rt.state.screen.locals.hold_turning(true);
            *seen = (pane, opens_a_dialog(&mut one));
            if value == "always" {
                // A frame asked for before the last of it still comes.
                one.pass(6.0);
                assert_eq!(one.pass(30.0), 0, "{style}: then it's asleep, the dialog open");
                assert!(on_screen(&one.rt, "clash-dialog"), "{style}");
            }
        }
        let [(saving, (art, shutters)), (moving, (full, _))] = seen;
        assert!(saving >= 2 && saving.abs_diff(moving) <= 1, "{style}: the pane, {saving} pictures and {moving}");
        assert!(art > 20 && art.abs_diff(full) <= 1, "{style}: a dialog, {art} frames and {full}");
        assert!(shutters, "{style}: its first shutter");
    }
}

/// The wipe the command palette and the open notice share, seen on the palette, goes by Motion alone: power being saved leaves it as it is.
#[test]
fn the_wipe_goes_by_motion_and_plays_while_power_is_saved() {
    let cases: [(&Set, bool, bool); 3] =
        [(&[(Motion::KEY, "on")], true, true), (&[(Motion::KEY, "off")], false, false), (&[(PowerSaving::KEY, "always")], false, true)];
    // Its bright edge as it comes, and the circles' rims as it goes.
    for (style, inks) in [(BOTH[0], [[0x6b, 0xf5, 0xff], [0xb4, 0xfd, 0xff]]), (BOTH[1], [[0x7d, 0xff, 0x8e], [0xb9, 0xe0, 0x4a]])] {
        for (values, reduced, moves) in cases {
            let (mut one, _) = window(style, values, reduced, false);
            for (open, ink) in [true, false].into_iter().zip(inks) {
                one.rt.key(if open {
                    crate::shortcuts::keys(InApp::Palette)[0].event()
                } else {
                    KeyEvent { key: Key::Escape, mods: Mods::default() }
                });
                let inked = |one: &mut Asleep<Phantom>| one.pixels().chunks(4).filter(|p| p[..3] == ink).count();
                // It's midway by the fourth frame.
                let most = (0..2)
                    .map(|_| {
                        (0..3).for_each(|_| one.handle());
                        inked(&mut one)
                    })
                    .max()
                    .expect("two");
                one.pass(1.0);
                let rest = inked(&mut one);
                let at = format!("{style}, {values:?}, reduced: {reduced}, open: {open}");
                assert_eq!(most > rest + 20, moves, "{at}: {most} points at most, {rest} at rest");
            }
        }
    }
}
/// The still picture under Reduce Motion is one, however the water moves when it does.
#[test]
fn water_changes_nothing_while_motion_is_off() {
    let (mut window, _) = window(&FULL_MOON, &[(Motion::KEY, "off")], false, false);
    let mut pictures = Vec::new();
    for water in [SLOW, FAST] {
        set(&mut window, &FULL_MOON, &[(Motion::KEY, "off"), (WATER, water)]);
        window.pass(1.0);
        pictures.push(window.rt.element_shaders()[0].params);
    }
    assert!(pictures[0] == pictures[1]);
}
