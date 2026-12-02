//! The overlays that open over the page: the status bar's notices popover, the menus (the row
//! menu, the file menu), the clash dialog of a Move (#24), the dialog that asks before many are
//! opened at once, and the command palette (#33). One at a
//! time, by one rule: opening one closes the others ([`opening`]). Each keeps its own machine; this
//! only says which closes which.
//!
//! | opening ↓ / closes → | popover | menu | clash dialog | open dialog | palette |
//! |---|---|---|---|---|---|
//! | popover (a click) | | ✓ | ✓ | ✓ | ✓ |
//! | menu | ✓ | | ✓ | ✓ | ✓ |
//! | clash dialog (a Move's answer) | ✓ | ✓ | | ✓ | ✓ |
//! | open dialog (Open of many) | ✓ | ✓ | ✓ | | ✓ |
//! | palette (⌘P) | ✓ | ✓ | ✓ | ✓ | |

use crate::menu;
use crate::model::Phantom;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlay {
    Notices,
    Menu,
    Clash,
    /// The dialog that asks before many items are opened at once.
    OpenMany,
    Palette,
}

impl Overlay {
    pub const ALL: [Overlay; 5] = [Overlay::Notices, Overlay::Menu, Overlay::Clash, Overlay::OpenMany, Overlay::Palette];
}

/// What opening `which` closes: every other overlay.
pub fn closes(which: Overlay) -> impl Iterator<Item = Overlay> {
    Overlay::ALL.into_iter().filter(move |o| *o != which)
}

/// `which` is opening: closes every other one. Call it as it opens.
pub fn opening(s: &mut Phantom, which: Overlay) {
    for other in closes(which) {
        match other {
            Overlay::Notices => {
                s.bar.close();
            }
            Overlay::Menu => s.menu = s.menu.then(menu::Event::Close),
            // Its Move dropped, nothing sent.
            Overlay::Clash => crate::model::moving::abandon(s),
            // Nothing opened.
            Overlay::OpenMany => s.open_many = None,
            Overlay::Palette => crate::model::palette::close(s),
        }
    }
}

/// The overlay drawn now, if any: the menu, else the popover. At most one, whatever the machines
/// say.
pub fn up(s: &Phantom) -> Option<Overlay> {
    if s.clash.is_some() {
        Some(Overlay::Clash)
    } else if s.open_many.is_some() {
        Some(Overlay::OpenMany)
    } else if s.menu.is_open() {
        Some(Overlay::Menu)
    } else if s.palette.is_open() {
        Some(Overlay::Palette)
    } else if s.bar.is_open() {
        Some(Overlay::Notices)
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

/// Whether the overlay up holds `keys`: every one holds the list's, the notices popover too, which
/// is modal for them (#789); the app's wait for all but the popover, so ⌘Z still undoes under it.
/// Escape is the popover's first ([`crate::bar::Bar::close`]).
pub fn blocks_keys(s: &Phantom, keys: Shortcuts) -> bool {
    match (up(s), keys) {
        (None, Shortcuts::List | Shortcuts::App) | (Some(Overlay::Notices), Shortcuts::App) => false,
        (Some(Overlay::Notices), Shortcuts::List) => true,
        (Some(Overlay::Menu | Overlay::Clash | Overlay::OpenMany | Overlay::Palette), Shortcuts::List | Shortcuts::App) => true,
    }
}

/// A click on the status bar's notice: the popover opens over whatever else was open.
pub fn press_notices(s: &mut Phantom) {
    s.bar.press();
    if s.bar.is_open() {
        opening(s, Overlay::Notices);
    }
}

/// A menu opens, over whatever else was open.
pub fn open_menu(s: &mut Phantom, open: menu::Open) {
    opening(s, Overlay::Menu);
    // A menu opens with its Move to ▸ closed.
    s.screen.move_sub = None;
    s.menu = s.menu.then(menu::Event::Open(open));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notice::Notice;
    use crate::service::MemoryService;

    /// Every overlay opening, over every set of the other open: it's the one drawn after, and the
    /// other is closed.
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
            other: None,
            renaming: None,
            explained: None,
        };
        for which in Overlay::ALL {
            for open in 0..32u8 {
                let mut rt = crate::tests::app(MemoryService::new());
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
                        s.clash = Some(clash());
                    }
                    if open & 8 != 0 {
                        crate::model::palette::open(s);
                    }
                    if open & 16 != 0 {
                        s.open_many = Some(crate::platform::OpenMany { items: Vec::new(), what: crate::platform::What::Files });
                    }
                    match which {
                        Overlay::Notices => {
                            s.bar.tell(Notice::warning("c"));
                            s.bar.tell(Notice::warning("d"));
                            press_notices(s);
                        }
                        Overlay::Menu => open_menu(s, menu::Open::Row { id: 1, at: (10.0, 10.0) }),
                        Overlay::Clash => {
                            opening(s, Overlay::Clash);
                            s.clash = Some(clash());
                        }
                        Overlay::OpenMany => {
                            opening(s, Overlay::OpenMany);
                            s.open_many = Some(crate::platform::OpenMany { items: Vec::new(), what: crate::platform::What::Files });
                        }
                        Overlay::Palette => crate::model::palette::open(s),
                    }
                });
                let s = &rt.state;
                assert_eq!(up(s), Some(which), "{which:?} over {open:05b}");
                assert!(!s.bar.is_open() || which == Overlay::Notices, "the popover still open after {which:?} over {open:05b}");
                assert!(!s.menu.is_open() || which == Overlay::Menu, "a menu still open after {which:?} over {open:05b}");
                assert!(s.clash.is_none() || which == Overlay::Clash, "the clash dialog still open after {which:?} over {open:05b}");
                assert!(s.open_many.is_none() || which == Overlay::OpenMany, "the open dialog still open after {which:?} over {open:05b}");
                assert!(!s.palette.is_open() || which == Overlay::Palette, "the palette still open after {which:?} over {open:05b}");
            }
        }
    }
}
