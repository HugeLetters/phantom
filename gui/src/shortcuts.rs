//! The app's keys, read from the command list (`commands`): [`on_key`] runs them, and the menus,
//! the palette and the tooltips show their hints from the same [`Spec`](crate::commands::Spec), so
//! a hint and its binding can't disagree. A double-click on a row opens it too, but that's a
//! pointer gesture, not a shortcut.
//!
//! | Command    | Keys                           |
//! |------------|--------------------------------|
//! | Open       | ⌘O, Return                     |
//! | Reveal     | ⇧⌘O                            |
//! | Add file…  | ⇧⌘A                            |
//! | Remove     | ⌫ (Delete off macOS), with no confirmation |
//! | Delete     | ⌘⌫ (Ctrl+Delete off macOS), with no confirmation |
//! | Copy       | ⌘C: each selected one's link   |
//! | Resume or Pause | Space, only with the list focused ([`Keys::in_list`], [`on_list_key`]): one key, which does the one [`toggle`](crate::commands::toggle) says |
//! | Undo       | ⌘Z: the newest change          |
//! | Command palette… | ⌘P: the command palette        |
//! | Zoom In, Zoom Out, Actual Size | ⌘+ (also ⌘=), ⌘−, ⌘0: every window's zoom |
//!
//! ⌘ is the platform's primary modifier: Ctrl off macOS, where the hints read as Rune labels a
//! [`rune::Chord`] there ("Ctrl+Shift+O"); macOS's read as its menus ("⇧⌘O"). Off macOS, Remove and
//! Delete (and the file list's Move to Trash) take the Delete key instead, Backspace being only
//! text's there ([`Keys::off_mac`]).
//!
//! With the file list focused, Open, Reveal and ⌘⌫ are the file commands with those keys, about the
//! selected files instead of the torrent (⌘⌫ is Move to Trash, which sets them Off and moves them).
//! ⌫ does nothing there: no key pressed in it reaches the torrent. The torrent list keeps them for torrents.
//!
//! Keys a focused control takes (Return and ⌫ in the link field) are its own: Rune hands the app
//! only those the focused control leaves. A command shows its key only where the key does it
//! ([`Command::keys_in`]): of Resume and Pause, one; in the menu bar, none that the file list or a
//! field has taken.
//!
//! Answered outside the declarations, as no command is behind them (`every_key_the_window_answers_to_is_a_commands`
//! lists the main window's):
//!
//! - ⌘, ⌘W ⌘Q in both windows (`main`): Settings, which is a place, and what every macOS app has. The menu
//!   bar's items for them show them, and the palette's Settings….
//! - Escape: leaves what's open, else clears the selection.
//! - Edit's ⌘X ⌘V ⇧⌘Z ⌘A, macOS's ⌘M ⌘H, off the Mac Alt and F10 (☰): the platform's, Rune's or AppKit's to match.
//! - Arrows, Home, End and Return in a list, a menu, a dialog, the palette or the notices, Space and Return on a
//!   focused control: how each is moved in and pressed. The palette's own are in its tip (`kit::palette`);
//!   ⌘Z with nothing typed there is Undo's, as the palette holds the window's keys.
//!
//! While a menu is open (the row menu, the file menu, the columns menu, the main menu ☰), a key it
//! shows beside an item runs that item, on the menu's selection, and closes the menu, as AppKit's
//! menus do ([`in_menu`], #612; Space on a lit item picks that one, and runs its own only where none is
//! lit, `kit::menu`); every other shortcut waits until it's closed. The palette and
//! the clash dialog take none. The notices popover is modal for the list's keys (#789): while it's
//! open a torrent's or a file's shortcut and Space do nothing, and Escape closes it first; the
//! app's (⌘Z, ⌘P) still run. One rule decides it all, [`overlay::blocks_keys`].

use rune::{ChordKey, ChordMod, Key, KeyEvent, KeyPlatform, Mods, Tx};

use crate::commands::{Command, Context, Focus, OnFiles, OnTorrents, on_files, on_torrents};
use crate::menu::{Menu, Open};
use crate::model::opening::{ask_torrents, press_torrents};
use crate::model::{Phantom, look_at_file};
use crate::overlay::{self, Shortcuts};
use crate::platform::Show;
use crate::ui::Entry;
use crate::views::{file_menu, main_menu, row_menu};

/// A key with the modifiers that must be held, and no others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chord {
    pub key: Named,
    pub cmd: bool,
    pub shift: bool,
}

/// The keys the list uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Named {
    Letter(char),
    Return,
    Space,
    Backspace,
    /// The forward Delete key (⌦ on a Mac).
    Delete,
}

/// A command's keys, the one shown first: the same on every platform, or other ones off macOS.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Keys {
    common: &'static [Chord],
    off_mac: Option<&'static [Chord]>,
    /// Only the focused torrent list has them ([`on_list_key`]), not the window ([`on_key`]).
    pub list_only: bool,
}

impl Keys {
    pub const NONE: Keys = Keys::all(&[]);

    /// `keys` on every platform.
    pub const fn all(keys: &'static [Chord]) -> Keys {
        Keys { common: keys, off_mac: None, list_only: false }
    }

    /// These keys, with `keys` instead off macOS.
    pub const fn off_mac(self, keys: &'static [Chord]) -> Keys {
        Keys { off_mac: Some(keys), ..self }
    }

    /// These keys, only the focused torrent list's.
    pub const fn in_list(self) -> Keys {
        Keys { list_only: true, ..self }
    }

    /// The keys on `platform`.
    pub fn on(self, platform: KeyPlatform) -> &'static [Chord] {
        match self.off_mac {
            Some(keys) if platform != KeyPlatform::Mac => keys,
            _ => self.common,
        }
    }
}

pub const fn chord(key: Named, cmd: bool, shift: bool) -> Chord {
    Chord { key, cmd, shift }
}

/// The platform whose keys this build reads and shows.
pub const PLATFORM: KeyPlatform = KeyPlatform::current();

impl Chord {
    /// As this platform shows it: "⇧⌘O" on macOS, "Ctrl+Shift+O" elsewhere.
    pub fn hint(self) -> String {
        self.hint_on(PLATFORM)
    }

    /// As `platform` shows it, Rune's way: on macOS as its menus do, modifiers in their order (⇧
    /// before ⌘), then the key; elsewhere words joined with "+", Ctrl first.
    pub fn hint_on(self, platform: KeyPlatform) -> String {
        self.rune().label_on(platform)
    }

    /// The same keys as Rune's chord, which knows each platform's labels.
    fn rune(self) -> rune::Chord {
        let key = match self.key {
            Named::Letter(c) => ChordKey::Char(c),
            Named::Space => ChordKey::Char(' '),
            Named::Return => ChordKey::Enter,
            Named::Backspace => ChordKey::Backspace,
            Named::Delete => ChordKey::Delete,
        };
        let mods = [(self.cmd, ChordMod::Primary), (self.shift, ChordMod::Shift)];
        mods.into_iter().filter(|(held, _)| *held).fold(rune::Chord::new(key), |chord, (_, m)| chord.with(m))
    }

    /// As Rune parses a menu's key: "cmd+shift+o".
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn accelerator(self) -> String {
        let key = match self.key {
            Named::Letter(',') => "comma".into(),
            Named::Letter('+' | '=') => "plus".into(),
            Named::Letter('-') => "minus".into(),
            Named::Letter(c) => c.to_string(),
            Named::Return => "enter".into(),
            Named::Space => "space".into(),
            Named::Backspace => "backspace".into(),
            Named::Delete => "delete".into(),
        };
        format!("{}{}{key}", if self.cmd { "cmd+" } else { "" }, if self.shift { "shift+" } else { "" })
    }

    /// Whether `ev` is this chord on this platform.
    pub fn matches(self, ev: &KeyEvent) -> bool {
        self.matches_on(ev, PLATFORM)
    }

    /// Whether `ev` is this chord on `platform`. Option mustn't be held, nor Control on macOS;
    /// elsewhere Control is the primary modifier, which Rune reports as `cmd` and `ctrl` both.
    pub fn matches_on(self, ev: &KeyEvent, platform: KeyPlatform) -> bool {
        let Mods { shift, cmd, alt, ctrl, .. } = ev.mods;
        let (cmd, ctrl) = if platform == KeyPlatform::Mac { (cmd, ctrl) } else { (cmd || ctrl, false) };
        let key = match (&ev.key, self.key) {
            (Key::Command(c), Named::Letter(l)) => c.eq_ignore_ascii_case(&l),
            (Key::Enter, Named::Return) | (Key::Backspace, Named::Backspace) | (Key::Delete, Named::Delete) => true,
            (Key::Text(t), Named::Space) => t == " ",
            _ => false,
        };
        // A Cmd letter arrives as `Key::Command` whether or not `mods.cmd` says so.
        let cmd_held = cmd || matches!(ev.key, Key::Command(_));
        // ⌘+ is ⇧⌘= on a US keyboard, ⌘= is the same key without ⇧: the sign decides, not ⇧.
        let shift_free = matches!(self.key, Named::Letter('+' | '=' | '-'));
        key && cmd_held == self.cmd && (shift == self.shift || shift_free) && !alt && !ctrl
    }

    /// The chord `ev` is on this platform, if it's one of the keys a command can have.
    pub fn of(ev: &KeyEvent) -> Option<Chord> {
        let key = match &ev.key {
            Key::Command(c) => Named::Letter(c.to_ascii_lowercase()),
            Key::Enter => Named::Return,
            Key::Backspace => Named::Backspace,
            Key::Delete => Named::Delete,
            Key::Text(t) if t == " " => Named::Space,
            _ => return None,
        };
        let cmd = ev.mods.cmd || (ev.mods.ctrl && PLATFORM != KeyPlatform::Mac) || matches!(ev.key, Key::Command(_));
        Some(chord(key, cmd, ev.mods.shift)).filter(|c| c.matches(ev))
    }

    /// The key event that is this chord, as this platform's Rune reports it: off macOS the
    /// primary modifier is the Control key, `cmd` and `ctrl` both. The main menu sends it for an
    /// item of macOS's that hands the window its key.
    pub fn event(self) -> KeyEvent {
        let key = match self.key {
            Named::Letter(c) => Key::Command(c),
            Named::Space => Key::Text(" ".into()),
            Named::Return => Key::Enter,
            Named::Backspace => Key::Backspace,
            Named::Delete => Key::Delete,
        };
        let ctrl = self.cmd && PLATFORM != KeyPlatform::Mac;
        KeyEvent { key, mods: Mods { shift: self.shift, cmd: self.cmd, ctrl, ..Mods::default() } }
    }
}

/// The command's keys, the shown one first.
#[cfg(test)]
pub fn keys(command: impl Into<Command>) -> &'static [Chord] {
    command.into().spec().keys
}

/// The command's keys on `platform`.
#[cfg(test)]
pub fn keys_on(command: impl Into<Command>, platform: KeyPlatform) -> &'static [Chord] {
    command.into().keys().on(platform)
}

/// The hint of a command whose keys do it whatever is selected: its first key. Where that isn't
/// known, [`Command::hint`].
pub fn hint(command: impl Into<Command>) -> String {
    let command = command.into();
    command.spec().keys.first().unwrap_or_else(|| panic!("{command:?} has no key")).hint()
}

/// The keys of [`hint`], one each.
pub fn keycaps(command: impl Into<Command>) -> Vec<String> {
    command.into().spec().keys.first().map(|k| k.rune().keycaps_on(PLATFORM)).unwrap_or_default()
}

/// The command `ev` is in the main window (a torrent's or the app's), if any; not one of the focused
/// list's alone, which [`on_list_key`] runs.
pub fn command_of(ev: &KeyEvent) -> Option<Command> {
    let pressed = |c: &Command| !c.keys().list_only && c.spec().keys.iter().any(|k| k.matches(ev));
    Command::all().filter(|c| !matches!(c, Command::Files(_) | Command::Sheet(_))).find(pressed)
}

/// A hint written as macOS shows it ("⇧⌘A", "⌘↩"), as this platform shows it: for tests, which
/// spell the keys the Mac's way.
#[cfg(test)]
pub fn shown(mac: &str) -> String {
    let (shift, rest) = mac.strip_prefix('⇧').map_or((false, mac), |rest| (true, rest));
    let (cmd, key) = rest.strip_prefix('⌘').map_or((false, rest), |rest| (true, rest));
    let key = match key {
        "↩" => Named::Return,
        "⌫" => Named::Backspace,
        "Space" => Named::Space,
        letter => match letter.chars().collect::<Vec<_>>()[..] {
            [c] => Named::Letter(c.to_ascii_lowercase()),
            _ => panic!("{mac:?} is no hint"),
        },
    };
    chord(key, cmd, shift).hint()
}

/// The command in the torrent list whose shown hint is `hint`, if any.
#[cfg(test)]
pub fn by_hint(shown: &str) -> Option<Command> {
    Command::all()
        .filter(|c| !matches!(c, Command::Files(_) | Command::Sheet(_)))
        .find(|c| c.spec().keys.first().is_some_and(|k| k.hint() == shown))
}

/// Runs the shortcut `ev` is, while no overlay holds it ([`overlay::blocks_keys`]: a menu, the
/// palette, a dialog, and for the list's keys the notices popover); whether it was one. An open
/// menu's own keys are [`in_menu`]'s.
pub fn on_key(s: &mut Phantom, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(command) = command_of(ev).filter(|c| s.mounted.offers(*c)) else { return false };
    let keys = match command {
        Command::App(_) => Shortcuts::App,
        Command::Torrents(_) | Command::Files(_) | Command::Sheet(_) => Shortcuts::List,
    };
    if overlay::blocks_keys(s, keys) {
        return false;
    }
    // Return is a direct request: an Open of a gone location says so; the ⌘ keys stay silent (#312).
    match (command, ev.key == Key::Enter) {
        (Command::Torrents(OnTorrents::Open), true) => open_by_return(s),
        (Command::Torrents(c), _) => run(s, c, tx),
        (Command::App(c), _) => crate::commands::run_in_app(s, c, tx),
        (Command::Files(_) | Command::Sheet(_), _) => unreachable!("the torrent list's keys are no file or sheet command's"),
    }
    true
}

/// A key while a menu is open: the item that shows it beside its label, in the menu or any of its
/// submenus, runs as its pick does, which closes the menu; one greyed does nothing. Whether the
/// menu showed it. What's matched is the hint drawn, so a key does only what the menu says. The
/// columns menu shows no keys.
pub fn in_menu(s: &mut Phantom, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Menu::Open(open) = s.menu else { return false };
    let Some(hint) = Chord::of(ev).map(Chord::hint) else { return false };
    let (entries, pick): (_, fn(&mut Phantom, &str, &mut Tx)) = match open {
        Open::Row { .. } => (row_menu::drawn(s, open), row_menu::pick),
        Open::File { .. } => (file_menu::drawn(s), file_menu::pick),
        Open::Main => (main_menu::drawn(s), main_menu::pick),
        Open::Columns { .. } => return false,
    };
    match showing(&entries, &hint) {
        Some((id, true)) => pick(s, &id, tx),
        Some((_, false)) => {}
        None => return false,
    }
    true
}

/// The entry of `entries`, or of their submenus, that shows `hint`: its id, and whether it can be
/// picked.
fn showing(entries: &[Entry], hint: &str) -> Option<(String, bool)> {
    let shows = |h: &Option<String>| h.as_deref() == Some(hint);
    entries.iter().find_map(|entry| match entry {
        Entry::Choice { id, hint: h, .. } if shows(h) => Some((id.to_string(), true)),
        Entry::Disabled { id, hint: h, .. } if shows(h) => Some((id.to_string(), false)),
        Entry::Sub { entries, .. } => showing(entries, hint),
        Entry::Choice { .. } | Entry::Disabled { .. } | Entry::Separator => None,
    })
}

/// Return's or a double-click's Open in the torrent list: every selected torrent the service lists
/// Open for, by Open's own selection rule (`Context::any`), none if none is. Not by Open's `when`
/// whole: its disk look is left out, since a direct request for a location that's gone says so
/// (#312).
pub fn open_by_return(s: &mut Phantom) {
    if Context::main(s, Focus::List).any(OnTorrents::Open) {
        ask_torrents(s, &crate::model::selection(s), Show::Open);
    }
}

/// A key only the focused torrent list has ([`Keys::in_list`]: Space, which pauses or resumes the
/// selection), before the list itself sees it: once per press. Whether it was one.
pub fn on_list_key(s: &mut Phantom, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let matches = |keys: &[Chord]| keys.iter().any(|k| k.matches(ev));
    let mut own = OnTorrents::ALL.into_iter().filter(|c| c.decl().keys.list_only && matches(c.spec().keys)).peekable();
    if own.peek().is_none() || overlay::blocks_keys(s, Shortcuts::List) {
        return false;
    }
    let ctx = Context::main(s, Focus::List);
    if let Some(command) = own.find(|c| matches(Command::from(*c).keys_in(&ctx)) && !tx.key_repeat()) {
        run(s, command, tx);
    }
    true
}

/// The shortcuts while the file list has focus: Open, Reveal and ⌘⌫ act on the selected files, where
/// the file menu offers them, and are the list's even where it doesn't (nothing is selected, or the
/// file is off disk). ⌫, which no file command has, does nothing (#1794): a key pressed there never reaches the
/// torrent. Whether it was one of either.
pub fn on_file_key(s: &mut Phantom, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if overlay::blocks_keys(s, Shortcuts::List) {
        return false;
    }
    let pressed = OnFiles::ALL.into_iter().find(|c| c.spec().keys.iter().any(|k| k.matches(ev)));
    let Some(command) = pressed.filter(|c| s.mounted.offers(*c)) else {
        return matches!(command_of(ev), Some(Command::Torrents(_)));
    };
    look_at_file(s);
    if on_files(s).contains(&command) {
        command.run(s, tx);
    }
    true
}

/// What a torrent command's key does to the selection: Open and Reveal looking at the disk first;
/// each only where it's offered (`Command::offer`), as the row menu offers it.
fn run(s: &mut Phantom, command: OnTorrents, tx: &mut Tx) {
    match command {
        OnTorrents::Open => press_torrents(s, Show::Open),
        OnTorrents::Reveal => press_torrents(s, Show::Reveal),
        other if on_torrents(s).contains(&other) => crate::commands::run_on_torrents(s, other, &crate::model::selection(s), tx),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{InApp, OnFiles};

    /// Every key of every command of the main window is that command's and no other's, and every hint
    /// names its own, whichever of Resume and Pause their one key does.
    #[test]
    fn each_key_and_hint_is_its_commands_alone() {
        let all = || Command::all().filter(|c| !matches!(c, Command::Files(_) | Command::Sheet(_)));
        for toggle in [OnTorrents::Resume, OnTorrents::Pause] {
            let ctx = Context { toggle, ..Context::empty(crate::windows::Which::Main, Focus::List) };
            for command in all() {
                for key in command.keys_in(&ctx) {
                    let theirs: Vec<Command> = all().filter(|c| c.keys_in(&ctx).iter().any(|k| k.matches(&key.event()))).collect();
                    assert_eq!(theirs, [command], "{key:?}");
                    // The window's, or the focused list's alone.
                    assert_eq!(command_of(&key.event()), Some(command).filter(|c| !c.keys().list_only), "{key:?}");
                }
                if let Some(shown) = command.hint(&ctx) {
                    assert_eq!(all().filter(|c| c.hint(&ctx).as_ref() == Some(&shown)).collect::<Vec<_>>(), [command], "{shown}");
                }
            }
        }
    }

    /// The hints of a few commands' keys as `platform` shows them, Open's second key last.
    fn hints_on(platform: KeyPlatform) -> Vec<String> {
        let commands: [Command; 7] = [
            OnTorrents::Open.into(),
            OnTorrents::Reveal.into(),
            InApp::AddFile.into(),
            OnTorrents::Remove.into(),
            OnTorrents::Delete.into(),
            InApp::Undo.into(),
            InApp::Palette.into(),
        ];
        let mut hints: Vec<String> = commands.into_iter().map(|c| keys_on(c, platform)[0].hint_on(platform)).collect();
        hints.push(keys_on(OnTorrents::Open, platform)[1].hint_on(platform));
        hints.extend([keys_on(OnTorrents::Pause, platform)[0], chord(Named::Letter(','), true, false)].map(|k| k.hint_on(platform)));
        hints
    }

    #[test]
    fn hints_read_as_macos_menus_show_them() {
        assert_eq!(hints_on(KeyPlatform::Mac), ["⌘O", "⇧⌘O", "⇧⌘A", "⌫", "⌘⌫", "⌘Z", "⌘P", "↩", "Space", "⌘,"]);
    }

    /// Off macOS, Ctrl is the primary modifier, the keys are words, and Remove and Delete take the
    /// Delete key.
    #[test]
    fn hints_read_with_ctrl_on_linux() {
        assert_eq!(
            hints_on(KeyPlatform::Linux),
            ["Ctrl+O", "Ctrl+Shift+O", "Ctrl+Shift+A", "Delete", "Ctrl+Delete", "Ctrl+Z", "Ctrl+P", "Enter", "Space", "Ctrl+,"]
        );
    }

    /// The hints shown are this platform's, and tests' Mac spelling reads as them.
    #[test]
    fn hints_are_this_platforms() {
        assert_eq!(hint(InApp::Palette), keys(InApp::Palette)[0].hint_on(PLATFORM));
        assert_eq!(shown("⇧⌘A"), hint(InApp::AddFile));
        assert_eq!(shown("⌘O"), hint(OnTorrents::Open));
        assert_eq!(shown("↩"), keys(OnTorrents::Open)[1].hint());
    }

    /// Remove is ⌫ and Delete ⌘⌫ on macOS; elsewhere Delete and Ctrl+Delete, and Backspace is
    /// nothing of the list's. The file list's Move to Trash follows Delete's.
    #[test]
    fn remove_and_delete_take_the_delete_key_off_macos() {
        let on = |c: Command, platform| keys_on(c, platform).iter().map(|k| k.hint_on(platform)).collect::<Vec<_>>();
        let (remove, delete, trash) = (OnTorrents::Remove.into(), OnTorrents::Delete.into(), OnFiles::MoveToTrash.into());
        assert_eq!([on(remove, KeyPlatform::Mac), on(delete, KeyPlatform::Mac), on(trash, KeyPlatform::Mac)], [["⌫"], ["⌘⌫"], ["⌘⌫"]]);
        let linux = [on(remove, KeyPlatform::Linux), on(delete, KeyPlatform::Linux), on(trash, KeyPlatform::Linux)];
        assert_eq!(linux, [["Delete"], ["Ctrl+Delete"], ["Ctrl+Delete"]]);
        let ctrl = Mods { cmd: true, ctrl: true, ..Mods::default() };
        let delete_key = |mods| KeyEvent { key: Key::Delete, mods };
        let backspace = |mods| KeyEvent { key: Key::Backspace, mods };
        let pressed = |ev: &KeyEvent, platform| {
            [remove, delete].into_iter().filter(|c| keys_on(*c, platform).iter().any(|k| k.matches_on(ev, platform))).collect::<Vec<_>>()
        };
        assert_eq!(pressed(&delete_key(Mods::default()), KeyPlatform::Linux), [remove]);
        assert_eq!(pressed(&delete_key(ctrl), KeyPlatform::Linux), [delete]);
        assert_eq!(pressed(&backspace(Mods::default()), KeyPlatform::Linux), []);
        assert_eq!(pressed(&backspace(ctrl), KeyPlatform::Linux), []);
        let cmd = Mods { cmd: true, logo: true, ..Mods::default() };
        assert_eq!(pressed(&backspace(Mods::default()), KeyPlatform::Mac), [remove]);
        assert_eq!(pressed(&backspace(cmd), KeyPlatform::Mac), [delete]);
        assert_eq!(pressed(&delete_key(Mods::default()), KeyPlatform::Mac), []);
        // This build's keys are its platform's.
        assert_eq!(keys(OnTorrents::Remove), keys_on(remove, PLATFORM));
    }

    /// Ctrl+P as each platform's Rune reports it: Control with the primary modifier off macOS,
    /// Control alone on macOS (a letter there with ⌘ also held, at worst).
    #[test]
    fn ctrl_p_is_the_palettes_off_macos_only() {
        let palette = keys(InApp::Palette)[0];
        let ctrl_p = KeyEvent { key: Key::Command('p'), mods: Mods { cmd: true, ctrl: true, ..Mods::default() } };
        assert!(palette.matches_on(&ctrl_p, KeyPlatform::Linux), "Ctrl+P on Linux");
        assert!(palette.matches_on(&ctrl_p, KeyPlatform::Windows), "Ctrl+P on Windows");
        let mac_ctrl_p = KeyEvent { key: Key::Text("p".into()), mods: Mods { ctrl: true, ..Mods::default() } };
        assert!(!palette.matches_on(&mac_ctrl_p, KeyPlatform::Mac), "Ctrl+P on macOS");
        assert!(!palette.matches_on(&ctrl_p, KeyPlatform::Mac), "⌃⌘P on macOS");
        let cmd_p = KeyEvent { key: Key::Command('p'), mods: Mods { cmd: true, logo: true, ..Mods::default() } };
        assert!(palette.matches_on(&cmd_p, KeyPlatform::Mac), "⌘P on macOS");
        let ctrl_shift_p = KeyEvent { key: Key::Command('p'), mods: Mods { shift: true, ..ctrl_p.mods } };
        assert!(!palette.matches_on(&ctrl_shift_p, KeyPlatform::Linux), "Shift makes it another key");
    }

    /// Option, Control or a missing modifier make it another key.
    #[test]
    fn a_chord_needs_exactly_its_modifiers() {
        // Remove's key: ⌫ on macOS, Delete elsewhere; with ⌘ (Ctrl), Delete's.
        let backspace = |mods| KeyEvent { key: keys(OnTorrents::Remove)[0].event().key.clone(), mods };
        assert_eq!(command_of(&backspace(Mods::default())), Some(OnTorrents::Remove.into()));
        assert_eq!(command_of(&backspace(Mods { cmd: true, ..Mods::default() })), Some(OnTorrents::Delete.into()));
        assert_eq!(command_of(&backspace(Mods { alt: true, ..Mods::default() })), None);
        assert_eq!(
            command_of(&KeyEvent { key: Key::Command('o'), mods: Mods { shift: true, ..Mods::default() } }),
            Some(OnTorrents::Reveal.into())
        );
        assert_eq!(command_of(&KeyEvent { key: Key::Down, mods: Mods::default() }), None, "↓ alone moves the selection");
        let z = |shift| KeyEvent { key: Key::Command('z'), mods: Mods { shift, ..Mods::default() } };
        assert_eq!((command_of(&z(false)), command_of(&z(true))), (Some(InApp::Undo.into()), None), "no redo");
    }
}
