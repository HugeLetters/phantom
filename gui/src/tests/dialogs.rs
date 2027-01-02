//! Dialogs in every style ([ADR 0016], the Surface): the focus stays in one, Escape and × close it,
//! what a screen reader hears; then Phantom Thieves' frame: where it takes a click, that its slabs
//! always hold the content, how it opens and closes, and that nothing moves once it's gone.
//!
//! [ADR 0016]: ../../../docs/adr/0016-styles-build-input-blocks.md

use super::moving::{answer, press};
use super::wired::{every_style, in_style_with};
use super::*;
use crate::style::reload::{self, DARK_HOUR, FULL_MOON};
use crate::style::thieves::THIEVES;
use crate::style::{AppStyle, Style};

const DIALOG: &str = "clash-dialog";

/// The styles that draw how a dialog leaves.
const LEAVES: [&dyn AppStyle; 3] = [&THIEVES, &FULL_MOON, &DARK_HOUR];

/// One torrent, standing still, so nothing but a dialog draws a frame, and its file already in /Films.
fn one() -> MemoryService {
    MemoryService::new().with_torrents(vec![TorrentInfo { status: Status::Paused, ..torrent(0, "A") }]).holding("/Films")
}

/// A file of torrent 0 already in /Films, asked about, in `style`, `frames` after it opened.
fn asked_after(style: &'static dyn AppStyle, frames: usize) -> Runtime<Phantom> {
    let mut rt = in_style_with(style, one());
    rt.update(|s, _| crate::model::moving::start(s, vec![0], proto::platform::test_path("/Films")));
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

fn asked(style: &'static dyn AppStyle) -> Runtime<Phantom> {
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

/// The dialog by its question in full, then its ×, body and buttons in the order they're read; its
/// scrim isn't there.
#[test]
fn in_every_style_a_screen_reader_hears_the_question_then_the_choices() {
    for style in every_style() {
        let rt = asked(style);
        let at = style.id();
        let elements = rt.elements();
        let dialog = elements.iter().find(|e| e.key.as_deref() == Some(DIALOG)).expect("the dialog");
        assert_eq!((dialog.role, dialog.label.as_deref()), ("dialog", Some("A is already in Films")), "{at}");
        let place = |what: &str, is: &dyn Fn(&rune::ElementInfo) -> bool| {
            elements
                .iter()
                .position(|e| !e.exiting && e.path.contains(DIALOG) && is(e))
                .unwrap_or_else(|| panic!("{at}: no {what} in the dialog"))
        };
        let said = |e: &rune::ElementInfo, words: &str| e.label.as_deref().or(e.text.as_deref()) == Some(words);
        let order = [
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
        rt.update(|s, _| crate::model::moving::start(s, vec![0], proto::platform::test_path("/Films")));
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
            // Off the Mac, letters' edges in the lowest window round otherwise as the list unfolds: by one step of 255 on Linux, by
            // up to 7 on Windows, in some 130 bytes of the picture. A slab or × out of place differs by far more.
            let here = match std::env::consts::OS {
                "linux" => 1,
                "windows" => 8,
                _ => 0,
            };
            let rounds = if size.1 < 600.0 && what == "unfolding" { here } else { 0 };
            let off = first.iter().zip(&last).enumerate().filter(|(i, (a, b))| a.abs_diff(**b) > rounds && !in_list(i / 4)).count();
            let most = first.iter().zip(&last).enumerate().filter(|(i, _)| !in_list(i / 4)).map(|(_, (a, b))| a.abs_diff(*b)).max();
            assert_eq!(off, 0, "{size:?}, {what}: the first frame isn't the one that stays, by {most:?} of 255 at most");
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
    let ways = [(1, false), (4, false), (60, false), (60, true)];
    for (style, (opened_for, by_click)) in LEAVES.into_iter().flat_map(|style| ways.map(|way| (style, way))) {
        let mut rt = asked_after(style, opened_for);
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
        let at = format!("{} after {opened_for} frames, clicked {by_click}", style.id());
        assert!(!open(&rt) && leaving(&rt), "{at}: it's on its way out");
        wait(&mut rt, 0.3);
        assert!(!leaving(&rt), "{at}: gone");
    }
}

/// To the app it's closed: while it's still drawn a key is the window's, a click lands under it, and
/// the focus is where it is once it's gone.
#[test]
fn leaving_the_window_under_it_is_live() {
    for style in LEAVES {
        let mut rt = asked(style);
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
        let mut rt = asked(style);
        escape(&mut rt);
        wait(&mut rt, 1.0);
        assert_eq!(now, focus(&rt), "the focus is back from the start");
    }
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
        crate::model::moving::start(s, vec![0], proto::platform::test_path("/Films"));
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
    rt.window_focus(true);
    rt.state.screen.locals.hold_turning(true);
    // The frame that hears it, and the one it asks for.
    rt.frame(FRAME);
    rt.frame(FRAME);
    let built = rt.state.screen.locals.views();
    assert!(frames_drawn(&mut rt, 1.0) >= 55, "it drifts");
    assert_eq!(rt.state.screen.locals.views(), built, "and the view isn't built for it");
    // Hidden, Rune draws no frame and builds no view; it only polls, as long as a poll asks for another.
    rt.set_live_visible(false);
    let mut polls = [true; 2];
    rt.update(|s, tx| {
        let now = tx.clock();
        polls = [(); 2].map(|()| s.screen.locals.poll(now, tx));
    });
    assert_eq!(polls, [false; 2], "hidden: nothing");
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
    rt.update(|s, _| crate::model::moving::start(s, vec![0], proto::platform::test_path("/Films")));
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
    rt.update(|s, _| crate::model::moving::start(s, vec![0], proto::platform::test_path("/Films")));
    wait(&mut rt, 1.0);
    press(&mut rt, "clash-show-all");
    press(&mut rt, "clash-show-all");
    let before = rect(&rt, "clash-slab-0");
    answer(&mut rt, proto::Clash::Replace);
    assert_eq!(rect(&rt, "clash-slab-0"), before);
}

/// The pixels of `rt`'s whole window, and where its modals are, with room for what their frames draw past
/// them.
fn window_and_modals<S: 'static>(rt: &mut Runtime<S>) -> (Vec<u8>, Vec<[f32; 4]>) {
    let named = |e: &rune::ElementInfo| e.key.as_deref().is_some_and(|k| k.ends_with("-dialog") || k.ends_with("-sheet"));
    let modals = rt.elements().into_iter().filter(named);
    // Settings' page is a sheet to Rune too, as big as its window.
    let modals = modals.filter(|e| e.rect[2] < 1000.0).map(|e| e.rect).collect();
    (rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU").rgba().to_vec(), modals)
}

const WIDE: (f32, f32) = (1200.0, 760.0);
/// Drawn small: the CPU takes a second to draw a frame's hatch at full size.
const SCALE: f32 = 0.25;

/// Checks that `swapped`, frame by frame, is `still` outside the modals of both.
fn same_around(at: &str, still: &[(Vec<u8>, Vec<[f32; 4]>)], swapped: &[(Vec<u8>, Vec<[f32; 4]>)]) {
    /// The most a frame draws past its content: the slabs' corners.
    const PAST: f32 = 110.0;
    let (wide, tall) = ((WIDE.0 * SCALE) as usize, (WIDE.1 * SCALE) as usize);
    assert_eq!(still.len(), swapped.len());
    for (n, (still, swapped)) in still.iter().zip(swapped).enumerate() {
        // One box round the modals of both.
        let modals = || still.1.iter().chain(&swapped.1);
        let edge = |from: f32, size: usize| (from * SCALE).clamp(0.0, size as f32) as usize;
        let (left, top) = [0, 1].map(|axis| modals().map(|r| r[axis]).fold(f32::MAX, f32::min) - PAST).into();
        let (right, bottom) = [0, 1].map(|axis| modals().map(|r| r[axis] + r[axis + 2]).fold(0.0, f32::max) + PAST).into();
        let (left, right) = (edge(left, wide), edge(right, wide));
        let rows = edge(top, tall)..edge(bottom, tall);
        let (mut around, mut off) = (0, Vec::new());
        for (y, (a, b)) in still.0.chunks(4 * wide).zip(swapped.0.chunks(4 * wide)).enumerate() {
            let sides = if rows.contains(&y) { [0..left, right..wide] } else { [0..wide, wide..wide] };
            for side in sides {
                around += side.len();
                let bytes = 4 * side.start..4 * side.end;
                if a[bytes.clone()] != b[bytes] {
                    off.push(y);
                }
            }
        }
        assert!(around > 10_000, "{at}, frame {n}: enough of the window is around them: {around}");
        assert!(off.is_empty(), "{at}, frame {n}: the scrim changed in {} rows, from {}", off.len(), off[0]);
    }
}

/// How many frames a swap is watched for: one modal has left and the other has opened by then.
const SWAP: usize = 14;

/// One dialog takes another's place and the scrim stays exactly as it is, its hatch moving on as it would
/// have: outside the two, every frame is the one drawn had the first stayed open. `by_answer`: the
/// service's answer closes the first, else Escape does, and the one that waited behind it is back.
fn the_scrim_stays(style: &'static dyn AppStyle, by_answer: bool) {
    use crate::model::opening::{OpenMany, What};
    let frames = |swap: bool| {
        let service = MemoryService::new()
            .with_torrents([0, 1].map(|id| TorrentInfo { status: Status::Paused, ..torrent(id, "Album") }).into())
            .with_files(1, super::moving::files(2))
            .with_not_its_own(1, &[0, 1])
            .holding("/Films")
            .clashes_take(if by_answer && !swap { 60.0 } else { 1.0 });
        let mut rt = in_style_with(style, service);
        // What a modal opens with there reaches far out of it.
        rt.set_system_reduced_motion(reload::BOTH.iter().any(|both| both.id() == style.id()));
        rt.set_viewport(WIDE, SCALE);
        rt.update(|s, _| crate::model::moving::start(s, vec![0], proto::platform::test_path("/Films")));
        if by_answer {
            rt.update(|s, _| crate::model::replacing::resume(s, &[1]));
            // The answer comes a frame or two into what's watched.
            wait(&mut rt, 0.98);
        } else {
            rt.update(|s, _| s.open_many = Some(OpenMany { what: What::Torrents, items: Vec::new() }));
            wait(&mut rt, 1.5);
            if swap {
                escape(&mut rt);
            }
        }
        assert!(!open(&rt), "the first one is up");
        let drawn: Vec<_> = (0..SWAP + 3)
            .map(|_| {
                rt.frame(FRAME);
                window_and_modals(&mut rt)
            })
            .collect();
        assert_eq!(open(&rt), swap);
        drawn
    };
    same_around(style.id(), &frames(false), &frames(true));
}

#[test]
fn the_scrim_stays_as_it_is_while_one_dialog_replaces_another() {
    LEAVES.into_iter().for_each(|style| the_scrim_stays(style, false));
}

#[test]
fn the_scrim_stays_as_it_is_when_the_services_answer_brings_the_next_dialog() {
    LEAVES.into_iter().for_each(|style| the_scrim_stays(style, true));
}

#[test]
fn phantoms_scrim_stays_as_it_is_while_one_dialog_replaces_another() {
    the_scrim_stays(&crate::style::phantom::PHANTOM, false);
}

/// Settings' window, wide, on the Appearance tab, in `style`.
fn settings_in(style: &'static dyn AppStyle) -> Desk {
    let mut d = super::settings::appearance_tab();
    d.settings.update(move |s, _| {
        for half in crate::style::theme::Appearance::BOTH {
            s.looks.borrow_mut().set(half, crate::style::ThemeHalf::defaults(style));
        }
    });
    d.settings.set_viewport(WIDE, SCALE);
    d.settle();
    d
}

/// Settings' window too, and with a frame or two between the one closing and the next opening.
#[test]
fn the_scrim_stays_as_it_is_when_the_next_sheet_opens_a_frame_or_two_later() {
    use crate::model::settings::{choose_icons, close_icons, customize};
    let frames = |between: Option<usize>| {
        let mut d = settings_in(&THIEVES);
        d.settings.update(|s, _| choose_icons(s));
        d.wait(0.5);
        if between.is_some() {
            d.settings.update(|s, _| close_icons(s));
        }
        let drawn: Vec<_> = (0..SWAP)
            .map(|n| {
                if between == Some(n) {
                    d.settings.update(|s, _| customize::open(s));
                }
                d.settings.frame(FRAME);
                window_and_modals(&mut d.settings)
            })
            .collect();
        assert_eq!(d.settings.find("customize-done").is_some(), between.is_some());
        drawn
    };
    same_around("two frames between", &frames(None), &frames(Some(2)));
}

/// Where the elements keyed `key` are drawn, and whether they're live.
fn drawn_at(d: &Desk, key: &str) -> Vec<([f32; 4], bool)> {
    let elements = d.settings.elements();
    elements.iter().filter(|e| e.key.as_deref() == Some(key)).map(|e| (e.rect, !e.inert && !e.exiting)).collect()
}

/// A popup anchored in a sheet is one object with it: opened while the sheet still opens, or open as the
/// sheet closes, it's drawn at the sheet's scale, where it lies beside its control at rest.
#[test]
fn a_popup_goes_with_its_sheet_as_it_opens_and_as_it_closes() {
    use crate::model::settings::{Side, customize};
    const SWATCH: &str = "customize-tile-both-swatch";
    const POPUP: &str = "customize-tile-both-popup";
    /// The frames it's watched for while open: the sheet and the popup have settled by then.
    const OPEN: usize = 20;
    let mut rest = None;
    for opened_after in [3, 30] {
        let mut d = settings_in(&THIEVES);
        d.settings.update(|s, _| customize::open(s));
        for _ in 0..opened_after {
            d.settings.frame(FRAME);
        }
        d.settings.update(|s, _| customize::open_picker(s, Side::Both, "tile"));
        let mut seen: Vec<[[f32; 4]; 2]> = Vec::new();
        let mut both = |d: &mut Desk| {
            d.settings.frame(FRAME);
            let (swatch, popup) = (drawn_at(d, SWATCH), drawn_at(d, POPUP));
            assert!(swatch.len() <= 1 && popup.len() <= 1, "one of each: {swatch:?}, {popup:?}");
            assert_eq!(swatch.len(), popup.len(), "they come and go together");
            if let ([(swatch, _)], [(popup, _)]) = (&swatch[..], &popup[..]) {
                seen.push([*swatch, *popup]);
            }
            popup.len()
        };
        for _ in 0..OPEN {
            both(&mut d);
        }
        d.settings.update(|s, _| customize::cancel(s));
        let leaving = (0..16).filter(|_| both(&mut d) == 1).count();
        assert!((10..=14).contains(&leaving), "it leaves with the sheet, in {leaving} frames");
        let [swatch, popup] = seen[OPEN - 1];
        let at_rest = *rest.get_or_insert(popup);
        assert_eq!(popup, at_rest, "it comes to rest at one place, whenever it opened");
        let mut scaled = 0;
        // The first frames lay it out before they know its size.
        for (n, [s, p]) in seen.iter().enumerate().skip(2) {
            let k = s[2] / swatch[2];
            scaled += usize::from((k - 1.0).abs() > 0.01);
            // The popup pops out of its middle, on top of the sheet's scale.
            for axis in [0, 1] {
                let middle = |of: [f32; 4]| of[axis] + of[axis + 2] / 2.0;
                let (off, rest) = (middle(*p) - s[axis], middle(popup) - swatch[axis]);
                assert!((off - rest * k).abs() < 0.6, "opened after {opened_after}, frame {n}: {off} off its swatch, not {}", rest * k);
            }
            assert!(n < OPEN - 1 || (p[2] - popup[2] * k).abs() < 0.6, "frame {n}: as big as the sheet's scale {k} makes it");
        }
        assert!(scaled >= 6, "the sheet moved with it up: {scaled}");
    }
}

/// The same in Jose's shop, whose sheets come moved as they're painted: one that holds a popup is built for each frame.
#[test]
fn a_popup_grows_with_joses_sheet_as_it_opens() {
    use crate::model::settings::{Side, customize};
    let mut d = settings_in(&crate::style::jose::JOSE);
    d.settings.update(|s, _| customize::open(s));
    (0..3).for_each(|_| _ = d.settings.frame(FRAME));
    d.settings.update(|s, _| customize::open_picker(s, Side::Both, "tile"));
    let wide: Vec<f32> = (0..90)
        .map(|_| {
            d.settings.frame(FRAME);
            drawn_at(&d, "customize-tile-both-popup")[0].0[2]
        })
        .collect();
    // The sheet comes from a little smaller, goes past its size and back.
    let (first, most, last) = (wide[0], wide.iter().copied().fold(0.0, f32::max), wide[89]);
    assert!(first < last * 0.98 && most > last * 1.005, "the popup's widths: {wide:?}");
}
