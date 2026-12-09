//! Button: `ui.button("add", "Add").primary().on_press(…).build()`. The key names it for tests,
//! scripts and anchoring menus.

use rune::{El, Tx, text};
use rune_kit::ButtonVariant;

use super::{Ui, keyed};
use crate::theme::Colors;

pub struct Button<'a> {
    ui: &'a Ui,
    key: String,
    label: String,
    inner: rune_kit::Button,
    /// Borderless, its label in the muted text color.
    muted: bool,
    /// What a press on the button does while it's disabled.
    when_disabled: Option<Box<dyn FnOnce(El) -> El>>,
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
    disabled: bool,
}

impl Ui {
    pub fn button(&self, key: impl Into<String>, label: &str) -> Button<'_> {
        Button {
            ui: self,
            key: key.into(),
            label: label.to_owned(),
            inner: rune_kit::Button::new(label),
            muted: false,
            when_disabled: None,
            first_focus: false,
            tab_stop: false,
            default: false,
            accessible: None,
            fill: false,
            hint: None,
            primary: false,
            disabled: false,
        }
    }
}

impl Button<'_> {
    /// The action a group of buttons leads with. While it's off it looks as quiet as any button
    /// that's off (#33): the lead's color is for when it can act.
    pub fn primary(mut self) -> Self {
        self.primary = true;
        self
    }

    /// Text only, a fill only under the pointer: lighter than a plain button.
    pub fn ghost(mut self) -> Self {
        self.inner = self.inner.variant(ButtonVariant::Ghost);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self.inner = self.inner.disabled(disabled);
        self
    }

    pub fn on_press<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.inner = self.inner.on_press(f);
        self
    }

    pub fn on_press_tx<S: 'static>(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.inner = self.inner.on_press_tx(f);
        self
    }

    /// A disabled button takes no presses itself; this one catches them on its key, to say why.
    pub fn on_press_disabled<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.when_disabled = Some(Box::new(move |e| e.on_press(f)));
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
    /// focused control takes Return itself (a text field, a pop-up menu); Space still presses the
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
        self.inner = self.inner.control_size(rune_kit::ControlSize::Small);
        self
    }

    /// No fill or border until it's hovered: a text button.
    pub fn borderless(mut self) -> Self {
        self.inner = self.inner.variant(ButtonVariant::Ghost);
        self
    }

    /// A text button in the muted color, for what shouldn't draw the eye (Dismiss all).
    pub fn muted(mut self) -> Self {
        self.muted = true;
        self
    }

    /// Its shortcut ("⌘Z") inside it after the label, muted; nothing for `None`.
    pub fn hint(mut self, hint: Option<String>) -> Self {
        self.hint = hint;
        self
    }

    pub fn build(self) -> El {
        let k = &self.ui.k;
        let mut inner = self.inner;
        if self.primary && !self.disabled {
            inner = inner.variant(ButtonVariant::Contrast);
        }
        if let Some(hint) = self.hint {
            let label = self.label.clone();
            let muted = k.ty.text_xsmall;
            let gap = self.ui.spacing.s3;
            inner = inner.label_with(move |font, ink| {
                rune::row()
                    .gap(gap)
                    .center_y()
                    .child(text(label).font(font).color(ink))
                    .child(text(hint).key("notice-action-hint").font(muted).color(ink.alpha(Colors::HINT_INK)))
            });
        }
        if self.muted {
            let color = k.c.text_muted;
            let label = self.label.clone();
            inner = inner.variant(ButtonVariant::Ghost).label_with(move |font, _| text(label).font(font).color(color));
        }
        let mut built = super::ringed(inner.build(k), k);
        if self.fill {
            built = built.w_full();
        }
        if let Some(label) = self.accessible {
            built = built.label(label);
        }
        if self.tab_stop {
            built = super::tab_stop(built);
        }
        if self.default {
            built = built.default_button();
        }
        let button = keyed(self.key, if self.first_focus { built.tab_index(1) } else { built });
        match self.when_disabled {
            Some(attach) => attach(button),
            None => button,
        }
    }
}
