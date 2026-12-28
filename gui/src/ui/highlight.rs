//! The Highlight, a kit part ([design/ui-kit.md](../../../design/ui-kit.md) §2, part 3;
//! [ADR 0016]): how a row, an item, a tab or a segment shows it's under the pointer, chosen, the
//! cursor, in use or off. Every list, menu item, tab and segment Phantom draws itself
//! goes through the look's `highlight` slot ([`super::blocks::Highlight`]), so a style that draws
//! the Highlight changes them all at once, while Phantom still lays them out.
//!
//! The slot gets the item's content as the screen laid it out: the part that takes the pointer,
//! which it draws in and around, and may move only inside the item's place ([ADR 0016]: the area that
//! takes the pointer is that place, whatever its look does). It gets the part's variants and flags
//! ([`HighlightData`]) and its wiring ([`HighlightWiring`]): the press that picks it, the
//! double-click that opens it, its menu, and the handlers that keep its flags. Phantom attaches the
//! wiring to all the slot returns unless the slot attaches it to a part.
//!
//! [`phantom`] is Phantom's own. Today's screens draw their highlights in six colors and four
//! shapes (the kit doc's §3); until the questions on unifying them are answered, Phantom's slot
//! draws each [`Place`] as it was drawn before the kit, and every other style reads the shape alone.
//!
//! [ADR 0016]: ../../../docs/adr/0016-styles-build-input-blocks.md

use std::cell::RefCell;
use std::rc::Rc;

use rune::{BoolHandler, El, PointerHandler, TxHandler, el};

use super::Ui;
use super::ground::{Ground, marked};
use super::sheet::{LIT, LIT_OVER};
use super::wiring::{Attach, Claim, Part, Parts, Tracked as CoreTracked, Wiring};

/// What a highlight is the highlight of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// A row of a list: the torrent list, the Files list, the folder browser, the App icon list.
    Row,
    /// An item of a menu or a list in one: the palette, a menu, a dropdown's list.
    Item,
    /// A tab over an area: the details pane's Files and Info.
    Tab,
    /// One of a few values side by side: a segmented choice, Hex's space.
    Segment,
}

/// Which of Phantom's screens it is, for Phantom's own slot alone: each still draws its highlight
/// as it did before the kit, until the questions on unifying them are answered. Every other style
/// reads [`Shape`] and what it sits on ([`Ui::ground`]), and ignores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The torrent list and the Files list: the table's selected fill, its hover tint easing in.
    List,
    /// The folder browser: the table's selected fill on the folder the browser is in, the
    /// window's hover on the rest.
    Folders,
    /// The command palette: its own fill on the highlighted row, no hover of its own (the pointer
    /// moves the highlight).
    Palette,
    /// A menu's rows: the hover color on the lit one ([`HighlightBuilder::lit_by_focus`]), at once, painted by Rune
    /// with no view built; and on one whose submenu is open ([`HighlightFlags::in_use`]).
    Menu,
    /// A clash dialog's "Show all N" list, only to read: a band under the file asked about now, no
    /// hover.
    Asked,
    /// The App icon list: quiet tiles, the accent over what's in use, a tile's hover and press.
    Icons,
    /// The App icon list's last tile, "+ Add image…": the window's hover, no fill at rest.
    IconsAdd,
    /// A segmented choice: hover and press on the segments; the selection an indicator sliding
    /// between them.
    Choice,
    /// Hex's color space: hover and press on the segments; the selected one filled, no slide.
    Space,
    /// The details pane's tabs: the label's ink, an accent line under the selected one.
    PaneTab,
}

/// What a highlighted thing is doing now, as the screen and the wiring last saw it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HighlightFlags {
    /// The pointer is over it (a press held on it counts). There's no pressed: a highlight shows no
    /// press of its own (desk b78475dc), so a style has none to draw.
    pub hovered: bool,
    /// It's chosen: in the list's selection, the folder the browser is in, the palette's
    /// highlighted row, the tab shown, the segment picked, a menu's lit row and one whose submenu is open.
    pub selected: bool,
    /// It's the cursor: the row the keys move from in a list that selects several, or it has the
    /// keyboard focus (a segment, a tile).
    pub focused: bool,
    /// What it stands for is in use, in part or whole (an App icon some appearance shows; a menu's row whose
    /// submenu is open).
    pub in_use: bool,
    /// It's off: it takes no press.
    pub off: bool,
}

/// What a style's highlight slot draws from ([`super::blocks::Highlight`]).
pub struct HighlightData<'a> {
    /// What it's found by, and the key of its local state ([`Ui::local`]): unique in the window.
    pub key: &'a str,
    pub shape: Shape,
    /// Phantom's own place for it ([`Place`]): only Phantom's slot reads it.
    pub place: Place,
    /// Whether the list selects several at once (⌘ and ⇧ with a click).
    pub several: bool,
    /// Which one it is of its list, from the top, or of its tabs or segments. None in a grid, whose rows aren't read one
    /// under another.
    pub index: Option<usize>,
    /// How far a table's row reaches past its list's left and right edges ([`Ui::table_room`]): its
    /// content's first and last `bleed` points are empty, and a style draws about the box inside.
    /// 0 elsewhere.
    pub bleed: f32,
    /// How much of its content is empty at the right end, inside `bleed`, in the row and in the header over it
    /// ([`Ui::table_ends`]): a style may move the row's content right by as much, and none of it leaves the list. 0
    /// where the content reaches the end.
    pub end_room: f32,
    /// How far past the box's left and right edges (inside `bleed`) a style may draw, as nothing
    /// clips there ([`Ui::list_reach`]): the room a table's row spans, or the
    /// room the palette and a dialog's list leave outside theirs, whose box, and so the
    /// pointer's reach, stays as the screen laid it out. 0 where the list's edges cut what's drawn
    /// past them.
    pub room: f32,
    /// The list's rows end at the edge of the float they're on, and `room` is what's past that edge (a menu's): a
    /// style may draw out over it. Elsewhere the room is inside what the list is on, but for a few points at most.
    pub over_edge: bool,
    /// A segment's selection is drawn by an indicator sliding between the segments, a sibling of
    /// theirs: the segments draw no selection of their own.
    pub slides: bool,
    /// This is that indicator, at the selected segment's place: draw the selection on it.
    pub indicator: bool,
    pub flags: HighlightFlags,
}

/// What the wiring puts on the part it's attached to. Each is on in [`HighlightAttach::ALL`]; one
/// turned off is the style's to do, or not to have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HighlightAttach {
    /// The press that picks it. Off, the style puts [`HighlightWiring::on_select`] where it wants it.
    pub select: bool,
    /// The double-click that opens it. Off, [`HighlightWiring::on_open`].
    pub open: bool,
    /// Its menu, on a right-click. Off, [`HighlightWiring::on_menu`].
    pub menu: bool,
    /// The pointer coming and going: [`HighlightFlags::hovered`]. Off, it stays false; Phantom still
    /// hears the pointer for what it does with it (a torrent row's toggle shows stronger). On a row lit by the
    /// focus ([`HighlightBuilder::lit_by_focus`]) it's the light: off, the style has Rune paint it
    /// (`El::focus_highlight`), and [`HighlightFlags::selected`] doesn't follow it.
    pub hover: bool,
}

impl HighlightAttach {
    /// Everything: what [`HighlightWiring::attach`] does.
    pub const ALL: HighlightAttach = HighlightAttach { select: true, open: true, menu: true, hover: true };
}

/// Where a highlight's flags are kept between frames: its local state ([`Ui::local`]).
#[derive(Default)]
pub(super) struct Tracked {
    hovered: bool,
    focused: bool,
}

/// The Highlight's own part of its wiring ([`HighlightWiring`]): whether it's chosen, the press
/// that picks it, the double-click that opens it, its menu, and the handlers that keep its flags.
pub struct Highlight {
    #[allow(dead_code, reason = "no style that ships asks yet")]
    selected: bool,
    on_select: Option<TxHandler>,
    on_open: Option<TxHandler>,
    on_menu: Option<PointerHandler>,
    /// What the screen does as the pointer comes and goes, whatever the flag tracks.
    hover: Option<BoolHandler>,
    /// The content takes the keyboard focus: track it for [`HighlightFlags::focused`].
    takes_focus: bool,
    /// The pointer only moves the focus here ([`HighlightBuilder::lit_by_focus`]).
    lit_by_focus: bool,
    off: bool,
    tracked: Rc<RefCell<Tracked>>,
    locals: super::Locals,
}

impl Part for Highlight {
    fn role(&self) -> &'static str {
        "row"
    }

    /// The content keeps the screen's key, role and focus; the core's `Attach` maps onto the
    /// highlight's: its press is the pick, and the menu and Open stay on. It has no pressed flag.
    fn attach(wiring: &HighlightWiring, part: El, a: Attach) -> Result<El, El> {
        Ok(wiring.part().wire(part, HighlightAttach { select: a.press, hover: a.hover, ..HighlightAttach::ALL }))
    }
}

impl Highlight {
    /// The press that picks it: Rune calls it as the press is released on it.
    fn select(&self) -> Option<TxHandler> {
        self.on_select.clone()
    }

    fn wire(&self, part: El, attach: HighlightAttach) -> El {
        let mut part = part;
        if let (true, Some(select)) = (attach.select, self.select()) {
            part = part.on_press(select);
        }
        if let (true, Some(open)) = (attach.open, &self.on_open) {
            part = part.on_double_press(open.clone());
        }
        if let (true, Some(menu)) = (attach.menu, &self.on_menu) {
            part = part.on_secondary_press_local_handler(menu.clone());
        }
        if !self.lit_by_focus {
            let tracked = self.tracked.clone();
            let (screen, locals) = (self.hover.clone(), self.locals.clone());
            part = part.chain_on_hover_change_handler(BoolHandler::from_erased(move |state, inside, tx| {
                tracked.borrow_mut().hovered = attach.hover && inside;
                if let Some(screen) = &screen {
                    screen.call(state, inside, tx);
                }
                locals.hovers(tx);
            }));
        } else if attach.hover && !self.off {
            // Rune still moves the focus to the row under the pointer, but paints nothing. An element of its own hears
            // the pointer: the row itself may hear it late (a submenu's, `El::hover_delays`).
            let (focus, over) = (self.tracked.clone(), self.tracked.clone());
            let hears = el().key("lit").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).a11y_hidden();
            let hears = hears.on_hover_change_any(move |inside, _| over.borrow_mut().hovered = inside);
            part = part
                .focus_highlight(rune::Color::TRANSPARENT)
                .chain_on_focus_change_handler(BoolHandler::any(move |focused, _| focus.borrow_mut().focused = focused))
                .child(hears);
        }
        if self.takes_focus {
            let focus = self.tracked.clone();
            part = part.chain_on_focus_change_handler(BoolHandler::any(move |focused, tx| {
                focus.borrow_mut().focused = focused && tx.focus_visible();
            }));
        }
        part
    }
}

/// A highlight's wiring, handed to the slot that draws it, to attach to the part that takes the
/// pointer: the core every kit part's wiring has, and the [`Highlight`]'s own. It attaches once,
/// or goes to a kit component ([`Wiring::hand_over`]), never both.
pub type HighlightWiring = Wiring<Highlight>;

impl Wiring<Highlight> {
    /// Whether it's chosen: what the press would pick is already picked.
    #[allow(dead_code, reason = "no style that ships asks yet")]
    pub fn selected(&self) -> bool {
        self.part().selected
    }

    /// The press that picks it, for a style that turned off [`HighlightAttach::select`]. `None`
    /// where the screen gives none (a list's selection is the list's own, a tile in use).
    #[allow(dead_code, reason = "no style that ships puts the press itself yet")]
    pub fn on_select(&self) -> Option<TxHandler> {
        self.part().select()
    }

    /// The double-click that opens it, for a style that turned off [`HighlightAttach::open`].
    #[allow(dead_code, reason = "no style that ships puts it itself yet")]
    pub fn on_open(&self) -> Option<TxHandler> {
        self.part().on_open.clone()
    }

    /// Its menu, for a style that turned off [`HighlightAttach::menu`].
    #[allow(dead_code, reason = "no style that ships puts the menu itself yet")]
    pub fn on_menu(&self) -> Option<PointerHandler> {
        self.part().on_menu.clone()
    }

    /// [`Wiring::attach`], with only what `attach` says of the highlight's own.
    pub fn attach_highlight(&self, part: El, attach: HighlightAttach) -> El {
        self.claim(Claim::Attached);
        self.part().wire(part, attach)
    }
}

/// A highlight being made ([`Ui::highlight`]): its variants and what the screen knows of it, then
/// its content ([`Self::build`]).
#[must_use]
pub struct HighlightBuilder<'u> {
    ui: &'u Ui,
    key: String,
    shape: Shape,
    place: Place,
    several: bool,
    index: Option<usize>,
    bleed: f32,
    end_room: f32,
    room: f32,
    over_edge: bool,
    slides: bool,
    indicator: bool,
    selected: bool,
    cursor: bool,
    in_use: bool,
    off: bool,
    on_select: Option<TxHandler>,
    on_open: Option<TxHandler>,
    on_menu: Option<PointerHandler>,
    hover: Option<BoolHandler>,
    takes_focus: bool,
    lit_by_focus: bool,
}

impl<'u> HighlightBuilder<'u> {
    /// The list selects several at once.
    pub fn several(mut self, several: bool) -> Self {
        self.several = several;
        self
    }
    /// Which one it is of its list ([`HighlightData::index`]).
    pub fn index(mut self, index: usize) -> Self {
        self.index = Some(index);
        self
    }
    /// A table's row reaching `bleed` points past its list's edges each side ([`HighlightData::bleed`]).
    pub fn bleed(mut self, bleed: f32) -> Self {
        self.bleed = bleed;
        self
    }
    /// Its content's last `end_room` points, inside `bleed`, are empty ([`HighlightData::end_room`]).
    pub fn end_room(mut self, end_room: f32) -> Self {
        self.end_room = end_room;
        self
    }
    /// How far past its box's edges a style may draw ([`HighlightData::room`]).
    pub fn room(mut self, room: f32) -> Self {
        self.room = room;
        self
    }
    /// The row ends at its float's edge, and a style may draw `room` points out over it ([`HighlightData::over_edge`]);
    /// 0 where the look leaves none.
    pub fn over_edge(mut self, room: f32) -> Self {
        (self.room, self.over_edge) = (room, room > 0.0);
        self
    }
    /// Its group's selection is an indicator sliding between the segments.
    pub fn slides(mut self) -> Self {
        self.slides = true;
        self
    }
    /// It's that indicator.
    pub fn indicator(mut self) -> Self {
        self.indicator = true;
        self
    }
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    /// It's the list's cursor.
    pub fn cursor(mut self, cursor: bool) -> Self {
        self.cursor = cursor;
        self
    }
    pub fn in_use(mut self, in_use: bool) -> Self {
        self.in_use = in_use;
        self
    }
    pub fn off(mut self, off: bool) -> Self {
        self.off = off;
        self
    }
    /// What a press on it does: picks it.
    pub fn on_select(mut self, select: TxHandler) -> Self {
        self.on_select = Some(select);
        self
    }
    /// What a double-click on it does.
    #[allow(dead_code, reason = "the lists' Open is the table's own")]
    pub fn on_open(mut self, open: TxHandler) -> Self {
        self.on_open = Some(open);
        self
    }
    /// What a right-click on it does: its menu.
    pub fn on_menu(mut self, menu: PointerHandler) -> Self {
        self.on_menu = Some(menu);
        self
    }
    /// What the screen does as the pointer comes and goes.
    pub fn on_hover(mut self, hover: BoolHandler) -> Self {
        self.hover = Some(hover);
        self
    }
    /// The content takes the keyboard focus: the flag follows it.
    pub fn takes_focus(mut self) -> Self {
        self.takes_focus = true;
        self
    }

    /// The row the pointer is on takes the focus (a menu's), so pointer and keys light one row: the one with the
    /// focus, once a key has moved it there or while the pointer is on it. A style that draws it has it
    /// [`HighlightFlags::selected`]; it's never [`HighlightFlags::hovered`].
    pub fn lit_by_focus(mut self) -> Self {
        self.lit_by_focus = true;
        self
    }

    /// What `content` builds, drawn as the look's style draws this highlight, with Phantom's behaviour
    /// attached. It's handed the `Ui` of what it sits on: a chosen row or item is a ground of its own
    /// ([`Ground::Chosen`]); a tab or a segment isn't.
    pub fn build(self, content: impl FnOnce(&Ui) -> El) -> El {
        self.build_with(|ui, _| content(ui))
    }

    /// [`Self::build`], its content told what the highlight is doing too: for a part in it that moves with it (an
    /// App icon's picture).
    pub fn build_with(self, content: impl FnOnce(&Ui, HighlightFlags) -> El) -> El {
        let ui = self.ui;
        let tracked = ui.local::<Tracked>(&format!("{}\u{0}highlight", self.key));
        let lit = {
            let t = tracked.borrow();
            self.lit_by_focus && !self.off && t.focused && (ui.locals.keys_show() || t.hovered)
        };
        let selected = self.selected || lit;
        let flags = {
            let t = tracked.borrow();
            HighlightFlags {
                hovered: t.hovered && !self.lit_by_focus,
                selected,
                focused: self.cursor || (t.focused && !self.lit_by_focus),
                in_use: self.in_use,
                off: self.off,
            }
        };
        let content = match self.shape {
            Shape::Row | Shape::Item if selected => marked(content(&ui.on(Ground::Chosen), flags), Ground::Chosen),
            Shape::Row | Shape::Item | Shape::Tab | Shape::Segment => content(ui, flags),
        };
        let part = Highlight {
            selected,
            on_select: self.on_select,
            on_open: self.on_open,
            on_menu: self.on_menu,
            hover: self.hover,
            takes_focus: self.takes_focus,
            lit_by_focus: self.lit_by_focus,
            off: self.off,
            tracked,
            locals: ui.locals.clone(),
        };
        // The core's own parts are the content's: the screen keys it, names it and gives it its
        // focus; its press is the pick ([`Highlight::on_select`]).
        let core = Parts {
            key: self.key.clone(),
            label: String::new(),
            disabled: self.off,
            press: None,
            when_disabled: None,
            takes_focus: true,
            first_focus: false,
            tab_stop: false,
            default: false,
            on_part: None,
        };
        let wiring = HighlightWiring::new(part, core, ui.local::<CoreTracked>(&format!("{}\u{0}core", self.key)), ui.locals.clone());
        let data = HighlightData {
            key: &self.key,
            shape: self.shape,
            place: self.place,
            several: self.several,
            index: self.index,
            bleed: self.bleed,
            end_room: self.end_room,
            room: self.room,
            over_edge: self.over_edge,
            slides: self.slides,
            indicator: self.indicator,
            flags,
        };
        #[cfg(test)]
        HIGHLIGHTS.with(|b| b.borrow_mut().push((self.key.clone(), self.shape, flags)));
        let drawn = (ui.blocks.highlight)(ui, &data, content, &wiring);
        if wiring.claimed() { drawn } else { wiring.attach(drawn) }
    }
}

impl Ui {
    /// A highlight keyed `key` (unique in the window), of `shape`, at Phantom's `place`:
    /// give it what the screen knows, then its content ([`HighlightBuilder::build`]).
    pub fn highlight(&self, key: impl Into<String>, shape: Shape, place: Place) -> HighlightBuilder<'_> {
        HighlightBuilder {
            ui: self,
            key: key.into(),
            shape,
            place,
            several: false,
            index: None,
            bleed: 0.0,
            end_room: 0.0,
            room: 0.0,
            over_edge: false,
            slides: false,
            indicator: false,
            selected: false,
            cursor: false,
            in_use: false,
            off: false,
            on_select: None,
            on_open: None,
            on_menu: None,
            hover: None,
            takes_focus: false,
            lit_by_focus: false,
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Each highlight's key, shape and flags, as each build handed them to its slot.
    pub static HIGHLIGHTS: RefCell<Vec<(String, Shape, HighlightFlags)>> = const { RefCell::new(Vec::new()) };
}

/// Phantom's highlight: each [`Place`] as it was drawn before the kit. It leaves the wiring to be
/// attached to all of it, but for a menu's row, whose light Rune paints.
pub fn phantom(ui: &Ui, h: &HighlightData, content: El, wiring: &HighlightWiring) -> El {
    let k = &ui.k;
    let c = &k.c;
    let f = h.flags;
    // The one hover every row, item and segment has, eased in and out.
    let hover = |r: El| {
        let r = r.hover(ui.colors.row_hover);
        match k.motion.hover {
            Some((enter, exit)) => r.token_hover_motion(enter, exit),
            None => r,
        }
    };
    match h.place {
        Place::List => {
            let style = ui.table_style();
            let mut r = if f.selected { content.fill(style.selected) } else { hover(content) };
            if h.several && f.focused {
                r = r.outline(1.0, -1.0, c.border_focus);
            }
            r
        }
        Place::Folders => {
            let r = content.radius(k.radius.sm);
            if f.selected { r.fill(ui.selected_fill()) } else { hover(r) }
        }
        Place::Palette => {
            let r = content.radius(k.radius.sm);
            // The pointer shows what a click runs; the keys move the pick.
            if f.selected { r.fill(ui.selected_fill()) } else { hover(r) }
        }
        Place::Menu => {
            let r = content.radius(k.radius.sm);
            let r = match (f.in_use, f.off) {
                // At once, as the focus's it takes over from when its submenu opens under the pointer.
                (true, _) => r.fill(c.hover).motion(rune::Spring::NONE),
                (false, true) => r,
                (false, false) => r.focus_highlight(c.hover),
            };
            wiring.attach_highlight(r, HighlightAttach { hover: false, ..HighlightAttach::ALL })
        }
        Place::Asked => {
            let r = content.radius(k.radius.sm);
            // The text's own color, faint: the band shows on a dialog in Dark too.
            if f.selected { r.fill(c.text_base.alpha(0.09)) } else { r }
        }
        Place::IconsAdd => content.radius(k.radius.md).hover(c.hover).focus_ring(2.0, 1.0, c.border_focus),
        Place::Icons => {
            // Every row is a quiet tile, so a chip the color of the sheet still stands off it; what's
            // in use is the accent over the tile, under the row's picture and words.
            let lit = f.in_use.then(|| {
                el().key("lit")
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .radius(k.radius.md)
                    .fill(c.border_focus.alpha(LIT))
                    .paint_order(-1)
                    .a11y_hidden()
            });
            let r = content.radius(k.radius.md).focus_ring(2.0, 1.0, c.border_focus).fill(ui.colors.tile_fill).children(lit);
            if f.selected {
                r
            } else {
                // Over a filled row the hover stays the accent, a little stronger, so what's in use
                // still reads under the pointer.
                let over = if f.in_use { c.border_focus.alpha(LIT_OVER - LIT) } else { ui.colors.tile_hover };
                let r = r.hover(over).press(ui.colors.row_pressed_over);
                match k.motion.hover {
                    Some((enter, exit)) => r.token_hover_motion(enter, exit),
                    None => r,
                }
            }
        }
        Place::Choice | Place::Space if h.indicator => content
            .radius(k.radius.md)
            .fill(c.bg_base)
            .box_shadow(rune::Shadow { spread: 0.5, color: c.border_strong, ..Default::default() })
            .token_motion(k.motion.control),
        Place::Choice | Place::Space => {
            let r = content.radius(k.radius.md).focus_ring(2.0, 1.0, c.border_focus);
            match (f.selected, h.slides) {
                (false, _) => hover(r).press(ui.colors.row_pressed_over),
                (true, true) => r,
                (true, false) => r.fill(c.bg_base).box_shadow(rune::Shadow { spread: 0.5, color: c.border_strong, ..Default::default() }),
            }
        }
        Place::PaneTab => {
            let mark = el().h(2.0).w_full().radius(1.0).fill(if f.selected { c.text_accent } else { rune::Color::TRANSPARENT });
            rune::col().h_full().justify_end().gap(ui.spacing.tab_mark_gap).child(content).child(mark)
        }
    }
}
