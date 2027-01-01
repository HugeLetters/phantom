//! The building blocks a style can draw itself ([ADR 0004]): [`Blocks`] has a slot for every one. A style
//! starts from its parent's ([`crate::style::Parent`]) and puts its own in place, each whole. A slot
//! that draws some of its cases as its parent does keeps the parent's slot and calls it, with the same [`Ui`]:
//! what that one draws with, tokens, texts and icons, is this look's.
//!
//! A slot is a closure the style builds from its style half's settings, so a block draws with
//! whatever the style resolved for that look (a setting, fonts it loaded, a texture it cached),
//! captured, not only with the tokens. A block that's here is drawn through its slot, so an
//! override replaces it for every screen. A block becomes overridable by moving its drawing into
//! a slot here.
//!
//! A block that takes input (the button, the toggle) is built whole by its slot ([ADR 0016]): the slot gets
//! the block's data, its flags (hovered, pressed, focused, disabled, the default button) and its
//! wiring (a button's: [`ButtonWiring`]), and returns an element of its own size and shape.
//! Phantom attaches the wiring to all of it unless the slot attaches it to a part. Focus is the slot's to draw: the wiring draws
//! no ring. What a block keeps between frames is local state ([`Ui::local`], [`Ui::spring`]).
//! A text field's slot gets its wiring and an [`Editor`]: Rune's text editing with
//! Phantom's handlers, which it places and may set the font and colors of, around which it draws
//! the frame, the focus, the refused and the off states.
//!
//! The Highlight, a kit part, is one too ([`Highlight`]): every row, item, tab and segment Phantom
//! draws itself. The slot gets the content as the screen laid it out, the part that takes the
//! pointer, and draws in and around it; its [`HighlightWiring`] puts the press that picks it, its
//! menu and the handlers that keep its flags on it.
//!
//! Segments ([`SegmentsSlot`]), tabs or a choice, are headless too: the slot gets them and the one chosen, and a
//! [`SegmentsWiring`] that puts each one's behaviour on what the slot draws for it, hands the picks to
//! rune-kit's segmented control, or wires a choice of two as one control.
//!
//! The progress bar, a kit part too ([`ProgressBar`]), takes no input: the slot gets the status and the
//! value, and no wiring.
//!
//! The Text, a kit part too ([`TextSlot`]), takes no input: the slot gets what the text is, its size, cut
//! and tone, and both draws it and measures it.
//!
//! The Backdrop ([`Backdrop`]) is the background of a window, a panel, a card or a settings row: the slot gets
//! the element with its content and draws behind and around it.
//!
//! The Divider ([`Divider`]) is the gap a drag moves: the slot gets it with its cursor, drag and hover on it, and
//! draws in it.
//!
//! The column title ([`ColumnTitle`]) is a title in any table's header: the slot gets its place, its words, the sort and
//! what the pointer does with it, and draws it.
//!
//! The page cut ([`PageCut`]) is how a window's page of settings ends under its tabs: the slot erases the rows past
//! an edge of its own and draws along it.
//!
//! The Picture ([`Picture`]), a preview of an image, takes no input: the slot gets an App icon or the two, and whether
//! its row is active, or a color, a swatch the kit puts a button's wiring on.
//!
//! A color picker's fields ([`Picker`]) come with their pointer and keys: the slot gets each with where the picked color
//! is in it, and draws the mark there, the frame and the focus.
//!
//! The mark ([`DrawMark`]) takes no input: the slot gets its shape, its tone and whether it's what's going on now.
//!
//! What a screen reader hears isn't a slot's to say or to hide: the kit puts the screen's words on the parts, and hides
//! the rest of what a slot returns.
//!
//! Still to come with Persona 5's other blocks: the cells themselves.
//!
//! [ADR 0004]: ../../docs/adr/0004-themes-override-building-blocks.md
//! [ADR 0016]: ../../docs/adr/0016-styles-build-input-blocks.md

use std::rc::Rc;

use rune::El;

use super::backdrop::Backdrop;
use super::color_picker::Picker;
use super::counts::Counts;
use super::divider::Divider;
use super::empty::DrawNothing;
use super::local::Spring;
use super::mark::DrawMark;
use super::page_cut::PageCut;
use super::page_turn::PageTurn;
use super::picture::Picture;
use super::table::ColumnTitle;
use super::text_field::{Editor, FieldData};
use super::{
    ButtonData, ButtonWiring, FieldWiring, HighlightData, HighlightWiring, Icon, ProgressData, SegmentsSlot, Surface, TextSlot, ToggleData,
    ToggleWiring, Ui,
};

/// Draws a button of its own size and shape from its data and what it's doing now
/// ([`ButtonData`]). Phantom's behaviour comes with it in the [`ButtonWiring`]: the slot attaches it to
/// the part that takes the pointer, or leaves it to Phantom to attach to all it returns.
pub type Button = Rc<dyn Fn(&Ui, &ButtonData, &ButtonWiring) -> El>;
/// Draws a switch or a checkbox from its data, its value and what it's doing now
/// ([`ToggleData`]), as [`Button`] draws a button: Phantom keeps the value and flips it on a press
/// through the [`ToggleWiring`].
pub type Toggle = Rc<dyn Fn(&Ui, &ToggleData, &ToggleWiring) -> El>;
/// Draws a highlight, the kit's part 3: a row, an item, a tab or a segment, from its variants and
/// what it's doing now ([`HighlightData`]), round its content as the screen laid it out: the part
/// that takes the pointer, which the slot draws in and around and moves only inside its place. Phantom's
/// behaviour comes with it in the [`HighlightWiring`].
pub type Highlight = Rc<dyn Fn(&Ui, &HighlightData, El, &HighlightWiring) -> El>;
/// Draws a single-line text field around its [`Editor`], which it places once, from the
/// field's data and what it's doing now ([`FieldData`]): its frame, what stands before its text, its focus and how it shows a
/// refused value, and while it's off. Phantom keys what it returns. Its [`FieldWiring`] is for a style that builds the
/// field from a kit component of its own: the text, and what changes and submits it.
pub type Field = Rc<dyn Fn(&Ui, &FieldData, Editor, &FieldWiring) -> El>;
/// Draws a progress bar and its number from a status and a value, or why there's none
/// ([`ProgressData`]).
pub type ProgressBar = Rc<dyn Fn(&Ui, &ProgressData) -> El>;
/// How each icon is drawn.
pub type Icons = Rc<dyn Fn(Icon) -> &'static rune::Icon>;

/// Every block, as a look draws it.
#[derive(Clone)]
pub struct Blocks {
    pub icons: Icons,
    pub button: Button,
    pub toggle: Toggle,
    pub highlight: Highlight,
    /// What the mark of a list goes from row to row on, a spring for each of its parts: the rows' content turns under the
    /// first ([`HighlightData::passing`](super::HighlightData::passing)). None: it's on its new row at once.
    pub slides: &'static [Spring],
    pub field: Field,
    pub progress_bar: ProgressBar,
    pub mark: DrawMark,
    pub segments: SegmentsSlot,
    pub surface: Surface,
    pub text: TextSlot,
    pub backdrop: Backdrop,
    pub divider: Divider,
    pub column_title: ColumnTitle,
    /// `None`: a window's page ends in a straight line under its tabs' band.
    pub page_cut: Option<PageCut>,
    /// `None`: an area with nothing to show has the kit's words in its middle ([`Ui::empty_state`], [`Ui::unavailable_state`]).
    pub nothing: Option<DrawNothing>,
    /// `None`: a screen has its figures as lines of its own.
    pub counts: Option<Counts>,
    /// `None`: the page picked is there at once.
    pub page_turn: Option<PageTurn>,
    pub picture: Picture,
    pub picker: Picker,
}

impl Blocks {
    pub fn icon(&self, icon: Icon) -> &'static rune::Icon {
        (self.icons)(icon)
    }
}
