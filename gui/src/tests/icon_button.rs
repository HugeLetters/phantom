//! Icon buttons in the app: an off row toggle's strike, Reduce Motion, and the frames they ask for.

use proto::{Status, TorrentFailure, TorrentInfo};
use rune::Runtime;

use super::asleep::Asleep;
use super::progress::in_style;
use super::{FRAME, app, tap, torrent, wait};
use crate::model::Phantom;
use crate::service::MemoryService;
use crate::style::thieves::THIEVES;
use crate::style::{begun, styles};

/// The list in `style`, one torrent standing at `status`, and its row toggle's key.
fn list(style: &'static dyn crate::style::AppStyle, status: Status) -> (Runtime<Phantom>, &'static str) {
    let mut t = TorrentInfo { status, download_bytes_per_sec: 0, ..torrent(7, "Seven") };
    if let (Status::Done { .. }, Some(content)) = (&t.status, &mut t.content) {
        content.progress_bytes = Some(content.size_bytes);
    }
    let mut rt = app(MemoryService::new().with_torrents(vec![t]));
    in_style(&mut rt, style);
    wait(&mut rt, 1.0);
    (rt, "toggle-button-7")
}

fn pixels(rt: &mut Runtime<Phantom>, key: &str) -> Vec<u8> {
    rt.capture_subtree_pixels(key).expect("the window draws on the CPU").rgba().to_vec()
}

fn middle(rt: &Runtime<Phantom>, key: &str) -> (f32, f32) {
    let e = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect("drawn");
    (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)
}

/// How many of the toggle's pixels are solid `rgb`, give or take the blending at an edge.
fn painted(rt: &mut Runtime<Phantom>, key: &str, rgb: [u8; 3]) -> usize {
    let near = |p: &&[u8]| p[3] > 240 && p[..3].iter().zip(rgb).all(|(a, b)| a.abs_diff(b) <= 6);
    pixels(rt, key).chunks(4).filter(near).count()
}

#[test]
fn phantom_thieves_strikes_an_off_row_toggle_through_on_both_grounds() {
    // The deep red strike on a plain row; the black one on the chosen row, the style's red.
    let grounds = [(false, [0xa8, 0x00, 0x0c]), (true, [0x0b, 0x0b, 0x0b])];
    let failed = Status::Error { failure: TorrentFailure::FetchFailed { detail: "no peers".into() } };
    for (chosen, strike) in grounds {
        let [off, on] = [failed.clone(), Status::Paused].map(|status| {
            let (mut rt, key) = list(&THIEVES, status);
            if chosen {
                tap(&mut rt, "rows/7");
                wait(&mut rt, 1.0);
            }
            painted(&mut rt, key, strike)
        });
        assert!(off >= 8 && on == 0, "chosen {chosen}: {off} pixels of the strike off, {on} on");
    }
}

#[test]
fn under_reduce_motion_the_slab_is_there_and_gone_in_one_frame() {
    let (mut rt, key) = list(&THIEVES, Status::Paused);
    rt.set_system_reduced_motion(true);
    wait(&mut rt, 1.0);
    let rest = pixels(&mut rt, key);
    let (x, y) = middle(&rt, key);
    rt.pointer_move(x, y);
    rt.frame(FRAME);
    let first = pixels(&mut rt, key);
    assert!(first != rest, "the slab, in the first frame");
    wait(&mut rt, 1.0);
    assert!(pixels(&mut rt, key) == first, "whole from that frame, and still");
    rt.pointer_move(x + 200.0, y);
    rt.frame(FRAME);
    assert!(pixels(&mut rt, key) == rest, "gone in the first frame");
}

#[test]
fn in_every_style_an_icon_button_asks_for_no_frame_at_rest_or_once_its_hover_is_over() {
    for style in styles().iter().chain(begun()).copied() {
        // Its bar stands still in every style.
        let (rt, key) = list(style, Status::Done { reached: None });
        let (x, y) = middle(&rt, key);
        let mut window = Asleep::new(rt, 0.5, |s| &s.screen.locals);
        let hover = |window: &mut Asleep<Phantom>| {
            window.rt.pointer_move(x, y);
            window.handle();
            window.pass(2.0);
        };
        window.pass(2.0);
        assert_eq!(window.pass(2.0), 0, "{}: at rest", style.id());
        hover(&mut window);
        window.rt.pointer_leave();
        window.handle();
        window.pass(2.0);
        assert_eq!(window.pass(2.0), 0, "{}: the pointer gone", style.id());
        // Phantom Thieves' slab drifts for as long as it's hovered; under Reduce Motion it stands.
        window.rt.set_system_reduced_motion(true);
        hover(&mut window);
        assert_eq!(window.pass(2.0), 0, "{}: hovered, under Reduce Motion", style.id());
    }
}
