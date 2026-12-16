//! Copy ▸ (#87): the row menu's and the file menu's copies of a value, and the palette's: a torrent's
//! name, path, info hash and original name (its magnet link is [`super::copy_magnet`]), a selected
//! file's name, path, original name and original path. Each copies the whole value, never what a
//! cell or the details pane's header cuts with "…", a line for each selected torrent or file that
//! has one, and says what was copied in the status bar, as the magnet link does.

use client::display;
use client::display::app::Copied;
use proto::{File, TorrentInfo};
use rune::Tx;

use crate::model::{Phantom, file_targets, selected_in_pane, selected_torrents};
use crate::notice::Notice;

/// Copies `what` of each selected torrent that has one, a line each in the list's order.
pub fn torrents(s: &mut Phantom, what: Copied, tx: &mut Tx) {
    let selected = selected_torrents(&s.table);
    let found: Vec<(&TorrentInfo, String)> =
        s.torrents.iter().filter(|t| selected.contains(&t.id)).filter_map(|t| Some((t, torrent_value(t, what)?))).collect();
    let (names, values): (Vec<String>, Vec<String>) = found.iter().map(|(t, v)| (t.display_name().to_owned(), v.clone())).unzip();
    told(s, what, &names.join("\n"), values, tx);
}

/// What a torrent has of `what`: none where it has none (no path before its info arrives, no
/// original name unless renamed).
fn torrent_value(t: &TorrentInfo, what: Copied) -> Option<String> {
    match what {
        Copied::Name => Some(t.display_name().to_owned()),
        Copied::Path => t.location.as_ref().map(|p| p.to_string_lossy().into_owned()),
        Copied::InfoHash => Some(t.info_hash.clone()),
        Copied::OriginalName => t.original_name.clone(),
        Copied::OriginalPath => None,
    }
}

/// Copies `what` of each selected file of the pane's torrent that has one, a line each.
pub fn files(s: &mut Phantom, what: Copied, tx: &mut Tx) {
    let Some((_, files)) = selected_in_pane(&s.table, &s.torrents, &s.pane) else { return };
    let targets = file_targets(&s.table, &s.torrents, &s.pane);
    let found: Vec<(String, String)> = files
        .into_iter()
        .filter_map(|f| {
            let on_disk = targets.iter().find(|t| t.index == f.index).map(|t| t.path.to_string_lossy().into_owned());
            Some((file_name(&f.path), file_value(f, on_disk, what)?))
        })
        .collect();
    let (names, values): (Vec<String>, Vec<String>) = found.into_iter().unzip();
    told(s, what, &names.join("\n"), values, tx);
}

/// What a file has of `what`; `on_disk` is where it is (or would be). Its original name and path are
/// those it has in its torrent as published, only while it's placed elsewhere.
fn file_value(f: &File, on_disk: Option<String>, what: Copied) -> Option<String> {
    match what {
        Copied::Name => Some(file_name(&f.path)),
        Copied::Path => on_disk,
        Copied::OriginalName => f.original.as_deref().map(file_name),
        Copied::OriginalPath => f.original.as_ref().map(|p| p.to_string_lossy().into_owned()),
        Copied::InfoHash => None,
    }
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// Puts `values` on the clipboard, a line each, and says so in the status bar, its list naming
/// `names`; nothing if there are none.
fn told(s: &mut Phantom, what: Copied, names: &str, values: Vec<String>, tx: &mut Tx) {
    if values.is_empty() {
        return;
    }
    s.bar.tell(Notice::new(display::app::copied(what, values.len())).brief().with_names(names));
    tx.copy(values.join("\n"));
}
