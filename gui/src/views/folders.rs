//! Move to Folder…'s list of folders (#358, Q7): a dialog over the window, its title what moves
//! ("Move front.jpg to", "Move 3 files to"), then the torrent's own folder and every folder in it,
//! each under the one it's in, indented, the chosen one marked as a selected row is (a click, or ↑ ↓,
//! chooses). New Folder… opens a name field in the list, inside the chosen folder: Return adds it
//! there, chosen, Escape goes back to the list. The buttons along the bottom: New Folder… at the
//! left; Cancel and Move (the default, Return) at the right. What can't be done there (another of
//! the torrent's files at a new path) is said in a tooltip under Move, and nothing moves. Escape or
//! × is Cancel. It's modal as the clash dialog is: the keys under it do nothing.

use client::display;
use rune::{El, Key, KeyEvent, ScrollSpec, Tx, col, el, row};

use super::clash::return_does;
use crate::model::Phantom;
use crate::model::placing::{self, Folders};
use crate::overlay::Overlay;
use crate::ui::{Tone, Ui};

/// How far each level of folders is indented.
const INDENT: f32 = 16.0;
/// The tallest the list grows before it scrolls, and at least, however short the window.
const LIST_MAX: f32 = 240.0;
const LIST_MIN: f32 = 84.0;
/// What the dialog takes around the list: its title, its buttons, its padding.
const AROUND: f32 = 170.0;

/// The open list, in `layer`, while it's up.
/// `window` is the window's size, when known: the list scrolls in what it leaves.
pub fn overlay(s: &Phantom, ui: &Ui, window: Option<(f32, f32)>, layer: &mut Vec<El>) {
    let Some(f) = s.placing.folders.as_ref().filter(|_| crate::overlay::up(s) == Some(Overlay::Folders)) else { return };
    let [cancel, move_, folder_name] = display::moving::place_choices();
    let presses =
        |button: El, act: fn(&mut Phantom)| button.on_key(move |s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| return_does(ev, || act(s)));
    let new = presses(ui.button("folders-new", display::moving::new_folder()).on_press(placing::new_folder).build(), placing::new_folder);
    let cancel = presses(ui.button("folders-cancel", cancel).on_press(placing::close_folders).build(), placing::close_folders);
    let go = ui.button("folders-move", move_).primary().first_focus(f.naming.is_none()).on_press(placing::move_files);
    let go = presses(go.build(), placing::move_files);
    let foot = row().key("buttons").w_full().gap(ui.spacing().s4).center_y().child(new).child(el().grow(1.0)).child(cancel).child(go);
    let body = col()
        .key("folders-body")
        .w_full()
        .max_h(window.map_or(LIST_MAX, |(_, h)| (h - AROUND).clamp(LIST_MIN, LIST_MAX)))
        .scroll(ScrollSpec { stick_bottom: false })
        .children(rows(f, ui, folder_name));
    let on_key = |s: &mut Phantom, ev: &KeyEvent, tx: &mut Tx| match ev.key {
        Key::Up | Key::Down if ev.mods == rune::Mods::default() => {
            placing::step(s, if ev.key == Key::Up { -1 } else { 1 }, tx);
            true
        }
        _ => return_does(ev, || placing::move_files(s)),
    };
    ui.dialog("folders", &f.title, body, foot, placing::close_folders, on_key, layer);
    if let Some(why) = f.note() {
        ui.tooltip_under("folders-new-note", "folders-new-field", &display::name_problem(why), layer);
    }
    if let Some(why) = &f.refused {
        ui.tooltip_below("folders-note", "folders-move", &why.words(), layer);
    }
}

/// Each folder as a row, indented by its depth, the chosen one filled; New Folder…'s field, while
/// it's open, at the end of the chosen folder's own, one level in.
fn rows(f: &Folders, ui: &Ui, label: &str) -> Vec<El> {
    let height = ui.spacing().row;
    let pad = ui.spacing().s4;
    // DEMO VARIANT (PHANTOM_DEMO_TREE=1): folders open only along the chosen one's path, a ▸ / ▾ on
    // those with folders in them, and the chosen folder's whole path in a line above the list.
    let tree = std::env::var_os("PHANTOM_DEMO_TREE").is_some();
    let here = f.folders[f.chosen].path.clone();
    let open = |p: &str| p.is_empty() || here == p || here.starts_with(&format!("{p}/"));
    let mut shown: Vec<usize> = Vec::new();
    let mut rows: Vec<El> = f
        .folders
        .iter()
        .enumerate()
        .filter(|(_, folder)| {
            let show = !tree || folder.path.rsplit_once('/').map_or(true, |(parent, _)| open(parent));
            if show {
                shown.push(0);
            }
            show
        })
        .map(|(i, folder)| {
            let has_inside = f.folders.get(i + 1).is_some_and(|n| n.depth > folder.depth);
            let mark = match (tree && has_inside, tree && open(&folder.path) && i != 0) {
                (false, _) => "   ",
                (true, true) => "▾ ",
                (true, false) => "▸ ",
            };
            let shown_name = if tree { format!("{mark}{}", folder.name) } else { folder.name.clone() };
            let chosen = i == f.chosen;
            let name = ui.cell_text(shown_name, Tone::Normal, false);
            let line = row()
                .key(format!("folders-row-{i}"))
                .w_full()
                .h(height)
                .center_y()
                .pl(pad + INDENT * folder.depth as f32)
                .pr(pad)
                .radius(ui.tokens().radius.sm)
                .cursor(rune::Cursor::Pointer)
                .child(name)
                .on_press(move |s: &mut Phantom| placing::choose(s, i));
            match chosen {
                true => line.fill(ui.selected_fill()),
                false => line.hover(ui.tokens().c.hover),
            }
        })
        .collect();
    if let Some((field, _)) = &f.naming {
        let depth = f.folders[f.chosen].depth;
        let after = if tree { 0 } else { f.folders[f.chosen + 1..].iter().take_while(|folder| folder.depth > depth).count() };
        let field = ui
            .text_field("folders-new-field", field, label)
            .placeholder(label)
            .on_edit(|s: &mut Phantom| &mut s.placing.folders.as_mut().and_then(|f| f.naming.as_mut()).expect("New Folder… is open").0)
            .on_submit(|s: &mut Phantom, _| {
                placing::submit_new_folder(s);
            })
            .on_key(|s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| match ev.key {
                Key::Escape => {
                    placing::close_new_folder(s);
                    true
                }
                _ => false,
            })
            .build()
            .grow(1.0)
            .min_w(0.0);
        let line = row().key("folders-new-row").w_full().h(height + 4.0).center_y().pl(INDENT * (depth + 1) as f32).child(field);
        let at = if tree { rows.len().min(shown_before(f, &open)) } else { f.chosen + 1 + after };
        rows.insert(at, line);
    }
    if tree {
        let path = if here.is_empty() { f.folders[0].name.clone() } else { here.replace('/', "  ›  ") };
        rows.insert(0, row().key("folders-path").w_full().h(height).center_y().pl(pad).pr(pad).child(ui.cell_text(format!("DEMO · path: {path}"), Tone::Muted, false)));
    }
    rows
}

/// DEMO: how many rows of the open tree come up to and with the chosen folder's.
fn shown_before(f: &Folders, open: &dyn Fn(&str) -> bool) -> usize {
    f.folders[..=f.chosen]
        .iter()
        .filter(|folder| folder.path.rsplit_once('/').map_or(true, |(parent, _)| open(parent)))
        .count()
}
