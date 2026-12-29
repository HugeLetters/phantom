//! Button: `ui.button("add", "Add").primary().on_press(…).build()`. The key names it for tests,
//! scripts and anchoring menus.
//!
//! A button is a block a style draws itself ([ADR 0016]): `build` hands the style's button slot
//! the button's data ([`ButtonData`]) and its [`ButtonWiring`], Phantom's behaviour, which the slot
//! attaches to the part that takes the pointer, or Phantom to all it returns.
//!
//! [ADR 0016]: ../../docs/adr/0016-styles-build-input-blocks.md

use std::rc::Rc;

use rune::{El, Tx, TxHandler};

use super::wiring::{ButtonWiring, Flags, Handler, OnPart, Parts, Press, Tracked, handler};
use super::{HalfPicture, Icon, Tone, Ui};

pub struct Button<'a> {
    ui: &'a Ui,
    key: String,
    label: String,
    kind: Kind,
    small: bool,
    tiny: bool,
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
    tone: Option<ButtonTone>,
    more: bool,
    drawn_by: Option<DrawnBy>,
}

/// What draws a button in place of the style's button slot: a part that takes no input of its own, pressed.
type DrawnBy = Box<dyn Fn(&Ui, &ButtonData, &ButtonWiring) -> El>;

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

/// How much a button stands out: the kit Button's emphasis ([design/ui-kit.md](../../design/ui-kit.md)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Emphasis {
    /// The action its group leads with.
    Primary,
    /// Any other button: Phantom's has a fill and a border.
    Secondary,
    /// Text only: Phantom's has a fill only under the pointer. `muted`: in the muted text color,
    /// for what shouldn't draw the eye (Dismiss all).
    Quiet { muted: bool },
    /// It takes something of the person's away: a file to the Trash, a saved theme. Phantom's looks as any other button.
    Destructive,
}

/// What a button is about, once that needs a look: the count of what went wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonTone {
    Warning,
    Error,
}

impl From<ButtonTone> for Tone {
    fn from(tone: ButtonTone) -> Tone {
        match tone {
            ButtonTone::Warning => Tone::Warning,
            ButtonTone::Error => Tone::Error,
        }
    }
}

/// How big a button is: the kit Button's size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    Regular,
    /// As AppKit's small controls: inside a notice, a popover or the status bar.
    Small,
    /// The smallest, lower than the line of words it stands by: a count, say. Its tone alone says how it stands out,
    /// whatever its emphasis, and it has room for its label and ›.
    Tiny,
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
    /// Its colors say so. A quiet button has none.
    pub tone: Option<ButtonTone>,
    /// There's more behind it: › ([`Icon::Into`]) after the label, or alone.
    pub more: bool,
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
            tiny: false,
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
            tone: None,
            more: false,
            drawn_by: None,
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

    /// `draw` draws it, not the style's button slot: for another part that's pressed (a color's
    /// swatch, the Picture), which gets the Button's behaviour.
    pub(super) fn drawn_by(mut self, draw: impl Fn(&Ui, &ButtonData, &ButtonWiring) -> El + 'static) -> Self {
        self.drawn_by = Some(Box::new(draw));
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

    /// It takes something of the person's away (Replace, a saved theme's Delete): [`Emphasis::Destructive`].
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

    /// The smallest, for a count beside a line of words ([`Size::Tiny`]).
    pub fn tiny(mut self) -> Self {
        self.tiny = true;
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

    /// What it's about, once that needs a look ([`ButtonData::tone`]).
    pub fn tone(mut self, tone: Option<ButtonTone>) -> Self {
        self.tone = tone;
        self
    }

    /// There's more behind it, a popover say: › after its label ([`ButtonData::more`]).
    pub fn more(mut self) -> Self {
        self.more = true;
        self
    }

    /// How wide it is as the look's style draws it, where nothing holds it narrower.
    pub fn width(self) -> f32 {
        super::sheet::natural_width(&self.build())
    }

    /// The button as the look's style draws it, with Phantom's behaviour attached: to the part
    /// the slot picked, or to all it drew.
    pub fn build(self) -> El {
        self.placed(None)
    }

    /// [`Self::build`] inside `label`, which puts words round it, as an HTML `<label>` does: all of that is the
    /// button. Pointing at the words hovers it, a press on them presses it, it's one Tab stop, and a screen reader
    /// reads the words and its own label as one. The style draws the button as it draws any, and isn't told: it lights
    /// for the words where the style draws its hover from [`ButtonData::flags`], as every style does a tiny one's.
    pub fn build_in_label(self, label: impl FnOnce(El) -> El) -> El {
        self.placed(Some(Box::new(label)))
    }

    fn placed(self, label: Option<Box<dyn FnOnce(El) -> El + '_>>) -> El {
        let ui = self.ui;
        let size = match () {
            () if self.inline => Size::Inline,
            () if self.in_row => Size::InRow(IN_ROW),
            () if self.tiny => Size::Tiny,
            () if self.small => Size::Small,
            () => Size::Regular,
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
        let mut wiring = ButtonWiring::new(press, parts, ui.local::<Tracked>(&self.key), ui.locals.clone());
        wiring.labelled = label.is_some();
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
            tone: self.tone,
            more: self.more,
        };
        #[cfg(feature = "harness")]
        super::wiring::BUILT.with(|b| b.borrow_mut().push((self.key.clone(), data.flags)));
        let drawn = match &self.drawn_by {
            Some(draw) => draw(ui, &data, &wiring),
            None => (ui.blocks.button)(ui, &data, &wiring),
        };
        assert!(
            !wiring.left_in_hand(),
            "control {}: a kit component was given the control's parts and not put in place with `hand_over`",
            self.key
        );
        let button = if wiring.claimed() { drawn } else { wiring.attach(drawn) };
        let button = match label {
            Some(label) => wiring.attach_label(label(button)),
            None => button,
        };
        if size == Size::InRow(IN_ROW) { button.mx(IN_ROW_ROOM).my(IN_ROW_ROOM) } else { button }
    }
}
