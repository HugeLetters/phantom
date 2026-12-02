//! The band's main menu (☰), where the OS has no menu bar (`platform::band`): the menu bar's
//! menus (`menu_bar::build`), each a submenu of one pull-down under its button, File, Edit,
//! Torrent, View and Window, then the app menu's own items (Settings…, Quit Phantom). The items,
//! their keys and their greying are the menu bar's, read from the same declaration; what's macOS's
//! alone (About, Hide; Help, whose search is AppKit's) is left out, and so is a menu left empty.
//! An item of macOS's does what AppKit does with it on the Mac (`menu_bar::Elsewhere`): Edit's send
//! their key to the window.
//!
//! It takes the keyboard while open, so Edit acts on the list, not on a field: as the menu bar does
//! with the list focused. A click on its button, F10 or a tap of Alt alone opens it; the kit closes
//! it on Escape or a press outside.

use rune::{El, Key, KeyEvent, Modifier, Tx};

use crate::menu::{Event, Menu, Open};
use crate::menu_bar::{self, Around, Elsewhere, Item, Keys, Own};
use crate::model::Phantom;
use crate::overlay::Overlay;
use crate::ui::{Entry, Icon, Ui};
use crate::windows::Which;

/// What the menu bar would be for the main window in front: the band's is the main window's.
const AROUND: Around = Around { front: Some(Which::Main), panel: false };

/// The main menu's open submenus: a menu (File ▸), and in it a submenu (View ▸ Columns ▸).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Subs {
    top: Option<String>,
    inner: Option<String>,
    alt: Tap,
}

/// A tap of the left Alt: down on its own, then released.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Tap {
    #[default]
    Idle,
    /// Alt went down on its own and nothing came since: its release opens the menu.
    Down,
    /// Alt was released. The menu opens in the frame's `poll` ([`settle`]), once what was queued
    /// with the release has been handled: a window losing focus sends the modifiers' release
    /// first (winit on Wayland and X11), and that is no tap.
    Released,
}

/// The main menu's button's key.
pub const BUTTON: &str = "main-menu-button";

/// The main menu's button, in the band, with the menu under it while it's open.
pub fn button(s: &Phantom, ui: &Ui, overlays: &mut Vec<El>) -> El {
    let open = s.menu == Menu::Open(Open::Main);
    let trigger = rune_kit::IconButton::new(ui.icon(Icon::Menu))
        .variant(rune_kit::IconButtonVariant::Ghost)
        .label(client::display::main_menu())
        .on_press(|s: &mut Phantom| toggle(s));
    let trigger = crate::ui::keyed_el(BUTTON, ui.glyph_el(trigger));
    let entries = drawn(s);
    let on_sub = |s: &mut Phantom, id: &str, open: bool| s.main_menu.set(id, open);
    let close = |s: &mut Phantom| close(s);
    ui.pull_down("main-menu", trigger, open, entries, pick, on_sub, close, overlays)
}

/// The main menu's entries, as it's drawn now.
pub fn drawn(s: &Phantom) -> Vec<Entry> {
    entries(&menu_bar::build(s, AROUND), &s.main_menu)
}

/// Opens the main menu, over whatever else was open, or closes it.
pub fn toggle(s: &mut Phantom) {
    match s.menu == Menu::Open(Open::Main) {
        true => close(s),
        false => crate::overlay::open_menu(s, Open::Main),
    }
}

fn close(s: &mut Phantom) {
    s.menu = s.menu.then(Event::Close);
    s.main_menu = Subs::default();
}

/// Whether something modal is up that F10 and Alt must leave alone: opening the main menu closes
/// the other overlays, and closing the clash dialog abandons its pending Move (`moving::abandon`).
fn blocked(s: &Phantom) -> bool {
    matches!(crate::overlay::up(s), Some(Overlay::Clash | Overlay::Palette))
}

/// F10, or the left Alt pressed and let go with nothing between (the menu follows in [`settle`]),
/// opens the main menu where the band has one, and closes it; whether it was one of those. Neither does anything while the
/// clash dialog or the palette is up. Any other key, before the main window's own keys see it, ends
/// an Alt's tap ([`interrupt`]), and so do a press of the pointer and the window losing focus
/// ([`cancel_tap`]). The right Alt is AltGr on many layouts: no tap.
pub fn on_key(s: &mut Phantom, ev: &KeyEvent) -> bool {
    if !s.frame.menu() {
        return false;
    }
    if blocked(s) {
        s.main_menu.alt = Tap::Idle;
        return false;
    }
    let alt = |m: &Modifier| matches!(m, Modifier::AltLeft);
    match &ev.key {
        Key::Function(10) if ev.mods == rune::Mods::default() => toggle(s),
        Key::Modifier { modifier, pressed: true } if alt(modifier) => {
            // Alone: no other modifier held with it.
            let rune::Mods { shift, cmd, ctrl, logo, .. } = ev.mods;
            s.main_menu.alt = if shift || cmd || ctrl || logo { Tap::Idle } else { Tap::Down };
            return false;
        }
        Key::Modifier { modifier, pressed: false } if alt(modifier) && s.main_menu.alt == Tap::Down => {
            s.main_menu.alt = Tap::Released;
        }
        _ => {
            s.main_menu.alt = Tap::Idle;
            return false;
        }
    }
    true
}

/// Opens or closes the main menu for a tap of Alt that was released, if nothing ended it since:
/// `poll` calls this after the frame's queued input, so a focus loss queued with the release
/// ([`cancel_tap`]) comes first. Whether the menu changed.
pub fn settle(s: &mut Phantom) -> bool {
    // Rune limitation: a release it synthesizes from a `PhysicalInput::Modifiers` change (what
    // winit sends on Wayland's `leave` and before X11's key-ups) is indistinguishable from a real
    // key-up, so `on_key` can't toggle at once. Once Rune marks synthesized releases
    // (anomalyco/rune#3105), a real one can toggle directly and this deferral can go.
    let released = s.main_menu.alt == Tap::Released;
    if released {
        s.main_menu.alt = Tap::Idle;
        if s.frame.menu() && !blocked(s) {
            toggle(s);
        }
    }
    released
}

/// Ends a tap of Alt: a press of the pointer between Alt's press and its release, or the window
/// losing focus (Rune then releases every held modifier, as Alt+Tab does), is no tap.
pub fn cancel_tap(s: &mut Phantom) {
    s.main_menu.alt = Tap::Idle;
}

/// A key the window sees before anything takes it: one that isn't Alt's own ends its tap, so Alt+F
/// typed into a field opens nothing.
pub fn interrupt(s: &mut Phantom, ev: &KeyEvent) {
    if !matches!(ev.key, Key::Modifier { .. }) {
        s.main_menu.alt = Tap::Idle;
    }
}

impl Subs {
    /// `menu`'s submenu open (Torrent ▸), as a scene shows it.
    pub fn at(menu: &str) -> Subs {
        Subs { top: Some(format!("{MENU}{menu}")), ..Subs::default() }
    }

    /// `menu`'s submenu `sub` open in it (View ▸ Columns ▸), as a scene shows it.
    pub fn inside(menu: &str, sub: &str) -> Subs {
        Subs { inner: Some(format!("{SUB}{menu}:{sub}")), ..Subs::at(menu) }
    }

    /// What a submenu's row asks: open or close it. A menu's (File ▸) closes whatever was open in
    /// the one before.
    fn set(&mut self, id: &str, open: bool) {
        let id = Some(id.to_owned());
        if id.as_deref().is_some_and(|id| id.starts_with(MENU)) {
            if open || self.top == id {
                self.inner = None;
                self.top = open.then_some(id).flatten();
            }
        } else if open || self.inner == id {
            self.inner = open.then_some(id).flatten();
        }
    }
}

/// The ids of a menu's submenu (`menu:File`) and of a submenu in one (`sub:View:Columns`).
const MENU: &str = "menu:";
const SUB: &str = "sub:";

/// The main menu for `menus`, the menu bar's: a submenu each, the app menu's items after them,
/// each submenu open as `subs` says.
pub fn entries(menus: &[menu_bar::Menu], subs: &Subs) -> Vec<Entry> {
    let (app, rest): (Vec<_>, Vec<_>) = menus.iter().partition(|m| m.name == "Phantom");
    let mut entries: Vec<Entry> = rest
        .into_iter()
        .filter_map(|menu| {
            let items = items(menu, subs);
            let id = format!("{MENU}{}", menu.name);
            let open = subs.top.as_deref() == Some(&id);
            (!items.is_empty()).then(|| Entry::Sub { id: id.into(), label: menu.name.into(), icon: None, entries: items, open })
        })
        .collect();
    entries.push(Entry::Separator);
    entries.extend(app.into_iter().flat_map(|menu| items(menu, subs)));
    tidy(entries)
}

/// A menu's items as the main menu shows them, separators where the menu bar has them.
fn items(menu: &menu_bar::Menu, subs: &Subs) -> Vec<Entry> {
    let entries = menu.items.iter().filter_map(|item| match item {
        Item::Separator => Some(Entry::Separator),
        Item::Own(own) => Some(own_entry(own, None)),
        Item::Submenu { title, enabled: false, .. } => Some(Entry::Disabled {
            id: format!("{SUB}{}:{title}", menu.name).into(),
            label: (*title).into(),
            hint: None,
            icon: None,
            checked: None,
        }),
        Item::Submenu { title, enabled: true, items } => {
            let id = format!("{SUB}{}:{title}", menu.name);
            let open = subs.inner.as_deref() == Some(&id);
            let entries = items.iter().map(|own| own_entry(own, Some(own.checked))).collect();
            Some(Entry::Sub { id: id.into(), label: (*title).into(), icon: None, entries, open })
        }
        Item::Standard { shown: false, .. } | Item::Standard { elsewhere: Elsewhere::MacOnly, .. } => None,
        Item::Standard { action, title, keys, enabled, .. } => Some(choice(action, title, Some(keys.hint()), *enabled, None, None)),
        Item::System { elsewhere: Elsewhere::MacOnly, .. } => None,
        Item::System { title, keys, .. } => Some(choice(title, title, keys.map(|k| k.hint()), true, None, None)),
    });
    tidy(entries.collect())
}

/// One of Phantom's own items, with its command's icon (Torrent ▸ shows the row menu's): `checked`,
/// in a submenu of ticks (View ▸ Columns), with the check in its gutter instead.
fn own_entry(own: &Own, checked: Option<bool>) -> Entry {
    let hint = match own.keys {
        Keys::None => None,
        Keys::Matched(k) | Keys::Shown(k) => Some(k.hint()),
    };
    let icon = match checked {
        Some(on) => on.then_some(Icon::Check),
        None => own.icon,
    };
    choice(&own.id, &own.title, hint, own.enabled, icon, checked)
}

/// The room after a key hint, so that it ends where a submenu row's arrow does: the kit draws the
/// arrow's glyph inside a 16 pt box, a few points in from the row's edge, and a hint at the edge.
/// Thin spaces, which the menu's width counts too.
pub const HINT_END: char = '\u{2009}';
const HINT_ROOM: usize = 3;

fn choice(id: &str, label: &str, hint: Option<String>, enabled: bool, icon: Option<Icon>, checked: Option<bool>) -> Entry {
    let hint = hint.map(|h| h + &HINT_END.to_string().repeat(HINT_ROOM));
    let (id, label) = (id.to_owned().into(), label.to_owned());
    match enabled {
        true => Entry::Choice { id, label, hint, icon, checked },
        false => Entry::Disabled { id, label, hint, icon, checked },
    }
}

/// No separator first, last, or next to another: what was between them was left out.
fn tidy(entries: Vec<Entry>) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::with_capacity(entries.len());
    for entry in entries {
        let after_one = out.last().is_none_or(|e| matches!(e, Entry::Separator));
        if !(matches!(entry, Entry::Separator) && after_one) {
            out.push(entry);
        }
    }
    if matches!(out.last(), Some(Entry::Separator)) {
        out.pop();
    }
    out
}

/// What a pick in the main menu does: a submenu's row opens it; any other item closes the menu and
/// runs as the menu bar's would, if the menu bar still offers it.
pub fn pick(s: &mut Phantom, id: &str, tx: &mut Tx) {
    if id.starts_with(MENU) || id.starts_with(SUB) {
        // A click on a submenu's row closed every open submenu, its own menu among them, as it
        // does for any pick; the row is in that menu, so it opens again with the row's submenu.
        if let Some((menu, _)) = id.strip_prefix(SUB).and_then(|rest| rest.split_once(':')) {
            s.main_menu.set(&format!("{MENU}{menu}"), true);
        }
        return s.main_menu.set(id, true);
    }
    close(s);
    let menus = menu_bar::build(s, AROUND);
    let items = menus.iter().flat_map(|m| &m.items);
    for item in items {
        match item {
            Item::Own(own) if own.id == id => return menu_bar::run(s, &own.pick, AROUND, tx),
            Item::Submenu { items, .. } => {
                if let Some(own) = items.iter().find(|own| own.id == id) {
                    return menu_bar::run(s, &own.pick, AROUND, tx);
                }
            }
            Item::Standard { action, keys, enabled, shown, elsewhere, .. } if *action == id => {
                return elsewhere_does(s, elsewhere, *keys, *enabled && *shown, tx);
            }
            Item::System { title, keys: Some(keys), elsewhere, .. } if *title == id => {
                return elsewhere_does(s, elsewhere, *keys, true, tx);
            }
            Item::System { title, elsewhere: Elsewhere::Pick(p), .. } if *title == id => return menu_bar::run(s, p, AROUND, tx),
            Item::Own(_) | Item::Separator | Item::Standard { .. } | Item::System { .. } => {}
        }
    }
}

/// An item of macOS's, picked in the main menu: its key to the window, or its pick.
fn elsewhere_does(s: &mut Phantom, elsewhere: &Elsewhere, keys: crate::shortcuts::Chord, enabled: bool, tx: &mut Tx) {
    match elsewhere {
        Elsewhere::Key if enabled => tx.send_key(keys.event()),
        Elsewhere::Pick(pick) => menu_bar::run(s, pick, AROUND, tx),
        Elsewhere::Key | Elsewhere::MacOnly => {}
    }
}
