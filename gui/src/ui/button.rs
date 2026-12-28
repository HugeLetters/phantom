//! Button: `ui.button("add", "Add").primary().on_press(…).build()`. The key names it for tests,
//! scripts and anchoring menus.
//!
//! A button is a block a style draws itself ([ADR 0016]): `build` hands the style's button slot
//! the button's data ([`ButtonData`]) and its [`ButtonWiring`], Phantom's behaviour, which the slot
//! attaches to the part that takes the pointer, or Phantom to all it returns. [`phantom`] is
//! Phantom's own: rune-kit's button, its focus ring 2.5 points out.
//!
//! [ADR 0016]: ../../../docs/adr/0016-styles-build-input-blocks.md

use std::rc::Rc;

use rune::{El, Tx, TxHandler, el, icon, row, text};
use rune_kit::{ButtonVariant, IconButton, IconButtonVariant, Select, State};

use super::ground::marked;
use super::table::DISABLED;
use super::wiring::{ButtonWiring, Flags, Handler, OnPart, Parts, Press, Tracked, handler};
use super::{HalfPicture, Icon, Ui};
use crate::style::Colors;

pub struct Button<'a> {
    ui: &'a Ui,
    key: String,
    label: String,
    kind: Kind,
    small: bool,
    inline: bool,
    press: Option<TxHandler>,
    /// The same press as written, for a kit component ([`super::ButtonWiring::on_press`]).
    kit_press: Option<Handler>,
    /// What a press on the button does while it's disabled.
    when_disabled: Option<TxHandler>,
    first_focus: bool,
    /// Tab reaches it with Full Keyboard Access off ([`super::tab_stop`]).
    tab_stop: bool,
    /// Return presses it wherever the focus is, unless the focused control takes Return itself.
    default: bool,
    /// What VoiceOver reads, when the label it shows doesn't say it (a glyph).
    accessible: Option<String>,
    fill: bool,
    /// A shortcut shown inside it after the label, muted.
    hint: Option<String>,
    primary: bool,
    destructive: bool,
    disabled: bool,
    icon: Option<Icon>,
    picture: Option<HalfPicture>,
    selected: bool,
    in_row: bool,
    on_part: Option<OnPart>,
    opens: Option<bool>,
}

/// How much a button stands out before it's primary: Phantom's builder's word, which
/// [`Emphasis`] carries to the slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// A fill and a border.
    Plain,
    /// Text only, a fill only under the pointer.
    Ghost,
    /// [`Kind::Ghost`], its label in the muted text color.
    Muted,
}

/// How much a button stands out: the kit Button's emphasis ([design/ui-kit.md](../../../design/ui-kit.md)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Emphasis {
    /// The action its group leads with.
    Primary,
    /// Any other button: Phantom's has a fill and a border.
    Secondary,
    /// Text only: Phantom's has a fill only under the pointer. `muted`: in the muted text color,
    /// for what shouldn't draw the eye (Dismiss all).
    Quiet { muted: bool },
    /// It puts something of the person's in the Trash. Phantom's looks as any other button.
    Destructive,
}

/// How big a button is: the kit Button's size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    Regular,
    /// As AppKit's small controls: inside a notice, a popover or the status bar.
    Small,
    /// A table row's own button (its Pause or Resume): a little under the row's height. It's no Tab stop, as the row has
    /// the keys, and has a little room round it: the kit sees to both. What the slot returns is this wide and high.
    InRow([f32; 2]),
    /// Only its label in small text, in a line of it (a folder of a path): no box, so it takes
    /// the room the text would. It's no Tab stop, which the kit sees to, and never off.
    Inline,
}

/// What a style's button slot draws ([`super::blocks::Button`]): the button's data, and what it's
/// doing now.
pub struct ButtonData<'a> {
    /// What tests and menus find it by; the key of its local state ([`Ui::local`]).
    pub key: &'a str,
    pub label: &'a str,
    /// The button's content is this icon, at rest as strong as its emphasis says (muted or not).
    /// `label` is then empty, but for a sign Phantom writes as text (×, −, +), which another style
    /// may draw as the icon instead.
    pub icon: Option<Icon>,
    /// The button's content is this picture; `label` is empty.
    pub picture: Option<&'a HalfPicture>,
    /// What it stands for is in use, and a press does nothing: its look says so. Only a picture's is.
    pub selected: bool,
    /// How much it stands out: primary, secondary or quiet.
    pub emphasis: Emphasis,
    pub size: Size,
    /// As wide as the room it's given, its label centred.
    pub fill: bool,
    /// Its shortcut ("⌘Z"), shown after the label.
    pub hint: Option<&'a str>,
    pub flags: Flags,
    /// It opens a list (a dropdown, its `label` the value shown), and whether that's open.
    pub opens: Option<bool>,
}

/// How big a table row's own button is, and the room round it: compact, so a row keeps its height.
const IN_ROW: [f32; 2] = [22.0, 18.0];
const IN_ROW_ROOM: f32 = 1.0;

impl Ui {
    pub fn button(&self, key: impl Into<String>, label: &str) -> Button<'_> {
        Button {
            ui: self,
            key: key.into(),
            label: label.to_owned(),
            kind: Kind::Plain,
            small: false,
            inline: false,
            press: None,
            kit_press: None,
            when_disabled: None,
            first_focus: false,
            tab_stop: false,
            default: false,
            accessible: None,
            fill: false,
            hint: None,
            primary: false,
            destructive: false,
            disabled: false,
            icon: None,
            picture: None,
            selected: false,
            in_row: false,
            on_part: None,
            opens: None,
        }
    }
}

impl Button<'_> {
    /// A dropdown: it opens a list, `open` now ([`ButtonData::opens`]). Its label is the
    /// value shown; [`Button::accessible`] names what the value is of.
    pub fn opens(mut self, open: bool) -> Self {
        self.opens = Some(open);
        self
    }

    /// Its content is `icon` ([`ButtonData::icon`]). A button with no label says what it does with
    /// [`Button::accessible`].
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// A table row's own button ([`Size::InRow`]).
    pub fn in_row(mut self) -> Self {
        self.in_row = true;
        self
    }

    /// Its content is `picture` ([`ButtonData::picture`]); its label is empty.
    pub fn picture(mut self, picture: HalfPicture) -> Self {
        self.picture = Some(picture);
        self
    }

    /// Whether what its picture stands for is in use ([`ButtonData::selected`]), which a screen reader hears too.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self.on_part(move |part| part.a11y_selected(selected))
    }

    /// What the screen adds to the element that takes the pointer and the focus: a tooltip, keys of
    /// its own. Each call adds to the ones before.
    pub fn on_part(mut self, add: impl FnOnce(El) -> El + 'static) -> Self {
        self.on_part = Some(match self.on_part.take() {
            Some(before) => Box::new(move |part| add(before(part))),
            None => Box::new(add),
        });
        self
    }

    /// The action a group of buttons leads with. While it's off it looks as quiet as any button
    /// that's off (#33): the lead's color is for when it can act.
    pub fn primary(mut self) -> Self {
        self.primary = true;
        self
    }

    /// It puts something of the person's in the Trash (Replace).
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    /// Text only, a fill only under the pointer: lighter than a plain button.
    pub fn ghost(mut self) -> Self {
        self.kind = Kind::Ghost;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_press<S: 'static>(self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_press_tx(move |s: &mut S, _: &mut Tx| f(s))
    }

    pub fn on_press_tx<S: 'static>(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        let f = Rc::new(f);
        let g = f.clone();
        self.press = Some(TxHandler::new(move |s: &mut S, tx: &mut Tx| g(s, tx)));
        self.kit_press = Some(handler(move |s: &mut S, tx: &mut Tx| f(s, tx)));
        self
    }

    /// A disabled button takes no presses itself; this one catches them on its key, to say why.
    pub fn on_press_disabled<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.when_disabled = Some(TxHandler::new(move |s: &mut S, _: &mut Tx| f(s)));
        self
    }

    /// What VoiceOver reads for it, when what it shows is a glyph: "Dismiss" for ×.
    pub fn accessible(mut self, label: &str) -> Self {
        self.accessible = Some(label.to_owned());
        self
    }

    /// First in the Tab order, so a page of settings that opens focuses it.
    pub fn first_focus(mut self, first: bool) -> Self {
        self.first_focus = first;
        self
    }

    /// Tab reaches it with Full Keyboard Access off, as it does a text field: for a button among
    /// controls that are all Tab stops (a color's picker).
    pub fn tab_stop(mut self) -> Self {
        self.tab_stop = true;
        self
    }

    /// The window's or sheet's default button: Return presses it wherever the focus is, unless the
    /// focused control takes Return itself (a text field, a dropdown); Space still presses the
    /// focused control. Drawn as it is otherwise.
    pub fn default_button(mut self) -> Self {
        self.default = true;
        self
    }

    /// As wide as the space it's given, the label centred.
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }

    /// Small, as AppKit's small controls: for buttons inside a notice, a popover or the status bar.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// A press in a line of small text ([`Size::Inline`]).
    pub fn inline(mut self) -> Self {
        self.inline = true;
        self
    }

    /// No fill or border until it's hovered: a text button.
    pub fn borderless(mut self) -> Self {
        self.kind = Kind::Ghost;
        self
    }

    /// A text button in the muted color, for what shouldn't draw the eye (Dismiss all).
    pub fn muted(mut self) -> Self {
        self.kind = Kind::Muted;
        self
    }

    /// Its shortcut ("⌘Z") inside it after the label, muted; nothing for `None`.
    pub fn hint(mut self, hint: Option<String>) -> Self {
        self.hint = hint;
        self
    }

    /// The button as the look's style draws it, with Phantom's behaviour attached: to the part
    /// the slot picked, or to all it drew.
    pub fn build(self) -> El {
        let ui = self.ui;
        let size = match (self.inline, self.in_row, self.small) {
            (true, ..) => Size::Inline,
            (false, true, _) => Size::InRow(IN_ROW),
            (false, false, true) => Size::Small,
            (false, false, false) => Size::Regular,
        };
        let parts = Parts {
            key: self.key.clone(),
            label: self.accessible.unwrap_or_else(|| self.label.clone()),
            disabled: self.disabled,
            press: self.press,
            when_disabled: self.when_disabled,
            takes_focus: !matches!(size, Size::Inline | Size::InRow(_)),
            first_focus: self.first_focus,
            tab_stop: self.tab_stop,
            default: self.default,
            on_part: self.on_part,
        };
        let press = Press::new(self.kit_press, self.opens.map(|open| (open, self.label.clone())));
        let wiring = ButtonWiring::new(press, parts, ui.local::<Tracked>(&self.key), ui.locals.clone());
        let data = ButtonData {
            key: &self.key,
            label: &self.label,
            icon: self.icon,
            picture: self.picture.as_ref(),
            selected: self.selected,
            // No button is both primary and text only; one that were would lead as primary.
            emphasis: match (self.primary, self.kind) {
                _ if self.destructive => Emphasis::Destructive,
                (true, _) => Emphasis::Primary,
                (false, Kind::Plain) => Emphasis::Secondary,
                (false, Kind::Ghost) => Emphasis::Quiet { muted: false },
                (false, Kind::Muted) => Emphasis::Quiet { muted: true },
            },
            size,
            fill: self.fill,
            hint: self.hint.as_deref(),
            flags: wiring.flags(),
            opens: self.opens,
        };
        #[cfg(test)]
        super::wiring::BUILT.with(|b| b.borrow_mut().push((self.key.clone(), data.flags)));
        let drawn = (ui.blocks.button)(ui, &data, &wiring);
        assert!(
            !wiring.left_in_hand(),
            "control {}: a kit component was given the control's parts and not put in place with `hand_over`",
            self.key
        );
        let button = if wiring.claimed() { drawn } else { wiring.attach(drawn) };
        if size == Size::InRow(IN_ROW) { button.mx(IN_ROW_ROOM).my(IN_ROW_ROOM) } else { button }
    }
}

/// Phantom's button: rune-kit's, its focus ring 2.5 points out ([`super::ringed`]). It leaves the
/// wiring to be attached to all of it. A dropdown is rune-kit's `Select` trigger.
pub fn phantom(ui: &Ui, b: &ButtonData, wiring: &ButtonWiring) -> El {
    let k = &ui.k;
    if let Some(open) = b.opens {
        return dropdown(ui, b, wiring, open);
    }
    if let Some(picture) = b.picture {
        return super::chip::phantom(ui, b, picture);
    }
    if b.size == Size::Inline {
        // Muted, it takes the text's full colour under the pointer; held, a fill behind it, as
        // every text button has.
        let lit = b.flags.hovered || b.flags.pressed;
        let muted = b.emphasis == (Emphasis::Quiet { muted: true });
        let ink = if muted && !lit { k.c.text_muted } else { k.c.text_base };
        let held = b.flags.pressed.then(|| el().pin(Some(-4.0), Some(-2.0), Some(-4.0), Some(-2.0)).radius(k.radius.sm).fill(k.c.pressed));
        return el().children(held).child(text(b.label.to_owned()).font(k.ty.text_small).color(ink));
    }
    if let Some(icon) = b.icon.filter(|_| b.label.is_empty()) {
        return icon_only(ui, b, icon);
    }
    let disabled = b.flags.disabled;
    let mut inner = rune_kit::Button::new(b.label).disabled(disabled);
    if matches!(b.emphasis, Emphasis::Quiet { .. }) {
        inner = inner.variant(ButtonVariant::Ghost);
    }
    if b.size == Size::Small {
        inner = inner.control_size(rune_kit::ControlSize::Small);
    }
    if b.emphasis == Emphasis::Primary && !disabled {
        inner = inner.variant(ButtonVariant::Contrast);
    }
    if let Some(hint) = b.hint {
        let (label, hint) = (b.label.to_owned(), hint.to_owned());
        let muted = k.ty.text_xsmall;
        let gap = ui.spacing.s3;
        inner = inner.label_with(move |font, ink| {
            rune::row()
                .gap(gap)
                .center_y()
                .child(text(label).font(font).color(ink))
                .child(text(hint).key("notice-action-hint").font(muted).color(ink.alpha(Colors::HINT_INK)))
        });
    }
    if b.emphasis == (Emphasis::Quiet { muted: true }) {
        let color = k.c.text_muted;
        let label = b.label.to_owned();
        inner = inner.variant(ButtonVariant::Ghost).label_with(move |font, _| text(label).font(font).color(color));
    }
    let built = super::ringed(inner.build(k), k);
    if b.fill { built.w_full() } else { built }
}

/// Phantom's dropdown: rune-kit's `Select` trigger, which draws its own hover, press and
/// focus, so it's handed the press and put in place rather than wired over.
fn dropdown(ui: &Ui, b: &ButtonData, wiring: &ButtonWiring, open: bool) -> El {
    let disabled = b.flags.disabled;
    let mut select = Select::new(b.key, &[b.label]).label(b.label).current(Some(b.label)).open(open);
    if disabled {
        select = select.state(State::Disabled);
    }
    let mut trigger = select.trigger(&ui.k);
    if let Some(press) = wiring.press().filter(|_| !disabled) {
        trigger = trigger.on_press(press);
    }
    wiring.hand_over(trigger)
}

/// Phantom's button whose content is an icon: rune-kit's icon button, muted, or for a table row's
/// own, a small neutral button.
fn icon_only(ui: &Ui, b: &ButtonData, glyph: Icon) -> El {
    if let Size::InRow(size) = b.size {
        return in_row(ui, b, glyph, size);
    }
    let k = &ui.k;
    let (variant, size) = match b.size {
        Size::Small => (IconButtonVariant::GhostMuted, rune_kit::ControlSize::Small),
        _ => (IconButtonVariant::Ghost, rune_kit::ControlSize::Regular),
    };
    // Rune lights a muted button's icon under the pointer, toward `icon_base`; these stay muted.
    let mut muted = k.clone();
    muted.c.icon_base = muted.c.icon_muted;
    let button = IconButton::new(ui.icon(glyph)).variant(variant).control_size(size).disabled(b.flags.disabled);
    super::ringed(button.build(&muted), k)
}

/// A table row's button (#33): its icon in a small rounded button, the
/// look's neutral button fill at rest, a step stronger on hover, stronger again pressed; off, the
/// same button greyed. The icon is muted, or in full strength where the button isn't
/// ([`Emphasis::Quiet`]).
fn in_row(ui: &Ui, b: &ButtonData, glyph: Icon, [w, h]: [f32; 2]) -> El {
    let c = &ui.k.c;
    let color = if b.emphasis == (Emphasis::Quiet { muted: true }) { c.text_muted } else { c.text_base };
    let button = row()
        .size(w, h)
        .center()
        .fill(c.bg_button_neutral)
        // Around the fill, not over it, so it takes in the row's own color (selected, hovered).
        .box_shadow(rune::Shadow { spread: 1.0, color: c.border_muted, ..Default::default() })
        .radius((ui.k.radius.sm - 1.0).max(0.0))
        .child(icon(ui.icon(glyph), 12.0).color(color));
    // On its own fill, whatever its row is.
    let button = marked(button, ui.ground());
    if b.flags.disabled { button.opacity(DISABLED) } else { button.cursor(rune::Cursor::Pointer).hover(c.hover).press(c.pressed) }
}
