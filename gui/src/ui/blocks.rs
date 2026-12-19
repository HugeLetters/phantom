//! The building blocks a style can draw itself ([ADR 0004]): [`BlockOverrides`] is what one
//! style draws, [`Blocks`] every block resolved, each whole from the first style along
//! style → parent → Phantom that draws it ([`Blocks::over`]). Each icon is a block of its own.
//!
//! A slot is a closure the style builds from its style half's settings, so a block draws with
//! whatever the style resolved for that look (a setting, fonts it loaded, a texture it cached),
//! captured, not only with the tokens. A block that's here is drawn through its slot, so an
//! override replaces it for every screen. A block becomes overridable by moving its drawing into
//! a slot here.
//!
//! A block that takes input (the button) is built whole by its slot ([ADR 0016]): the slot gets
//! the block's data, its flags (hovered, pressed, focused, disabled, the default button) and its
//! [`Wiring`], and returns an element of its own size and shape. Phantom attaches the wiring to
//! all of it unless the slot attaches it to a part. Focus is the slot's to draw: the wiring draws
//! no ring. What a block keeps between frames is local state ([`Ui::local`], [`Ui::spring`]).
//!
//! A torrent list row is one too ([`Row`]): the slot gets the row's cells as the list laid them
//! out, the part that takes the pointer, and draws in and around them; its [`RowWiring`] puts the
//! row's menu and hover on them.
//!
//! Still to come with Persona 5's other blocks: selection as a progress input (P5 draws its bar by
//! selection too; the torrent's halted status it has: [`super::Bar`]), and the cells themselves.
//!
//! [ADR 0004]: ../../../docs/adr/0004-styles-override-building-blocks.md
//! [ADR 0016]: ../../../docs/adr/0016-styles-build-input-blocks.md

use std::rc::Rc;

use machine::Every;
use rune::El;

use super::{BandSide, Bar, ButtonData, Icon, RowData, RowWiring, Tone, Ui, Wiring};

/// Draws a button of its own size and shape from its data and what it's doing now
/// ([`ButtonData`]). Phantom's behaviour comes with it in the [`Wiring`]: the slot attaches it to
/// the part that takes the pointer, or leaves it to Phantom to attach to all it returns.
pub type Button = Rc<dyn Fn(&Ui, &ButtonData, &Wiring) -> El>;
/// Draws a torrent list row from what it's doing now ([`RowData`]) and its cells, as the list laid
/// them out at the row's place: the part that takes the pointer, which the slot draws in and
/// around but doesn't move. Phantom's behaviour comes with it in the [`RowWiring`].
pub type Row = Rc<dyn Fn(&Ui, &RowData, El, &RowWiring) -> El>;
/// Draws a progress bar: a fraction, or a torrent halted with no number and why ([`Bar`]).
pub type ProgressBar = Rc<dyn Fn(&Ui, Bar) -> El>;
/// Draws a dot in the color of `tone`.
pub type StatusDot = Rc<dyn Fn(&Ui, Tone) -> El>;
/// Draws one tab, selected or not: the screen keys it and gives it its press.
pub type Tab = Rc<dyn Fn(&Ui, &str, bool) -> El>;
/// Draws the row holding the tabs.
pub type TabBar = Rc<dyn Fn(&Ui, Vec<El>) -> El>;
/// Draws what goes in the band's free room on one side (a logo), which stays a place to
/// drag the window by.
pub type Band = Rc<dyn Fn(&Ui, BandSide) -> El>;
/// Draws how a field edited in place shows its focus, around the `field` (plain, no box of its
/// own), over `behind`, the color of the row it's in. It's opaque: the field covers the cell's
/// own text.
pub type FieldFocus = Rc<dyn Fn(&Ui, El, rune::Color) -> El>;
/// The icons a style draws: `None` for one it leaves to its parent.
pub type Icons = Rc<dyn Fn(Icon) -> Option<&'static rune::Icon>>;

/// What one style draws itself; `None` is its parent's.
#[derive(Clone, Default)]
pub struct BlockOverrides {
    pub icons: Option<Icons>,
    pub button: Option<Button>,
    pub row: Option<Row>,
    pub progress_bar: Option<ProgressBar>,
    pub status_dot: Option<StatusDot>,
    pub tab: Option<Tab>,
    pub tab_bar: Option<TabBar>,
    pub band: Option<Band>,
    pub field_focus: Option<FieldFocus>,
}

/// Every block, as a look draws it.
#[derive(Clone)]
pub struct Blocks {
    pub icons: Vec<(Icon, &'static rune::Icon)>,
    pub button: Button,
    pub row: Row,
    pub progress_bar: ProgressBar,
    pub status_dot: StatusDot,
    pub tab: Tab,
    pub tab_bar: TabBar,
    pub band: Band,
    pub field_focus: FieldFocus,
}

impl Blocks {
    /// The blocks every chain ends at: Phantom's, complete, its icons drawn by `icon`. Phantom's
    /// blocks are the ones written in this module's siblings; its icons are its style's assets.
    pub fn phantom(icon: fn(Icon) -> &'static rune::Icon) -> Blocks {
        Blocks {
            icons: Icon::every().into_iter().map(|i| (i, icon(i))).collect(),
            button: Rc::new(super::button::phantom),
            row: Rc::new(super::row::phantom),
            progress_bar: Rc::new(super::progress::phantom),
            status_dot: Rc::new(super::status::phantom_dot),
            tab: Rc::new(super::tabs::phantom_tab),
            tab_bar: Rc::new(super::tabs::phantom_tab_bar),
            band: Rc::new(super::tabs::phantom_band),
            field_focus: Rc::new(super::text_field::phantom_focus),
        }
    }

    /// These blocks with what `style` draws over them, each block whole.
    pub fn over(mut self, style: &BlockOverrides) -> Blocks {
        if let Some(icons) = &style.icons {
            for (icon, drawing) in &mut self.icons {
                *drawing = icons(*icon).unwrap_or(*drawing);
            }
        }
        Blocks {
            icons: self.icons,
            button: style.button.clone().unwrap_or(self.button),
            row: style.row.clone().unwrap_or(self.row),
            progress_bar: style.progress_bar.clone().unwrap_or(self.progress_bar),
            status_dot: style.status_dot.clone().unwrap_or(self.status_dot),
            tab: style.tab.clone().unwrap_or(self.tab),
            tab_bar: style.tab_bar.clone().unwrap_or(self.tab_bar),
            band: style.band.clone().unwrap_or(self.band),
            field_focus: style.field_focus.clone().unwrap_or(self.field_focus),
        }
    }

    pub fn icon(&self, icon: Icon) -> &'static rune::Icon {
        self.icons.iter().find(|(i, _)| *i == icon).map(|(_, d)| *d).expect("every icon is drawn")
    }
}
