//! Button: `ui.button("add", "Add").primary().on_press(…).build()`. The key names it for tests,
//! scripts and anchoring menus.
//!
//! A button is a block a style draws itself ([ADR 0016]): `build` hands the style's button slot
//! the button's data ([`ButtonData`]) and its [`ButtonWiring`], Phantom's behaviour, which the slot
//! attaches to the part that takes the pointer, or Phantom to all it returns.
//!
//! [ADR 0016]: ../../docs/adr/0016-styles-build-input-blocks.md

use std::rc::Rc;
use std::time::Duration;

use rune::{El, Tx, TxHandler};

use super::popover::EXPLAIN_AFTER;
use super::wiring::{Asked, Attach, ButtonWiring, Flags, Handler, OnPart, Parts, Press, Question, Tracked, handler};
use super::{HalfPicture, Icon, KeyLine, Ui, heard};

pub struct Button<'a> {
    ui: &'a Ui,
    key: String,
    label: String,
    emphasis: Emphasis,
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
    after: Option<Tail>,
    disabled: bool,
    icon: Option<Icon>,
    picture: Option<HalfPicture>,
    selected: bool,
    in_row: bool,
    on_part: Option<OnPart>,
    /// The tooltip's words, and what puts it on all that's drawn.
    tip: Option<(String, OnPart)>,
    opens: Option<bool>,
    /// The label that asks, and what assistive technology reads then ([`Button::asks_first`]).
    asks: Option<(String, String)>,
}

/// What kind of button it is, one of these: the kit Button's emphasis ([design/ui-kit.md](../../design/ui-kit.md)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Emphasis {
    /// The action its group leads with.
    Primary,
    /// Any other button: Phantom's has a fill and a border.
    Secondary,
    /// Text only: Phantom's has a fill only under the pointer. `muted`: in the muted text color,
    /// for what shouldn't draw the eye (Dismiss all).
    Quiet { muted: bool },
    /// It takes something of the person's away: a file to the Trash, a saved theme. Phantom's looks as any other button, but
    /// while it asks ([`AsksFirst::now`]).
    Destructive,
    /// It stands for something that needs attention.
    Warning,
    /// It stands for something that went wrong.
    Error,
}

/// How big a button is: the kit Button's size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    Regular,
    /// As AppKit's small controls: inside a notice, a popover or the status bar.
    Small,
    /// The smallest, lower than the line of words it stands by: a count, say. It has room for its label and what stands after it.
    Tiny,
    /// A table row's own button (its Pause or Resume): a little under the row's height. It's no Tab stop, as the row has
    /// the keys, and has a little room round it: the kit sees to both. What the slot returns is this wide and high.
    InRow([f32; 2]),
    /// Only its label in small text, in a line of it (a folder of a path): no box, so it takes
    /// the room the text would. It's no Tab stop, which the kit sees to, and never off.
    Inline,
}

/// What stands after a button's label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After<'a> {
    /// Its shortcut ("⌘Z").
    Keys(&'a str),
    /// An icon, which is never read out.
    Icon(Icon),
}

/// [`After`], as the builder holds it.
enum Tail {
    Keys(String),
    Icon(Icon),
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
    /// Its kind: how much it stands out, or what it stands for.
    pub emphasis: Emphasis,
    pub size: Size,
    /// As wide as the room it's given, its label centred.
    pub fill: bool,
    /// What stands after the label, or alone where that's empty.
    pub after: Option<After<'a>>,
    pub flags: Flags,
    /// It opens a list (a dropdown, its `label` the value shown), and whether that's open.
    pub opens: Option<bool>,
    /// It asks before it acts.
    pub asks: Option<AsksFirst<'a>>,
}

/// A button that asks before it acts ([`Button::asks_first`]), as its style draws it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AsksFirst<'a> {
    /// It was pressed and asks for a second press: its emphasis is [`Emphasis::Destructive`], and its label the one that asks.
    pub now: bool,
    /// The label it has when that's the other way. The button is as wide as the wider of the two, so asking never resizes it.
    pub other: &'a str,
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
            emphasis: Emphasis::Secondary,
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
            after: None,
            disabled: false,
            icon: None,
            picture: None,
            selected: false,
            in_row: false,
            on_part: None,
            tip: None,
            opens: None,
            asks: None,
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

    /// Its tooltip, which a screen reader hears after its name.
    pub fn help(self, words: impl Into<String>) -> Self {
        let words = words.into();
        self.tipped(words.clone(), move |all| all.help(words))
    }

    /// [`Self::help`] of a line of words that names a key. A look that draws its own tooltips shows `line` for it.
    pub fn help_keyed(self, words: String, line: KeyLine) -> Self {
        self.ui.keyed_help(&words, line);
        self.help(words)
    }

    /// It says what it does in a tooltip the screen puts under it ([`Ui::tooltip_below`]) once the pointer rests on it:
    /// `on_rest` hears it come to rest (`true`, after the same wait as macOS's) and leave (`false`). The wait is on all
    /// that's drawn, not on the part, which would hear the pointer come as late.
    pub fn explained<S: 'static>(self, message: &str, on_rest: impl Fn(&mut S, bool) + 'static) -> Self {
        self.tipped(message.to_owned(), move |all| {
            all.on_hover_change(move |s: &mut S, resting, _: &mut Tx| on_rest(s, resting)).hover_delays(EXPLAIN_AFTER, Duration::ZERO)
        })
    }

    /// `tip` on all of it, off or not; `words` on what's heard.
    fn tipped(mut self, words: String, tip: impl FnOnce(El) -> El + 'static) -> Self {
        self.tip = Some((words, Box::new(tip)));
        self
    }

    /// What the screen adds to the element that takes the pointer and the focus: keys of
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
        self.emphasis = Emphasis::Primary;
        self
    }

    /// It takes something of the person's away, and acts on the first press (Replace): [`Emphasis::Destructive`]. One that
    /// isn't a dialog's answer asks first ([`Self::asks_first`]).
    pub fn destructive(mut self) -> Self {
        self.emphasis = Emphasis::Destructive;
        self
    }

    /// It takes something away, and asks first: the first press only turns it [`Emphasis::Destructive`], showing `label` (a
    /// word as short as its own), and the second acts. Anything else puts it back: a press elsewhere, the focus leaving it,
    /// Escape, which does no more than that, or its going from the view. No timer does. The second click of a double-click and
    /// a held key's repeats aren't a second press. While it asks, assistive technology reads `question` for it, and is told it
    /// as it begins: what the next press does, and to what ("Press again to delete Evening").
    pub fn asks_first(mut self, label: &str, question: &str) -> Self {
        self.asks = Some((label.to_owned(), question.to_owned()));
        self
    }

    /// It stands for something that needs attention: [`Emphasis::Warning`].
    pub fn warning(mut self) -> Self {
        self.emphasis = Emphasis::Warning;
        self
    }

    /// It stands for something that went wrong: [`Emphasis::Error`].
    pub fn error(mut self) -> Self {
        self.emphasis = Emphasis::Error;
        self
    }

    /// Text only, a fill only under the pointer: lighter than a plain button.
    pub fn ghost(mut self) -> Self {
        self.emphasis = Emphasis::Quiet { muted: false };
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
        self.emphasis = Emphasis::Quiet { muted: false };
        self
    }

    /// A text button in the muted color, for what shouldn't draw the eye (Dismiss all).
    pub fn muted(mut self) -> Self {
        self.emphasis = Emphasis::Quiet { muted: true };
        self
    }

    /// Its shortcut ("⌘Z") inside it after the label, muted; nothing for `None`.
    pub fn hint(mut self, hint: Option<String>) -> Self {
        if let Some(keys) = hint {
            self.after = Some(Tail::Keys(keys));
        }
        self
    }

    /// An icon after its label, or alone where that's empty ([`After::Icon`]).
    pub fn icon_after(mut self, icon: Icon) -> Self {
        self.after = Some(Tail::Icon(icon));
        self
    }

    /// How wide it is as the look's style draws it, where nothing holds it narrower.
    pub fn width(self) -> f32 {
        super::sheet::natural_width(&self.build())
    }

    /// The button as the look's style draws it, with Phantom's behaviour attached: to the part
    /// the slot picked, or to all it drew.
    pub fn build(self) -> El {
        self.placed(None, |ui, data, wiring| (ui.blocks.button)(ui, data, wiring))
    }

    /// The button with no look of its own, so the style's button slot isn't asked: `content` is all there is of it, told
    /// what the button is doing ([`ButtonData::flags`]), with Phantom's behaviour on the element it returns, which the
    /// button keys. It makes anything that takes no input of its own pressable: a preview.
    pub fn headless(self, content: impl FnOnce(&Ui, &ButtonData) -> El) -> El {
        self.placed(None, |ui, data, wiring| {
            // Keyed on the part itself: it's what a popup opens beside, and what a tooltip is of.
            wiring.attach_with(content(ui, data), Attach { key: false, ..Attach::ALL }).key(wiring.key().to_owned())
        })
    }

    /// [`Self::build`] inside `label`, which puts words round it, as an HTML `<label>` does: all of that is the
    /// button. Pointing at the words hovers it, a press on them presses it, it's one Tab stop, and a screen reader
    /// reads the words and its own label as one. The style draws the button as it draws any, and isn't told: it lights
    /// for the words where the style draws its hover from [`ButtonData::flags`], as every style does a tiny one's.
    pub fn build_in_label(self, label: impl FnOnce(El) -> El) -> El {
        self.placed(Some(Box::new(label)), |ui, data, wiring| (ui.blocks.button)(ui, data, wiring))
    }

    fn placed(mut self, in_label: Option<Box<dyn FnOnce(El) -> El + '_>>, draw: impl FnOnce(&Ui, &ButtonData, &ButtonWiring) -> El) -> El {
        let ui = self.ui;
        let name = self.accessible.take().unwrap_or_else(|| self.label.clone());
        // Words that only repeat the name are heard once.
        let (words, tip) = self.tip.take().map(|(words, tip)| (Some(words).filter(|words| *words != name), tip)).unzip();
        if let Some(words) = words.flatten() {
            self = self.on_part(|part| part.description(words));
        }
        let size = match () {
            () if self.inline => Size::Inline,
            () if self.in_row => Size::InRow(IN_ROW),
            () if self.tiny => Size::Tiny,
            () if self.small => Size::Small,
            () => Size::Regular,
        };
        let (question, asks_label) =
            self.asks.map(|(label, words)| (Question { asked: ui.local::<Asked>(&self.key), words }, label)).unzip();
        if let Some(question) = question.as_ref().filter(|_| self.disabled) {
            question.put_back();
        }
        let asking = question.as_ref().filter(|q| q.asking());
        let (label, emphasis) = match &asks_label {
            Some(asks) if asking.is_some() => (asks, Emphasis::Destructive),
            _ => (&self.label, self.emphasis),
        };
        let asks = asks_label.as_ref().map(|asks| match asking {
            Some(_) => AsksFirst { now: true, other: &self.label },
            None => AsksFirst { now: false, other: asks },
        });
        let parts = Parts {
            key: self.key.clone(),
            label: asking.map_or(name, |q| q.words.clone()),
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
        wiring.labelled = in_label.is_some();
        wiring.question = question;
        let data = ButtonData {
            key: &self.key,
            label,
            icon: self.icon,
            picture: self.picture.as_ref(),
            selected: self.selected,
            emphasis,
            size,
            fill: self.fill,
            after: self.after.as_ref().map(|tail| match tail {
                Tail::Keys(keys) => After::Keys(keys),
                Tail::Icon(icon) => After::Icon(*icon),
            }),
            flags: wiring.flags(),
            opens: self.opens,
            asks,
        };
        #[cfg(feature = "harness")]
        super::wiring::BUILT.with(|b| b.borrow_mut().push((self.key.clone(), data.flags)));
        let drawn = draw(ui, &data, &wiring);
        assert!(
            !wiring.left_in_hand(),
            "control {}: a kit component was given the control's parts and not put in place with `hand_over`",
            self.key
        );
        let button = heard::only(if wiring.claimed() { drawn } else { wiring.attach(drawn) });
        let button = match in_label {
            Some(label) => wiring.attach_label(label(button)),
            None => button,
        };
        let button = match tip {
            None => button,
            Some(tip) if heard::is_wired(&button) => tip(button),
            Some(tip) => tip(button).description(""),
        };
        if size == Size::InRow(IN_ROW) { button.mx(IN_ROW_ROOM).my(IN_ROW_ROOM) } else { button }
    }
}
