//! A torrent row's context menu: the torrent commands available for the selection (`commands`),
//! in the list's order, each with its icon and key. What it offers is the list's call; this groups
//! the items and runs the one picked. Move to ▸ opens a submenu (#87): the default folder, the
//! recent ones (`model::recent`), Other… (the folder picker). Copy ▸ opens another: the torrent's
//! name, path, info hash, magnet link and, once renamed, original name (#87). Each opens on a click or
//! Return, or when the pointer rests on it a moment, as macOS's do; the pointer on another item
//! closes it, on the other submenu's item opens that one instead.

use proto::{AbsolutePath, TorrentId};
use rune::{Align, El, PointerPress, Side, Tx, el};

use crate::commands::{Offer, OnTorrents, Selected, on_torrents, on_torrents_offered, run_on_torrents};
use crate::menu::{Event, Menu, Open};
use crate::model::recent;
use crate::model::{Phantom, look_at_disk, select_for_menu};
use crate::ui::{Entry, Ui};

/// Opens the menu at `press` for a right-click on torrent `id`'s row.
pub fn open(s: &mut Phantom, id: TorrentId, press: PointerPress, _: &mut Tx) {
    select_for_menu(&mut *s.service, &mut s.table, &s.torrents, &mut s.pane, id);
    look_at_disk(s);
    crate::overlay::open_menu(s, Open::Row { id, at: (press.x, press.y) });
}

/// A submenu of the row menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sub {
    MoveTo,
    Copy,
}

/// The id of Copy ▸, the one item that holds the copies.
const COPY: &str = "copy-sub";

/// How long the pointer rests on a submenu's item before it opens, as long as macOS waits.
const OPEN_AFTER: std::time::Duration = std::time::Duration::from_millis(200);

/// The open row menu, in `layer`.
/// `window` is the window's size, when known: the menu stays inside it. `layout` is where an
/// element was drawn at the last frame, by key: the menu's rows, for the pointer over them.
pub fn overlay(s: &Phantom, ui: &Ui, window: Option<(f32, f32)>, layout: impl Fn(&str) -> Option<[f32; 4]>, layer: &mut Vec<El>) {
    let Menu::Open(open @ Open::Row { at, .. }) = s.menu else { return };
    let entries = drawn(s, open);
    // Which entries are rows the pointer can rest on, by their place: the kit keys each
    // "row-menu-item<place>". Move to ▸ and Copy ▸ are the ones that open.
    let rows: Vec<(usize, Option<Sub>)> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match e {
            Entry::Choice { .. } | Entry::Disabled { .. } => Some((i, None)),
            Entry::Sub { id, .. } => Some((i, Some(if id == COPY { Sub::Copy } else { Sub::MoveTo }))),
            Entry::Separator => None,
        })
        .collect();
    ui.context_menu(
        "row-menu",
        Some(at),
        window,
        drawn(s, open),
        move |s: &mut Phantom, picked, tx| pick(s, picked, tx),
        |s: &mut Phantom| s.menu = s.menu.then(Event::Close),
        layer,
    );
    // The kit's items take no hover handler, so Phantom follows the pointer over them itself: a
    // zone over each row that takes no presses (but a greyed row's that says why) and no hover of its own. It's anchored to its row
    // (under it, pulled up by its height), which makes it part of the open menu: Rune leaves the
    // pointer nothing else while a modal is up.
    for (i, opens) in rows {
        // A greyed row that says why has its own key (`ui::off_key`).
        let off = match entries.get(i) {
            Some(Entry::Disabled { id, why: Some(why), .. }) => Some((id.to_string(), why.clone())),
            _ => None,
        };
        let item = match &off {
            Some((id, _)) => crate::ui::off_key("row-menu", id),
            None => format!("row-menu-item{i}"),
        };
        let Some([_, _, w, h]) = layout(&item) else { continue };
        let zone = el().key(format!("row-menu-zone{i}")).size(w, h).anchored(item, Side::Bottom, Align::Start, -h).a11y_hidden();
        if let Some((id, why)) = off.as_ref().filter(|(id, _)| s.screen.menu_off.as_deref() == Some(id)) {
            ui.off_note("row-menu", id, why, layer);
        }
        layer.push(match opens {
            Some(sub) => zone
                .on_hover_change(move |s: &mut Phantom, inside, _: &mut Tx| {
                    if inside && s.menu == Menu::Open(open) {
                        s.screen.row_sub = Some((open, sub));
                    }
                })
                .hover_delays(OPEN_AFTER, std::time::Duration::ZERO),
            None => {
                let zone = zone.on_hover_change(move |s: &mut Phantom, inside, _: &mut Tx| {
                    if inside && s.screen.row_sub.is_some_and(|(o, _)| o == open) {
                        s.screen.row_sub = None;
                    }
                });
                // A greyed row that says why takes a press, as a greyed button does: the reason shows.
                match off {
                    Some((id, _)) => zone.on_press(move |s: &mut Phantom| s.screen.menu_off = Some(id.clone())),
                    None => zone,
                }
            }
        });
    }
}

/// The entries of the row menu `open`, as it's drawn now.
pub fn drawn(s: &Phantom, open: Open) -> Vec<Entry> {
    let sub = s.screen.row_sub.filter(|(o, _)| *o == open).map(|(_, sub)| sub);
    entries(&on_torrents_offered(s), &Selected::of(&s.table, &s.torrents), &recent::offered(s), sub)
}

/// What a pick in the menu does: Move to and Copy open or close their submenus; a folder of Move to
/// moves the selection there, Other… asks for one; any other item runs its command and closes the menu.
pub fn pick(s: &mut Phantom, picked: &str, tx: &mut Tx) {
    let toggled = match picked {
        id if id == OnTorrents::MoveTo.spec().id => Some(Sub::MoveTo),
        COPY => Some(Sub::Copy),
        _ => None,
    };
    if let Some(sub) = toggled {
        let Menu::Open(open) = s.menu else { return };
        s.screen.row_sub = (s.screen.row_sub != Some((open, sub))).then_some((open, sub));
        return;
    }
    s.menu = s.menu.then(Event::Close);
    if picked == OTHER {
        return crate::model::moving::move_to(s, tx);
    }
    // The folder is in the id, as the palette's entry carries it: the menu may have been drawn
    // with other folders than are offered now.
    if let Some(folder) = picked.strip_prefix(FOLDER).and_then(|p| AbsolutePath::new(p).ok()) {
        crate::model::moving::move_selection_to(s, folder);
        return;
    }
    if let Some(item) = on_torrents(s).into_iter().find(|i| i.spec().id == picked) {
        run_on_torrents(s, item, tx);
    }
}

/// The start of the id of a folder of Move to ▸, which ends with the folder's path, and the id of Other….
const FOLDER: &str = "move-to:";
const OTHER: &str = "move-other";

/// Move to ▸'s entries: the default folder (its key hint "Default"), the recent ones, then Other….
fn move_to_entries(folders: &[recent::Offered]) -> Vec<Entry> {
    let mut entries: Vec<Entry> = folders
        .iter()
        .zip(recent::names(folders))
        .map(|(f, label)| Entry::Choice {
            id: format!("{FOLDER}{}", f.folder.display()).into(),
            label,
            hint: f.default.then(|| client::display::moving::default_folder().to_owned()),
            icon: None,
            checked: None,
        })
        .collect();
    if !entries.is_empty() {
        entries.push(Entry::Separator);
    }
    entries.push(Entry::Choice {
        id: OTHER.into(),
        label: client::display::moving::other_folder().into(),
        hint: None,
        icon: None,
        checked: None,
    });
    entries
}

/// The menu's entries for the `selected` torrents: the items, a separator between groups, those an
/// undo putting the selection back keeps off greyed, saying so in their tip
/// (`Offer::comes_back`, #468); Move to with its
/// submenu of `folders` and Copy with its submenu of the copies, whichever is `open`.
pub fn entries(items: &[(OnTorrents, Offer)], selected: &Selected, folders: &[recent::Offered], open: Option<Sub>) -> Vec<Entry> {
    let can_delete = items.iter().any(|(item, _)| *item == OnTorrents::Delete);
    let mut entries = Vec::new();
    for (i, (item, offer)) in items.iter().enumerate() {
        if i > 0 && item.group() != items[i - 1].0.group() {
            entries.push(Entry::Separator);
        }
        // The copies are one item, Copy ▸, where the first of them is.
        if item.is_copy() {
            if !items[..i].iter().any(|(c, _)| c.is_copy()) {
                let copies: Vec<(OnTorrents, Offer)> = items.iter().filter(|(c, _)| c.is_copy()).cloned().collect();
                entries.push(copy_sub(&copies, selected.torrents.len(), open == Some(Sub::Copy)));
            }
            continue;
        }
        let spec = item.spec();
        let label = match item {
            OnTorrents::MoveTo => client::display::moving::move_to_submenu().into(),
            item => item.wording(selected.counted(*item), can_delete),
        };
        entries.push(match (item, offer) {
            (_, Offer::Disabled(_) | Offer::Hidden) => {
                Entry::Disabled { id: spec.id.into(), label, hint: None, icon: spec.icon, checked: None, why: offer.why() }
            }
            (OnTorrents::MoveTo, Offer::Enabled) => Entry::Sub {
                id: spec.id.into(),
                label,
                icon: spec.icon,
                entries: move_to_entries(folders),
                open: open == Some(Sub::MoveTo),
            },
            (_, Offer::Enabled) => Entry::Choice { id: spec.id.into(), label, hint: spec.hint(), icon: spec.icon, checked: None },
        });
    }
    entries
}

/// Copy ▸ for the `copies` the list offers: a submenu of them, each worded for what it copies
/// (Name, Path, Info hash, Magnet link, Original name) and the magnet link with its key; greyed, with
/// the first one's tip, while an undo puts the torrents back and none can be done.
fn copy_sub(copies: &[(OnTorrents, Offer)], torrents: usize, open: bool) -> Entry {
    use client::display::app::{copy_item, copy_magnet_item, copy_submenu};
    let (id, label, icon) = (COPY.into(), copy_submenu().to_owned(), Some(crate::ui::Icon::Copy));
    if !copies.iter().any(|(_, offer)| offer.enabled()) {
        let why = copies.iter().find_map(|(_, offer)| offer.why());
        return Entry::Disabled { id, label, hint: None, icon, checked: None, why };
    }
    let entries = copies
        .iter()
        .map(|(item, offer)| {
            let spec = item.spec();
            let label = match item.copies() {
                Some(what) => copy_item(what).to_owned(),
                None => copy_magnet_item(torrents).to_owned(),
            };
            match offer {
                Offer::Enabled => Entry::Choice { id: spec.id.into(), label, hint: spec.hint(), icon: None, checked: None },
                Offer::Disabled(_) | Offer::Hidden => {
                    Entry::Disabled { id: spec.id.into(), label, hint: None, icon: None, checked: None, why: offer.why() }
                }
            }
        })
        .collect();
    Entry::Sub { id, label, icon, entries, open }
}
