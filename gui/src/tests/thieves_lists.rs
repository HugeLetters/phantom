//! The two lists' parts a style draws itself: a file that's off, the speeds, the column titles. Phantom's look
//! is what it was before they were parts, to the pixel; Phantom Thieves' is grey, on plates, on a band.

use rune::Runtime;

use super::wired::in_style_with;
use super::*;
use crate::style::phantom::PHANTOM;
use crate::style::thieves::{THIEVES, palette};
use crate::style::{Look, Style, ThemeHalf};
use crate::ui::{Ground, Role, Tone, Ui};

fn ui(style: &'static dyn Style) -> Ui {
    Look::build(&ThemeHalf::defaults(style)).ui
}

/// Grey is what's off, in either list's row: every kind of text, but an error's red stays.
#[test]
fn a_row_thats_off_is_grey() {
    let base = ui(&THIEVES);
    for (ground, grey) in [(Ground::Panel, palette::off_text()), (Ground::Chosen, palette::off_on_red())] {
        let on = base.on(ground);
        let off = on.off(true);
        for role in [Role::Text, Role::Value, Role::Status] {
            assert_ne!(on.text(role, "Off").ink(), grey);
            assert_eq!(off.text(role, "Off").ink(), grey, "{role:?} on {ground:?}");
            assert_eq!(off.text(role, "Off").tone(Tone::Error).ink(), on.text(role, "Off").tone(Tone::Error).ink());
        }
        assert!(off.on(Ground::Raised).is_off(), "whatever is drawn on");
    }
    let phantom = ui(&PHANTOM);
    let ink = |ui: &Ui| ui.text(Role::Text, "Off").ink();
    assert_eq!(ink(&phantom.off(true)), ink(&phantom), "Phantom's name stays as it is");
}

/// Where the element whose path ends with `path` is.
fn rect(rt: &Runtime<Phantom>, path: &str) -> [f32; 4] {
    let found = rt.elements().into_iter().find(|e| !e.exiting && e.path.ends_with(path));
    found.unwrap_or_else(|| panic!("no {path}")).rect
}

/// Where a row's cell is. The row's place is keyed as its content is, so its key is there twice.
fn cell(rt: &Runtime<Phantom>, list: &str, row: u32, column: &str) -> [f32; 4] {
    let row = format!("{list}/viewport/rows/{row}/");
    let found = rt.elements().into_iter().find(|e| !e.exiting && e.path.contains(&row) && e.path.ends_with(&format!("/{column}")));
    found.unwrap_or_else(|| panic!("no {column} in {row}")).rect
}

/// How much of the window there is in `color`, of all of it, from 0 to 1.
fn share(rt: &mut Runtime<Phantom>, [x, y, w, h]: [f32; 4], color: rune::Color) -> f32 {
    let shot = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
    let pixels = shot.rgba();
    let (width, scale) = (shot.size().0 as usize, shot.size().0 as f32 / rect(rt, "kit-root")[2]);
    let px = |v: f32| (v * scale).round() as usize;
    let hex = u32::from_str_radix(&color.hex()[1..7], 16).expect("a color").to_be_bytes();
    let near = |p: &[u8]| hex[1..].iter().zip(p).all(|(a, b)| a.abs_diff(*b) < 12);
    let at = (px(y)..px(y + h)).flat_map(|y| (px(x)..px(x + w)).map(move |x| (y * width + x) * 4));
    let (mut all, mut found) = (0, 0);
    for at in at {
        all += 1;
        found += usize::from(near(&pixels[at..at + 3]));
    }
    found as f32 / all as f32
}

/// An album, its second file off, both half there.
fn album(style: &'static dyn Style) -> Runtime<Phantom> {
    let files = (0..3).map(|index| proto::File {
        original: None,
        index,
        path: format!("{index:02} Track.flac").into(),
        size_bytes: 4 << 20,
        progress_bytes: Some(2 << 20),
        priority: if index == 1 { proto::Priority::Off } else { proto::Priority::Normal },
        missing: false,
        mismatched: false,
        on_disk: true,
        too_big: None,
    });
    let content = Content { size_bytes: 8 << 20, full_size_bytes: 12 << 20, progress_bytes: Some(4 << 20) };
    let t = TorrentInfo { content: Some(content), ..torrent(1, "Album") };
    let mut rt = in_style_with(style, MemoryService::new().with_torrents(vec![t]).with_files(1, files.collect()));
    rt.update(|s, _| s.table.select("1"));
    for _ in 0..3 {
        settle(&mut rt);
    }
    rt
}

#[test]
fn an_off_files_bar_is_grey() {
    let mut rt = album(&THIEVES);
    for (file, off) in [(0, false), (1, true)] {
        let at = cell(&rt, "files", file, "progress");
        for color in [palette::red(), palette::paper()] {
            assert_eq!(share(&mut rt, at, color) < 0.001, off, "file {file}, {color:?}");
        }
        assert_eq!(share(&mut rt, at, palette::off_text()) > 0.05, off, "file {file}");
    }
    rt.update(|s, _| s.pane.files.select("1"));
    settle(&mut rt);
    settle(&mut rt);
    let at = cell(&rt, "files", 1, "progress");
    assert!(share(&mut rt, at, palette::off_text()) > 0.05, "as grey on the red band");
    assert_eq!(share(&mut rt, at, palette::deep_red()), 0.0);
}
