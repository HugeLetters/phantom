//! A torrent short of disk space in Phantom Thieves (#1511): a yellow star that turns with no view built for it, and
//! its word in yellow. The other warning signs stay the look's icon.

use proto::Status;
use rune::Runtime;

use super::asleep::Asleep;
use super::progress::in_style;
use super::{MIB, app, torrent, wait};
use crate::model::Phantom;
use crate::service::MemoryService;
use crate::style::phantom::PHANTOM;
use crate::style::thieves::{THIEVES, palette::Palette};
use crate::style::{AppStyle, Look, ThemeHalf};
use crate::ui::{Ground, Icon, Mark, MarkData, Role, Tone, Ui};

/// Its disk is short of space for the first `count` torrents.
fn warn(rt: &mut Runtime<Phantom>, count: u64) {
    rt.update(|s, _| {
        let needs = (0..count).map(|id| proto::Needs { id, bytes: 50 * MIB }).collect();
        s.volumes = vec![proto::Volume {
            mount: proto::AbsolutePath::new("/Volumes/MyDisk").expect("absolute"),
            name: "MyDisk".into(),
            free_bytes: Some(MIB),
            needs,
        }];
    });
}

/// Three torrents in `style`, paused in the service, so it reports nothing, and the first two shown short of space.
fn short(style: &'static dyn AppStyle) -> Runtime<Phantom> {
    let content = proto::Content { size_bytes: 100 * MIB, full_size_bytes: 100 * MIB, progress_bytes: Some(50 * MIB) };
    let t = |id| proto::TorrentInfo { content: Some(content), status: Status::Paused, ..torrent(id, "Seven") };
    let mut rt = app(MemoryService::new().with_torrents((0..3).map(t).collect()));
    in_style(&mut rt, style);
    wait(&mut rt, 0.5);
    warn(&mut rt, 2);
    wait(&mut rt, 1.0);
    rt
}

fn sign(rt: &mut Runtime<Phantom>, id: u64) -> Vec<u8> {
    rt.capture_subtree_pixels(&format!("short-on-space/{id}")).expect("the window draws on the CPU").rgba().to_vec()
}

#[test]
fn the_stars_turn_thirty_times_a_second_without_the_view() {
    let mut window = Asleep::new(short(&THIEVES), 1.0, |s| &s.screen.locals);
    window.rt.state.screen.locals.hold_turning(false);
    window.handle();
    // The third's star sets off between two pictures of the others.
    window.pass(0.5);
    window.handle();
    warn(&mut window.rt, 3);
    window.handle();
    window.pass(0.5);
    let (built, before) = (window.rt.state.screen.locals.views(), sign(&mut window.rt, 1));
    // They and the poster's stars keep one beat, so together they ask for no more frames than one.
    let frames = window.pass(2.0);
    assert!((58..=62).contains(&frames), "{frames} frames in 2 s");
    assert!(sign(&mut window.rt, 1) != before, "a star turned");
    assert_eq!(window.rt.state.screen.locals.views(), built, "no view is built for it");
    window.rt.window_focus(false);
    window.handle();
    window.pass(0.5);
    let stands = sign(&mut window.rt, 1);
    assert_eq!(window.pass(30.0), 0, "behind another app the window sleeps");
    assert!(sign(&mut window.rt, 1) == stands, "and the star stands");
}

#[test]
fn the_stars_stand_still_under_reduce_motion() {
    let mut rt = short(&THIEVES);
    rt.set_system_reduced_motion(true);
    let mut window = Asleep::new(rt, 1.0, |s| &s.screen.locals);
    window.rt.state.screen.locals.hold_turning(false);
    window.handle();
    window.pass(1.0);
    assert_eq!(window.pass(30.0), 0);
}

/// It takes the room of Phantom's sign: the words beside it stand where they'd stand.
#[test]
fn every_styles_sign_takes_the_same_room() {
    for style in [&PHANTOM as &'static dyn AppStyle, &THIEVES] {
        let rt = short(style);
        let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("short-on-space/1")).expect("a sign");
        assert_eq!(e.rect[2..], [14.0, 14.0], "{}", style.id());
    }
}

/// On every ground its words, its sign and a count of notices are the one yellow (the user, 2026-12-28), but for the two
/// it can't be read on: the red band, where every word is white, and an off-white slip.
#[test]
fn a_warning_is_yellow_wherever_that_can_be_read() {
    let ui: Ui = Look::build(&ThemeHalf::defaults(&THIEVES)).ui;
    let ink = |ground, role| ui.on(ground).text(role, "Downloading").tone(Tone::Warning).ink();
    let yellow = Palette::default().yellow;
    for ground in [Ground::Main, Ground::Panel, Ground::Secondary, Ground::Raised] {
        for role in [Role::Status, Role::Detail] {
            assert_eq!(ink(ground, role), yellow, "{role:?} on {ground:?}");
        }
        let on = ui.on(ground);
        assert_eq!(on.tokens().c.warning.icon, yellow, "a sign on {ground:?}");
        assert_eq!(on.colors().count_fill(Tone::Warning), yellow.alpha(0.18), "a count on {ground:?}");
    }
    assert_eq!(ink(Ground::Chosen, Role::Status), Palette::default().white);
    assert_eq!(ink(Ground::Slip, Role::Detail), Palette::default().black);
}

/// Only a live warning has the star: what goes with words to read is the look's icon, as Phantom draws it.
#[test]
fn a_line_and_a_notice_keep_the_icon() {
    for (style, stars) in [(&PHANTOM as &'static dyn AppStyle, 0), (&THIEVES, 1)] {
        let ui = Look::build(&ThemeHalf::defaults(style)).ui;
        // A view is a plain function: what it draws is its state.
        let view = |(ui, live): &(Ui, bool), _: &mut rune::Cx<(Ui, bool)>| {
            let mark = Mark::Icon { icon: Icon::Warning, size: 14.0 };
            ui.mark(MarkData { key: "sign", mark, tone: Tone::Warning, live: *live })
        };
        let signs = [true, false].map(|live| {
            let mut rt = Runtime::new((ui.clone(), live), view, (100.0, 100.0), rune::Env { system_dark: true, scale: 1.0 });
            rt.frame(0.0);
            rt.elements().iter().any(|e| e.role == "icon")
        });
        assert_eq!(signs, [stars == 0, true], "{}", style.id());
    }
}
