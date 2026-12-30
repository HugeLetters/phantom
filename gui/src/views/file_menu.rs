//! The context menu of the selected files, in the details pane (#151): the file commands available
//! (`commands`): Open and Reveal in Finder for one file on disk, Rename… for one file and Move to
//! Folder… (#358), Copy ▸ with a submenu of the copies (#87), Priority ▸ with a submenu of the
//! priorities, the current one checked (none for a mixed selection), and Move to Trash, each with its icon
//! and key. What it offers is the list's call; this groups the items and runs the one picked.

use proto::Priority;
use rune::{El, PointerPress, Tx};

use super::sentences::note;
use crate::commands::{Command, Context, Focus, Offer, OnFiles, on_files, on_files_offered};
use crate::menu::{Event, Menu, Open};
use crate::model::{Phantom, common_priority, look_at_file, select_file_for_menu};
use crate::ui::{Entry, Icon, Ui};

/// Opens the menu at `press` for a right-click on file `index`'s row.
pub fn open(s: &mut Phantom, index: usize, press: PointerPress, _: &mut Tx) {
    select_file_for_menu(&mut s.pane, index);
    look_at_file(s);
    crate::overlay::open_menu(s, Open::File { at: (press.x, press.y) });
}

/// The open file menu, in `layer`.
/// `window` is the window's size, when known: the menu stays inside it.
pub fn overlay(s: &Phantom, ui: &Ui, window: Option<(f32, f32)>, layer: &mut Vec<El>) {
    let Menu::Open(Open::File { at }) = s.menu else { return };
    // Priority ▸ and Copy ▸ are submenus the menu drives, as the main menu's are: the pointer's rest on
    // their row, →, ←. One is open at a time.
    let on_sub = |s: &mut Phantom, id: &str, open: bool| {
        let Some(sub) = Sub::of(id) else { return };
        match open {
            true => s.screen.file_sub = Some(sub),
            false if s.screen.file_sub == Some(sub) => s.screen.file_sub = None,
            false => {}
        }
    };
    ui.context_menu_subs(
        "file-menu",
        Some(at),
        window,
        drawn(s),
        pick,
        on_sub,
        super::why_off(s),
        |s: &mut Phantom| s.menu = s.menu.then(Event::Close),
        layer,
    );
}

/// The file menu's entries, as it's drawn now.
pub fn drawn(s: &Phantom) -> Vec<Entry> {
    entries(&on_files_offered(s), &Context::main(s, Focus::List), common_priority(&s.table, &s.torrents, &s.pane), s.screen.file_sub)
}

/// A submenu of the file menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sub {
    Priority,
    Copy,
}

/// The id of Priority ▸, the one item that holds the four priorities.
const PRIORITY: &str = "priority-sub";
/// The id of Copy ▸, the one item that holds the copies.
const COPY: &str = "copy-sub";

impl Sub {
    fn of(id: &str) -> Option<Sub> {
        match id {
            PRIORITY => Some(Sub::Priority),
            COPY => Some(Sub::Copy),
            _ => None,
        }
    }
}

/// What a pick in the menu does: closes it and runs the item, if it's still offered.
pub fn pick(s: &mut Phantom, picked: &str, tx: &mut Tx) {
    // A click or Return on Priority ▸ or Copy ▸ opens its submenu; the pick closed it with the rest, so open it again.
    if let Some(sub) = Sub::of(picked) {
        s.screen.file_sub = Some(sub);
        return;
    }
    s.menu = s.menu.then(Event::Close);
    if let Some(item) = on_files(s).into_iter().find(|i| i.spec().id == picked) {
        item.run(s, tx);
    }
}

/// The menu's entries: Open and Reveal, then Rename… and Move to Folder…, then Copy ▸, then Priority ▸,
/// then Move to Trash, a separator between the groups that are there. Copy ▸ opens a submenu of the
/// copies the selection allows (Name, Path, and Original name and Original path of a placed file).
/// Priority ▸ opens a submenu of High,
/// Normal, Low and Off, the current one checked: a check in the icon gutter, left of
/// its label (the priorities keep the gutter, `ui::menu::gutter`), none for a mix. `open` is the
/// submenu that's open. Those an undo
/// putting the torrent back keeps off are greyed and say so in their tip (`Offer::comes_back`,
/// #468): for a submenu, the item itself, which then opens nothing.
pub fn entries(items: &[(OnFiles, Offer)], ctx: &Context, checked: Option<Priority>, open: Option<Sub>) -> Vec<Entry> {
    let mut entries = Vec::new();
    for group in 0..5u8 {
        let in_group: Vec<(OnFiles, Offer)> = items.iter().filter(|(i, _)| i.group() == group).cloned().collect();
        if in_group.is_empty() {
            continue;
        }
        if !entries.is_empty() {
            entries.push(Entry::Separator);
        }
        match group {
            2 => {
                entries.push(copies(&in_group, ctx, open == Some(Sub::Copy)));
                continue;
            }
            3 => {
                entries.push(priorities(&in_group, checked, open == Some(Sub::Priority)));
                continue;
            }
            _ => {}
        }
        for (item, offer) in in_group {
            let spec = item.spec();
            let (id, label) = (spec.id.into(), spec.name.into());
            let icon = spec.icon;
            entries.push(match offer {
                Offer::Enabled => Entry::Choice { id, label, value: None, hint: Command::from(item).hint(ctx), icon, checked: None },
                Offer::Disabled(_) | Offer::Hidden => {
                    Entry::Disabled { id, label, hint: None, icon, checked: None, why: offer.why().as_ref().map(note) }
                }
            });
        }
    }
    entries
}

/// Priority ▸ for the priority `items`: a submenu while any is offered, else a greyed item with the
/// first one's tip.
fn priorities(items: &[(OnFiles, Offer)], checked: Option<Priority>, open: bool) -> Entry {
    let (id, label) = (PRIORITY.into(), client::display::app::priority_title().to_owned());
    if !items.iter().any(|(_, offer)| offer.enabled()) {
        let why = items.iter().find_map(|(_, offer)| offer.why().as_ref().map(note));
        return Entry::Disabled { id, label, hint: None, icon: None, checked: None, why };
    }
    let entries = items
        .iter()
        .map(|(item, offer)| {
            let spec = item.spec();
            let current = match item {
                OnFiles::Priority(p) => checked == Some(*p),
                OnFiles::Open
                | OnFiles::Reveal
                | OnFiles::Rename
                | OnFiles::MoveToFolder
                | OnFiles::CopyName
                | OnFiles::CopyPath
                | OnFiles::CopyOriginalName
                | OnFiles::CopyOriginalPath
                | OnFiles::MoveToTrash => false,
            };
            let icon = current.then_some(Icon::Check);
            let (id, label) = (spec.id.into(), spec.name.into());
            match offer {
                Offer::Enabled => Entry::Choice { id, label, value: None, hint: None, icon, checked: Some(current) },
                Offer::Disabled(_) | Offer::Hidden => {
                    Entry::Disabled { id, label, hint: None, icon, checked: Some(current), why: offer.why().as_ref().map(note) }
                }
            }
        })
        .collect();
    Entry::Sub { id, label, icon: None, entries, open }
}

/// Copy ▸ for the copy `items`: a submenu of them, each by what it copies ("Path" with its key),
/// greyed with the first one's tip while none can be done.
fn copies(items: &[(OnFiles, Offer)], ctx: &Context, open: bool) -> Entry {
    let (id, label, icon) = (COPY.into(), client::display::app::copy_submenu().to_owned(), Some(Icon::Copy));
    if !items.iter().any(|(_, offer)| offer.enabled()) {
        let why = items.iter().find_map(|(_, offer)| offer.why().as_ref().map(note));
        return Entry::Disabled { id, label, hint: None, icon, checked: None, why };
    }
    let entries = items
        .iter()
        .map(|(item, offer)| {
            let spec = item.spec();
            let label = item.copies().map(client::display::app::copy_item).unwrap_or(spec.name).to_owned();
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
