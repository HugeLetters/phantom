//! macOS integration: what the system hands Phantom from outside its window, the magnet links
//! clicked anywhere and the .torrent files opened from Finder (the bundle declares both), and
//! what Phantom hands it: Open and Reveal in Finder (Linux: `xdg-open`, the file manager; Windows: the shell), the App icon, the menu bar's own items, and
//! the Settings window's frame, kept from one run to the next ([`remember_frame`]). On Linux the
//! same two hooks get a launch's magnet link or file from its arguments (`launch_args`), and on Windows (`opened_args`).

pub mod app_icon;
pub mod band;
pub mod desktop_entry;
pub mod dock_icon;
#[cfg(not(target_os = "macos"))]
#[cfg_attr(windows, path = "explorer.rs")]
pub mod file_manager;
pub mod front;
pub mod instance;
pub mod launch;
#[cfg(target_os = "linux")]
pub mod launch_args;
pub mod looks;
pub mod menu_bar;
pub mod names;
#[cfg(any(windows, test))]
pub mod opened_args;
pub mod player;
pub mod power;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use proto::{Action, AddSource, StreamUrl};
use rune::Tx;

use client::display;

use crate::model::{AddFailure, Phantom, add};
use crate::notice::Notice;
use crate::service::AddRequest;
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
/// The user's home folder, to write as `~` in a path, on every platform (`~\\` on Windows).
pub fn tilde_home() -> Option<PathBuf> {
    proto::platform::home()
}

/// The folders the system mounts the person's volumes in (USB drives, disk images): a folder in one
/// of them is a volume, shown by its name. macOS: `/Volumes`; Linux: the user's own `/media/<me>` and
/// `/run/media/<me>`; Windows: none (its drive letters are short already).
pub fn volumes() -> Vec<PathBuf> {
    if cfg!(target_os = "macos") {
        return vec![PathBuf::from("/Volumes")];
    }
    if cfg!(windows) {
        return Vec::new();
    }
    let me = std::env::var_os("USER").map(PathBuf::from).or_else(|| proto::platform::home()?.file_name().map(PathBuf::from));
    me.map_or_else(Vec::new, |me| vec![PathBuf::from("/media").join(&me), PathBuf::from("/run/media").join(&me)])
}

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
        IconChange::Style(style) => app_icon::appkit::follow(style),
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

/// Whether the system keeps Settings' frame itself (AppKit does, on the Mac, [`remember_frame`]);
/// where it doesn't, the size is kept in `gui.json`.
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
    CantStart(String),
}

/// What Phantom asks of the desktop it runs on: to open or reveal a path (the Mac's Finder, Linux's file
/// manager), to play a file in the player it opens with, and to look at the disk. [`SystemDesktop`], or [`Shown`]
/// where nothing may open. Which items to hand it, and what to say of a failure, is `model::opening`'s.
pub trait Desktop {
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
    /// Opens the system's privacy settings at Local Network, where an app is allowed to reach the network of
    /// its own home: only macOS has it.
    fn open_privacy_settings(&mut self) {}
    /// Opens the Recycle Bin's Properties window, where the person sets its limit: only Windows has it.
    fn open_bin_properties(&mut self) {}
    /// The Shows that failed after `show` returned `Ok` (Linux runs its commands on a thread),
    /// each once; the app tells them as `show` does its own failures ([`tell_failed`]).
    fn failed(&mut self) -> Vec<Failed> {
        Vec::new()
    }
}

/// A Show that failed after [`Desktop::show`] returned: what was shown, and why not.
pub type Failed = (PathBuf, Show, ShowError);

/// Runs `open` (macOS); on Linux `xdg-open` and the file manager's `ShowItems`, on Windows the shell ([`file_manager`]),
/// off the UI thread, a failure told by [`Desktop::failed`], as a player's is.
pub struct SystemDesktop {
    looks: looks::Looks,
    wake: Arc<dyn Fn() + Send + Sync>,
    failed: Arc<Mutex<Vec<Failed>>>,
}

impl SystemDesktop {
    /// `wake` has the app draw what a look at the disk found, or a Show that failed.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let looks = looks::Looks::new({
            let wake = wake.clone();
            move || wake()
        });
        Self { looks, wake, failed: Arc::default() }
    }

    /// Linux and Windows: `show` may take as long as what it starts, so it's on a thread of its own; what it couldn't show, and
    /// why, comes back through `failed`.
    #[cfg(not(target_os = "macos"))]
    fn in_background(&self, how: Show, show: impl FnOnce() -> Vec<(PathBuf, String)> + Send + 'static) {
        let (failed, wake) = (self.failed.clone(), self.wake.clone());
        std::thread::spawn(move || {
            for (path, why) in show() {
                failed.lock().unwrap().push((path, how, ShowError::CantStart(why)));
                wake();
            }
        });
    }
}

/// Opens the file at `path` as the system does any file, to the end of the command: where a player couldn't be started.
fn open_plainly(path: &Path) -> Result<(), String> {
    #[cfg(not(target_os = "macos"))]
    return file_manager::show(path, Show::Open);
    #[cfg(target_os = "macos")]
    Command::new("open").args(open_args(path, Show::Open)).spawn().map(drop).map_err(|e| e.to_string())
}

/// The arguments of the Mac's `open` for `path`: `-R` (selected in Finder) to reveal.
#[cfg(target_os = "macos")]
fn open_args(path: &Path, how: Show) -> Vec<&std::ffi::OsStr> {
    let flag = (how == Show::Reveal).then(|| std::ffi::OsStr::new("-R"));
    flag.into_iter().chain([path.as_os_str()]).collect()
}

/// The Mac's commands stay `open` and `open -R`.
#[cfg(all(test, target_os = "macos"))]
#[test]
fn the_mac_still_runs_open_and_open_dash_r() {
    let path = Path::new("/Users/me/Downloads/a b.mkv");
    assert_eq!(open_args(path, Show::Open), ["/Users/me/Downloads/a b.mkv"]);
    assert_eq!(open_args(path, Show::Reveal), ["-R", "/Users/me/Downloads/a b.mkv"]);
}

/// System Settings' Privacy & Security, at Local Network where it knows the anchor.
const LOCAL_NETWORK: &str = "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_LocalNetwork";

impl Desktop for SystemDesktop {
    #[cfg(target_os = "macos")]
    fn open_privacy_settings(&mut self) {
        // `open` is always there; where it opens nothing, the popup says in words where to go.
        let _ = Command::new("open").arg(LOCAL_NETWORK).spawn();
    }

    #[cfg(windows)]
    fn open_bin_properties(&mut self) {
        std::thread::spawn(file_manager::bin_properties);
    }

    fn show(&mut self, path: &Path, how: Show) -> Result<(), ShowError> {
        if !path.exists() {
            return Err(ShowError::NotOnDisk);
        }
        #[cfg(target_os = "macos")]
        return Command::new("open").args(open_args(path, how)).spawn().map(drop).map_err(|e| ShowError::CantStart(e.to_string()));
        #[cfg(not(target_os = "macos"))]
        {
            let path = path.to_owned();
            self.in_background(how, move || file_manager::show(&path, how).err().map(|why| (path, why)).into_iter().collect());
            Ok(())
        }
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
                failed.lock().unwrap().push((path, Show::Open, ShowError::CantStart(why)));
                wake();
            }
        });
    }

    fn failed(&mut self) -> Vec<Failed> {
        std::mem::take(&mut *self.failed.lock().unwrap())
    }

    /// Reveal is one call with every path, where the platform takes a list: the Mac's `open -R a b`
    /// Linux's `ShowItems` and Windows' own, so the file manager selects items that share a folder in one
    /// window. Open is one call per item, as its default has it.
    fn show_many(&mut self, paths: &[PathBuf], how: Show) -> Vec<Result<(), ShowError>> {
        if how != Show::Reveal || paths.len() < 2 {
            return paths.iter().map(|p| self.show(p, how)).collect();
        }
        let there: Vec<&PathBuf> = paths.iter().filter(|p| p.exists()).collect();
        let started = match there.is_empty() {
            true => Ok(()),
            #[cfg(not(target_os = "macos"))]
            false => {
                let there: Vec<PathBuf> = there.into_iter().cloned().collect();
                self.in_background(how, move || file_manager::reveal_together(&there));
                Ok(())
            }
            #[cfg(target_os = "macos")]
            false => Command::new("open").arg("-R").args(&there).spawn().map(drop).map_err(|e| ShowError::CantStart(e.to_string())),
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

impl Desktop for Shown {
    fn open_privacy_settings(&mut self) {
        self.0.lock().unwrap().push((LOCAL_NETWORK.into(), Show::Open));
    }

    fn open_bin_properties(&mut self) {
        self.0.lock().unwrap().push(("Recycle Bin".into(), Show::Open));
    }

    fn show(&mut self, path: &Path, how: Show) -> Result<(), ShowError> {
        self.0.lock().unwrap().push((path.to_owned(), how));
        self.2.lock().unwrap().push((how, vec![path.to_owned()]));
        Ok(())
    }

    /// As [`SystemDesktop`]'s: a Reveal of several is one call.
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

/// The command that opens the app once process `pid` has exited: this program again, told whom to wait for
/// ([`after_restart`]), which keeps this one's environment.
#[cfg(windows)]
pub fn relaunch_command(pid: u32, exe: &Path, args: &[String], _: &[(String, String)]) -> Command {
    let args: Vec<_> = args.iter().map(std::ffi::OsString::from).collect();
    let mut command = Command::new(exe);
    command.args(if opened_args::only_opens(&args) { Vec::new() } else { args }).env(RESTARTS, pid.to_string());
    command
}

/// The process a restarted Phantom takes over from, in its environment.
#[cfg(windows)]
const RESTARTS: &str = "PHANTOM_RESTARTS";

/// First thing at a start: after a restart, waits for the Phantom before to exit, which would otherwise take this launch for a
/// second one. 20 s at most: one that hangs is then treated as a running one.
#[cfg(windows)]
pub fn after_restart() {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    let Some(pid) = std::env::var(RESTARTS).ok().and_then(|pid| pid.parse().ok()) else { return };
    // SAFETY: at the start of `main`, before any other thread exists.
    unsafe { std::env::remove_var(RESTARTS) };
    // SAFETY: takes no pointer.
    let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if !process.is_null() {
        // SAFETY: just opened, and nobody else's.
        let process = unsafe { OwnedHandle::from_raw_handle(process) };
        // SAFETY: an open process.
        unsafe { WaitForSingleObject(process.as_raw_handle(), 20_000) };
    }
}

/// The command that waits for process `pid` to exit, then opens the app: the bundle (`open -n`, a
/// new instance, since the old one may still be quitting) when `exe` is inside one, else `exe`
/// itself with `args`. `open` doesn't pass this process's environment on, so `env` goes to it as
/// `--env`; a bare binary keeps it. Everything reaches the shell as an argument, never in its script.
#[cfg(not(windows))]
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

#[cfg(test)]
mod tests {
    use super::placed;
    #[cfg(not(windows))]
    use super::relaunch_command;
    #[cfg(not(windows))]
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
    #[cfg(not(windows))]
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
