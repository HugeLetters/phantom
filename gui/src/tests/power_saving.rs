//! Power saving in Phantom Thieves (#1439): what never stops stands still while it saves, and the window sleeps;
//! short reactions and what a torrent reports still show.

use proto::Status;

use super::asleep::Asleep;
use super::progress::long_list;
use super::{app, settle, torrent};
use crate::model::Phantom;
use crate::platform::power::{Power, State};
use crate::service::MemoryService;
use crate::style::setting::{Value, Values};
use crate::style::theme::Appearance;
use crate::style::thieves::THIEVES;
use crate::style::{PowerSaving, Style, ThemeHalf};

const CHARGER: State = State { on_battery: false, saving: false };
const BATTERY: State = State { on_battery: true, saving: false };
/// The system's own power saving, on the charger.
const SYSTEM: State = State { on_battery: false, saving: true };

/// What never stops, each by itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Endless {
    Stars,
    /// The bars of seeding torrents.
    Bars,
    /// A selected row's sliver, and its number's.
    Selected,
    /// A button under the pointer.
    Hovered,
}
pub(super) const ALL: [Endless; 4] = [Endless::Stars, Endless::Bars, Endless::Selected, Endless::Hovered];

/// The main window with `shown` in it, and nothing else that never stops.
pub(super) fn window(setting: &'static str, shown: &[Endless]) -> (Asleep<Phantom>, Power) {
    let mut rt = long_list(200);
    choose(&mut rt, setting);
    if shown.contains(&Endless::Selected) {
        rt.update(|s, _| s.table.select("1"));
    }
    settle(&mut rt);
    if shown.contains(&Endless::Bars) {
        rt.update(|s, _| s.torrents.iter_mut().for_each(|t| t.status = Status::Seeding));
    }
    let mut window = Asleep::new(rt, 1.0, |s| &s.screen.locals);
    window.rt.state.screen.locals.hold_turning(!shown.contains(&Endless::Stars));
    let power = Power::default();
    window.rt.state.screen.locals.follow_power({
        let power = power.clone();
        move || power.state()
    });
    if shown.contains(&Endless::Hovered) {
        let (x, y) = window.middle("add-file");
        window.rt.pointer_move(x, y);
    }
    window.handle();
    window.pass(1.0);
    (window, power)
}

pub(super) fn choose(rt: &mut rune::Runtime<Phantom>, setting: &'static str) {
    rt.update(|s, _| {
        for half in [Appearance::Light, Appearance::Dark] {
            let mut settings = Values::defaults(THIEVES.settings());
            assert!(settings.set(PowerSaving::KEY, Value::Choice(setting)));
            s.looks.borrow_mut().set(half, ThemeHalf { style: &THIEVES, settings });
        }
    });
}

/// The system says `now`, and wakes the window as `main` wires it.
fn says(window: &mut Asleep<Phantom>, power: &Power, now: State) {
    if power.set(|p| *p = now) {
        window.handle();
    }
    // What was on its way lands.
    window.pass(1.5);
}

/// Each value of the setting against each thing the system says, switched over while the window shows: saving, the
/// window draws nothing at all in half a minute; not saving, it draws every frame.
#[test]
fn what_never_stops_stands_still_exactly_while_it_saves() {
    for (setting, saves) in [("on-battery", [false, true, true]), ("always", [true; 3]), ("never", [false; 3])] {
        let (mut window, power) = window(setting, &ALL);
        for (now, saves) in [CHARGER, BATTERY, SYSTEM].into_iter().zip(saves).cycle().take(6) {
            says(&mut window, &power, now);
            if saves {
                assert_eq!(window.pass(30.0), 0, "{setting}, {now:?}: asleep");
            } else {
                let frames = window.pass(1.0);
                assert!(frames >= 55, "{setting}, {now:?}: {frames} frames in a second");
            }
        }
    }
}

/// Each kind by itself: on the charger it moves, on battery it stands.
#[test]
fn each_that_never_stops_stands_still_on_battery() {
    for one in ALL {
        let (mut window, power) = window("on-battery", &[one]);
        let frames = window.pass(1.0);
        let least = if one == Endless::Stars { 14 } else { 55 };
        assert!(frames >= least, "{one:?} moves: {frames} frames in a second");
        says(&mut window, &power, BATTERY);
        assert_eq!(window.pass(30.0), 0, "{one:?} on battery: asleep");
    }
}

/// The choice takes effect as it's made, both ways.
#[test]
fn the_setting_switches_over_at_once() {
    let (mut window, power) = window("on-battery", &ALL);
    says(&mut window, &power, BATTERY);
    for (setting, moves) in [("never", true), ("always", false), ("never", true), ("on-battery", false)] {
        choose(&mut window.rt, setting);
        window.handle();
        window.pass(1.5);
        assert_eq!(window.pass(1.0) >= 55, moves, "{setting} on battery");
    }
}

/// Saving, a button still springs into its hover and out of it, over several frames.
#[test]
fn a_short_reaction_still_moves() {
    let (mut window, _) = window("always", &ALL);
    for leaves in [true, false] {
        let (x, y) = window.middle("add-file");
        if leaves {
            window.rt.pointer_leave()
        } else {
            window.rt.pointer_move(x, y)
        }
        window.handle();
        let mut seen = vec![window.pixels()];
        for _ in 0..6 {
            window.pass(1.01 / 60.0);
            seen.push(window.pixels());
        }
        let changes = seen.array_windows().filter(|[a, b]| a != b).count();
        assert!(changes >= 4, "leaves: {leaves}: {changes} of 6 frames moved");
        window.pass(1.5);
        assert_eq!(window.pass(30.0), 0, "then asleep");
    }
}

/// Saving, a bar and its number follow what the torrent reports, and the window sleeps between reports.
#[test]
fn a_bar_still_shows_its_reports() {
    let (mut window, _) = window("always", &ALL);
    let mut before = window.pixels();
    for percent in [60, 70, 80] {
        window.rt.update(|s, _| {
            let t = &mut s.torrents[0];
            t.status = Status::Downloading;
            let content = t.content.as_mut().expect("it has its info");
            content.progress_bytes = Some(content.size_bytes * percent / 100);
        });
        window.handle();
        window.pass(1.0);
        let label = format!("{percent}%");
        assert!(window.rt.elements().iter().any(|e| e.text.as_deref() == Some(&*label)), "{label}");
        let now = window.pixels();
        assert!(now != before, "{label}: the bar moved");
        before = now;
        assert_eq!(window.pass(10.0), 0, "{label}: asleep till the next");
    }
}

/// Saving, a dialog opens as ever, picture for picture, and then its hatch stands still.
#[test]
fn a_dialog_opens_and_then_stands_still() {
    let opens = |setting, moves| {
        // Its one torrent is paused, so nothing but the dialog moves.
        let service = MemoryService::new().with_torrents(vec![torrent(0, "a")]).holding("/Films").paused();
        let mut rt = app(service);
        choose(&mut rt, setting);
        settle(&mut rt);
        let mut window = Asleep::new(rt, 1.0, |s| &s.screen.locals);
        assert_eq!(window.pass(1.0), 0, "{setting}: asleep before it opens");
        window.rt.update(|s, _| crate::model::moving::start(s, vec![0], proto::AbsolutePath::new("/Films").expect("a path")));
        window.handle();
        let mut pictures = vec![window.pixels()];
        for _ in 0..10 {
            window.pass(1.01 / 60.0);
            pictures.push(window.pixels());
        }
        window.pass(1.5);
        assert!(window.rt.state.moving.dialog().is_some(), "{setting}: it's open");
        assert_eq!(window.pass(1.0) >= 55, moves, "{setting}: its hatch drifts");
        pictures
    };
    let (saving, moving) = (opens("always", false), opens("never", true));
    let changes = moving.array_windows().filter(|[a, b]| a != b).count();
    assert!(changes >= 6, "it opens over several frames: {changes}");
    assert!(saving == moving, "saving, it opens the same");
}
