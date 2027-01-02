//! How a modal opens in Persona 3 Reload's two styles (#12): it answers from its first frame, closes well while it opens,
//! and at the end, as with Reduce Motion, there's nothing of it but the modal.

use rune::{Key, KeyEvent, Mods, Runtime};

use super::{FRAME, MemoryService, on_screen, torrent, wait};
use crate::model::Phantom;
use crate::style::phantom::PHANTOM;
use crate::style::reload::{BOTH, DARK_HOUR, FULL_MOON, Reload, SEED};
use crate::style::theme::Appearance;
use crate::style::{Style, ThemeHalf};

/// How long the longest takes, in seconds.
const OPENS: f64 = 1.4;

fn window(look: &'static Reload, reduced: bool) -> Runtime<Phantom> {
    let paused = proto::TorrentInfo { status: proto::Status::Paused, ..torrent(0, "A") };
    let mut rt = super::app_in(MemoryService::new().with_torrents(vec![paused]).holding("/Films"), true);
    rt.update(|s, _| s.looks.borrow_mut().set(Appearance::Dark, ThemeHalf::defaults(look)));
    rt.set_system_reduced_motion(reduced);
    wait(&mut rt, 1.0);
    rt
}

/// A file already there is asked about, drawn until the dialog's first frame.
fn asked(look: &'static Reload, reduced: bool) -> Runtime<Phantom> {
    let mut rt = window(look, reduced);
    ask(&mut rt);
    rt
}

fn ask(rt: &mut Runtime<Phantom>) {
    rt.update(|s, _| crate::model::moving::start(s, vec![0], proto::AbsolutePath::new("/Films").expect("a path")));
    for _ in 0..60 {
        rt.frame(FRAME);
        if open(rt) {
            return;
        }
    }
    panic!("it asks");
}

fn open(rt: &Runtime<Phantom>) -> bool {
    rt.elements().iter().any(|e| !e.exiting && !e.inert && e.key.as_deref() == Some("clash-dialog"))
}

fn frames(rt: &mut Runtime<Phantom>, n: usize) {
    for _ in 0..n {
        rt.frame(FRAME);
    }
}

fn pixels(rt: &mut Runtime<Phantom>) -> Vec<u8> {
    rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU").rgba().to_vec()
}

/// How many pixels are the color of `look`'s foam or feathers.
fn art(rt: &mut Runtime<Phantom>, look: &'static Reload) -> usize {
    let color: [u8; 3] = if look.id() == FULL_MOON.id() { [0xb4, 0xfd, 0xff] } else { [0x01, 0x06, 0x03] };
    pixels(rt).chunks(4).filter(|p| p[..3] == color).count()
}

fn escape(rt: &mut Runtime<Phantom>) {
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
}

fn cancel(rt: &mut Runtime<Phantom>) {
    let (x, y) = rt.find("clash-cancel").expect("Cancel");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

#[test]
fn it_answers_a_press_and_escape_from_its_first_frame_and_under_its_art() {
    for look in BOTH {
        for after in [0, 10, 14, 24] {
            for close in [escape, cancel] {
                let mut rt = asked(look, false);
                frames(&mut rt, after);
                close(&mut rt);
                rt.frame(FRAME);
                rt.frame(FRAME);
                assert!(!open(&rt), "{look}, {after} frames in");
            }
        }
    }
}

/// Closed at any moment of its opening, all of it goes in the time a modal takes to: the window is as it was before.
#[test]
fn closed_as_it_opens_nothing_of_it_stays() {
    for look in BOTH {
        for after in [0, 4, 9, 20, 45] {
            let mut rt = window(look, false);
            rt.state.screen.locals.hold_turning(true);
            wait(&mut rt, 0.5);
            let before = art(&mut rt, look);
            ask(&mut rt);
            frames(&mut rt, after);
            escape(&mut rt);
            wait(&mut rt, 0.5);
            assert!(!on_screen(&rt, "clash-dialog"), "{look}, {after} frames in");
            assert_eq!(art(&mut rt, look), before, "{look}, {after} frames in: some of its art stayed");
        }
    }
}

/// The circles that eat it follow how far gone it is: the view is built as it sets off and once it's gone, never between.
#[test]
fn no_view_is_built_while_a_modal_closes() {
    for look in BOTH {
        let mut rt = asked(look, false);
        wait(&mut rt, OPENS);
        escape(&mut rt);
        frames(&mut rt, 2);
        let views = rt.state.screen.locals.views();
        frames(&mut rt, 10);
        assert!(panel(&mut rt).is_some(), "{look}: it's still closing");
        assert_eq!(rt.state.screen.locals.views(), views, "{look}");
    }
}

/// Once it's over, it's the dialog that Reduce Motion shows from its first frame.
#[test]
fn at_its_end_and_with_reduce_motion_there_is_only_the_dialog() {
    for look in BOTH {
        let mut still = asked(look, true);
        assert!(still.elements().iter().all(|e| e.key.as_deref().is_none_or(|k| !k.contains("foam") && !k.contains("feathers"))));
        let first = still.find("clash-cancel");
        wait(&mut still, OPENS);
        assert_eq!(first, still.find("clash-cancel"), "{look}: nothing moves");
        let mut rt = asked(look, false);
        frames(&mut rt, 15);
        assert!(art(&mut rt, look) > art(&mut still, look) + 2000, "{look}: it's on");
        wait(&mut rt, OPENS);
        assert_eq!(rt.find("clash-cancel"), first, "{look}");
        assert!(rt.elements().iter().all(|e| e.key.as_deref().is_none_or(|k| !k.contains("foam") && !k.contains("feathers"))));
        let shot = |rt: &mut Runtime<Phantom>| rt.capture_subtree_pixels("clash-dialog").expect("drawn").rgba().to_vec();
        assert!(shot(&mut rt) == shot(&mut still), "{look}: the dialog at rest");
    }
}

/// Full Moon's falls in from over the window: no part of it shows before, as it did for a frame when it set off before its
/// height was known. So it does as it opens again.
#[test]
fn it_only_ever_falls_in() {
    let mut rt = window(&FULL_MOON, false);
    for again in 0..2 {
        ask(&mut rt);
        let place = |rt: &Runtime<Phantom>| {
            let dialog = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("clash-dialog"));
            let [_, y, _, h] = dialog.expect("the dialog").rect;
            y + h
        };
        let rest = place(&rt);
        let mut feet = Vec::new();
        for _ in 0..9 {
            rt.frame(FRAME);
            feet.push(place(&rt));
        }
        // It may still stand in its place, unseen, to be laid out.
        let falls: Vec<_> = feet.iter().copied().skip_while(|foot| *foot == rest).collect();
        assert!(falls.len() > 5, "opening {again}: it's on its way soon: {feet:?}");
        // A tilted panel reaches a little lower than its height.
        assert!(falls[0] < 20.0 && falls.is_sorted(), "opening {again}: {feet:?}");
        wait(&mut rt, OPENS);
        escape(&mut rt);
        wait(&mut rt, 1.0);
    }
}

/// Where there's no room for it, so it has no height, its opening still ends, and it's there once there is room.
#[test]
fn an_opening_without_a_height_ends_too() {
    for look in BOTH {
        let mut rt = window(look, false);
        rt.set_viewport((960.0, 20.0), 2.0);
        ask(&mut rt);
        wait(&mut rt, 0.5 + OPENS);
        assert!(rt.elements().iter().all(|e| e.key.as_deref().is_none_or(|k| !k.contains("foam") && !k.contains("feathers"))), "{look}");
        rt.set_viewport((960.0, 540.0), 2.0);
        wait(&mut rt, 0.5);
        let there = panel(&mut rt).expect("the dialog");
        let mut still = asked(look, true);
        wait(&mut still, OPENS);
        assert!(whole(&there, &panel(&mut still).expect("the dialog")) > 0.97, "{look}");
    }
}

/// Each opening has foam or feathers of its own, but for one that's given a seed.
#[test]
fn it_never_opens_the_same_twice() {
    for look in BOTH {
        let art = |seed: Option<u32>| {
            SEED.set(seed);
            let mut rt = asked(look, false);
            frames(&mut rt, 15);
            pixels(&mut rt)
        };
        assert!(art(None) != art(None), "{look}");
        assert!(art(Some(7)) == art(Some(7)), "{look}");
    }
}

/// The window may change its size as it opens.
#[test]
fn it_opens_in_a_window_that_is_resized() {
    for look in BOTH {
        for size in [(640.0, 320.0), (1500.0, 900.0)] {
            let mut rt = asked(look, false);
            frames(&mut rt, 12);
            rt.set_viewport(size, 2.0);
            frames(&mut rt, 6);
            assert!(art(&mut rt, look) > 500, "{look}: it goes on");
            wait(&mut rt, OPENS);
            let dialog = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("clash-dialog")).expect("the dialog").rect;
            assert!((dialog[0] + dialog[2] / 2.0 - size.0 / 2.0).abs() < 1.0, "{look}: {dialog:?} in {size:?}");
        }
    }
}

/// The panel as it is on the window now, if it's there.
fn panel(rt: &mut Runtime<Phantom>) -> Option<Vec<u8>> {
    Some(rt.capture_subtree_pixels("clash-dialog").ok()?.rgba().to_vec())
}

/// How much of the panel looks as it does at rest.
fn whole(panel: &[u8], rest: &[u8]) -> f64 {
    let same = |(a, b): &(&[u8], &[u8])| a.iter().zip(*b).all(|(a, b)| a.abs_diff(*b) < 12);
    panel.chunks(4).zip(rest.chunks(4)).filter(same).count() as f64 / (rest.len() / 4) as f64
}

/// The frame an opening ends on still has the modal, all of it, though the view without the opening comes a frame later: at
/// its own size, and in a window resized on the way.
#[test]
fn the_modal_is_whole_in_the_frame_its_opening_ends_on() {
    // The first frame nothing of its art lies on it.
    for (look, clear) in [(&FULL_MOON, 72), (&DARK_HOUR, 34)] {
        for resized in [false, true] {
            let mut rt = asked(look, false);
            frames(&mut rt, 12);
            if resized {
                rt.set_viewport((1100.0, 700.0), 2.0);
            }
            frames(&mut rt, clear - 12);
            let seen: Vec<_> = (clear..95)
                .map(|_| {
                    rt.frame(FRAME);
                    panel(&mut rt).expect("the dialog")
                })
                .collect();
            wait(&mut rt, OPENS);
            let rest = panel(&mut rt).expect("the dialog");
            for (i, seen) in seen.iter().enumerate() {
                let whole = whole(seen, &rest);
                assert!(whole > 0.97, "{look}, resized: {resized}, frame {}: {whole} of it is there", clear + i + 1);
            }
        }
    }
}

/// Nor does it blink when the opening ends while the modal is already closing: the circles only ever take more of it.
#[test]
fn a_modal_closing_as_its_opening_ends_only_goes() {
    for (look, closes) in [(&FULL_MOON, [68, 72]), (&DARK_HOUR, [35, 40])] {
        for after in closes {
            let mut rt = asked(look, false);
            wait(&mut rt, OPENS);
            let rest = panel(&mut rt).expect("the dialog");
            let mut rt = asked(look, false);
            frames(&mut rt, after);
            escape(&mut rt);
            let mut before = 1.0;
            let mut seen = 0;
            for frame in 0..20 {
                rt.frame(FRAME);
                let Some(now) = panel(&mut rt).filter(|now| now.len() == rest.len()) else { break };
                let now = whole(&now, &rest);
                assert!(now < before + 0.02, "{look}, closed {after} frames in, {frame} frames on: {before} of it, then {now}");
                (before, seen) = (now, seen + 1);
            }
            assert!(seen > 8, "{look}: it was seen to close");
        }
    }
}

/// A modal that was open in another style stays as it is when this one comes; the next to open does so in this one's way.
#[test]
fn a_modal_open_in_another_style_does_not_open_again() {
    let art_there = |rt: &Runtime<Phantom>| {
        rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.contains("foam") || k.contains("feathers")))
    };
    for look in BOTH {
        let mut rt = window(look, false);
        let reload = rt.state.looks.borrow().theme().get(Appearance::Dark).clone();
        let phantom = ThemeHalf::defaults(&PHANTOM);
        rt.update(|s, _| s.looks.borrow_mut().set(Appearance::Dark, phantom));
        wait(&mut rt, 0.5);
        ask(&mut rt);
        wait(&mut rt, 0.5);
        rt.update(|s, _| s.looks.borrow_mut().set(Appearance::Dark, reload));
        for _ in 0..30 {
            rt.frame(FRAME);
            assert!(open(&rt) && !art_there(&rt), "{look}: it was there already");
        }
        escape(&mut rt);
        wait(&mut rt, 0.5);
        ask(&mut rt);
        frames(&mut rt, 12);
        assert!(art_there(&rt), "{look}: this one opens in it");
    }
}
