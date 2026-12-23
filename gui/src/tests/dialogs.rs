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

/// A file of torrent 0 already in /Films, asked about, in `style`, `frames` after it opened.
fn asked_after(style: &'static dyn Style, frames: usize) -> Runtime<Phantom> {
    let mut rt = in_style_with(style, MemoryService::new().with_torrents(vec![torrent(0, "A")]).holding("/Films"));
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
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(DIALOG))
}

/// Whether anything of it is drawn still, on its way out.
fn leaving(rt: &Runtime<Phantom>) -> bool {
    rt.elements().iter().any(|e| e.exiting && e.key.as_deref() == Some(DIALOG))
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

/// From the first frame it's drawn in, through its opening and as its list unfolds and folds, the
/// slabs drawn are those of the content drawn.
#[test]
fn the_slabs_hold_the_content_in_every_frame() {
    for size in [(960.0, 600.0), (640.0, 320.0)] {
        let service =
            MemoryService::new().with_torrents(vec![torrent(0, "Album")]).with_files(0, super::moving::files(18)).holding_all("/Films");
        let mut rt = in_style_with(&THIEVES, service);
        rt.set_viewport(size, 2.0);
        wait(&mut rt, 0.5);
        rt.update(|s, _| crate::model::moving::start(s, vec![0], proto::AbsolutePath::new("/Films").expect("a path")));
        let mut drawn = 0;
        let mut held = |rt: &Runtime<Phantom>, at: &str| {
            let elements = rt.elements();
            let find = |key: &str| elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key));
            let Some(panel) = find(DIALOG) else { return };
            let layer = find("clash-layer").expect("its layer");
            if layer.opacity == 0.0 {
                assert_eq!(drawn, 0, "{at}: it's never hidden again");
                return;
            }
            drawn += 1;
            let ([_, top, _, h], upper, lower) = (panel.target, find("clash-slab-0"), find("clash-slab-1"));
            let (upper, lower) = (upper.expect("a slab").target, lower.expect("a slab").target);
            let foot = lower[1] + lower[3] - (top + h);
            assert!(
                upper[1] < top + 8.0 && (6.0..60.0).contains(&foot),
                "{at}: {foot} under the content; {upper:?} {lower:?} {:?}",
                panel.target
            );
        };
        for n in 0..30 {
            rt.frame(FRAME);
            held(&rt, &format!("{size:?}, opening, frame {n}"));
        }
        for to in ["unfolding", "folding"] {
            let (x, y) = rt.find("clash-show-all").expect("Show all");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            for n in 0..30 {
                rt.frame(FRAME);
                held(&rt, &format!("{size:?}, {to}, frame {n}"));
            }
        }
        assert!(drawn >= 85, "{size:?}: drawn in {drawn} frames");
    }
}

#[test]
fn it_leaves_in_its_own_time_closed_while_open_or_still_opening() {
    for opened_for in [1, 4, 60] {
        let mut rt = asked_after(&THIEVES, opened_for);
        escape(&mut rt);
        rt.frame(FRAME);
        assert!(!open(&rt) && leaving(&rt), "after {opened_for} frames: it's on its way out");
        wait(&mut rt, 0.3);
        assert!(!leaving(&rt), "after {opened_for} frames: gone");
    }
}

/// A Move's question comes while Resume's is up, and beats it: no click closed Resume's, which leaves
/// all the same.
#[test]
fn it_leaves_as_well_when_the_services_answer_closed_it() {
    let service = MemoryService::new()
        .with_torrents(vec![torrent(0, "A"), TorrentInfo { status: Status::FilesDontMatch, ..torrent(1, "Album") }])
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
    let resume = |rt: &Runtime<Phantom>, exiting: bool| {
        rt.elements().iter().any(|e| e.exiting == exiting && e.key.as_deref() == Some("replace-dialog"))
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
    rt.set_live_visible(false);
    // The poll that hears it went.
    frames_drawn(&mut rt, 0.1);
    let hidden = frames_drawn(&mut rt, 1.0);
    rt.set_live_visible(true);
    let seen = frames_drawn(&mut rt, 1.0);
    assert!(hidden <= 1 && seen >= 55, "{hidden} frames while hidden, {seen} once it's back");
    escape(&mut rt);
    wait(&mut rt, 1.0);
    assert_eq!(frames_drawn(&mut rt, 2.0), 0, "closed");
}

#[test]
fn under_reduce_motion_it_opens_whole_and_nothing_moves() {
    let mut rt = in_style_with(&THIEVES, MemoryService::new().with_torrents(vec![torrent(0, "A")]).holding("/Films"));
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
