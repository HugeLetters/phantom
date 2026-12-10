//! The context menu of the selected files, in the details pane (#151): the file commands available
//! (`commands`): Open and Reveal in Finder for one file on disk, Rename… for one file and Move to
//! Folder… (#358), the priorities under their title with the current one checked (none for a mixed
//! selection), and Move to Trash, each with its icon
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
pub fn overlay(s: &Phantom, ui: &Ui, window: Option<(f32, f32)>, layer: &mut Vec<El>) {
    let Menu::Open(Open::File { at }) = s.menu else { return };
    ui.context_menu("file-menu", Some(at), window, drawn(s), pick, |s: &mut Phantom| s.menu = s.menu.then(Event::Close), layer);
}

/// The file menu's entries, as it's drawn now.
pub fn drawn(s: &Phantom) -> Vec<Entry> {
    entries(&on_files_offered(s), common_priority(&s.table, &s.torrents, &s.pane))
}

/// What a pick in the menu does: closes it and runs the item, if it's still offered.
pub fn pick(s: &mut Phantom, picked: &str, tx: &mut Tx) {
    s.menu = s.menu.then(Event::Close);
    if let Some(item) = on_files(s).into_iter().find(|i| i.spec().id == picked) {
        item.run(s, tx);
    }
}

/// The menu's entries: Open and Reveal, then Rename… and Move to Folder…, then the priorities under
/// their title, then Move to Trash,
/// a separator between the groups that are there. The current priority is checked: a check in the
/// icon gutter, left of its label (the priorities keep the gutter, `ui::menu::gutter`). Those an undo putting the torrent back keeps off are greyed
/// and say so in their tip (`Offer::comes_back`, #468).
pub fn entries(items: &[(OnFiles, Offer)], checked: Option<Priority>) -> Vec<Entry> {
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
            entries.push(Entry::Title(client::display::app::priority_title().into()));
        }
        for (item, offer) in in_group {
            let spec = item.spec();
            let (id, label) = (spec.id.into(), spec.name.into());
            // The current priority has the check in the icon gutter, as the other items their
            // icons; the priorities have none of their own, and a mixed selection no check.
            let icon = match item {
                OnFiles::Priority(p) => (checked == Some(p)).then_some(Icon::Check),
                OnFiles::Open | OnFiles::Reveal | OnFiles::Rename | OnFiles::MoveToFolder | OnFiles::MoveToTrash => spec.icon,
            };
            let checked = match item {
                OnFiles::Priority(p) => Some(checked == Some(p)),
                OnFiles::Open | OnFiles::Reveal | OnFiles::Rename | OnFiles::MoveToFolder | OnFiles::MoveToTrash => None,
            };
            entries.push(match offer {
                Offer::Enabled => Entry::Choice { id, label, hint: spec.hint(), icon, checked },
                Offer::Disabled(_) | Offer::Hidden => Entry::Disabled { id, label, hint: None, icon, checked, why: offer.why() },
            });
        }
    }
    entries
}
