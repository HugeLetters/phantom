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

/// The tallest the list grows before it scrolls, and at least, however short the window.
const LIST_MAX: f32 = 340.0;
const LIST_MIN: f32 = 84.0;
/// What the dialog takes around the list: its title, its buttons, its padding.
const AROUND: f32 = 205.0;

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
    let list = col()
        .key("folders-body")
        .w_full()
        .max_h(window.map_or(LIST_MAX, |(_, h)| (h - AROUND).clamp(LIST_MIN, LIST_MAX)))
        .scroll(ScrollSpec { stick_bottom: false })
        .children(rows(f, ui, folder_name));
    let body = col().key("folders-all").w_full().gap(4.0).child(path_bar(f, ui)).child(list);
    let on_key = |s: &mut Phantom, ev: &KeyEvent, tx: &mut Tx| match ev.key {
        _ if s.placing.folders.as_ref().is_some_and(|f| f.naming.is_some()) && !matches!(ev.key, Key::Enter) => false,
        Key::Up | Key::Down if ev.mods == rune::Mods::default() => {
            placing::step(s, if ev.key == Key::Up { -1 } else { 1 }, tx);
            true
        }
        Key::Right if ev.mods == rune::Mods::default() => placing::go_in(s),
        Key::Left | Key::Backspace if ev.mods == rune::Mods::default() => {
            placing::up(s);
            true
        }
        _ => return_does(ev, || if !placing::go_in(s) { placing::move_files(s) }),
    };
    ui.dialog("folders", &f.title, body, foot, placing::close_folders, on_key, layer);
    if let Some(why) = f.note() {
        ui.tooltip_under("folders-new-note", "folders-new-field", &display::name_problem(why), layer);
    }
    if let Some(why) = &f.refused {
        ui.tooltip_below("folders-note", "folders-move", &why.words(), layer);
    }
}

/// DEMO: the path bar, root › … › here, each part a press that goes there; cut in the middle, keeping
/// the root and the folder shown, when the whole doesn't fit; the whole path on hover.
fn path_bar(f: &Folders, ui: &Ui) -> El {
    let mut chain: Vec<usize> = Vec::new();
    let mut depth = f.folders[f.chosen].depth;
    for j in (0..=f.chosen).rev() {
        if f.folders[j].depth == depth {
            chain.push(j);
            if depth == 0 {
                break;
            }
            depth -= 1;
        }
    }
    chain.reverse();
    let whole = chain.iter().map(|&j| f.folders[j].name.clone()).collect::<Vec<_>>().join("  ›  ");
    let room = ui.dialog_room() - 16.0;
    let n = chain.len();
    // The root is kept, cut in its middle to a third of the room when the path is cut; the folder
    // shown too, to what's left.
    let name = |j: usize| -> String {
        if n > 1 && j == chain[0] {
            crate::ui::shorten_middle(&f.folders[j].name, |t| ui.caption_fits(t, room * 0.36))
        } else {
            f.folders[j].name.clone()
        }
    };
    let sep = |k: usize| ui.dialog_small("›", true).key(format!("folders-sep-{k}")).mx(6.0);
    // `keep` of the folders between the root and the one shown stay, those nearest it.
    let candidate = |keep: usize| -> Vec<Option<usize>> {
        let mut parts: Vec<Option<usize>> = vec![Some(chain[0])];
        if n > 1 {
            let middle = n - 2;
            if keep < middle {
                parts.push(None);
            }
            parts.extend(chain[1 + middle - keep.min(middle)..].iter().map(|&j| Some(j)));
        }
        parts
    };
    let text_of = |parts: &[Option<usize>]| -> String { parts.iter().map(|p| p.map_or("…".to_owned(), name)).collect::<Vec<_>>().join("  ›  ") };
    let keep = (0..=n.saturating_sub(2)).rev().find(|&k| ui.caption_fits(&text_of(&candidate(k)), room * 0.96)).unwrap_or(0);
    let parts = candidate(keep);
    let mut bar = row().key("folders-path").w_full().h(28.0).center_y().pl(4.0).pr(4.0);
    for (k, p) in parts.iter().enumerate() {
        if k > 0 {
            bar = bar.child(sep(k));
        }
        let crumb = match *p {
            None => ui.dialog_small("…", true).key("folders-cut").help(whole.clone()),
            Some(j) => {
                let last = j == f.chosen;
                let label = name(j);
                let shown = crate::ui::shorten_middle(&label, |t| ui.caption_fits(t, room * 0.6));
                let el = ui.dialog_small(&shown, !last).key(format!("folders-crumb-{j}")).help(whole.clone());
                match last {
                    true => el,
                    false => el.cursor(rune::Cursor::Pointer).on_press(move |s: &mut Phantom| placing::choose(s, j)),
                }
            }
        };
        bar = bar.child(crumb);
    }
    bar
}

/// DEMO: the folders in the one shown, one row each (its name, how many items it holds), the picked
/// one filled; New Folder…'s field, while it's open, first; a muted line when there are none.
fn rows(f: &Folders, ui: &Ui, label: &str) -> Vec<El> {
    let height = ui.spacing().row;
    let pad = ui.spacing().s4;
    let mut rows: Vec<El> = Vec::new();
    if let Some((field, _)) = &f.naming {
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
        rows.push(row().key("folders-new-row").w_full().h(height + 4.0).center_y().child(field));
    }
    let kids = placing::children(f, f.chosen);
    for &i in &kids {
        let folder = &f.folders[i];
        let items = match folder.items {
            1 => "1 item".to_owned(),
            n => format!("{n} items"),
        };
        let line = row()
            .key(format!("folders-row-{i}"))
            .w_full()
            .h(height)
            .center_y()
            .gap(8.0)
            .pl(pad)
            .pr(pad)
            .radius(ui.tokens().radius.sm)
            .cursor(rune::Cursor::Pointer)
            .child(ui.cell_text(folder.name.clone(), Tone::Normal, false))
            .child(el().grow(1.0))
            .child(ui.dialog_small(&items, true))
            .child(ui.dialog_small("›", true))
            .on_press(move |s: &mut Phantom| placing::choose(s, i));
        rows.push(match f.cursor == Some(i) {
            true => line.fill(ui.selected_fill()),
            false => line.hover(ui.tokens().c.hover),
        });
    }
    if kids.is_empty() && f.naming.is_none() {
        rows.push(row().key("folders-none").w_full().h(height * 2.0).center().child(ui.dialog_small("No folders inside", true)));
    }
    rows
}
