//! The context menu of the selected files, in the details pane (#151): the file commands available
//! (`commands`): Open and Reveal in Finder for one file on disk, Rename… for one file and Move to
//! Folder… (#358), Priority ▸ with a submenu of the priorities, the current one checked (none for a
//! mixed selection), and Move to Trash, each with its icon
//! and key. What it offers is the list's call; this groups the items and runs the one picked.

use proto::Priority;
use rune::{El, PointerPress, Tx};

use crate::commands::{Offer, OnFiles, on_files, on_files_offered};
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
/// `layout` is where an element was drawn at the last frame, by key: a greyed item's, for a press on it.
pub fn overlay(s: &Phantom, ui: &Ui, window: Option<(f32, f32)>, layout: impl Fn(&str) -> Option<[f32; 4]>, layer: &mut Vec<El>) {
    let Menu::Open(Open::File { at }) = s.menu else { return };
    // Priority ▸ is a submenu the kit drives, as the main menu's are: the pointer's rest on its row, →, ←.
    let on_sub = |s: &mut Phantom, id: &str, open: bool| {
        if id == PRIORITY {
            s.screen.priority_sub = open;
        }
    };
    ui.context_menu_subs(
        "file-menu",
        Some(at),
        window,
        drawn(s),
        pick,
        on_sub,
        |s: &mut Phantom| s.menu = s.menu.then(Event::Close),
        layer,
    );
    // A press on a greyed item that says why shows it, as a greyed button's does.
    let shown = s.screen.menu_off.as_deref();
    ui.off_notes("file-menu", &drawn(s), shown, layout, |s: &mut Phantom, id| s.screen.menu_off = Some(id.to_owned()), layer);
}

/// The file menu's entries, as it's drawn now.
pub fn drawn(s: &Phantom) -> Vec<Entry> {
    entries(&on_files_offered(s), common_priority(&s.table, &s.torrents, &s.pane), s.screen.priority_sub)
}

/// The id of Priority ▸, the one item that holds the four priorities.
const PRIORITY: &str = "priority-sub";

/// What a pick in the menu does: closes it and runs the item, if it's still offered.
pub fn pick(s: &mut Phantom, picked: &str, tx: &mut Tx) {
    // A click or Return on Priority ▸ opens its submenu; the pick closed it with the rest, so open it again.
    if picked == PRIORITY {
        s.screen.priority_sub = true;
        return;
    }
    s.menu = s.menu.then(Event::Close);
    if let Some(item) = on_files(s).into_iter().find(|i| i.spec().id == picked) {
        item.run(s, tx);
    }
}

/// The menu's entries: Open and Reveal, then Rename… and Move to Folder…, then Priority ▸, then Move
/// to Trash, a separator between the groups that are there. Priority ▸ opens a submenu of High,
/// Normal, Low and Off (`sub`: open), the current one checked: a check in the icon gutter, left of
/// its label (the priorities keep the gutter, `ui::menu::gutter`), none for a mix. Those an undo
/// putting the torrent back keeps off are greyed and say so in their tip (`Offer::comes_back`,
/// #468): for the priorities, Priority ▸ itself, which then opens nothing.
pub fn entries(items: &[(OnFiles, Offer)], checked: Option<Priority>, sub: bool) -> Vec<Entry> {
    let mut entries = Vec::new();
    for group in 0..4u8 {
        let in_group: Vec<(OnFiles, Offer)> = items.iter().filter(|(i, _)| i.group() == group).cloned().collect();
        if in_group.is_empty() {
            continue;
        }
        if !entries.is_empty() {
            entries.push(Entry::Separator);
        }
        if group == 2 {
            entries.push(priorities(&in_group, checked, sub));
            continue;
        }
        for (item, offer) in in_group {
            let spec = item.spec();
            let (id, label) = (spec.id.into(), spec.name.into());
            let icon = spec.icon;
            entries.push(match offer {
                Offer::Enabled => Entry::Choice { id, label, hint: spec.hint(), icon, checked: None },
                Offer::Disabled(_) | Offer::Hidden => Entry::Disabled { id, label, hint: None, icon, checked: None, why: offer.why() },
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
        let why = items.iter().find_map(|(_, offer)| offer.why());
        return Entry::Disabled { id, label, hint: None, icon: None, checked: None, why };
    }
    let entries = items
        .iter()
        .map(|(item, offer)| {
            let spec = item.spec();
            let current = match item {
                OnFiles::Priority(p) => checked == Some(*p),
                OnFiles::Open | OnFiles::Reveal | OnFiles::Rename | OnFiles::MoveToFolder | OnFiles::MoveToTrash => false,
            };
            let icon = current.then_some(Icon::Check);
            let (id, label) = (spec.id.into(), spec.name.into());
            match offer {
                Offer::Enabled => Entry::Choice { id, label, hint: None, icon, checked: Some(current) },
                Offer::Disabled(_) | Offer::Hidden => {
                    Entry::Disabled { id, label, hint: None, icon, checked: Some(current), why: offer.why() }
                }
            }
        })
        .collect();
    Entry::Sub { id, label, icon: None, entries, open }
}
