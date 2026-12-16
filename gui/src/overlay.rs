//! The overlays that open over the page: the status bar's popovers (its notices', and why it's hard to
//! reach, #9), the menus (the row
//! menu, the file menu), the clash dialog of a Move (#24), the dialog that asks before many are
//! opened at once, and the command palette (#33). One at a time, by one rule: opening one closes
//! the others ([`opening`]), but for the clash dialog, which it only hides: its Move waits, and the
//! dialog is back once nothing else is up. A Move's question beats what the person opened to look
//! at: a clash dialog whose answer comes closes the popover, a menu or the palette. Questions don't
//! interrupt each other: it waits behind the open dialog, as a second Move's waits behind the
//! first's (#788). The dialog Resume asks in at Files don't match is a question too: it hides
//! as the clash dialog does, and waits behind both. Move to Folder…'s list of folders (#358) is the
//! person's, as the open dialog is. Each keeps its own machine; this only says which closes which.
//!
//! | opening ↓ / closes → | popover | menu | clash dialog | Resume dialog | open dialog | folders | palette |
//! |---|---|---|---|---|---|---|---|
//! | popover (a click; either closes the other) | | ✓ | hides | hides | ✓ | ✓ | ✓ |
//! | menu | ✓ | | hides | hides | ✓ | ✓ | ✓ |
//! | clash dialog (a Move's answer) | ✓ | ✓ | | hides | waits for it | waits for it | ✓ |
//! | Resume dialog (Resume at Files don't match) | ✓ | ✓ | waits for it | | waits for it | waits for it | ✓ |
//! | open dialog (Open of many) | ✓ | ✓ | hides | hides | | ✓ | ✓ |
//! | folders (Move to Folder…) | ✓ | ✓ | hides | hides | ✓ | | ✓ |
//! | palette (⌘P) | ✓ | ✓ | hides | hides | ✓ | ✓ | |

use crate::menu;
use crate::model::Phantom;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlay {
    Notices,
    /// Why it's hard to reach (#9).
    Reach,
    Menu,
    Clash,
    /// The dialog Resume asks in at Files don't match.
    Replace,
    /// The dialog that asks before many items are opened at once.
    OpenMany,
    /// Move to Folder…'s list of the torrent's folders (#358).
    Folders,
    Palette,
}

impl Overlay {
    pub const ALL: [Overlay; 8] = [
        Overlay::Notices,
        Overlay::Reach,
        Overlay::Menu,
        Overlay::Clash,
        Overlay::Replace,
        Overlay::OpenMany,
        Overlay::Folders,
        Overlay::Palette,
    ];
}

/// What opening `which` closes: every other overlay, but the open dialog and the list of folders for
/// a clash dialog, which waits behind them (a question doesn't interrupt another).
pub fn closes(which: Overlay) -> impl Iterator<Item = Overlay> {
    Overlay::ALL.into_iter().filter(move |o| {
        *o != which && !(matches!(which, Overlay::Clash | Overlay::Replace) && matches!(o, Overlay::OpenMany | Overlay::Folders))
    })
}

/// `which` is opening: closes every other one. Call it as it opens.
pub fn opening(s: &mut Phantom, which: Overlay) {
    for other in closes(which) {
        match other {
            Overlay::Notices => {
                s.bar.close();
            }
            Overlay::Reach => s.reach_open = false,
            Overlay::Menu => s.menu = s.menu.then(menu::Event::Close),
            // Hidden, not closed: its Move waits, and it's back once nothing else is up (#788).
            Overlay::Clash => {}
            // Hidden likewise: Resume's question waits, and it's back once nothing else is up.
            Overlay::Replace => {}
            // Nothing opened.
            Overlay::OpenMany => s.open_many = None,
            // Closed: its files stay where they are.
            Overlay::Folders => s.placing.folders = None,
            Overlay::Palette => crate::model::palette::close(s),
        }
    }
}

/// The overlay drawn now, if any: the menu, else the popover; the clash dialog only when none of
/// the others is up. At most one, whatever the machines say.
pub fn up(s: &Phantom) -> Option<Overlay> {
    if s.open_many.is_some() {
        Some(Overlay::OpenMany)
    } else if s.placing.folders.is_some() {
        Some(Overlay::Folders)
    } else if s.menu.is_open() {
        Some(Overlay::Menu)
    } else if s.palette.is_open() {
        Some(Overlay::Palette)
    } else if s.bar.is_open() {
        Some(Overlay::Notices)
    } else if s.reach_open {
        Some(Overlay::Reach)
    } else if s.moving.dialog().is_some() {
        Some(Overlay::Clash)
    } else if s.replacing.dialog().is_some() {
        Some(Overlay::Replace)
    } else {
        None
    }
}

/// The window's keys an overlay may hold: the list's (a torrent's or a file's shortcut, Space), or
/// the app's (⌘Z, ⌘P, Add file…).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcuts {
    List,
    App,
}

/// Whether the overlay up holds `keys`: every one holds the list's, the status bar's popovers too, which
/// are modal for them (#789); the app's wait for all but those, so ⌘Z still undoes under one.
/// Escape is the popover's first ([`crate::bar::Bar::close`]).
pub fn blocks_keys(s: &Phantom, keys: Shortcuts) -> bool {
    match (up(s), keys) {
        (None, Shortcuts::List | Shortcuts::App) | (Some(Overlay::Notices | Overlay::Reach), Shortcuts::App) => false,
        (Some(Overlay::Notices | Overlay::Reach), Shortcuts::List) => true,
        (
            Some(Overlay::Menu | Overlay::Clash | Overlay::Replace | Overlay::OpenMany | Overlay::Folders | Overlay::Palette),
            Shortcuts::List | Shortcuts::App,
        ) => true,
    }
}

/// A click on the status bar's notice: the popover opens over whatever else was open.
pub fn press_notices(s: &mut Phantom) {
    s.bar.press();
    if s.bar.is_open() {
        opening(s, Overlay::Notices);
    }
}

/// A click on the status bar's "Hard to reach": why opens over whatever else was open.
pub fn press_reach(s: &mut Phantom) {
    opening(s, Overlay::Reach);
    s.reach_open = s.hard_to_reach().is_some();
}

/// A menu opens, over whatever else was open.
pub fn open_menu(s: &mut Phantom, open: menu::Open) {
    opening(s, Overlay::Menu);
    // A menu opens with its Move to ▸ closed.
    s.screen.move_sub = None;
    s.screen.priority_sub = false;
    s.screen.menu_off = None;
    s.menu = s.menu.then(menu::Event::Open(open));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notice::Notice;
    use crate::service::MemoryService;

    /// Every overlay opening, over every set of the other open: it's the one drawn after, and the
    /// others are closed, but for a clash dialog, which is hidden and drawn again once it's closed.
    /// A clash dialog that comes closes the others too, but for the open dialog and the list of
    /// folders, behind which it waits.
    #[test]
    fn opening_one_closes_the_others() {
        let clash = || crate::model::moving::Clash {
            id: 1,
            name: "Album".into(),
            to: proto::AbsolutePath::new("/Films").unwrap(),
            files: vec![proto::AbsolutePath::new("/Films/Album/a").unwrap()],
            remaining: 0,
            at: 1,
            of: 1,
            apply_to_rest: false,
            renames: None,
            places: false,
            names: None,
            other: None,
            renaming: None,
            explained: None,
        };
        for which in Overlay::ALL {
            // The list of folders never stands with the open dialog or a menu: opening either closes it.
            // Nor why it's hard to reach with anything but a hidden clash dialog.
            for open in (0..=255u8).filter(|o| (o & 64 == 0 || o & (16 | 2) == 0) && (o & 128 == 0 || o & !(128 | 4) == 0)) {
                let mut rt = crate::tests::app(MemoryService::new().hard_to_reach(proto::HardToReach::NoRouter));
                rt.update(move |s, _| {
                    if open & 1 != 0 {
                        s.bar.tell(Notice::warning("a"));
                        s.bar.tell(Notice::warning("b"));
                        s.bar.press();
                    }
                    if open & 2 != 0 {
                        s.menu = s.menu.then(menu::Event::Open(menu::Open::Row { id: 1, at: (10.0, 10.0) }));
                    }
                    if open & 4 != 0 {
                        s.moving = crate::model::moving::Moving::showing(clash());
                    }
                    if open & 8 != 0 {
                        crate::model::palette::open(s);
                    }
                    if open & 16 != 0 {
                        s.open_many = Some(crate::model::opening::OpenMany { items: Vec::new(), what: crate::model::opening::What::Files });
                    }
                    if open & 32 != 0 {
                        s.replacing = crate::model::replacing::showing(&["Album"]);
                    }
                    if open & 64 != 0 {
                        s.placing.folders = Some(crate::model::placing::Folders::showing());
                    }
                    if open & 128 != 0 {
                        s.reach_open = true;
                    }
                    match which {
                        Overlay::Reach => press_reach(s),
                        Overlay::Notices => {
                            s.bar.tell(Notice::warning("c"));
                            s.bar.tell(Notice::warning("d"));
                            press_notices(s);
                        }
                        Overlay::Menu => open_menu(s, menu::Open::Row { id: 1, at: (10.0, 10.0) }),
                        Overlay::Clash => {
                            s.moving = crate::model::moving::Moving::showing(clash());
                            opening(s, Overlay::Clash);
                        }
                        Overlay::Replace => {
                            s.replacing = crate::model::replacing::showing(&["Album"]);
                            opening(s, Overlay::Replace);
                        }
                        Overlay::OpenMany => {
                            opening(s, Overlay::OpenMany);
                            s.open_many =
                                Some(crate::model::opening::OpenMany { items: Vec::new(), what: crate::model::opening::What::Files });
                        }
                        Overlay::Folders => {
                            opening(s, Overlay::Folders);
                            s.placing.folders = Some(crate::model::placing::Folders::showing());
                        }
                        Overlay::Palette => crate::model::palette::open(s),
                    }
                });
                let s = &rt.state;
                // A question waits behind the open dialog or the list of folders, and a Resume's
                // behind a Move's.
                let waits = matches!(which, Overlay::Clash | Overlay::Replace) && open & (16 | 64) != 0;
                let behind_clash = which == Overlay::Replace && open & 4 != 0 && !waits;
                let expected = match (waits, behind_clash) {
                    (true, _) if open & 16 != 0 => Overlay::OpenMany,
                    (true, _) => Overlay::Folders,
                    (_, true) => Overlay::Clash,
                    _ => which,
                };
                assert_eq!(up(s), Some(expected), "{which:?} over {open:06b}");
                let asked = open & 32 != 0 || which == Overlay::Replace;
                assert_eq!(s.replacing.dialog().is_some(), asked, "the Resume dialog hidden, not closed, by {which:?} over {open:06b}");
                assert!(!s.bar.is_open() || which == Overlay::Notices, "the popover still open after {which:?} over {open:05b}");
                assert!(!s.reach_open || which == Overlay::Reach, "why it's hard to reach still shown after {which:?} over {open:08b}");
                assert!(!s.menu.is_open() || which == Overlay::Menu, "a menu still open after {which:?} over {open:05b}");
                let kept = open & 4 != 0 || which == Overlay::Clash;
                assert_eq!(s.moving.dialog().is_some(), kept, "the clash dialog hidden, not closed, by {which:?} over {open:05b}");
                assert!(
                    s.open_many.is_none() || which == Overlay::OpenMany || waits,
                    "the open dialog still open after {which:?} over {open:05b}"
                );
                assert!(
                    s.placing.folders.is_none() || which == Overlay::Folders || waits,
                    "the folders still open after {which:?} over {open:07b}"
                );
                assert!(!s.palette.is_open() || which == Overlay::Palette, "the palette still open after {which:?} over {open:05b}");
            }
        }
    }
}
