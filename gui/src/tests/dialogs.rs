//! Dialogs in every style ([ADR 0016], the Surface): the focus stays in one, Escape and × close it,
//! what a screen reader hears; then Phantom Thieves' frame: where it takes a click, that its slabs
//! always hold the content, how it opens and closes, and that nothing moves once it's gone.
//!
//! [ADR 0016]: ../../../docs/adr/0016-styles-build-input-blocks.md

use super::moving::{answer, press};
use super::wired::{every_style, in_style_with};
use super::*;
use crate::style::Style;
use crate::style::thieves::THIEVES;

const DIALOG: &str = "clash-dialog";

/// One torrent, standing still, so nothing but a dialog draws a frame, and its file already in /Films.
fn one() -> MemoryService {
    MemoryService::new().with_torrents(vec![TorrentInfo { status: Status::Paused, ..torrent(0, "A") }]).holding("/Films")
}

/// A file of torrent 0 already in /Films, asked about, in `style`, `frames` after it opened.
fn asked_after(style: &'static dyn Style, frames: usize) -> Runtime<Phantom> {
    let mut rt = in_style_with(style, one());
    rt.update(|s, _| crate::model::moving::start(s, vec![0], proto::AbsolutePath::new("/Films").expect("a path")));
    for _ in 0..60 {
        rt.frame(FRAME);
        if open(&rt) {
            break;
        }
    }
    assert!(open(&rt), "it asks");
    for _ in 0..frames {
        rt.frame(FRAME);
    }
    rt
}

fn asked(style: &'static dyn Style) -> Runtime<Phantom> {
    asked_after(style, 60)
}

fn escape(rt: &mut Runtime<Phantom>) {
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
}

/// Whether the dialog is there, and not on its way out.
fn open(rt: &Runtime<Phantom>) -> bool {
    rt.elements().iter().any(|e| !e.exiting && !e.inert && e.key.as_deref() == Some(DIALOG))
}

/// Whether anything of it is drawn still, on its way out.
fn leaving(rt: &Runtime<Phantom>) -> bool {
    rt.elements().iter().any(|e| e.inert && e.key.as_deref() == Some(DIALOG))
}

fn rect(rt: &Runtime<Phantom>, key: &str) -> [f32; 4] {
    rt.elements().iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect
}

fn click(rt: &mut Runtime<Phantom>, x: f32, y: f32) {
    rt.pointer_move(x, y);
    rt.frame(FRAME);
    rt.pointer_down(x, y);
    rt.frame(FRAME);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn in_every_style_the_focus_stays_in_a_dialog_and_escape_closes_it() {
    for style in every_style() {
        let mut rt = asked(style);
        for back in [false, true] {
            for n in 0..12 {
                rt.key(KeyEvent { key: Key::Tab, mods: Mods { shift: back, ..Default::default() } });
                rt.frame(FRAME);
                let outside: Vec<String> =
                    rt.elements().into_iter().filter(|e| e.focused && !e.exiting && !e.path.contains(DIALOG)).map(|e| e.path).collect();
                assert!(outside.is_empty(), "{}: after {n} Tabs, the focus is on {outside:?}", style.id());
            }
        }
        escape(&mut rt);
        settle(&mut rt);
        assert!(!open(&rt) && rt.state.moving.dialog().is_none(), "{}", style.id());
    }
}

/// The dialog, its question in full, then its ×, body and buttons in the order they're read; its
/// scrim isn't there.
#[test]
fn in_every_style_a_screen_reader_hears_the_question_then_the_choices() {
    for style in every_style() {
        let rt = asked(style);
        let at = style.id();
        let elements = rt.elements();
        let dialog = elements.iter().find(|e| e.key.as_deref() == Some(DIALOG)).expect("the dialog");
        assert_eq!(dialog.role, "dialog", "{at}");
        let place = |what: &str, is: &dyn Fn(&rune::ElementInfo) -> bool| {
            elements
                .iter()
                .position(|e| !e.exiting && e.path.contains(DIALOG) && is(e))
                .unwrap_or_else(|| panic!("{at}: no {what} in the dialog"))
        };
        let said = |e: &rune::ElementInfo, words: &str| e.label.as_deref().or(e.text.as_deref()) == Some(words);
        let order = [
            place("question", &|e| e.key.as_deref() == Some("clash-title") && said(e, "A is already in Films")),
            place("×", &|e| e.role == "button" && said(e, "Close")),
            place("Replace", &|e| e.role == "button" && said(e, "Replace")),
            place("Rename…", &|e| e.role == "button" && said(e, "Rename…")),
        ];
        assert!(order.is_sorted(), "{at}: read in this order: {order:?}");
    }
}

/// All of the ×'s 32 points take the click, and the slabs' corners, drawn past the content, don't let
/// one through to the window under them.
#[test]
fn the_corner_closes_wherever_its_clicked_and_the_slabs_dont() {
    for size in [(960.0, 600.0), (640.0, 320.0)] {
        for (fx, fy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.5, 0.5)] {
            let mut rt = asked_after(&THIEVES, 0);
            rt.set_viewport(size, 2.0);
            wait(&mut rt, 0.5);
            let [x, y, w, h] = rect(&rt, "close");
            assert!((w - 32.0).abs() < 0.01 && (h - 32.0).abs() < 0.01, "{w} by {h}");
            assert!(x > 0.0 && y > 0.0 && x + w < size.0 && y + h < size.1, "all of it in the window");
            let at = |f: f32, from: f32, len: f32| from + 0.75 + f * (len - 1.5);
            click(&mut rt, at(fx, x, w), at(fy, y, h));
            assert!(!open(&rt), "a click {fx}, {fy} across it closes, in {size:?}");
        }
        let mut rt = asked_after(&THIEVES, 0);
        rt.set_viewport(size, 2.0);
        wait(&mut rt, 0.5);
        let [x, y, w, h] = rect(&rt, DIALOG);
        // On the slabs under the content and beside it.
        for (px, py) in [(x + w / 2.0, y + h + 6.0), (x - 6.0, y + h * 0.5), (x + w + 6.0, y + h * 0.5)] {
            click(&mut rt, px, py);
            assert!(open(&rt), "a click at {px}, {py} does nothing");
        }
    }
}

/// With nothing moving, the first frame it's drawn in, and the first with its list unfolded or folded
/// again, is the frame that stays: no slab or × is drawn for a height the content had before.
#[test]
fn its_first_frame_is_right_as_it_opens_and_as_its_list_unfolds() {
    for size in [(960.0, 600.0), (640.0, 320.0)] {
        let service =
            MemoryService::new().with_torrents(vec![torrent(0, "Album")]).with_files(0, super::moving::files(18)).holding_all("/Films");
        let mut rt = in_style_with(&THIEVES, service);
        rt.set_system_reduced_motion(true);
        rt.set_viewport(size, 2.0);
        wait(&mut rt, 0.5);
        let drawn = |rt: &mut Runtime<Phantom>| rt.capture_subtree_pixels("clash-layer").expect("drawn").rgba().to_vec();
        rt.update(|s, _| crate::model::moving::start(s, vec![0], proto::AbsolutePath::new("/Films").expect("a path")));
        let mut last = Vec::new();
        for what in ["opening", "unfolding", "folding"] {
            if what != "opening" {
                rt.update(crate::model::moving::show_all);
            }
            for _ in 0..60 {
                rt.frame(FRAME);
                if open(&rt) {
                    break;
                }
            }
            let first = drawn(&mut rt);
            assert!(first != last, "{size:?}, {what}: it changed");
            wait(&mut rt, 0.5);
            last = drawn(&mut rt);
            // The list's own drawing isn't the frame's: a chosen row's look is the Highlight's.
            let list = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("clash-all")).map_or([0.0; 4], |e| e.rect);
            let wide = size.0 as usize * 2;
            let in_list = |i: usize| {
                let (x, y) = ((i % wide) as f32 / 2.0, (i / wide) as f32 / 2.0);
                x > list[0] - 20.0 && x < list[0] + list[2] + 20.0 && y > list[1] - 4.0 && y < list[1] + list[3]
            };
            let off = first.iter().zip(&last).enumerate().filter(|(i, (a, b))| a != b && !in_list(i / 4)).count();
            assert_eq!(off, 0, "{size:?}, {what}: the first frame isn't the one that stays");
        }
    }
}

/// The keys work from the first frame, while its content is still coming into sight.
#[test]
fn in_every_style_its_default_has_the_focus_from_the_first_frame() {
    for style in every_style() {
        let focus = |rt: &Runtime<Phantom>| rt.elements().into_iter().find(|e| e.focused && !e.exiting).map(|e| e.path);
        let (first, later) = (focus(&asked_after(style, 0)), focus(&asked(style)));
        assert!(first.is_some() && first == later, "{}: {first:?}, then {later:?}", style.id());
    }
}

#[test]
fn it_leaves_in_its_own_time_closed_while_open_or_still_opening() {
    for (opened_for, by_click) in [(1, false), (4, false), (60, false), (60, true)] {
        let mut rt = asked_after(&THIEVES, opened_for);
        match by_click {
            false => escape(&mut rt),
            true => {
                let (x, y) = rt.find("clash-cancel").expect("Cancel");
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
            }
        }
        rt.frame(FRAME);
        rt.frame(FRAME);
        let at = format!("after {opened_for} frames, clicked {by_click}");
        assert!(!open(&rt) && leaving(&rt), "{at}: it's on its way out");
        wait(&mut rt, 0.3);
        assert!(!leaving(&rt), "{at}: gone");
    }
}

/// To the app it's closed: while it's still drawn a key is the window's, a click lands under it, and
/// the focus is where it is once it's gone.
#[test]
fn leaving_the_window_under_it_is_live() {
    let mut rt = asked(&THIEVES);
    escape(&mut rt);
    rt.frame(FRAME);
    rt.frame(FRAME);
    let focus = |rt: &Runtime<Phantom>| rt.elements().into_iter().find(|e| e.focused && !e.exiting).map(|e| e.path);
    let now = focus(&rt);
    // Behind the scrim, clear of the dialog.
    let (x, y) = rt.find("rows/0").expect("the torrent's row");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(FRAME);
    assert!(leaving(&rt) && rt.state.table.selected_len() == 1, "the click selects the row");
    let mut rt = asked(&THIEVES);
    escape(&mut rt);
    wait(&mut rt, 1.0);
    assert_eq!(now, focus(&rt), "the focus is back from the start");
}

/// A Move's question comes while Resume's is up, and beats it: no click closed Resume's, which leaves
/// all the same.
#[test]
fn it_leaves_as_well_when_the_services_answer_closed_it() {
    let service = MemoryService::new()
        .with_torrents(vec![torrent(0, "A"), torrent(1, "Album")])
        .with_files(1, super::moving::files(2))
        .with_not_its_own(1, &[0, 1])
        .holding("/Films")
        .clashes_take(1.0);
    let mut rt = in_style_with(&THIEVES, service);
    rt.update(|s, _| {
        crate::model::moving::start(s, vec![0], proto::AbsolutePath::new("/Films").expect("a path"));
        crate::model::replacing::resume(s, &[1]);
    });
    wait(&mut rt, 0.5);
    let resume = |rt: &Runtime<Phantom>, leaving: bool| {
        rt.elements().iter().any(|e| e.inert == leaving && e.key.as_deref() == Some("replace-dialog"))
    };
    assert!(resume(&rt, false) && !open(&rt), "Resume asks");
    for _ in 0..120 {
        rt.frame(FRAME);
        if open(&rt) {
            break;
        }
    }
    assert!(open(&rt), "then the Move does");
    assert!(resume(&rt, true), "and Resume's dialog is on its way out");
}

/// How many frames the window draws by itself in `seconds`, as Rune's window decides it: the next at
/// once while the last one moves something, else when it asked to wake.
fn frames_drawn(rt: &mut Runtime<Phantom>, seconds: f64) -> usize {
    let end = rt.clock() + seconds;
    let (mut frames, mut animating) = (0, false);
    loop {
        let wait = match animating || rt.has_pending_input() || rt.live_pending() {
            true => FRAME,
            false => rt.next_wake().map_or(f64::INFINITY, |w| w.as_secs_f64().max(FRAME)),
        };
        if rt.clock() + wait > end {
            return frames;
        }
        animating = rt.frame(wait);
        frames += 1;
    }
}

/// The hatch under it drifts for as long as it's open and seen, and then the window rests.
#[test]
fn the_window_draws_on_only_while_the_dialog_is_open_and_seen() {
    let mut rt = asked(&THIEVES);
    assert!(frames_drawn(&mut rt, 1.0) >= 55, "it drifts");
    // Hidden, Rune draws no frame and builds no view; it only polls, as long as a poll asks for another.
    rt.set_live_visible(false);
    let mut polls = [true; 2];
    rt.update(|s, tx| {
        let now = tx.clock();
        polls = [(); 2].map(|()| s.screen.locals.poll(now, tx));
    });
    assert_eq!(polls, [true, false], "hidden: the drift's last frame, then nothing");
    rt.set_live_visible(true);
    assert!(frames_drawn(&mut rt, 1.0) >= 55, "it drifts on once it's seen");
    escape(&mut rt);
    wait(&mut rt, 1.0);
    assert_eq!(frames_drawn(&mut rt, 2.0), 0, "closed");
}

#[test]
fn under_reduce_motion_it_opens_whole_and_nothing_moves() {
    let mut rt = in_style_with(&THIEVES, one());
    rt.set_system_reduced_motion(true);
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::moving::start(s, vec![0], proto::AbsolutePath::new("/Films").expect("a path")));
    settle(&mut rt);
    settle(&mut rt);
    let first = rt.capture_subtree_pixels("clash-layer").expect("drawn").rgba().to_vec();
    wait(&mut rt, 1.0);
    assert_eq!(frames_drawn(&mut rt, 2.0), 0);
    assert!(rt.capture_subtree_pixels("clash-layer").expect("drawn").rgba() == first, "whole from the start");
}

/// The dialog that asks about one file after another is one opening: only its words change.
#[test]
fn the_next_file_keeps_the_slabs() {
    let service =
        MemoryService::new().with_torrents(vec![torrent(0, "Album")]).with_files(0, super::moving::files(3)).holding_all("/Films");
    let mut rt = in_style_with(&THIEVES, service);
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::moving::start(s, vec![0], proto::AbsolutePath::new("/Films").expect("a path")));
    wait(&mut rt, 1.0);
    press(&mut rt, "clash-show-all");
    press(&mut rt, "clash-show-all");
    let before = rect(&rt, "clash-slab-0");
    answer(&mut rt, proto::Clash::Replace);
    assert_eq!(rect(&rt, "clash-slab-0"), before);
}
