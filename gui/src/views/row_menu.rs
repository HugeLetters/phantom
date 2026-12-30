//! A torrent row's context menu: the torrent commands available for the selection (`commands`),
//! in the list's order, each with its icon and key. What it offers is the list's call; this groups
//! the items and runs the one picked. Move to ▸ opens a submenu (#87): the default folder, the
//! recent ones (`model::recent`), Other… (the folder picker). Copy ▸ opens another: the torrent's
//! name, path, info hash, magnet link and, once renamed, original name (#87). Each opens on a click or
//! Return, or when the pointer rests on it a moment, as macOS's do; the pointer on another item
//! closes it, on the other submenu's item opens that one instead.

use proto::{AbsolutePath, TorrentId};
use rune::{El, PointerPress, Tx};

use super::sentences::note;
use crate::commands::{Command, Context, Focus, Offer, OnTorrents, on_torrents, on_torrents_offered, run_on_torrents};
use crate::menu::{Event, Menu, Open};
use crate::model::recent;
use crate::model::{Phantom, look_at_disk, select_for_menu, selection};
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

/// The open row menu, in `layer`.
/// `window` is the window's size, when known: the menu stays inside it.
pub fn overlay(s: &Phantom, ui: &Ui, window: Option<(f32, f32)>, layer: &mut Vec<El>) {
    let Menu::Open(open @ Open::Row { at, .. }) = s.menu else { return };
    // Move to ▸ and Copy ▸ are submenus the menu drives, as the file menu's are: the pointer's rest on
    // their row, →, ←. One is open at a time.
    let on_sub = move |s: &mut Phantom, id: &str, shown: bool| {
        let Some(sub) = Sub::of(id) else { return };
        if s.menu != Menu::Open(open) {
            return;
        }
        match shown {
            true => s.screen.row_sub = Some((open, sub)),
            false if s.screen.row_sub == Some((open, sub)) => s.screen.row_sub = None,
            false => {}
        }
    };
    ui.context_menu_subs(
        "row-menu",
        Some(at),
        window,
        drawn(s, open),
        pick,
        on_sub,
        super::why_off(s),
        |s: &mut Phantom| s.menu = s.menu.then(Event::Close),
        layer,
    );
}

impl Sub {
    fn of(id: &str) -> Option<Sub> {
        match id {
            COPY => Some(Sub::Copy),
            id if id == OnTorrents::MoveTo.spec().id => Some(Sub::MoveTo),
            _ => None,
        }
    }
}

/// The entries of the row menu `open`, as it's drawn now.
pub fn drawn(s: &Phantom, open: Open) -> Vec<Entry> {
    let sub = s.screen.row_sub.filter(|(o, _)| *o == open).map(|(_, sub)| sub);
    entries(&on_torrents_offered(s), &Context::main(s, Focus::List), &recent::offered(s), sub)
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
    let ids = selection(s);
    if picked == OTHER {
        return crate::model::moving::pick_folder(s, ids, None, tx);
    }
    // The folder is in the id, as the palette's entry carries it: the menu may have been drawn
    // with other folders than are offered now.
    if let Some(folder) = picked.strip_prefix(FOLDER).and_then(|p| AbsolutePath::new(p).ok()) {
        return crate::model::moving::start(s, ids, folder);
    }
    if let Some(item) = on_torrents(s).into_iter().find(|i| i.spec().id == picked) {
        run_on_torrents(s, item, &ids, tx);
    }
}

/// The start of the id of a folder of Move to ▸, which ends with the folder's path, and the id of Other….
const FOLDER: &str = "move-to:";
const OTHER: &str = "move-other";

/// Move to ▸'s entries: the default folder (marked "Default"), the recent ones, then Other….
fn move_to_entries(folders: &[recent::Offered]) -> Vec<Entry> {
    let mut entries: Vec<Entry> = folders
        .iter()
        .zip(recent::names(folders))
        .map(|(f, label)| Entry::Choice {
            id: format!("{FOLDER}{}", f.folder.display()).into(),
            label,
            value: f.default.then(|| client::display::moving::default_folder().to_owned()),
            hint: None,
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
        value: None,
        hint: None,
        icon: None,
        checked: None,
    });
    entries
}

/// The menu's entries for the torrents selected in `ctx`: the items, a separator between groups, those an
/// undo putting the selection back keeps off greyed, saying so in their tip
/// (`Offer::comes_back`, #468); Move to with its
/// submenu of `folders` and Copy with its submenu of the copies, whichever is `open`.
pub fn entries(items: &[(OnTorrents, Offer)], ctx: &Context, folders: &[recent::Offered], open: Option<Sub>) -> Vec<Entry> {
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
                entries.push(copy_sub(&copies, ctx, open == Some(Sub::Copy)));
            }
            continue;
        }
        let spec = item.spec();
        let label = match item {
            OnTorrents::MoveTo => client::display::moving::move_to_submenu().into(),
            item => item.wording(ctx.selected.counted(*item), can_delete),
        };
        entries.push(match (item, offer) {
            (_, Offer::Disabled(_) | Offer::Hidden) => Entry::Disabled {
                id: spec.id.into(),
                label,
                hint: None,
                icon: spec.icon,
                checked: None,
                why: offer.why().as_ref().map(note),
            },
            (OnTorrents::MoveTo, Offer::Enabled) => Entry::Sub {
                id: spec.id.into(),
                label,
                icon: spec.icon,
                entries: move_to_entries(folders),
                open: open == Some(Sub::MoveTo),
            },
            (_, Offer::Enabled) => Entry::Choice {
                id: spec.id.into(),
                label,
                value: None,
                hint: Command::from(*item).hint(ctx),
                icon: spec.icon,
                checked: None,
            },
        });
    }
    entries
}

/// Copy ▸ for the `copies` the list offers: a submenu of them, each worded for what it copies
/// (Name, Path, Info hash, Magnet link, Original name) and the magnet link with its key; greyed, with
/// the first one's tip, while an undo puts the torrents back and none can be done.
fn copy_sub(copies: &[(OnTorrents, Offer)], ctx: &Context, open: bool) -> Entry {
    use client::display::app::{copy_item, copy_magnet_item, copy_submenu};
    let (id, label, icon) = (COPY.into(), copy_submenu().to_owned(), Some(crate::ui::Icon::Copy));
    if !copies.iter().any(|(_, offer)| offer.enabled()) {
        let why = copies.iter().find_map(|(_, offer)| offer.why().as_ref().map(note));
        return Entry::Disabled { id, label, hint: None, icon, checked: None, why };
    }
    let entries = copies
        .iter()
        .map(|(item, offer)| {
            let spec = item.spec();
            let label = match item.copies() {
                Some(what) => copy_item(what).to_owned(),
                None => copy_magnet_item(ctx.selected.torrents.len()).to_owned(),
            };
            match offer {
                Offer::Enabled => Entry::Choice {
                    id: spec.id.into(),
                    label,
                    value: None,
                    hint: Command::from(*item).hint(ctx),
                    icon: None,
                    checked: None,
                },
                Offer::Disabled(_) | Offer::Hidden => Entry::Disabled {
                    id: spec.id.into(),
                    label,
                    hint: None,
                    icon: None,
                    checked: None,
                    why: offer.why().as_ref().map(note),
                },
            }
        })
        .collect();
    Entry::Sub { id, label, icon, entries, open }
}
