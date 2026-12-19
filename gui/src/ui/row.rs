//! A list row a style draws itself ([ADR 0016]): the torrent list hands the style's row slot the
//! row's cells, laid out in the list's columns, with what it's doing now ([`RowData`]), and the
//! row's [`RowWiring`], Phantom's behaviour, which the slot attaches to the part that takes the
//! pointer, or Phantom to all it returns. [`phantom`] is Phantom's own: the table's fill when
//! selected, a tint under the pointer, an outline round the list's cursor.
//!
//! The cells are the row's part: the list lays them out at the row's place, keys them by the
//! torrent and puts on them what it owns, the selection by a click (⌘ and ⇧ too) and Open on a
//! double-click. A style draws in and around them and may lay out what's inside them (padding),
//! but never moves them: the area that takes the pointer is the row's place, whatever its look
//! does on hover or selection.
//!
//! [ADR 0016]: ../../../docs/adr/0016-styles-build-input-blocks.md

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::{BoolHandler, El, PointerHandler};

use super::Ui;

/// What a row is doing now, as the list and the wiring last saw it, for the slot to draw from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RowFlags {
    /// The pointer is over the row (a press held on it counts).
    pub hovered: bool,
    /// The row is in the list's selection.
    pub selected: bool,
    /// The list's cursor is on it: the row the keys move from, and what the Menu key opens a menu
    /// for, while the list has the focus.
    pub focused: bool,
}

/// What a style's row slot draws ([`super::blocks::Row`]): the row's data, and what it's doing now.
pub struct RowData<'a> {
    /// The torrent's id: what tests and menus find the row by, and the key of its local state
    /// ([`Ui::local`]).
    #[cfg_attr(not(any(test, debug_assertions)), allow(dead_code, reason = "Phantom Thieves' alone so far, begun in debug builds only"))]
    pub key: &'a str,
    /// Its place in the list, from the top.
    #[cfg_attr(not(any(test, debug_assertions)), allow(dead_code, reason = "Phantom Thieves' alone so far, begun in debug builds only"))]
    pub index: usize,
    /// How wide the list lays the row out, and how high.
    #[cfg_attr(not(any(test, debug_assertions)), allow(dead_code, reason = "Phantom Thieves' alone so far, begun in debug builds only"))]
    pub size: (f32, f32),
    /// Whether the list selects several rows at once: ⌘ and ⇧ with a click, ⌘A.
    pub multi: bool,
    pub flags: RowFlags,
}

/// What the wiring puts on the part it's attached to. Each is on in [`RowAttach::ALL`]; one turned
/// off is the style's to do, or not to have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowAttach {
    /// The row's menu, on a right-click (and on the Menu key, the row being the list's cursor).
    /// Off, the style puts [`RowWiring::menu`] where it wants it.
    pub menu: bool,
    /// The pointer coming and going: [`RowFlags::hovered`]. Off, it stays false; Phantom still
    /// hears the pointer for what it does with it (the toggle's strength).
    pub hover: bool,
}

impl RowAttach {
    /// Everything: what [`RowWiring::attach`] does.
    pub const ALL: RowAttach = RowAttach { menu: true, hover: true };
}

/// Where a row's hover is kept between frames: its local state ([`Ui::local`]).
#[derive(Default)]
pub(super) struct Tracked {
    hovered: bool,
}

/// A row's behaviour, handed to the slot that draws it, to attach to the part that takes the
/// pointer. It attaches once.
pub struct RowWiring {
    menu: PointerHandler,
    /// What Phantom does as the pointer comes and goes, whatever the flag tracks.
    hover: BoolHandler,
    tracked: Rc<RefCell<Tracked>>,
    attached: Cell<bool>,
}

impl RowWiring {
    pub(super) fn new(menu: PointerHandler, hover: BoolHandler, tracked: Rc<RefCell<Tracked>>) -> RowWiring {
        RowWiring { menu, hover, tracked, attached: Cell::new(false) }
    }

    /// Whether the slot attached it to a part itself.
    pub(super) fn attached(&self) -> bool {
        self.attached.get()
    }

    /// The row's menu, for a style that turned off [`RowAttach::menu`].
    #[cfg_attr(not(test), allow(dead_code, reason = "no style that ships puts the menu itself yet"))]
    pub fn menu(&self) -> PointerHandler {
        self.menu.clone()
    }

    /// Puts all of Phantom's behaviour on `part`, the row's cells or what holds them; place what it
    /// returns where `part` was.
    pub fn attach(&self, part: El) -> El {
        self.attach_with(part, RowAttach::ALL)
    }

    /// [`Self::attach`], with only what `attach` says.
    pub fn attach_with(&self, part: El, attach: RowAttach) -> El {
        assert!(!self.attached.replace(true), "a row's wiring attaches to one part");
        let mut part = part;
        if attach.menu {
            part = part.on_secondary_press_local_handler(self.menu.clone());
        }
        let tracked = self.tracked.clone();
        let phantom = self.hover.clone();
        part.on_hover_change_handler(BoolHandler::from_erased(move |state, inside, tx| {
            tracked.borrow_mut().hovered = attach.hover && inside;
            phantom.call(state, inside, tx);
        }))
    }
}

impl Ui {
    /// The row of the list keyed `key`, at `index`, its `cells` as the list laid them out, drawn as
    /// the look's style draws a row, with Phantom's behaviour attached: `menu` on a right-click,
    /// `hover` as the pointer comes and goes.
    pub fn row(&self, data: RowParts<'_>, cells: El, menu: PointerHandler, hover: BoolHandler) -> El {
        let tracked = self.local::<Tracked>(&format!("{}\u{0}row", data.key));
        let wiring = RowWiring::new(menu, hover, tracked.clone());
        let flags = RowFlags { hovered: tracked.borrow().hovered, selected: data.selected, focused: data.cursor };
        let data = RowData { key: data.key, index: data.index, size: data.size, multi: data.multi, flags };
        #[cfg(test)]
        ROWS.with(|b| b.borrow_mut().push((data.key.to_owned(), flags)));
        let drawn = (self.blocks.row)(self, &data, cells, &wiring);
        if wiring.attached() { drawn } else { wiring.attach(drawn) }
    }
}

/// What the list knows of a row before it's drawn ([`Ui::row`]).
pub struct RowParts<'a> {
    pub key: &'a str,
    pub index: usize,
    pub size: (f32, f32),
    pub multi: bool,
    pub selected: bool,
    /// The list's cursor is on it.
    pub cursor: bool,
}

#[cfg(test)]
thread_local! {
    /// Each row's key and flags, as each build handed them to its slot.
    pub static ROWS: RefCell<Vec<(String, RowFlags)>> = const { RefCell::new(Vec::new()) };
}

/// Phantom's row: the table's selected fill, else a tint under the pointer, and a 1-point outline
/// inside the list's cursor while the list selects several. It leaves the wiring to be attached to
/// all of it.
pub fn phantom(ui: &Ui, row: &RowData, cells: El, _: &RowWiring) -> El {
    let style = ui.table_style();
    let k = &ui.k;
    let mut r = if row.flags.selected {
        cells.fill(style.selected)
    } else {
        let r = cells.hover(style.stripe.mix(style.selected, 0.5));
        match k.motion.hover {
            Some((enter, exit)) => r.token_hover_motion(enter, exit),
            None => r,
        }
    };
    if row.multi && row.flags.focused {
        r = r.outline(1.0, -1.0, k.c.border_focus);
    }
    r
}
