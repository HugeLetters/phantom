//! While Phantom isn't the app in front (#1433), what never stops stands where it is and the window sleeps; reports and
//! one-off transitions still show.

use proto::Status;

use super::asleep::Asleep;
use super::power_saving::{ALL, Endless, choose, window};
use super::{app, settle, torrent};
use crate::model::Phantom;
use crate::service::MemoryService;

fn front(window: &mut Asleep<Phantom>, front: bool) {
    window.rt.window_focus(front);
    window.handle();
}

/// The picture, and how far the stars are through their cycle.
fn seen(window: &mut Asleep<Phantom>) -> (Vec<u8>, Vec<f32>) {
    let stars = window.rt.element_shaders().iter().map(|s| s.params[0][0]).collect();
    (window.pixels(), stars)
}

/// Behind another app the window draws nothing and its picture stands; back in front it goes on from that picture,
/// once `resume` has done what the person does.
fn stands_and_goes_on(window: &mut Asleep<Phantom>, what: &str, resume: impl FnOnce(&mut Asleep<Phantom>)) {
    front(window, false);
    // What was on its way lands.
    window.pass(1.5);
    let held = seen(window);
    assert_eq!(window.pass(30.0), 0, "{what}: no frame behind another app");
    assert!(seen(window) == held, "{what}: it stands where it was");
    front(window, true);
    assert!(seen(window) == held, "{what}: and goes on from there");
    resume(window);
    assert!(window.pass(1.0) >= 14, "{what}: moving again");
    assert!(seen(window) != held, "{what}: drawn otherwise");
}

/// Each by itself, so none hides behind another's frames.
#[test]
fn each_that_never_stops_stands_behind_another_app() {
    for one in ALL {
        let (mut window, _) = window("never", &[one]);
        window.pass(0.37);
        stands_and_goes_on(&mut window, &format!("{one:?}"), |w| {
            // Rune forgets the pointer as a window loses the keys: it hovers again as it moves.
            if one == Endless::Hovered {
                let (x, y) = w.middle("add-file");
                w.rt.pointer_move(x, y);
                w.handle();
            }
        });
    }
}

/// A page with all of them asks for no frame at all: one that's added and keeps drawing fails here.
#[test]
fn a_window_behind_another_app_asks_for_no_frame() {
    let (mut window, _) = window("never", &ALL);
    stands_and_goes_on(&mut window, "all of them", |_| {});
}

/// A bar of a design of its own, an error's, twitches: that stops too.
#[test]
fn every_bar_stands_behind_another_app() {
    for status in [Status::Downloading, Status::Checking, Status::FetchingInfo, Status::Error { failure: proto::TorrentFailure::DiskFull }]
    {
        let (mut window, _) = window("never", &[Endless::Bars]);
        window.rt.update(|s, _| s.torrents.iter_mut().for_each(|t| t.status = status.clone()));
        window.handle();
        window.pass(1.0);
        front(&mut window, false);
        window.pass(1.5);
        assert_eq!(window.pass(30.0), 0, "{status:?}: no frame behind another app");
    }
}

/// A bar and its number follow what the torrent reports, and the window sleeps between reports.
#[test]
fn a_bar_shows_its_reports_behind_another_app() {
    let (mut window, _) = window("never", &ALL);
    front(&mut window, false);
    window.pass(1.5);
    // The first row's bar, without its number.
    let bar = |w: &mut Asleep<Phantom>| {
        let path = w.rt.elements().into_iter().find(|e| !e.exiting && e.path.contains("/rows/0/") && e.path.ends_with("/progress-bar"));
        let path = path.unwrap_or_else(|| panic!("no bar: {:?}", w.rt.elements().iter().map(|e| &e.path).collect::<Vec<_>>())).path;
        w.rt.capture_subtree_pixels(&path).expect("the window draws on the CPU").rgba().to_vec()
    };
    let mut before = bar(&mut window);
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
        let now = bar(&mut window);
        assert!(now != before, "{label}: the bar moved");
        before = now;
        assert_eq!(window.pass(10.0), 0, "{label}: asleep till the next");
    }
}

/// A dialog that comes behind another app opens all the way, then stands; its hatch goes on from there.
#[test]
fn a_dialog_opens_behind_another_app_and_stands() {
    let dialog = || {
        let service = MemoryService::new().with_torrents(vec![torrent(0, "a")]).holding("/Films").paused();
        let mut rt = app(service);
        choose(&mut rt, "never");
        settle(&mut rt);
        Asleep::new(rt, 1.0, |s| &s.screen.locals)
    };
    let open = |w: &mut Asleep<Phantom>| {
        w.rt.update(|s, _| crate::model::moving::start(s, vec![0], proto::AbsolutePath::new("/Films").expect("a path")));
        w.handle();
    };
    let mut window = dialog();
    front(&mut window, false);
    window.pass(1.5);
    open(&mut window);
    let first = window.pixels();
    window.pass(1.5);
    assert!(window.rt.state.moving.dialog().is_some() && window.pixels() != first, "it opened");
    assert_eq!(window.pass(30.0), 0, "then nothing drifts");

    let mut window = dialog();
    open(&mut window);
    window.pass(1.5);
    stands_and_goes_on(&mut window, "an open dialog", |_| {});
}
