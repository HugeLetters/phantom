//! Open and Reveal, the rules over the model (#1157 T2): which items a command hands the system
//! (torrents, a torrent's files), when a dialog asks first, which are streamed to a player, and how a failure
//! is worded. What a system does with a path is `platform::Desktop`'s, and no system call is made here.

use std::path::{Path, PathBuf};

use client::display;
use proto::{StreamUrl, TorrentId};
use rune::Tx;

use super::{Phantom, reveal_target};
use crate::notice::Notice;
use crate::platform::player::Player;
use crate::platform::{Desktop, Show, ShowError};
use crate::service::Connection;

/// What a list of items to show is of: it words the dialog that asks before many are opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Torrents,
    Files,
}

/// The most items opened at once with no question: above it a dialog asks first ("Open 12
/// torrents?"). Reveal never asks.
pub const OPEN_WITHOUT_ASKING: usize = 10;

/// An Open of many items, waiting for the person's answer to the dialog that asks.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenMany {
    pub items: Vec<Item>,
    pub what: What,
}

/// The answer to the dialog: Open hands the system every item, Cancel opens nothing. The dialog
/// closes either way.
pub fn answer_open_many(s: &mut Phantom, open: bool) {
    let Some(OpenMany { items, .. }) = s.open_many.take() else { return };
    if open {
        hand_over(s, items, Show::Open, Vec::new());
    }
}

/// Opens or reveals the selected files of the torrent the pane shows, if the file menu offers it:
/// Open for those on disk, the others skipped; Reveal for each, a file that isn't on disk showing its
/// folder, else the torrent's destination. A failure shows in the status bar, one notice for all
/// that failed.
pub fn show_file(s: &mut Phantom, how: Show) {
    let item = match how {
        Show::Open => crate::commands::OnFiles::Open,
        Show::Reveal => crate::commands::OnFiles::Reveal,
    };
    if !crate::commands::on_files(s).contains(&item) {
        return;
    }
    let Some(details) = s.pane.details.as_ref() else { return };
    let (of, location) = (details.id, details.location.to_path_buf());
    let targets = crate::model::file_targets(&s.table, &s.torrents, &s.pane);
    let items = targets.into_iter().filter_map(|t| match how {
        Show::Open => s.looked.opens_file(t.index, t.on_disk).then_some(Item {
            path: t.path,
            of: Some(of),
            unfinished: (!t.whole).then_some(t.index),
            how,
        }),
        Show::Reveal => {
            let (path, as_) = file_reveal_place(&*s.desktop, &t.path, &location);
            Some(Item { path, of: Some(of), unfinished: None, how: as_ })
        }
    });
    let items: Vec<Item> = items.collect();
    show_all(s, items, how, What::Files);
}

/// What Reveal shows for a file that's at `path` in the torrent at `location`: the file itself if
/// it's there; else its folder, opened; else where the torrent goes ([`reveal_place`]).
fn file_reveal_place(desktop: &dyn Desktop, path: &Path, location: &Path) -> (PathBuf, Show) {
    if desktop.exists(path) {
        return (path.to_owned(), Show::Reveal);
    }
    match path.parent().filter(|folder| desktop.exists(folder)) {
        Some(folder) => (folder.to_owned(), Show::Open),
        None => reveal_place(desktop, location),
    }
}

/// What Reveal shows for a torrent at `location`: that, highlighted in its folder, if it's on disk;
/// else its destination (the folder it's in), opened: where its files will go.
fn reveal_place(desktop: &dyn Desktop, location: &Path) -> (PathBuf, Show) {
    match crate::model::destination(location) {
        Some(destination) if !desktop.exists(location) => (destination.to_owned(), Show::Open),
        _ => (location.to_owned(), Show::Reveal),
    }
}

/// Return's or a double-click's Open in the Files list: the selected files, looked at on the disk
/// first, done only where the file menu offers Open (some on disk): nothing otherwise.
pub fn open_file(s: &mut Phantom) {
    crate::model::look_at_file(s);
    show_file(s, Show::Open);
}

/// Hands `path` to the system as `how` says; a failure is an error notice: Phantom's few words
/// in the bar, the path and the system's reason in the list.
pub fn show(s: &mut Phantom, path: &Path, how: Show) {
    show_of(s, path, how, None);
}

/// [`show`] for a file of torrent `of`: a failure for want of the file offers to Check it.
pub fn show_of(s: &mut Phantom, path: &Path, how: Show, of: Option<TorrentId>) {
    show_all(s, vec![Item { path: path.to_owned(), of, unfinished: None, how }], how, What::Files);
}

/// Something to hand the system: `path`, of torrent `of` if it's one's, shown as `how`: an Open, or
/// a Reveal (which, of what isn't there, opens its folder instead).
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub path: PathBuf,
    pub of: Option<TorrentId>,
    /// Which of the torrent's files it is, while the torrent may lack some of it: an Open streams it if
    /// it can ([`Opening`]).
    pub unfinished: Option<usize>,
    pub how: Show,
}

/// An item the system wasn't handed, and why. `folder`: it was a folder opened in place of what a
/// Reveal asked for.
struct Failure {
    item: Item,
    error: ShowError,
    folder: bool,
}

/// Hands each item to the system (a Reveal asked for, `asked`), and tells what failed: one notice,
/// whether one failed or several.
pub fn show_all(s: &mut Phantom, items: Vec<Item>, asked: Show, what: What) {
    show_items(s, items, asked, what, Vec::new());
}

/// Hands the system every item, and tells of those it refused and those that `failed` before. This is the one place every Open and
/// Reveal goes through (Return, the keys, the menus and the palette): an Open of more than
/// [`OPEN_WITHOUT_ASKING`] items asks first, in a dialog ([`answer_open_many`]), and hands over
/// nothing yet; Reveal never asks. An item twice (two torrents beside the same destination) is
/// shown once.
fn show_items(s: &mut Phantom, mut items: Vec<Item>, asked: Show, what: What, failed: Vec<Failure>) {
    let mut seen = Vec::new();
    items.retain(|i| {
        !std::mem::replace(&mut seen.contains(&(i.path.clone(), i.how)), true) && {
            seen.push((i.path.clone(), i.how));
            true
        }
    });
    if asked == Show::Open && items.len() > OPEN_WITHOUT_ASKING {
        crate::overlay::opening(s, crate::overlay::Overlay::OpenMany);
        s.open_many = Some(OpenMany { items, what });
        return cant_show_all(s, asked, failed);
    }
    hand_over(s, items, asked, failed);
}

/// [`show_items`] with the question answered: every item to the system, once the service has said which
/// of them are streamed.
fn hand_over(s: &mut Phantom, items: Vec<Item>, asked: Show, failed: Vec<Failure>) {
    let items = items
        .into_iter()
        .map(|item| {
            let by = by(s, &item);
            (item, by)
        })
        .collect();
    Opening { items, asked, failed }.go_on(s);
}

/// How an item is opened.
enum By {
    /// From the disk: what's at its path.
    Disk,
    /// By this player from a URL, if the service gives one for this file of this torrent (#126).
    Asking(Player, TorrentId, usize),
    Playing(Player, StreamUrl),
}

/// How `item` is opened, as far as the app can say. The service says which files are streamed; it isn't
/// asked of one that's whole, nor where the file's default app can't play a URL.
fn by(s: &Phantom, item: &Item) -> By {
    let (Show::Open, Some(id), Some(file), Connection::Connected { .. }) = (item.how, item.of, item.unfinished, &s.connection) else {
        return By::Disk;
    };
    s.desktop.player(&item.path).map_or(By::Disk, |player| By::Asking(player, id, file))
}

/// Items on their way to the system: all go together, so what fails is one notice.
struct Opening {
    items: Vec<(Item, By)>,
    asked: Show,
    failed: Vec<Failure>,
}

impl Opening {
    /// Asks the service for the next URL, and once there's none to ask for, hands every item over. A URL
    /// the service doesn't give, or can't, has the file opened from the disk.
    fn go_on(mut self, s: &mut Phantom) {
        let next = self.items.iter().enumerate().find_map(|(at, (_, by))| match by {
            By::Asking(player, id, file) => Some((at, player.clone(), *id, *file)),
            By::Disk | By::Playing(..) => None,
        });
        let Some((at, player, id, file)) = next else { return self.hand_over(s) };
        let done = move |s: &mut Phantom, url: Result<Option<StreamUrl>, client::Failure>, _: &mut Tx| {
            self.items[at].1 = match url {
                Ok(Some(url)) => By::Playing(player, url),
                Ok(None) | Err(_) => By::Disk,
            };
            self.go_on(s);
        };
        s.service.stream(id, file, Box::new(done));
    }

    /// The streamed ones to their players, and the others to the system; tells what failed.
    fn hand_over(self, s: &mut Phantom) {
        let mut items = Vec::new();
        for (item, by) in self.items {
            match by {
                By::Playing(player, url) => s.desktop.play(&item.path, &player, &url),
                By::Disk | By::Asking(..) => items.push(item),
            }
        }
        let mut failed = self.failed;
        failed.extend(hand_to_system(s, items, self.asked));
        cant_show_all(s, self.asked, failed);
    }
}

/// Every item to the system, the Reveals in one call and the Opens one by one; those it refused.
fn hand_to_system(s: &mut Phantom, items: Vec<Item>, asked: Show) -> Vec<Failure> {
    let mut errors: Vec<Option<ShowError>> = vec![None; items.len()];
    for how in [Show::Reveal, Show::Open] {
        let at: Vec<usize> = (0..items.len()).filter(|i| items[*i].how == how).collect();
        if at.is_empty() {
            continue;
        }
        let paths: Vec<PathBuf> = at.iter().map(|i| items[*i].path.clone()).collect();
        for (i, answer) in at.into_iter().zip(s.desktop.show_many(&paths, how)) {
            errors[i] = answer.err();
        }
    }
    items.into_iter().zip(errors).filter_map(|(item, error)| Some(Failure { folder: item.how != asked, item, error: error? })).collect()
}

/// Tells why items couldn't be shown, in one notice: with one, as [`cant_show`] (a folder opened in
/// place of what isn't there names the folder and offers nothing: Show folder would be outside the
/// destination, Check isn't about it); with several, each path and its reason in the list.
fn cant_show_all(s: &mut Phantom, asked: Show, mut failed: Vec<Failure>) {
    let reason = |e: &ShowError| match e {
        ShowError::NotOnDisk => display::app::not_on_disk().to_owned(),
        ShowError::CantStart(why) => why.clone(),
    };
    match failed.len() {
        0 => {}
        1 => {
            let Failure { item, error, folder } = failed.remove(0);
            if !folder {
                return cant_show(s, &item.path, asked, error, item.of);
            }
            let short = match error {
                ShowError::NotOnDisk => display::app::cant_open_folder(),
                ShowError::CantStart(_) => display::app::cant_start_finder(),
            };
            s.bar.tell(Notice::error(short).with_listing(display::app::show_failed_listing(&item.path, &reason(&error))));
        }
        n => {
            let reasons: Vec<String> = failed.iter().map(|f| reason(&f.error)).collect();
            let listing =
                display::app::show_failed_listings(failed.iter().map(|f| f.item.path.as_path()).zip(reasons.iter().map(String::as_str)));
            let short = match failed.iter().all(|f| matches!(f.error, ShowError::CantStart(_))) {
                true => display::app::cant_start_finder().to_owned(),
                false => display::app::cant_show_many(asked.action(), n),
            };
            s.bar.tell(Notice::error(short).with_listing(listing));
        }
    }
}

/// Tells the Shows that failed on the desktop's own thread, as [`show`] tells its failures; whether
/// there was one.
pub fn tell_failed(s: &mut Phantom) -> bool {
    let failed = s.desktop.failed();
    let any = !failed.is_empty();
    for (path, how, why) in failed {
        cant_show(s, &path, how, why, None);
    }
    any
}

/// Tells why `path` couldn't be shown: Phantom's few words in the bar, the path and the reason in
/// the list.
fn cant_show(s: &mut Phantom, path: &Path, how: Show, e: ShowError, of: Option<TorrentId>) {
    let missing = matches!(e, ShowError::NotOnDisk);
    let (short, reason, folder) = match e {
        // The file's folder, if that is there: Show folder.
        ShowError::NotOnDisk => (display::app::cant_show(how.action()), display::app::not_on_disk().to_owned(), path.parent()),
        ShowError::CantStart(reason) => (display::app::cant_start_finder(), reason, None),
    };
    let notice = Notice::error(short).with_listing(display::app::show_failed_listing(path, &reason));
    let check = of.filter(|_| missing).map(|id| crate::model::retry::check(s, id));
    s.bar.tell(notice.with_actions(folder.map(crate::notice::NoticeAction::folder).into_iter().chain(check).collect()));
}

/// The torrents of `ids`, in the list's order, the service lists `how` for, each with the item its
/// location is. One of a single file is that file, number 0; one of several is a folder, which no
/// player opens.
fn locations(s: &Phantom, ids: &[TorrentId], how: Show) -> Vec<(TorrentId, Item)> {
    let listed = s.torrents.iter().filter(|t| ids.contains(&t.id) && t.actions.does(how.action()));
    let item = |t: &proto::TorrentInfo| {
        let whole = t.content.is_some_and(|c| c.progress_bytes.is_some_and(|had| had >= c.full_size_bytes));
        Some((t.id, Item { path: reveal_target(t)?.to_owned(), of: Some(t.id), unfinished: (!whole).then_some(0), how }))
    };
    listed.filter_map(item).collect()
}

/// What `item`, a torrent's location, is shown as: of a Reveal, [`reveal_place`].
fn placed(s: &Phantom, item: Item) -> Item {
    match item.how {
        Show::Open => item,
        Show::Reveal => {
            let (path, how) = reveal_place(&*s.desktop, &item.path);
            Item { path, unfinished: None, how, ..item }
        }
    }
}

/// Opens or reveals the locations of the torrents of `ids` that were on disk at the last look
/// ([`crate::model::look_at_disk`]) and the service lists the action for, the others skipped; a
/// Reveal of one that isn't there shows its destination, if that was ([`reveal_place`]). A failure
/// shows in the status bar, one notice for all.
pub fn show_torrents(s: &mut Phantom, ids: &[TorrentId], how: Show) {
    let places = locations(s, ids, how).into_iter().filter(|(id, _)| match how {
        Show::Open => s.looked.opens(*id),
        Show::Reveal => s.looked.reveals(*id),
    });
    let items: Vec<Item> = places.map(|(_, item)| placed(s, item)).collect();
    show_all(s, items, how, What::Torrents);
}

/// A command key's Open or Reveal (⌘O, ⇧⌘O) for the selected torrents: looks at the disk, then does
/// it only if the command is offered now, as the menu would offer it; as for any item not offered,
/// nothing happens otherwise (#307).
pub fn press_torrents(s: &mut Phantom, how: Show) {
    crate::model::look_at_disk(s);
    let command = match how {
        Show::Open => crate::commands::OnTorrents::Open,
        Show::Reveal => crate::commands::OnTorrents::Reveal,
    };
    if crate::commands::on_torrents(s).contains(&command) {
        show_torrents(s, &crate::model::selection(s), how);
    }
}

/// Opens or reveals the torrents of `ids` with no look taken before, for Return, a double-click and a
/// torrent's group in the palette: a direct request, so each location that's gone is said so, as a
/// failed Open says it (#312), in one notice with any other failure.
pub fn ask_torrents(s: &mut Phantom, ids: &[TorrentId], how: Show) {
    let items = locations(s, ids, how).into_iter().map(|(_, item)| placed(s, item));
    let (there, gone): (Vec<Item>, Vec<Item>) = items.partition(|item| s.desktop.exists(&item.path));
    let failed = gone.into_iter().map(|item| Failure { folder: item.how != how, item, error: ShowError::NotOnDisk }).collect();
    show_items(s, there, how, What::Torrents, failed);
}
