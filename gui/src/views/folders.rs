//! Move to Folder…'s browser (#87): a dialog over the window that shows one folder of the torrent
//! at a time, as Finder's column does. It opens in the torrent's own folder; a path bar at the top
//! names where you are (each part a click that goes back there), and the list under it holds the
//! folders directly inside, each with how many items it holds. A click goes in; the choice is the
//! folder you're in: Move moves into it. New Folder… (at the far left) opens a name field first in
//! the list, for a folder inside this one, and Return in it makes it and goes in. A folder with no
//! folders in it says so. Keys: ↑ ↓ pick a row, → or ⌘↓ go into it, ← or ⌘↑ go up; Return is always
//! Move (the default button); Escape or × is Cancel. What can't be done there (another of the
//! torrent's files at a new path) is said in a tooltip under Move, and nothing moves. It's modal as
//! the clash dialog is: the keys under it do nothing.

use client::display;
use rune::{El, Key, KeyEvent, Mods, ScrollSpec, Tx, TxHandler, col, el, row};

use super::clash::return_does;
use super::sentences::note;
use crate::model::Phantom;
use crate::model::placing::{self, Folders};
use crate::overlay::Overlay;
use crate::style::Sides;
use crate::ui::{Asks, Cut, DialogButtons, Icon, Role, Shape, Ui};

/// The tallest the list grows before it scrolls, and at least, however short the window.
const LIST_MAX: f32 = 340.0;
const LIST_MIN: f32 = 64.0;
/// What else the dialog's body has: the path bar.
const BESIDE: f32 = 45.0;
/// Inside the scrolling list, so the name field's focus ring isn't cut off at its edges.
const RING_ROOM: f32 = 4.0;
/// Between what a folder's row says.
const GAP: f32 = 8.0;
/// Between the parts of the path where it's words, on the hover of what's cut.
const SEPARATOR: &str = "  ›  ";
/// Beside a › of the path bar, on either side.
const APART: f32 = 6.0;

/// The open browser, in `layer`, while it's up.
/// `window` is the window's size, when known: the list scrolls in what it leaves.
pub fn overlay(s: &Phantom, ui: &Ui, window: Option<(f32, f32)>, layer: &mut Vec<El>) {
    let Some(f) = s.placing.folders.as_ref().filter(|_| crate::overlay::up(s) == Some(Overlay::Folders)) else { return };
    let file = placing::asked_file(s, f);
    let asks = Asks { key: "folders", title: &f.title, name: file.as_deref(), kind: None, window };
    let [cancel, move_, folder_name] = display::moving::place_choices();
    let presses =
        |button: El, act: fn(&mut Phantom)| button.on_key(move |s: &mut Phantom, ev: &KeyEvent, _: &mut Tx| return_does(ev, || act(s)));
    let content = |ui: &Ui| {
        let new =
            presses(ui.button("folders-new", display::moving::new_folder()).on_press(placing::new_folder).build(), placing::new_folder);
        let cancel = presses(ui.button("folders-cancel", cancel).on_press(placing::close_folders).build(), placing::close_folders);
        let go = ui.button("folders-move", move_).primary().first_focus(f.naming.is_none()).on_press(placing::move_files);
        let go = presses(go.build(), placing::move_files);
        let foot = DialogButtons::new(go).cancel(cancel).other(new);
        let list = ui
            .list_room(
                col()
                    .key("folders-body")
                    .max_h(ui.dialog_list(asks, BESIDE, LIST_MIN, LIST_MAX))
                    .scroll(ScrollSpec { stick_bottom: false })
                    .padding(RING_ROOM),
                RING_ROOM,
            )
            .children(rows(f, ui, folder_name, ui.dialog_room(window) - 2.0 * RING_ROOM));
        let list = ui.scroll_ends("folders", ui.stays_scrolled(list, "folders-body"), Sides::default());
        let body = col().key("folders-all").w_full().gap(4.0).child(path_bar(f, ui, ui.dialog_room(window))).child(list);
        (body, foot)
    };
    let on_key = |s: &mut Phantom, ev: &KeyEvent, tx: &mut Tx| {
        // The name field has the arrows for its text; only Return means something else there.
        if s.placing.folders.as_ref().is_some_and(|f| f.naming.is_some()) && !matches!(ev.key, Key::Enter) {
            return false;
        }
        let plain = ev.mods == Mods::default();
        let cmd = ev.mods.cmd && !ev.mods.shift && !ev.mods.alt;
        match ev.key {
            Key::Up | Key::Down if plain => {
                placing::step(s, if ev.key == Key::Up { -1 } else { 1 }, tx);
                true
            }
            Key::Right if plain => placing::go_in(s),
            Key::Down if cmd => placing::go_in(s),
            Key::Left if plain => {
                placing::up(s);
                true
            }
            Key::Up if cmd => {
                placing::up(s);
                true
            }
            _ => return_does(ev, || placing::move_files(s)),
        }
    };
    ui.dialog(asks, content, placing::close_folders, on_key, layer);
    if let Some(why) = f.note() {
        ui.tooltip_under("folders-new-note", "folders-new-field", display::name_problem(why), layer);
    }
    if let Some(why) = &f.refused {
        ui.tooltip_below("folders-note", "folders-move", note(&why.words()), layer);
    }
}

/// One part of the path bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Part {
    /// Folder number `at` of the path (0 the torrent's own), as much of its name as is shown.
    Folder { at: usize, name: String },
    /// The folders between the first and the one shown, when there's no room for them.
    Cut,
}

/// What the path bar shows of `names` (the torrent's own folder first, the folder shown last), in
/// a line that `fits`. It's whole while it fits. When it doesn't, the folders in the middle go
/// first, to one "…", the farthest from the folder shown first; only then is the first folder's
/// name cut in its middle, and the folder shown's last.
pub(crate) fn path_parts(names: &[&str], fits: impl Fn(&str) -> bool) -> Vec<Part> {
    let n = names.len();
    let folder = |at: usize, name: &str| Part::Folder { at, name: name.to_owned() };
    let line = |parts: &[Part]| -> String {
        let shown: Vec<&str> = parts
            .iter()
            .map(|p| match p {
                Part::Folder { name, .. } => name.as_str(),
                Part::Cut => "…",
            })
            .collect();
        shown.join(SEPARATOR)
    };
    // `keep` of the folders between the first and the last stay, those nearest the last.
    let with = |keep: usize| -> Vec<Part> {
        let mut parts = vec![folder(0, names[0])];
        if n > 1 {
            let middle = n - 2;
            if keep < middle {
                parts.push(Part::Cut);
            }
            parts.extend((n - 1 - keep.min(middle)..n).map(|at| folder(at, names[at])));
        }
        parts
    };
    for keep in (0..n.saturating_sub(1).max(1)).rev() {
        let parts = with(keep);
        if fits(&line(&parts)) {
            return parts;
        }
    }
    // Nothing more to collapse: the first folder's name gives way, then the last's.
    let mut parts = with(0);
    let last = parts.len() - 1;
    let cut = |parts: &mut Vec<Part>, i: usize| {
        let Part::Folder { name, .. } = &parts[i] else { return };
        let probe = |t: &str| {
            let mut tried = parts.clone();
            tried[i] = Part::Folder { at: 0, name: t.to_owned() };
            fits(&line(&tried))
        };
        let short = crate::ui::shorten_middle(name, probe);
        if let Part::Folder { name, .. } = &mut parts[i] {
            *name = short;
        }
    };
    cut(&mut parts, 0);
    if last > 0 && !fits(&line(&parts)) {
        cut(&mut parts, last);
    }
    parts
}

/// The path bar: the torrent's own folder › … › the folder shown, each part before the last a
/// press that goes back there; whatever is cut has its whole name on hover.
fn path_bar(f: &Folders, ui: &Ui, room: f32) -> El {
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
    let names: Vec<&str> = chain.iter().map(|&j| f.folders[j].name.as_str()).collect();
    let whole = names.join(SEPARATOR);
    // The bar's own padding.
    let room = room - 8.0;
    let arrow = ui.sign_width(Icon::Into, &ui.text(Role::Detail, "")) + 2.0 * APART;
    // Room for the words between the arrows, and for the arrows.
    let fits = |t: &str| {
        let words = t.split(SEPARATOR).map(|part| ui.text(Role::Name, part).width());
        words.sum::<f32>() + arrow * t.matches(SEPARATOR).count() as f32 <= room
    };
    let parts = path_parts(&names, fits);
    let mut bar = row().key("folders-path").w_full().h(28.0).center_y().pl(4.0).pr(4.0);
    for (k, part) in parts.iter().enumerate() {
        if k > 0 {
            bar = bar.child(ui.sign(Icon::Into, &ui.text(Role::Detail, "")).key(format!("folders-sep-{k}")).mx(APART));
        }
        bar = bar.child(match part {
            Part::Cut => ui.text(Role::Detail, "…").build().key("folders-cut").help(whole.clone()),
            Part::Folder { at, name } => {
                let j = chain[*at];
                let last = j == f.chosen;
                let key = format!("folders-crumb-{j}");
                let whole = names[*at];
                if last {
                    let room = ui.text(Role::Name, name).width();
                    ui.text(Role::Name, whole).cut(Cut::Middle).room(room).whole_on_hover().build().key(key)
                } else {
                    let button = ui.button(key, name).muted().inline().accessible(whole);
                    let button = if name == whole { button } else { button.help(whole) };
                    button.on_press(move |s: &mut Phantom| placing::choose(s, j)).build().cursor(rune::Cursor::Pointer)
                }
            }
        });
    }
    bar
}

/// The folders in the one shown, one row each (its name, how many items it holds), the picked one
/// filled; New Folder…'s field, while it's open, first; a muted line when there are none.
/// `room` is how wide a row is.
fn rows(f: &Folders, ui: &Ui, label: &str, room: f32) -> Vec<El> {
    let height = ui.spacing().row;
    let pad = ui.spacing().s4;
    let mut rows: Vec<El> = Vec::new();
    if let Some((field, _)) = &f.naming {
        let field = ui
            .text_field("folders-new-field", field, label)
            .refused(f.note().is_some())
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
    for (at, &i) in kids.iter().enumerate() {
        let items = match f.folders[i].items {
            1 => "1 item".to_owned(),
            n => format!("{n} items"),
        };
        // What the padding, the gaps, the count and the arrow leave the name.
        let count = ui.text(Role::Value, &items).width();
        // A look whose highlight reaches past the row starts its words further in than the padding, too.
        let room = room
            - ui.spacing().row_step
            - ui.list_reach()
            - 2.0 * pad
            - 3.0 * GAP
            - count
            - ui.sign_width(Icon::Into, &ui.text(Role::Detail, ""));
        let line = |ui: &Ui| {
            row()
                .key(format!("folders-row-{i}"))
                .w_full()
                .h(height)
                .center_y()
                .gap(GAP)
                .pl(pad)
                .pr(pad)
                .cursor(rune::Cursor::Pointer)
                .child(ui.text(Role::Text, &f.folders[i].name).cut(Cut::Middle).room(room).whole_on_hover().build().max_w(room))
                .child(el().grow(1.0))
                .child(ui.text(Role::Value, &items).quiet().build())
                // Quiet on the chosen row too, where Phantom doesn't quiet a detail by itself.
                .child(ui.sign(Icon::Into, &ui.text(Role::Detail, "").quiet()))
        };
        // A row of a list on a dialog, chosen while the cursor is on it.
        rows.push(
            ui.highlight(format!("folders-row-{i}"), Shape::Row)
                .nth("folders", at)
                .room(ui.list_reach())
                .selected(f.cursor == Some(i))
                .on_select(TxHandler::new(move |s: &mut Phantom, _: &mut Tx| placing::choose(s, i)))
                .build_sliding(line),
        );
    }
    if kids.is_empty() && f.naming.is_none() {
        rows.push(row().key("folders-none").w_full().h(height * 2.0).center().child(ui.text(Role::Detail, "No folders inside").build()));
    }
    rows
}
