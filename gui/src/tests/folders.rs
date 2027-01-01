//! Move to Folder…'s browser (#87), driven as a person would against the fake: it opens in the
//! torrent's own folder, shows the folders directly in the one it's in, goes in by a click, a part of
//! the path bar or a key, and Move moves into the folder it's in. The path bar is whole while the
//! dialog is wide enough and cut in a set order when it isn't; the name field's focus ring and the
//! list's fades are drawn inside the visible list.

use proto::{File, Priority};
use rune::render::unpack_fade;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::files::selected;
use super::generated::{rect_of, texts_under};
use super::placing::{file_pick, place, places_sent};
use super::progress::in_style;
use super::wired::every_style;
use super::*;
use crate::style::thieves::THIEVES;
use crate::views::folders::{Part, path_parts};

const MOVE_TO_FOLDER: &str = "Move to Folder…";
const ROOT: &str = "The Long Way Home (2011-2018) Complete Series [1080p]";
const DEEP: &str = "Season 1/Extras/Subs/en/Forced/Signs and Songs";

/// A season pack: `poster.jpg` first (the file that moves), two seasons, one of them six folders
/// deep, and `more` folders (`More 00`…) at the top, to make the list scroll.
pub(super) fn pack(more: usize) -> MemoryService {
    pack_in(ROOT, more)
}

/// [`pack`] in a torrent called `root`.
fn pack_in(root: &str, more: usize) -> MemoryService {
    let mut paths: Vec<String> = ["poster.jpg", "Season 1/Episodes/e01.mkv", "Season 1/Extras/Subs/en/Forced/Signs and Songs/forced.srt"]
        .iter()
        .map(|p| p.to_string())
        .collect();
    paths.extend(["Season 1/Extras/Subs/fr/s.srt", "Season 2/e01.mkv", "Season 2/Extras/making-of.mkv"].map(String::from));
    paths.extend((0..more).map(|i| format!("More {i:02}/a.mkv")));
    holding(root, paths)
}

/// A torrent called `root` of files at `paths`.
fn holding(root: &str, paths: Vec<String>) -> MemoryService {
    let files = paths
        .into_iter()
        .enumerate()
        .map(|(index, path)| File {
            original: None,
            index,
            path: path.into(),
            size_bytes: MIB,
            progress_bytes: Some(0),
            priority: Priority::Normal,
            missing: false,
            mismatched: false,
            on_disk: true,
            too_big: None,
        })
        .collect();
    MemoryService::new().with_torrents(vec![torrent(1, root)]).with_files(1, files)
}

/// Move to Folder… of `poster.jpg`, open, in a window of `size`.
pub(super) fn open(service: MemoryService, size: (f32, f32)) -> Runtime<Phantom> {
    let mut rt = selected(service, 0, 1);
    file_pick(&mut rt, 0, MOVE_TO_FOLDER);
    rt.set_viewport(size, 2.0);
    settle(&mut rt);
    rt
}

const WIDE: (f32, f32) = (960.0, 600.0);
pub(super) const SMALL: (f32, f32) = (640.0, 320.0);

fn press(rt: &mut Runtime<Phantom>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt);
}

fn plain(rt: &mut Runtime<Phantom>, key: Key) {
    press(rt, key, Mods::default());
}

fn cmd() -> Mods {
    Mods { cmd: true, ..Mods::default() }
}

/// The path of the folder it's in.
fn here(rt: &Runtime<Phantom>) -> String {
    let f = rt.state.placing.folders.as_ref().expect("open");
    f.folders[f.chosen].path.clone()
}

/// The path of the picked row, if any.
fn picked(rt: &Runtime<Phantom>) -> Option<String> {
    let f = rt.state.placing.folders.as_ref().expect("open");
    f.cursor.map(|i| f.folders[i].path.clone())
}

fn index_of(rt: &Runtime<Phantom>, path: &str) -> usize {
    let f = rt.state.placing.folders.as_ref().expect("open");
    f.folders.iter().position(|x| x.path == path).unwrap_or_else(|| panic!("no folder {path}"))
}

/// Clicks down to the folder at `path`, a row at a time, from the folder it's in (an ancestor of it).
fn go_to(rt: &mut Runtime<Phantom>, path: &str) {
    let parts: Vec<&str> = path.split('/').collect();
    for n in 1..=parts.len() {
        let step = parts[..n].join("/");
        if here(rt).starts_with(&step) && here(rt).len() >= step.len() && !here(rt).is_empty() {
            continue;
        }
        let i = index_of(rt, &step);
        rt.update(move |_, tx| tx.scroll_into_view(format!("folders-row-{i}")));
        settle(rt);
        tap(rt, &format!("folders-row-{i}"));
    }
}

/// What the path bar says, part by part, without its arrows.
fn bar(rt: &Runtime<Phantom>) -> Vec<String> {
    texts_under(rt, "folders-path").into_iter().filter(|t| t != "›").collect()
}

/// The names of the rows of the list, in order.
fn listed(rt: &Runtime<Phantom>) -> Vec<String> {
    let f = rt.state.placing.folders.as_ref().expect("open");
    let here = f.chosen;
    crate::model::placing::children(f, here).into_iter().map(|i| f.folders[i].name.clone()).collect()
}

/// It opens in the torrent's own folder, naming it in the path bar, and lists only the folders
/// directly in it, each with how many items it holds.
#[test]
fn it_opens_at_the_torrents_root_listing_only_the_folders_in_it() {
    let rt = open(pack(0), WIDE);
    assert_eq!(here(&rt), "");
    assert_eq!(bar(&rt), [ROOT]);
    assert_eq!(listed(&rt), ["Season 1", "Season 2"]);
    let shown = texts_under(&rt, "folders-body");
    assert!(shown.iter().any(|t| t == "Season 1") && shown.iter().any(|t| t == "2 items"), "{shown:?}");
    assert!(!shown.iter().any(|t| t == "Episodes" || t == "poster.jpg"), "nothing from deeper, no files: {shown:?}");
}

/// A click on a row goes into it, a part of the path bar goes back to it; the folder you're in is the
/// last part, and no press.
#[test]
fn a_click_goes_in_and_the_path_bar_goes_back() {
    // A short name, so the whole path shows and every part of it can be pressed.
    let mut rt = open(pack_in("Pack", 0), WIDE);
    let one = index_of(&rt, "Season 1");
    tap(&mut rt, &format!("folders-row-{one}"));
    assert_eq!(
        (here(&rt), bar(&rt), listed(&rt)),
        ("Season 1".into(), vec!["Pack".into(), "Season 1".into()], vec!["Episodes".into(), "Extras".into()])
    );
    go_to(&mut rt, "Season 1/Extras/Subs");
    assert_eq!(bar(&rt), ["Pack", "Season 1", "Extras", "Subs"]);
    tap(&mut rt, &format!("folders-crumb-{one}"));
    assert_eq!(here(&rt), "Season 1");
    go_to(&mut rt, "Season 1/Extras");
    tap(&mut rt, "folders-crumb-0");
    assert_eq!((here(&rt), listed(&rt)), (String::new(), vec!["Season 1".into(), "Season 2".into()]));
}

/// ↑ ↓ pick a row; → or ⌘↓ go into the picked one; ← or ⌘↑ go up, picking the folder left. A folder
/// with nothing picked isn't entered, and ⌫ does nothing.
#[test]
fn the_keys_pick_go_in_and_go_up() {
    let mut rt = open(pack(0), WIDE);
    plain(&mut rt, Key::Right);
    assert_eq!((here(&rt), picked(&rt)), (String::new(), None), "→ with no row picked goes nowhere");
    plain(&mut rt, Key::Down);
    assert_eq!(picked(&rt).as_deref(), Some("Season 1"));
    plain(&mut rt, Key::Down);
    assert_eq!(picked(&rt).as_deref(), Some("Season 2"));
    plain(&mut rt, Key::Up);
    plain(&mut rt, Key::Right);
    assert_eq!((here(&rt), picked(&rt)), ("Season 1".into(), None), "→ goes into the picked folder");
    plain(&mut rt, Key::Down);
    press(&mut rt, Key::Down, cmd());
    assert_eq!((here(&rt), picked(&rt)), ("Season 1/Episodes".into(), None), "⌘↓ goes in too");
    plain(&mut rt, Key::Backspace);
    assert_eq!(here(&rt), "Season 1/Episodes", "⌫ isn't Finder's");
    plain(&mut rt, Key::Left);
    assert_eq!((here(&rt), picked(&rt)), ("Season 1".into(), Some("Season 1/Episodes".into())), "← goes up");
    press(&mut rt, Key::Up, cmd());
    assert_eq!((here(&rt), picked(&rt)), (String::new(), Some("Season 1".into())), "⌘↑ goes up too");
    plain(&mut rt, Key::Left);
    assert_eq!(here(&rt), "", "nothing above the torrent's own folder");
}

/// Persona 3 Reload's bar on the first folder picked is all there in the first frame: it doesn't fade in under words
/// already in its ink.
#[test]
fn the_bar_on_the_first_folder_picked_is_at_once() {
    for style in crate::style::reload::BOTH {
        let mut rt = open(pack(0), WIDE);
        in_style(&mut rt, style);
        settle(&mut rt);
        rt.key(KeyEvent { key: Key::Down, mods: Mods::default() });
        rt.frame(FRAME);
        let soon = rt.capture_subtree_pixels("folders-body").expect("the list draws on the CPU").rgba().to_vec();
        wait(&mut rt, 1.0);
        let rest = rt.capture_subtree_pixels("folders-body").expect("the list draws on the CPU");
        assert_eq!(soon.iter().zip(rest.rgba()).filter(|(a, b)| a.abs_diff(*b) > 2).count(), 0, "{style}");
    }
}

/// Return is Move, the default button, always: into the folder you're in, even with a row picked.
#[test]
fn return_moves_into_the_folder_it_is_in() {
    let service = pack(0);
    let probe = service.probe();
    let mut rt = open(service, WIDE);
    go_to(&mut rt, "Season 1/Extras");
    plain(&mut rt, Key::Down);
    assert_eq!(picked(&rt).as_deref(), Some("Season 1/Extras/Subs"));
    plain(&mut rt, Key::Enter);
    assert!(rt.state.placing.folders.is_none(), "closed");
    assert_eq!(places_sent(&probe), [(vec![1], place(&[(0, "Season 1/Extras/poster.jpg")]))]);
}

/// New Folder… in a folder six levels down makes the folder there and goes into it, empty.
#[test]
fn new_folder_in_a_deep_folder_goes_into_it() {
    let service = pack(0);
    let probe = service.probe();
    let mut rt = open(service, SMALL);
    go_to(&mut rt, DEEP);
    assert_eq!(listed(&rt), Vec::<String>::new());
    assert!(texts_under(&rt, "folders-body").iter().any(|t| t == "No folders inside"));
    tap(&mut rt, "folders-new");
    rt.paste("Commentary");
    plain(&mut rt, Key::Enter);
    let deeper = format!("{DEEP}/Commentary");
    assert_eq!(here(&rt), deeper);
    assert_eq!(bar(&rt).last().map(String::as_str), Some("Commentary"));
    assert!(rt.find("folders-new-field").is_none(), "the field closed");
    tap(&mut rt, "folders-move");
    assert_eq!(places_sent(&probe), [(vec![1], place(&[(0, &format!("{deeper}/poster.jpg"))]))]);
}

/// The path bar is whole while it fits the dialog, however many parts it has.
#[test]
fn the_path_bar_is_not_cut_while_it_fits() {
    for size in [WIDE, SMALL] {
        let mut rt = open(pack(0), size);
        assert_eq!(bar(&rt), [ROOT], "{size:?}: the root alone, whole");
        go_to(&mut rt, "Season 2");
        assert_eq!(bar(&rt), [ROOT, "Season 2"], "{size:?}");
        let last = format!("folders-crumb-{}", index_of(&rt, "Season 2"));
        let (path, last) = (rect_of(&rt, "folders-path").unwrap(), rect_of(&rt, &last).unwrap());
        assert!(last[0] + last[2] <= path[0] + path[2], "{size:?}: inside the bar: {last:?} {path:?}");
    }
}

/// Too long for the dialog, the folders between the first and the one shown give way to a "…" and
/// the line still ends inside the bar.
#[test]
fn a_path_bar_too_long_collapses_its_middle() {
    for size in [WIDE, SMALL] {
        let mut rt = open(pack(0), size);
        go_to(&mut rt, DEEP);
        let parts = bar(&rt);
        assert_eq!((parts.len(), parts[1].as_str(), parts[2].as_str()), (3, "…", "Signs and Songs"), "{size:?}: {parts:?}");
        let path = rect_of(&rt, "folders-path").unwrap();
        let last = rect_of(&rt, &format!("folders-crumb-{}", index_of(&rt, DEEP))).unwrap();
        assert!(last[0] + last[2] <= path[0] + path[2], "{size:?}: inside the bar: {last:?} {path:?}");
    }
}

/// What gives way first, as a line of characters: the folders in the middle one by one, the farthest
/// from the folder shown first, then the first folder's name in its middle, the last's at the end.
#[test]
fn the_path_gives_way_in_order() {
    let names = ["Root", "Aa", "Bb", "Cc", "Dd"];
    let shown = |room: usize| -> Vec<String> {
        path_parts(&names, |t| t.chars().count() <= room)
            .into_iter()
            .map(|p| match p {
                Part::Folder { name, .. } => name,
                Part::Cut => "…".into(),
            })
            .collect()
    };
    assert_eq!(shown(32), ["Root", "Aa", "Bb", "Cc", "Dd"], "whole when it fits");
    assert_eq!(shown(31), ["Root", "…", "Bb", "Cc", "Dd"]);
    assert_eq!(shown(24), ["Root", "…", "Cc", "Dd"]);
    assert_eq!(shown(17), ["Root", "…", "Dd"], "the middle gone, the first name still whole");
    let long = ["The Long Way Home", "x", "Dd"];
    let parts = path_parts(&long, |t| t.chars().count() <= 20);
    let [Part::Folder { name: first, .. }, Part::Cut, Part::Folder { name: last, .. }] = &parts[..] else { panic!("{parts:?}") };
    assert!(
        first.contains('…') && first.starts_with("The") && first.ends_with('y') || first.ends_with('e'),
        "the first cut in its middle: {first}"
    );
    assert_eq!(last, "Dd", "the last whole");
    let alone = path_parts(&["A name far too long"], |t| t.chars().count() <= 10);
    assert!(matches!(&alone[..], [Part::Folder { name, .. }] if name.contains('…') && name.chars().count() <= 10), "{alone:?}");
}

/// The name field's focus ring (it reaches a point or two out of the field) is drawn whole: the field
/// is in the visible list with room around it, however the list is: with folders or without, with a
/// refused name, in a small window or a big one.
#[test]
fn the_name_fields_focus_ring_is_inside_the_visible_list() {
    // How far the field's ring reaches out of it.
    const RING: f32 = 2.0;
    for size in [WIDE, SMALL] {
        for in_a_folder in [false, true] {
            for refused in [false, true] {
                let mut rt = open(pack(6), size);
                if in_a_folder {
                    go_to(&mut rt, DEEP);
                }
                tap(&mut rt, "folders-new");
                if refused {
                    rt.paste(".phantom");
                    plain(&mut rt, Key::Enter);
                }
                let state = format!("{size:?}, deep {in_a_folder}, refused {refused}");
                assert!(rt.elements().iter().any(|e| e.focused && e.path.contains("folders-new-field")), "{state}: focused");
                let [x, y, w, h] = rect_of(&rt, "folders-new-field").unwrap_or_else(|| panic!("{state}: no field"));
                let [bx, by, bw, bh] = rect_of(&rt, "folders-body").unwrap();
                assert!(
                    x - RING >= bx && y - RING >= by && x + w + RING <= bx + bw && y + h + RING <= by + bh,
                    "{state}: the ring of {:?} reaches out of {:?}",
                    [x, y, w, h],
                    [bx, by, bw, bh]
                );
            }
        }
    }
}

/// How far the list's top and bottom edges fade, in points, as drawn.
fn fades(rt: &Runtime<Phantom>) -> [f32; 2] {
    let mut edges = [0.0f32; 2];
    // Rune keeps a scroll viewport's fade once, for all that's in it, or on each thing drawn.
    for fade in rt.instances.iter().map(|i| i.fade).chain(rt.spatial_nodes().iter().map(|n| n.fade)) {
        let (w, _) = unpack_fade(fade);
        edges = [edges[0].max(w[1]), edges[1].max(w[3])];
    }
    edges
}

/// An edge of the list fades while there's more to scroll that way, and not otherwise.
#[test]
fn the_list_fades_only_where_there_is_more() {
    let mut rt = open(pack(14), SMALL);
    assert!(fades(&rt)[0] == 0.0 && fades(&rt)[1] > 0.0, "at the top: more below only: {:?}", fades(&rt));
    let (x, y) = rt.find("folders-body").unwrap();
    rt.wheel(x, y, -30.0);
    settle(&mut rt);
    assert!(fades(&rt)[0] > 0.0 && fades(&rt)[1] > 0.0, "in the middle: both: {:?}", fades(&rt));
    rt.wheel(x, y, -10_000.0);
    settle(&mut rt);
    assert!(fades(&rt)[0] > 0.0 && fades(&rt)[1] == 0.0, "at the end: more above only: {:?}", fades(&rt));
    let mut few = open(pack(0), WIDE);
    assert_eq!(fades(&few), [0.0, 0.0], "everything shows: no fade");
    go_to(&mut few, "Season 1/Extras");
    assert_eq!(fades(&few), [0.0, 0.0]);
}

/// Which of the edges `key`'s list is cut at have their line: the top one, the foot one.
fn cuts(rt: &Runtime<Phantom>, key: &str) -> [bool; 2] {
    ["cut-top", "cut-foot"].map(|edge| rt.elements().iter().any(|e| e.path.ends_with(&format!("{key}-ends/{edge}")) && e.opacity > 0.5))
}

/// In a look that cuts what scrolls, no edge fades: one with more past it is cut hard along the look's line, at once.
#[test]
fn a_list_cut_hard_has_a_line_only_where_there_is_more() {
    let mut rt = open(pack(14), SMALL);
    in_style(&mut rt, &THIEVES);
    rest(&mut rt);
    let (x, y) = rt.find("folders-body").unwrap();
    for (by, lines, what) in [
        (0.0, [false, true], "at the top"),
        (-5.0, [false, true], "with only the room over the rows hidden"),
        (-30.0, [true; 2], "in the middle"),
        (-10_000.0, [true, false], "at the end"),
    ] {
        rt.wheel(x, y, by);
        rt.frame(FRAME);
        rt.frame(FRAME);
        assert_eq!(cuts(&rt, "folders"), lines, "{what}, at once");
        settle(&mut rt);
        assert_eq!((cuts(&rt, "folders"), fades(&rt)), (lines, [0.0; 2]), "{what}");
    }
    let mut few = open(pack(0), WIDE);
    in_style(&mut few, &THIEVES);
    rest(&mut few);
    assert_eq!((cuts(&few, "folders"), fades(&few)), ([false; 2], [0.0; 2]), "everything shows");
}

/// Frames until what a style draws has come to rest: its own springs, which [`settle`] doesn't land.
fn rest(rt: &mut Runtime<Phantom>) {
    for _ in 0..(1.0 / FRAME) as usize {
        rt.frame(FRAME);
    }
}

/// In every style, from the start: a click on a row goes into its folder, and every folder of the path
/// that can be pressed draws otherwise under the pointer, and again held; the folder shown, no press,
/// draws as it did (#1412).
#[test]
fn every_folder_of_the_path_that_can_be_pressed_shows_it() {
    for style in every_style() {
        let mut rt = selected(pack_in("Pack", 0), 0, 1);
        in_style(&mut rt, style);
        file_pick(&mut rt, 0, MOVE_TO_FOLDER);
        rt.set_viewport(WIDE, 2.0);
        rest(&mut rt);
        for (row, path) in [("Season 1", ""), ("Extras", "Season 1"), ("Subs", "Season 1/Extras")] {
            let path = if path.is_empty() { row.to_owned() } else { format!("{path}/{row}") };
            let i = index_of(&rt, &path);
            tap(&mut rt, &format!("folders-row-{i}"));
            rest(&mut rt);
            assert_eq!(here(&rt), path, "{}: the click went in", style.id());
        }
        let crumbs: Vec<String> = ["", "Season 1", "Season 1/Extras", "Season 1/Extras/Subs"]
            .iter()
            .map(|path| format!("folders-crumb-{}", index_of(&rt, path)))
            .collect();
        for (i, crumb) in crumbs.iter().enumerate() {
            let shown = |rt: &mut Runtime<Phantom>| {
                rest(rt);
                rt.capture_subtree_pixels("folders-path").expect("the window draws on the CPU").rgba().to_vec()
            };
            rt.pointer_leave();
            let idle = shown(&mut rt);
            let (x, y) = rt.find(crumb).unwrap_or_else(|| panic!("no {crumb}"));
            rt.pointer_move(x, y);
            let hovered = shown(&mut rt);
            let pressable = i + 1 < crumbs.len();
            assert_eq!(idle != hovered, pressable, "{}: {crumb} hovered", style.id());
            if pressable {
                rt.pointer_down(x, y);
                let held = shown(&mut rt);
                assert!(held != hovered && held != idle, "{}: {crumb} held", style.id());
                // Let go off it, so nothing is pressed.
                rt.pointer_move(x, y + 200.0);
                rt.pointer_up(x, y + 200.0);
            }
        }
    }
}

/// In every style a name too long for its row is cut at the same letter at rest and under the pointer, whose row may
/// step in.
#[test]
fn a_cut_name_stays_as_it_is_under_the_pointer() {
    let long = "Season 1 - The Winter Campaign (Director's Cut, Extended Edition, Remastered)";
    for style in every_style() {
        let mut rt = selected(holding("Pack", vec!["poster.jpg".into(), format!("{long}/e01.mkv"), format!("{long} 2/e01.mkv")]), 0, 1);
        in_style(&mut rt, style);
        file_pick(&mut rt, 0, MOVE_TO_FOLDER);
        rt.set_viewport(WIDE, 2.0);
        rest(&mut rt);
        for i in [index_of(&rt, long), index_of(&rt, &format!("{long} 2"))] {
            let row = format!("folders-row-{i}");
            let name = |rt: &Runtime<Phantom>| {
                let elements = rt.elements();
                let name = elements
                    .iter()
                    .find(|e| !e.exiting && e.path.contains(&row) && e.text.as_deref().is_some_and(|t| t.contains('…')))
                    .unwrap_or_else(|| panic!("{row} is cut"));
                name.rect[2]
            };
            let idle = name(&rt);
            let (x, y) = rt.find(&row).expect("a row");
            rt.pointer_move(x, y);
            for _ in 0..30 {
                rt.frame(FRAME);
                assert!((name(&rt) - idle).abs() < 0.1, "{}: {row} is {idle} wide at rest, {} hovered", style.id(), name(&rt));
            }
            rt.pointer_leave();
            rest(&mut rt);
        }
    }
}

/// In every style a folder's name too long for its row is cut in the middle, its start and its end kept, and whole on
/// hover; one that fits says nothing on hover (#1706).
#[test]
fn a_long_folder_name_is_cut_in_the_middle_and_whole_on_hover() {
    const LONG: &str = "Season 1 - The Winter Campaign (Director's Cut, Extended Edition, Remastered from the Negatives)";
    for style in every_style() {
        let mut rt = selected(holding("Pack", vec!["poster.jpg".into(), format!("{LONG}/e01.mkv"), "Season 2/e01.mkv".into()]), 0, 1);
        in_style(&mut rt, style);
        file_pick(&mut rt, 0, MOVE_TO_FOLDER);
        rt.set_viewport(WIDE, 2.0);
        rest(&mut rt);
        for (path, cut) in [(LONG, true), ("Season 2", false)] {
            let row = format!("folders-row-{}", index_of(&rt, path));
            let mut said = texts_under(&rt, &row);
            said.retain(|t| !t.ends_with("item"));
            let mut shown = said.concat();
            // Phantom Thieves draws the count's figure apart from "item".
            if shown.ends_with('1') {
                shown.pop();
            }
            if cut {
                let (start, end) = shown.split_once('…').unwrap_or_else(|| panic!("{}: no … in {shown:?}", style.id()));
                assert!(!start.is_empty() && LONG.starts_with(start), "{}: its start: {shown:?}", style.id());
                assert!(!end.is_empty() && LONG.ends_with(end), "{}: its end: {shown:?}", style.id());
            } else {
                assert_eq!(shown, path, "{}", style.id());
            }
            let elements = rt.elements();
            let words = elements.iter().find(|e| !e.exiting && e.path.contains(&row) && e.text.is_some()).expect("its name");
            assert_eq!(hovered(&mut rt, words.rect), cut.then(|| path.to_owned()), "{}: {path:?}", style.id());
        }
    }
}

/// Persona 3's name field in the list has more room at its sides than its rows: the folders' names line up with what's typed.
#[test]
fn a_new_folders_name_is_typed_over_the_other_names() {
    for style in crate::style::reload::BOTH {
        let mut rt = open(pack(0), WIDE);
        in_style(&mut rt, style);
        rt.update(|s, _| crate::model::placing::new_folder(s));
        settle(&mut rt);
        rt.paste("Artwork");
        settle(&mut rt);
        let elements = rt.elements();
        let starts = |text: &str| {
            let drawn = |e: &&rune::ElementInfo| !e.exiting && e.path.contains("folders-body") && e.text.as_deref() == Some(text);
            elements.iter().filter(drawn).map(|e| e.rect[0]).fold(0.0, f32::max)
        };
        let [typed, there] = ["Artwork", "Season 1"].map(starts);
        assert!(typed > 0.0 && (typed - there).abs() < 0.6, "{style}: {typed} over {there}");
    }
}
