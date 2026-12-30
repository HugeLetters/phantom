//! Rename… opens a field over a name, a file's in its row or the torrent's in the pane's header (#1413):
//! the style's own field, and nothing but the name's place changes, in any frame, in every style.

use std::collections::HashMap;

use proto::{File, Priority, Status, TorrentInfo};
use rune::{Key, KeyEvent, Mods, Runtime, TextEdit};

use super::wired::{every_style, in_style_with};
use super::{FRAME, settle, torrent};
use crate::model::{Phantom, placing, renaming};
use crate::service::MemoryService;
use crate::style::AppStyle;
use crate::ui::{FIELDS_BUILT, TYPING};
use crate::views::details;

const WHOLE: (f32, f32) = (960.0, 640.0);
/// Short enough for the pane's one-line header.
const SHORT: (f32, f32) = (960.0, 400.0);

/// The file renamed: far enough down that the list has scrolled to it.
const FILE: usize = 20;
const NAME: &str = "Take 20.flac";

/// A torrent of thirty files in `folder`, the one at [`FILE`] selected, in a window `size` large.
fn window(style: &'static dyn AppStyle, size: (f32, f32), folder: &str) -> Runtime<Phantom> {
    let files = (0..30).map(|index| File {
        original: None,
        index,
        path: format!("{folder}Take {index:02}.flac").into(),
        size_bytes: 1 << 20,
        progress_bytes: Some(0),
        priority: Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    });
    let still = |id, name| TorrentInfo { status: Status::Paused, download_bytes_per_sec: 0, ..torrent(id, name) };
    let torrents = vec![still(0, "a"), still(1, "Album"), still(2, "Zebra")];
    let mut rt = in_style_with(style, MemoryService::new().with_torrents(torrents).with_files(1, files.collect()).paused());
    rt.set_viewport(size, 2.0);
    // The pane is there at once: what a style draws over it as it opens is no part of it.
    rt.set_system_reduced_motion(true);
    rt.update(|s, _| s.table.select("1"));
    for _ in 0..3 {
        settle(&mut rt);
    }
    rt.set_system_reduced_motion(false);
    rt.update(|s, tx| {
        s.pane.files.select(FILE.to_string());
        tx.scroll_into_view_in("files", FILE.to_string());
    });
    for _ in 0..3 {
        settle(&mut rt);
    }
    rt
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Of {
    File,
    Torrent,
}

impl Of {
    fn open(self, s: &mut Phantom) {
        match self {
            Of::File => placing::open_rename(s),
            Of::Torrent => renaming::open(s, 1),
        }
    }

    fn is_open(self, s: &Phantom) -> bool {
        match self {
            Of::File => s.placing.rename.is_some(),
            Of::Torrent => s.rename.id.is_some(),
        }
    }

    fn field(self, s: &mut Phantom) -> &mut TextEdit {
        match self {
            Of::File => &mut s.placing.rename.as_mut().expect("open").field,
            Of::Torrent => &mut s.rename.field,
        }
    }

    /// Whether the element at `path` is the name's own, or the same name (or its path) said elsewhere.
    fn is_name(self, path: &str) -> bool {
        let own: &[&str] = match self {
            Of::File => return in_files_cell(path),
            Of::Torrent => &["/details-name", "/rename", "/details-location", "/rows/1/name/"],
        };
        own.iter().any(|name| path.contains(name))
    }
}

/// Whether the element at `path` is in the cell of the file's name. A style's row may put a part of its own round
/// the cells.
fn in_files_cell(path: &str) -> bool {
    path.split_once("files/viewport/rows/20/").is_some_and(|(_, inside)| inside.contains("path/"))
}

/// Where everything keyed in the list and the pane is, but the name.
fn places(rt: &Runtime<Phantom>, of: Of) -> HashMap<String, [f32; 4]> {
    let kept = rt.elements().into_iter().filter(|e| !e.exiting && e.key.is_some() && !of.is_name(&e.path));
    kept.filter(|e| e.path.contains("/list") || e.path.contains("/details")).map(|e| (e.path, e.rect)).collect()
}

fn press(rt: &mut Runtime<Phantom>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
}

/// The user (desk `c1e6ce34`): nothing but the name's own place changes, in any frame, as a rename starts, is
/// typed in, refused, cancelled with Escape and sent with Return.
#[test]
fn only_the_files_name_changes_in_any_frame() {
    only_the_name_changes(Of::File);
}

#[test]
fn only_the_torrents_name_changes_in_any_frame() {
    only_the_name_changes(Of::Torrent);
}

fn only_the_name_changes(of: Of) {
    for style in every_style() {
        for size in [WHOLE, SHORT] {
            let mut rt = window(style, size, "Disc 1/");
            let before = places(&rt, of);
            assert!(before.len() > 30, "{} things to compare", before.len());
            let hold = |rt: &mut Runtime<Phantom>, doing: &str| {
                for frame in 0..24 {
                    rt.frame(FRAME);
                    let now = places(rt, of);
                    for (path, was) in &before {
                        let is = now.get(path);
                        let same = is.is_some_and(|is| is.iter().zip(was).all(|(a, b)| (a - b).abs() < 0.01));
                        assert!(same, "{}, {size:?}, {of:?}, {doing}, frame {frame}: {path} was at {was:?}, is at {is:?}", style.id());
                    }
                }
            };
            rt.update(move |s, _| of.open(s));
            hold(&mut rt, "starting");
            assert!(of.is_open(&rt.state));
            for c in ["N", "/"] {
                press(&mut rt, Key::Text(c.into()));
                hold(&mut rt, "typing");
            }
            press(&mut rt, Key::Enter);
            hold(&mut rt, "refused");
            assert!(of.is_open(&rt.state), "a name can't have a slash");
            press(&mut rt, Key::Escape);
            hold(&mut rt, "Escape");
            assert!(!of.is_open(&rt.state));
            rt.update(move |s, _| of.open(s));
            hold(&mut rt, "starting again");
            // In the one-line header the size follows the name, so a shorter one would rightly move it.
            let to = if (size, of) == (SHORT, Of::Torrent) { "Album" } else { "Alb" };
            press(&mut rt, Key::Text(to.into()));
            hold(&mut rt, "typing again");
            press(&mut rt, Key::Enter);
            hold(&mut rt, "Return");
            assert!(!of.is_open(&rt.state));
        }
    }
}

/// The element of the file's cell that shows `text`.
fn shown(rt: &Runtime<Phantom>, text: &str) -> Option<[f32; 4]> {
    let cell = rt.elements().into_iter().filter(|e| !e.exiting && in_files_cell(&e.path));
    cell.into_iter().find(|e| e.text.as_deref() == Some(text)).map(|e| e.rect)
}

/// A file's field is the style's, its folder in it before the name, and both read where the path did.
#[test]
fn a_file_is_renamed_in_the_styles_field_where_its_path_was() {
    for style in every_style() {
        let mut rt = window(style, WHOLE, "Disc 1/");
        let [x, y, w, _] = shown(&rt, &format!("Disc 1/{NAME}")).expect("the path");
        FIELDS_BUILT.with(|b| b.borrow_mut().clear());
        rt.update(|s, _| Of::File.open(s));
        settle(&mut rt);
        assert!(FIELDS_BUILT.with(|b| b.borrow().iter().any(|(key, _)| key == "file-rename-field")), "{}: its own field", style.id());
        let field = super::generated::rect_of(&rt, "file-rename-field").expect("the field");
        assert!((field[3] - 24.0).abs() < 0.5, "{}: as tall in a row of any height: {field:?}", style.id());
        let folder = shown(&rt, "Disc 1/").expect("the folder");
        let name = shown(&rt, NAME).expect("the name");
        let id = style.id();
        assert!((folder[0] - x).abs() < 0.6 && (folder[1] - y).abs() < 0.6, "{id}: the folder at {folder:?}, the path at {x}, {y}");
        assert!((name[0] - folder[0] - folder[2]).abs() < 1.0, "{id}: the name {name:?} follows the folder {folder:?}");
        assert!(name[0] < x + w, "{id}");
    }
}

/// #1422: a folder too long for the row gives way, and the field keeps room to type in.
#[test]
fn a_very_long_folder_leaves_the_field_room_to_type() {
    let folder = "A folder with a very long name that goes on and on, far past any column there is/";
    for style in every_style() {
        let mut rt = window(style, (640.0, 640.0), folder);
        rt.update(|s, _| Of::File.open(s));
        settle(&mut rt);
        let cell = super::generated::rect_of(&rt, details::FILE_RENAME_FIELD).expect("the field's place");
        let before = shown(&rt, folder).expect("the folder");
        let input = rt.elements().into_iter().find(|e| !e.exiting && e.focused && e.path.contains("file-rename-field"));
        let input = input.expect("the field has the focus").rect;
        let id = style.id();
        assert!(input[2] >= TYPING - 0.5, "{id}: the text has {} points", input[2]);
        assert!(input[0] + input[2] <= cell[0] + cell[2] + 0.5, "{id}: the text {input:?} is in its cell {cell:?}");
        assert!(before[2] > 20.0 && before[0] + before[2] <= input[0] + 0.5, "{id}: the folder {before:?} stops at the text {input:?}");
    }
}

/// A screen reader hears the field as before: its name, and the file's name as its value, without the folder.
#[test]
fn a_screen_reader_hears_the_name_without_its_folder() {
    for style in every_style() {
        let mut rt = window(style, WHOLE, "Disc 1/");
        rt.update(|s, _| Of::File.open(s));
        settle(&mut rt);
        let tree = rt.accessibility_tree();
        let field = tree.nodes.iter().find(|(id, _)| *id == tree.focus).expect("the field has the focus");
        assert_eq!((field.1.label(), field.1.value()), (Some("Name"), Some(NAME)), "{}", style.id());
        rt.update(|s, _| {
            let field = Of::File.field(s);
            (field.anchor, field.focus) = (0, field.text.len());
        });
        settle(&mut rt);
        press(&mut rt, Key::Text("B".into()));
        settle(&mut rt);
        assert_eq!(rt.state.placing.rename.as_ref().map(|r| (r.folder.as_str(), r.field.text.as_str())), Some(("Disc 1/", "B")));
    }
}
