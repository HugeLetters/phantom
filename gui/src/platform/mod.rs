//! macOS integration: what the system hands Phantom from outside its window, the magnet links
//! clicked anywhere and the .torrent files opened from Finder (the bundle declares both), and
//! what Phantom hands it: Open and Reveal in Finder (Linux: `xdg-open`, the file manager), the App icon, the menu bar's own items, and
//! the Settings window's frame, kept from one run to the next ([`remember_frame`]). On Linux the
//! same two hooks get a launch's magnet link or file from its arguments ([`launch_args`]).

pub mod app_icon;
pub mod band;
pub mod desktop_entry;
pub mod dock_icon;
#[cfg(target_os = "linux")]
pub mod file_manager;
pub mod instance;
pub mod launch;
#[cfg(target_os = "linux")]
pub mod launch_args;
pub mod looks;
pub mod menu_bar;
pub mod player;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use proto::{Action, AddSource, StreamUrl, TorrentId};
use rune::Tx;

use client::display;

use crate::model::{AddFailure, Phantom, add, reveal_target};
use crate::notice::Notice;
use crate::service::{AddRequest, Connection};
use player::{Native, Player};

/// Why something handed to the app from outside (a file opened from Finder, a link clicked in a
/// browser) isn't added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(clippy::enum_variant_names, reason = "each says what it isn't")]
pub enum OpenRefusal {
    NotOnDisk,
    NotATorrentFile,
    NotAMagnetLink,
}

impl OpenRefusal {
    /// As the add's notice says it.
    pub fn words(self) -> &'static str {
        match self {
            Self::NotOnDisk => display::app::not_on_disk(),
            Self::NotATorrentFile => display::app::only_torrent_files(),
            Self::NotAMagnetLink => display::app::only_magnet_links(),
        }
    }
}

/// Rune's `on_open_url`: macOS hands us a link; bring the window back and add it (asking where,
/// without a default destination: the picker shows with the window).
pub fn open_url(s: &mut Phantom, url: &str, _: &mut Tx) {
    // Linux: a launch's magnet reaches Rune as `magnet://?…` (`launch_args`).
    #[cfg(target_os = "linux")]
    let url = &*launch_args::magnet(url);
    match open_link(url) {
        Ok(request) => {
            s.window.raise();
            add(s, vec![request], Vec::new());
        }
        Err(refused) => add(s, Vec::new(), vec![refused]),
    }
}

/// The window keeps its size and place under `name` from one run to the next, as AppKit keeps a
/// window's frame (`NSWindow.frameAutosaveName`, in the app's defaults): the one kept, if any, is
/// taken now, unless it's on no display connected now ([`placed`]). Rune calls this each time it
/// creates the window.
#[cfg(target_os = "macos")]
pub fn remember_frame(window: &rune::WindowHandle, name: &str) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSScreen, NSView};
    use objc2_foundation::{NSPoint, NSRect, NSString};
    use rune::raw_window_handle::RawWindowHandle;
    let frame = |r: NSRect| [r.origin.x, r.origin.y, r.size.width, r.size.height];
    let _ = window.with_raw_handle(|handle| {
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return };
        // SAFETY: the handle is the live window's content view, borrowed on the main thread for
        // this call only.
        let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
        let Some(window) = view.window() else { return };
        let name = NSString::from_str(name);
        let restored = window.setFrameUsingName(&name);
        window.setFrameAutosaveName(&name);
        let Some(mtm) = MainThreadMarker::new().filter(|_| restored) else { return };
        let displays: Vec<Frame> = NSScreen::screens(mtm).iter().map(|s| frame(s.frame())).collect();
        let Some(main) = NSScreen::mainScreen(mtm).map(|s| frame(s.visibleFrame())) else { return };
        let (now, to) = (frame(window.frame()), placed(frame(window.frame()), &displays, main));
        if to != now {
            window.setFrameOrigin(NSPoint::new(to[0], to[1]));
        }
    });
}

/// Shows what changed about the App icon where the system does: the Dock and the bundle on macOS
/// (the tints kept reach the Dock as the icon they draw, `dock_icon::follow`; the bundle shows the
/// icon's own picture). Nothing shows the App icon elsewhere yet: it's only kept.
#[cfg(target_os = "macos")]
pub fn show_app_icon(change: crate::model::settings::IconChange<'_>) {
    use crate::model::settings::IconChange;
    match change {
        IconChange::Chose(choice) => app_icon::appkit::choose(choice),
        IconChange::Theme(theme) => app_icon::appkit::follow(theme),
        IconChange::Loaded(icon) => app_icon::appkit::loaded(icon),
        IconChange::Added(_) | IconChange::Tints(_) => {}
    }
}

/// Nothing shows the App icon elsewhere yet: it's only kept.
#[cfg(not(target_os = "macos"))]
pub fn show_app_icon(_: crate::model::settings::IconChange<'_>) {}

/// Elsewhere the system keeps no frame: Settings' size is kept in `gui.json` instead ([`KEEPS_SETTINGS_FRAME`]).
#[cfg(not(target_os = "macos"))]
pub fn remember_frame(_: &rune::WindowHandle, _: &str) {}

/// Whether the system keeps Settings' frame itself (AppKit does, on the Mac) and so also has its
/// window made hidden at launch; where it doesn't, the size is kept in `gui.json` and the window
/// is made the first time it opens (Wayland has no hidden toplevel: Rune's is a toplevel without a
/// buffer, which GNOME counts as an open window, a second dot under the dock icon).
pub const KEEPS_SETTINGS_FRAME: bool = cfg!(target_os = "macos");

/// A frame as AppKit has it, in points: x and y of its bottom-left corner, width, height.
pub type Frame = [f64; 4];

/// Where a window restored at `frame` goes: there while some of it is on one of `displays`, else
/// centred in `main` (the main display's area that the menu bar and the Dock leave), as when the
/// display it was left on is unplugged.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn placed(frame: Frame, displays: &[Frame], main: Frame) -> Frame {
    let [x, y, w, h] = frame;
    let overlaps = |&[dx, dy, dw, dh]: &Frame| x < dx + dw && dx < x + w && y < dy + dh && dy < y + h;
    if displays.iter().any(overlaps) {
        return frame;
    }
    let [mx, my, mw, mh] = main;
    [(mx + (mw - w) / 2.0).round(), (my + (mh - h) / 2.0).round(), w, h]
}

/// The URL comes from outside the app, so only magnets go through.
pub fn open_link(url: &str) -> Result<AddRequest, AddFailure> {
    match AddRequest::link(url) {
        Ok(request @ AddRequest::Link { source: AddSource::Magnet(_), .. }) if url.starts_with("magnet:") => Ok(request),
        Ok(_) => Err(AddFailure::refused_link(url, OpenRefusal::NotAMagnetLink)),
        // A magnet link, but not one Add takes.
        Err(problem) if url.starts_with("magnet:") => Err(AddFailure::not_a_link(url, problem)),
        Err(_) => Err(AddFailure::refused_link(url, OpenRefusal::NotAMagnetLink)),
    }
}

/// Rune's `on_open_files`: the system hands us files (Finder, the Dock, `open -a`); bring the window back and add
/// the torrents.
pub fn open_files(s: &mut Phantom, paths: &[PathBuf], _: &mut Tx) {
    let opened = open_torrent_files(paths);
    if !opened.adds.is_empty() {
        s.window.raise();
    }
    add(s, opened.adds, opened.refused);
}

pub struct Opened {
    pub adds: Vec<AddRequest>,
    /// The files that aren't .torrent files on disk, and why.
    pub refused: Vec<AddFailure>,
}

/// The paths come from outside the app, so only .torrent files on disk go through; the others
/// are refused, and the rest still added.
pub fn open_torrent_files(paths: &[PathBuf]) -> Opened {
    let mut adds = Vec::new();
    let mut refused = Vec::new();
    for path in paths {
        match torrent_file(path) {
            Ok(()) => adds.push(AddRequest::File(path.clone())),
            Err(why) => refused.push(AddFailure::refused(&AddRequest::File(path.clone()), why)),
        }
    }
    Opened { adds, refused }
}

/// Why `path` isn't a .torrent file Phantom can add.
fn torrent_file(path: &Path) -> Result<(), OpenRefusal> {
    let is_torrent = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("torrent"));
    match std::fs::metadata(path) {
        Err(_) => Err(OpenRefusal::NotOnDisk),
        Ok(meta) if !meta.is_file() || !is_torrent => Err(OpenRefusal::NotATorrentFile),
        Ok(_) => Ok(()),
    }
}

/// What a torrent's location is shown as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    /// A file in its default app, a folder in Finder, showing its contents.
    Open,
    /// In a Finder window, selected in its parent folder.
    Reveal,
}

impl Show {
    /// The action the service lists when this can be done.
    pub fn action(self) -> Action {
        match self {
            Show::Open => Action::Open,
            Show::Reveal => Action::Reveal,
        }
    }
}

/// Why the system wasn't handed a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShowError {
    /// Nothing is at the path.
    NotOnDisk,
    /// `open` couldn't be started: the system's reason.
    NoFinder(String),
}

/// How Phantom hands a path to the system: [`SystemFinder`], or [`Shown`] where nothing may open.
pub trait Finder {
    /// `Err` says, as a sentence, why it couldn't.
    fn show(&mut self, path: &Path, how: Show) -> Result<(), ShowError>;
    /// Several at once, an answer for each path in order. By default one call each; a finder that
    /// can hand the system several in one call (Reveal: Finder selects items that share a folder
    /// in one window) does.
    fn show_many(&mut self, paths: &[PathBuf], how: Show) -> Vec<Result<(), ShowError>> {
        paths.iter().map(|p| self.show(p, how)).collect()
    }
    /// The system's default app for the file at `path`, if it's a player that can be given a URL to play (IINA, or an app declaring `http`)
    /// (#126); none for a folder.
    fn player(&self, _path: &Path) -> Option<Player> {
        None
    }
    /// Has `player` play the file at `path` from `url`; if it can't be handed that, the file's opened.
    fn play(&mut self, path: &Path, _player: &Player, _url: &StreamUrl) {
        let _ = self.show(path, Show::Open);
    }
    /// Whether something is at `path` right now (a link counts, and isn't followed): the one look
    /// at the disk that Open and Reveal's offer rests on, taken when a menu holding them opens or
    /// their shortcut is pressed (#307).
    fn exists(&self, path: &Path) -> bool;
    /// [`exists`](Self::exists) for drawing, which never waits for the disk: as last looked.
    fn seen(&self, path: &Path) -> bool {
        self.exists(path)
    }
    /// Whether [`seen`](Self::seen) has an answer no frame has drawn yet.
    fn news(&self) -> bool {
        false
    }
    /// Opens System Settings at Local Network: only macOS has it.
    fn show_local_network(&mut self) {}
    /// The Shows that failed after `show` returned `Ok` (Linux runs its commands on a thread),
    /// each once; the app tells them as `show` does its own failures ([`tell_failed`]).
    fn failed(&mut self) -> Vec<Failed> {
        Vec::new()
    }
}

/// A Show that failed after [`Finder::show`] returned: what was shown, and why not.
pub type Failed = (PathBuf, Show, ShowError);

/// Runs `open` (macOS); on Linux `xdg-open` and the file manager's `ShowItems` ([`file_manager`]),
/// off the UI thread, a failure told by [`Finder::failed`], as a player's is.
pub struct SystemFinder {
    looks: looks::Looks,
    wake: Arc<dyn Fn() + Send + Sync>,
    failed: Arc<Mutex<Vec<Failed>>>,
}

impl SystemFinder {
    /// `wake` has the app draw what a look at the disk found, or a Show that failed.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let looks = looks::Looks::new({
            let wake = wake.clone();
            move || wake()
        });
        Self { looks, wake, failed: Arc::default() }
    }

    /// [`Self::show_on_linux`] for several paths revealed in one `ShowItems` call: a failure comes
    /// back through `failed`, once for each path.
    #[cfg(target_os = "linux")]
    fn reveal_many_on_linux(&self, paths: &[&PathBuf]) {
        let items: Vec<(PathBuf, bool)> = paths.iter().map(|p| ((*p).clone(), p.is_dir())).collect();
        let (failed, wake) = (self.failed.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let paths: Vec<&Path> = items.iter().map(|(p, _)| p.as_path()).collect();
            let mut processes = file_manager::Processes;
            if file_manager::run(&[file_manager::show_items(&paths)], &mut processes).is_ok() {
                return;
            }
            // No `ShowItems`: each on its own, with its folder opened in its place.
            for (path, is_dir) in &items {
                if let Err(why) = file_manager::run(&file_manager::commands(path, Show::Reveal, *is_dir), &mut processes) {
                    failed.lock().unwrap().push((path.clone(), Show::Reveal, ShowError::NoFinder(why)));
                    wake();
                }
            }
        });
    }

    /// `gdbus` and `xdg-open` run to their end, so on a thread of their own; a failure comes back
    /// through `failed`.
    #[cfg(target_os = "linux")]
    fn show_on_linux(&self, path: &Path, how: Show) -> Result<(), ShowError> {
        let commands = file_manager::commands(path, how, path.is_dir());
        let (path, failed, wake) = (path.to_owned(), self.failed.clone(), self.wake.clone());
        std::thread::spawn(move || {
            if let Err(why) = file_manager::run(&commands, &mut file_manager::Processes) {
                failed.lock().unwrap().push((path, how, ShowError::NoFinder(why)));
                wake();
            }
        });
        Ok(())
    }
}

/// Opens the file at `path` as the system does any file, to the end of the command: where a player couldn't be started.
fn open_plainly(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        file_manager::run(&file_manager::commands(path, Show::Open, path.is_dir()), &mut file_manager::Processes)
    }
    #[cfg(not(target_os = "linux"))]
    {
        Command::new("open").args(open_args(path, Show::Open)).spawn().map(drop).map_err(|e| e.to_string())
    }
}

/// The arguments of the Mac's `open` for `path`: `-R` (selected in Finder) to reveal.
#[cfg(not(target_os = "linux"))]
fn open_args(path: &Path, how: Show) -> Vec<&std::ffi::OsStr> {
    let flag = (how == Show::Reveal).then(|| std::ffi::OsStr::new("-R"));
    flag.into_iter().chain([path.as_os_str()]).collect()
}

/// The Mac's commands stay `open` and `open -R`.
#[cfg(all(test, not(target_os = "linux")))]
#[test]
fn the_mac_still_runs_open_and_open_dash_r() {
    let path = Path::new("/Users/me/Downloads/a b.mkv");
    assert_eq!(open_args(path, Show::Open), ["/Users/me/Downloads/a b.mkv"]);
    assert_eq!(open_args(path, Show::Reveal), ["-R", "/Users/me/Downloads/a b.mkv"]);
}

/// System Settings' Privacy & Security, at Local Network where it knows the anchor.
const LOCAL_NETWORK: &str = "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_LocalNetwork";

impl Finder for SystemFinder {
    #[cfg(target_os = "macos")]
    fn show_local_network(&mut self) {
        // `open` is always there; where it opens nothing, the popup says in words where to go.
        let _ = Command::new("open").arg(LOCAL_NETWORK).spawn();
    }

    fn show(&mut self, path: &Path, how: Show) -> Result<(), ShowError> {
        if !path.exists() {
            return Err(ShowError::NotOnDisk);
        }
        #[cfg(not(target_os = "linux"))]
        {
            // The Mac's `open` (Windows has no file manager arm yet: the same, which fails there).
            Command::new("open").args(open_args(path, how)).spawn().map(drop).map_err(|e| ShowError::NoFinder(e.to_string()))
        }
        #[cfg(target_os = "linux")]
        self.show_on_linux(path, how)
    }

    /// The system's default app, if it can be given a URL ([`player::Native`]); none for a folder.
    fn player(&self, path: &Path) -> Option<Player> {
        if !path.is_file() {
            return None;
        }
        player::System::default_for(path)
    }

    /// On a thread of its own: it takes as long as the player does to start. One that can't be started has
    /// the file opened as any file is.
    fn play(&mut self, path: &Path, player: &Player, url: &StreamUrl) {
        let (path, player, url) = (path.to_owned(), player.clone(), url.clone());
        let (failed, wake) = (self.failed.clone(), self.wake.clone());
        std::thread::spawn(move || {
            if player::System::start(&player, &url).is_ok() {
                return;
            }
            if let Err(why) = open_plainly(&path) {
                failed.lock().unwrap().push((path, Show::Open, ShowError::NoFinder(why)));
                wake();
            }
        });
    }

    fn failed(&mut self) -> Vec<Failed> {
        std::mem::take(&mut *self.failed.lock().unwrap())
    }

    /// Reveal is one call with every path, where the platform takes a list: the Mac's `open -R a b`
    /// and Linux's `ShowItems`, so the file manager selects items that share a folder in one
    /// window. Open is one call per item, as its default has it.
    fn show_many(&mut self, paths: &[PathBuf], how: Show) -> Vec<Result<(), ShowError>> {
        if how != Show::Reveal || paths.len() < 2 {
            return paths.iter().map(|p| self.show(p, how)).collect();
        }
        let there: Vec<&PathBuf> = paths.iter().filter(|p| p.exists()).collect();
        let started = match there.is_empty() {
            true => Ok(()),
            #[cfg(target_os = "linux")]
            false => {
                self.reveal_many_on_linux(&there);
                Ok(())
            }
            #[cfg(not(target_os = "linux"))]
            false => Command::new("open").arg("-R").args(&there).spawn().map(drop).map_err(|e| ShowError::NoFinder(e.to_string())),
        };
        paths.iter().map(|p| if p.exists() { started.clone() } else { Err(ShowError::NotOnDisk) }).collect()
    }

    fn exists(&self, path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok()
    }

    fn seen(&self, path: &Path) -> bool {
        self.looks.there(path, |path| std::fs::symlink_metadata(path).is_ok())
    }

    fn news(&self) -> bool {
        self.looks.news()
    }
}

/// A show of several paths at once, and the paths.
type Together = (Show, Vec<PathBuf>);

/// Opens nothing and remembers what it was asked, in order, for tests and headless runs. Clones
/// share the record.
#[derive(Clone, Default)]
pub struct Shown(Arc<Mutex<Vec<(PathBuf, Show)>>>, Arc<Mutex<Vec<PathBuf>>>, Arc<Mutex<Vec<Together>>>, Arc<Mutex<Playing>>);

/// What [`Shown`] knows of players.
#[derive(Default)]
struct Playing {
    /// The bundle id of every file's default app.
    default_app: String,
    /// Whether that app declares the `http` scheme.
    declares_http: bool,
    /// The names that are folders'.
    folders: Vec<String>,
    played: Vec<(Player, StreamUrl)>,
}

impl Shown {
    /// Every file's default app is the one whose bundle id this is.
    #[cfg(test)]
    pub fn opens_with(&self, bundle_id: &str) {
        let mut playing = self.3.lock().unwrap();
        playing.default_app = bundle_id.into();
        playing.declares_http = false;
    }

    /// Every file's default app is the one whose bundle id this is, and it declares `http`.
    #[cfg(test)]
    pub fn opens_with_http_app(&self, bundle_id: &str) {
        self.opens_with(bundle_id);
        self.3.lock().unwrap().declares_http = true;
    }

    /// What's named so is a folder.
    #[cfg(test)]
    pub fn folder(&self, name: &str) {
        self.3.lock().unwrap().folders.push(name.into());
    }

    /// The URLs handed to players, in order.
    #[cfg(test)]
    pub fn played(&self) -> Vec<(Player, StreamUrl)> {
        self.3.lock().unwrap().played.clone()
    }

    /// The disk it stands for has nothing at `path` from now on; before, everything is there.
    #[cfg(test)]
    pub fn lose(&self, path: &Path) {
        self.1.lock().unwrap().push(path.to_owned());
    }

    /// The disk has `path` again.
    #[cfg(test)]
    pub fn restore(&self, path: &Path) {
        self.1.lock().unwrap().retain(|p| p != path);
    }

    #[cfg(test)]
    pub fn all(&self) -> Vec<(PathBuf, Show)> {
        self.0.lock().unwrap().clone()
    }

    /// The calls it was made, each with the paths it held: one per Open, one for all that a
    /// Reveal showed at once.
    #[cfg(test)]
    pub fn calls(&self) -> Vec<(Show, Vec<PathBuf>)> {
        self.2.lock().unwrap().clone()
    }
}

impl Finder for Shown {
    fn show_local_network(&mut self) {
        self.0.lock().unwrap().push((LOCAL_NETWORK.into(), Show::Open));
    }

    fn show(&mut self, path: &Path, how: Show) -> Result<(), ShowError> {
        self.0.lock().unwrap().push((path.to_owned(), how));
        self.2.lock().unwrap().push((how, vec![path.to_owned()]));
        Ok(())
    }

    /// As [`SystemFinder`]'s: a Reveal of several is one call.
    fn show_many(&mut self, paths: &[PathBuf], how: Show) -> Vec<Result<(), ShowError>> {
        if how != Show::Reveal || paths.len() < 2 {
            return paths.iter().map(|p| self.show(p, how)).collect();
        }
        self.0.lock().unwrap().extend(paths.iter().map(|p| (p.clone(), how)));
        self.2.lock().unwrap().push((how, paths.to_vec()));
        paths.iter().map(|_| Ok(())).collect()
    }

    fn player(&self, path: &Path) -> Option<Player> {
        let playing = self.3.lock().unwrap();
        if playing.folders.iter().any(|f| path.ends_with(f)) {
            return None;
        }
        let kind = player::Kind::of(&playing.default_app, playing.declares_http)?;
        Some(Player { kind, app: PathBuf::from("/Applications").join(&playing.default_app), command: Vec::new() })
    }

    fn play(&mut self, _: &Path, player: &Player, url: &StreamUrl) {
        self.3.lock().unwrap().played.push((player.clone(), url.clone()));
    }

    fn exists(&self, path: &Path) -> bool {
        !self.1.lock().unwrap().iter().any(|p| p == path)
    }
}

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
            let (path, as_) = file_reveal_place(&*s.finder, &t.path, &location);
            Some(Item { path, of: Some(of), unfinished: None, how: as_ })
        }
    });
    let items: Vec<Item> = items.collect();
    show_all(s, items, how, What::Files);
}

/// What Reveal shows for a file that's at `path` in the torrent at `location`: the file itself if
/// it's there; else its folder, opened; else where the torrent goes ([`reveal_place`]).
fn file_reveal_place(finder: &dyn Finder, path: &Path, location: &Path) -> (PathBuf, Show) {
    if finder.exists(path) {
        return (path.to_owned(), Show::Reveal);
    }
    match path.parent().filter(|folder| finder.exists(folder)) {
        Some(folder) => (folder.to_owned(), Show::Open),
        None => reveal_place(finder, location),
    }
}

/// What Reveal shows for a torrent at `location`: that, highlighted in its folder, if it's on disk;
/// else its destination (the folder it's in), opened: where its files will go.
fn reveal_place(finder: &dyn Finder, location: &Path) -> (PathBuf, Show) {
    match crate::model::destination(location) {
        Some(destination) if !finder.exists(location) => (destination.to_owned(), Show::Open),
        _ => (location.to_owned(), Show::Reveal),
    }
}

/// Return's or a double-click's Open in the Files list: the selected files, looked at on the disk
/// first, done only where the file menu offers Open (some on disk): nothing otherwise.
pub fn open_file(s: &mut Phantom) {
    crate::model::look_at_file(s);
    show_file(s, Show::Open);
}

/// Restarts the app, as the status bar's "Phantom was updated" offers: a relaunch is started that
/// waits for this process to exit, then the app quits. A second press before it has quit starts
/// nothing more. If the relaunch can't start the app stays and says why.
pub fn restart(s: &mut Phantom, tx: &mut Tx) {
    if s.relaunching {
        return;
    }
    match s.relauncher.relaunch() {
        Ok(()) => {
            s.relaunching = true;
            tx.quit();
        }
        Err(why) => s.bar.tell(
            Notice::error(display::connection::cant_restart())
                .with_text(display::sentence(&why))
                .with_actions(vec![crate::model::retry::restart()]),
        ),
    }
}

/// How Phantom starts itself again: [`SystemRelauncher`], or [`Relaunched`] where nothing may start.
pub trait Relauncher {
    /// Starts a relaunch that waits for this process to exit; `Err` says why it couldn't.
    fn relaunch(&mut self) -> Result<(), String>;
}

/// The folders a run is kept to (see AGENTS.md), with their values, those `get` finds set.
pub fn forwarded_env(get: impl Fn(&str) -> Option<String>) -> Vec<(String, String)> {
    ["PHANTOM_DATA_DIR", "PHANTOM_DOWNLOAD_DIR"].into_iter().filter_map(|name| Some((name.to_owned(), get(name)?))).collect()
}

/// The command that waits for process `pid` to exit, then opens the app: the bundle (`open -n`, a
/// new instance, since the old one may still be quitting) when `exe` is inside one, else `exe`
/// itself with `args`. `open` doesn't pass this process's environment on, so `env` goes to it as
/// `--env`; a bare binary keeps it. Everything reaches the shell as an argument, never in its script.
pub fn relaunch_command(pid: u32, exe: &Path, args: &[String], env: &[(String, String)]) -> Command {
    let bundle = exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app"));
    let mut sh = Command::new("/bin/sh");
    let launch = match bundle {
        Some(_) => "exec open -n \"$@\"",
        None => "exec \"$@\"",
    };
    sh.arg("-c").arg(format!("while kill -0 {pid} 2>/dev/null; do sleep 0.2; done; {launch}")).arg("phantom-relaunch");
    match bundle {
        Some(app) => {
            for (name, value) in env {
                sh.arg("--env").arg(format!("{name}={value}"));
            }
            sh.arg(app)
        }
        // Linux: what this launch was opened with (`launch_args`) stays behind.
        #[cfg(target_os = "linux")]
        None => sh.arg(exe).args(launch_args::without_routed(args)),
        #[cfg(not(target_os = "linux"))]
        None => sh.arg(exe).args(args),
    };
    sh
}

/// Relaunches this app once it has exited.
pub struct SystemRelauncher;

impl Relauncher for SystemRelauncher {
    fn relaunch(&mut self) -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let args: Vec<String> = std::env::args().skip(1).collect();
        relaunch_command(std::process::id(), &exe, &args, &forwarded_env(|n| std::env::var(n).ok()))
            .spawn()
            .map(drop)
            .map_err(|e| e.to_string())
    }
}

/// Starts nothing and counts what it was asked, for tests and headless runs. Clones share the count.
#[derive(Clone, Default)]
pub struct Relaunched(Arc<Mutex<u32>>);

impl Relaunched {
    #[cfg(test)]
    pub fn times(&self) -> u32 {
        *self.0.lock().unwrap()
    }
}

impl Relauncher for Relaunched {
    fn relaunch(&mut self) -> Result<(), String> {
        *self.0.lock().unwrap() += 1;
        Ok(())
    }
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
    s.finder.player(&item.path).map_or(By::Disk, |player| By::Asking(player, id, file))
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
                By::Playing(player, url) => s.finder.play(&item.path, &player, &url),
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
        for (i, answer) in at.into_iter().zip(s.finder.show_many(&paths, how)) {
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
        ShowError::NoFinder(why) => why.clone(),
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
                ShowError::NoFinder(_) => display::app::cant_start_finder(),
            };
            s.bar.tell(Notice::error(short).with_listing(display::app::show_failed_listing(&item.path, &reason(&error))));
        }
        n => {
            let reasons: Vec<String> = failed.iter().map(|f| reason(&f.error)).collect();
            let listing =
                display::app::show_failed_listings(failed.iter().map(|f| f.item.path.as_path()).zip(reasons.iter().map(String::as_str)));
            let short = match failed.iter().all(|f| matches!(f.error, ShowError::NoFinder(_))) {
                true => display::app::cant_start_finder().to_owned(),
                false => display::app::cant_show_many(asked.action(), n),
            };
            s.bar.tell(Notice::error(short).with_listing(listing));
        }
    }
}

/// Tells the Shows that failed on the finder's own thread, as [`show`] tells its failures; whether
/// there was one.
pub fn tell_failed(s: &mut Phantom) -> bool {
    let failed = s.finder.failed();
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
        ShowError::NoFinder(reason) => (display::app::cant_start_finder(), reason, None),
    };
    let notice = Notice::error(short).with_listing(display::app::show_failed_listing(path, &reason));
    let check = of.filter(|_| missing).map(|id| crate::model::retry::check(s, id));
    s.bar.tell(notice.with_actions(folder.map(crate::notice::NoticeAction::folder).into_iter().chain(check).collect()));
}

/// The selected torrents, in the list's order, the service lists `how` for, each with the item its
/// location is. One of a single file is that file, number 0; one of several is a folder, which no
/// player opens.
fn locations(s: &Phantom, how: Show) -> Vec<(TorrentId, Item)> {
    let selected = crate::model::selected_torrents(&s.table);
    let listed = s.torrents.iter().filter(|t| selected.contains(&t.id) && t.actions.does(how.action()));
    let item = |t: &proto::TorrentInfo| {
        let whole = t.content.is_some_and(|c| c.progress_bytes.is_some_and(|had| had >= c.full_size_bytes));
        Some((t.id, Item { path: reveal_target(t)?.to_owned(), of: Some(t.id), unfinished: (!whole).then_some(0), how }))
    };
    listed.filter_map(item).collect()
}

/// Opens or reveals the selected torrents' locations that were on disk at the last look
/// ([`crate::model::look_at_disk`]) and the service lists the action for, the others skipped; a
/// Reveal of one that isn't there shows its destination, if that was ([`reveal_place`]). A failure
/// shows in the status bar, one notice for all.
pub fn show_torrents(s: &mut Phantom, how: Show) {
    let places = locations(s, how).into_iter().filter(|(id, _)| match how {
        Show::Open => s.looked.opens(*id),
        Show::Reveal => s.looked.reveals(*id),
    });
    let items: Vec<Item> = places
        .map(|(_, item)| match how {
            Show::Open => item,
            Show::Reveal => {
                let (path, how) = reveal_place(&*s.finder, &item.path);
                Item { path, unfinished: None, how, ..item }
            }
        })
        .collect();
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
        show_torrents(s, how);
    }
}

/// Return's or a double-click's Open for the selected torrents: a direct request, so each location
/// that's gone is said so, as a failed Open says it (#312), in one notice with any other failure.
pub fn open_torrents(s: &mut Phantom) {
    let items = locations(s, Show::Open).into_iter().map(|(_, item)| item);
    let (there, gone): (Vec<Item>, Vec<Item>) = items.partition(|item| s.finder.exists(&item.path));
    let failed = gone.into_iter().map(|item| Failure { item, error: ShowError::NotOnDisk, folder: false }).collect();
    show_items(s, there, Show::Open, What::Torrents, failed);
}

#[cfg(test)]
mod tests {
    use super::{placed, relaunch_command};
    use std::path::Path;

    /// A laptop's display, and an external one to its right; the main display's area under the
    /// menu bar, above the Dock.
    const LAPTOP: [f64; 4] = [0.0, 0.0, 1512.0, 982.0];
    const EXTERNAL: [f64; 4] = [1512.0, 0.0, 2560.0, 1440.0];
    const MAIN: [f64; 4] = [0.0, 80.0, 1512.0, 870.0];

    /// Settings left on a display that's still there stays where it was, also partly off it; left
    /// on one unplugged since, it opens centred on the main display (#257).
    #[test]
    fn a_window_left_on_a_display_that_is_gone_opens_centred_on_the_main_one() {
        let on_external = [2000.0, 400.0, 600.0, 460.0];
        assert_eq!(placed(on_external, &[LAPTOP, EXTERNAL], MAIN), on_external, "its display is there");
        let straddling = [1300.0, 400.0, 600.0, 460.0];
        assert_eq!(placed(straddling, &[LAPTOP], MAIN), straddling, "partly on the laptop's");
        assert_eq!(placed(on_external, &[LAPTOP], MAIN), [456.0, 285.0, 600.0, 460.0], "unplugged: centred, its size kept");
    }

    /// A bundled app is relaunched through `open -n` of the bundle once the process is gone; a bare
    /// binary (a development run) is run again with its arguments.
    #[test]
    fn a_restart_waits_for_the_exit_then_opens_the_bundle_or_runs_the_binary_again() {
        let args = |c: &std::process::Command| c.get_args().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>();
        let app = Path::new("/Applications/Phantom.app/Contents/MacOS/phantom-gui");
        let bundled = relaunch_command(42, app, &["x".into()], &[]);
        let a = args(&bundled);
        assert!(a[1].starts_with("while kill -0 42 ") && a[1].ends_with("exec open -n \"$@\""), "{a:?}");
        assert_eq!(a[3..], ["/Applications/Phantom.app"], "the bundle, not the binary, and no environment");
        // LaunchServices doesn't pass this process's environment on: the data and download folders go as `--env`,
        // each one argument, whatever the value holds.
        let env =
            [("PHANTOM_DATA_DIR".to_owned(), "/tmp/a b/'q\" $x".to_owned()), ("PHANTOM_DOWNLOAD_DIR".to_owned(), "/tmp/d".to_owned())];
        let a = args(&relaunch_command(42, app, &[], &env));
        assert_eq!(
            a[3..],
            ["--env", "PHANTOM_DATA_DIR=/tmp/a b/'q\" $x", "--env", "PHANTOM_DOWNLOAD_DIR=/tmp/d", "/Applications/Phantom.app"],
            "{a:?}"
        );
        assert!(!a[1].contains("$x") && !a[1].contains("/tmp"), "values reach the shell as arguments, never in its script");
        let bare = relaunch_command(7, Path::new("/tmp/target/debug/phantom-gui"), &["--flag".into()], &env);
        let a = args(&bare);
        assert!(a[1].starts_with("while kill -0 7 ") && a[1].ends_with("exec \"$@\""), "{a:?}");
        assert_eq!(a[3..], ["/tmp/target/debug/phantom-gui", "--flag"], "a bare binary keeps the environment by itself");
    }

    /// Linux: the launch's magnet or file reached this process as `magnet://?…` and `file://…`
    /// (`launch_args`); a restart after an update must not add them again, so they stay behind.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_restart_does_not_pass_on_the_launchs_magnet_or_file() {
        let args = |c: &std::process::Command| c.get_args().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>();
        let launch = ["magnet://?xt=urn:btih:1".to_owned(), "file:///tmp/a.torrent".to_owned(), "https://x.test/a".to_owned()];
        let a = args(&relaunch_command(7, Path::new("/opt/phantom/phantom-gui"), &launch, &[]));
        assert_eq!(a[3..], ["/opt/phantom/phantom-gui"], "{a:?}");
        let kept = ["--flag".to_owned(), "value".to_owned()];
        let mixed: Vec<String> = kept.iter().cloned().chain(launch).collect();
        let a = args(&relaunch_command(7, Path::new("/opt/phantom/phantom-gui"), &mixed, &[]));
        assert_eq!(a[3..], ["/opt/phantom/phantom-gui", "--flag", "value"], "{a:?}");
    }

    /// The environment forwarded is the two folders, when set.
    #[test]
    fn only_the_data_and_download_folders_are_forwarded_when_set() {
        let got = super::forwarded_env(|name| match name {
            "PHANTOM_DATA_DIR" => Some("/tmp/a b".into()),
            _ => None,
        });
        assert_eq!(got, [("PHANTOM_DATA_DIR".to_owned(), "/tmp/a b".to_owned())]);
        assert!(super::forwarded_env(|_| None).is_empty());
    }
}
