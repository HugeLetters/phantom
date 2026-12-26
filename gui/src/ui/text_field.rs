//! Single-line text field: `ui.text_field("magnet-field", &s.magnet, "Magnet link").on_edit(…)
//! .on_submit(…).build()`. It's as wide as its text unless it grows in its row (`.grow(1.0)` on
//! what's built) or is given a [`width`](TextField::width), which it fills whatever its text.
//!
//! A boxed field is a block a style draws itself ([ADR 0016]): `build` hands the style's field
//! slot the field's data ([`FieldData`]) and its [`Editor`], Rune's text editing with Phantom's
//! handlers on it. The slot draws the frame, the focus, the refused and the off states around the editor and
//! may set the text's font and colors; the editing (typing, the caret, selection, IME, what the
//! value is) stays Rune's and Phantom's. [`phantom`] is Phantom's own: rune-kit's box with a sheen
//! and, focused, a ring; in a list's row (a file being renamed), the row's own fill and an accent line under the text.
//! A field [`plain`](TextField::plain) sits in something else, which shows its focus, and goes through no slot. Either way its text starts where the
//! style says ([`Spacing::field_text`](crate::style::Spacing)).
//!
//! [ADR 0016]: ../../../docs/adr/0016-styles-build-input-blocks.md

use std::rc::Rc;

use rune::{Color, El, TextEdit, TextStyle, Tx, el, row, text};
use rune_kit::{FieldMetrics, Kit, TextInput};

use super::wiring::{Edit, FieldWiring, Handler, Parts, Text, Tracked, handler};
use super::{Ground, Ui};

pub struct TextField<'a> {
    ui: &'a Ui,
    key: String,
    edit: TextEdit,
    placeholder: String,
    width: Option<f32>,
    height: Option<f32>,
    inner: TextInput,
    plain: bool,
    /// The text's font, where the screen set it: it matches a text the field stands in for.
    font: Option<TextStyle>,
    prefix: String,
    refused: bool,
    disabled: bool,
    /// The label, for the wiring.
    label: String,
    /// The handlers as written, for a kit component the style builds the field from
    /// ([`FieldWiring`]).
    kit_edit: Option<Handler>,
    kit_change: Option<Handler>,
    kit_submit: Option<Handler>,
}

/// What a style's field slot draws ([`super::blocks::Field`]): the field's data, and what it's
/// doing now.
pub struct FieldData<'a> {
    /// What tests find it by, and the key of its local state ([`Ui::local`]). Phantom puts it on
    /// the element the slot returns.
    pub key: &'a str,
    /// Shown while the field is empty, which the slot draws itself, inert, cut to one line
    /// ([`FieldFlags::empty`]).
    pub placeholder: &'a str,
    /// What stands before the text, inside the field, and isn't edited: a renamed file's folder (`Making of/`),
    /// or empty. The slot draws it in a grey of its own ([`Editor::plain_after`]).
    pub prefix: &'a str,
    /// The height the screen gave it, which the slot keeps: a field over a heading (Rename) is
    /// the heading's height. `None`: the slot's own.
    pub height: Option<f32>,
    pub flags: FieldFlags,
}

/// What a field is doing now, as Phantom last saw it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FieldFlags {
    /// It has the keyboard focus.
    pub focused: bool,
    /// The screen refused what's in it, and says why in a note it draws itself (under the
    /// field, or by its button): the field's own look of it is the style's, never a red outline.
    pub refused: bool,
    /// It holds no text: the placeholder shows.
    pub empty: bool,
    /// It's off: it takes no focus, typing or press (Phantom makes it inert), and the slot draws
    /// it so. Add's link field while there's no service to add to.
    pub disabled: bool,
}

/// Rune's text editing with Phantom's handlers on it, for a field slot to place, once: the text,
/// typing, the caret, selection, IME and the value are theirs. A style may set how the text looks
/// ([`font`](Self::font), [`ink`](Self::ink), [`selection`](Self::selection)), never how it
/// behaves, and builds it [`boxed`](Self::boxed) in rune-kit's box or [`plain`](Self::plain) for a
/// frame of its own. Either way the text starts the style's
/// [`field_text`](crate::style::Spacing::field_text) in from its left and sits in the middle of
/// its height, so a field opened over a text (Rename, which lays out with the same length) leaves
/// it where it was.
pub struct Editor {
    inner: TextInput,
    /// Where the text starts: the style's `field_text`.
    inset: f32,
    /// The font set so far, and whether the screen set it.
    font: Option<TextStyle>,
    screens_font: bool,
    ink: Option<Color>,
    selection: Option<Color>,
}

impl Editor {
    /// The text's font (the caret and selection follow it), unless the screen set one to match
    /// a text the field stands in for (Rename's heading), which stays.
    pub fn font(mut self, style: TextStyle) -> Self {
        if !self.screens_font {
            self.inner = self.inner.text_style(style);
            self.font = Some(style);
        }
        self
    }

    /// The text's color, and the caret's.
    pub fn ink(mut self, ink: Color) -> Self {
        self.ink = Some(ink);
        self
    }

    /// The selection's color, drawn at 30% under the text.
    pub fn selection(mut self, color: Color) -> Self {
        self.selection = Some(color);
        self
    }

    /// In rune-kit's box: its fill, border and hover tint, as wide as it's given, 28 points tall
    /// unless the screen set a height. Its focus and sheen are the slot's to add.
    pub fn boxed(self, ui: &Ui) -> El {
        self.build(ui, false)
    }

    /// No box: the text, the caret and the selection only, in a strip as wide as it's given and
    /// 28 points tall unless the screen set a height, which takes a press anywhere on it. For a
    /// frame the slot draws around it.
    pub fn plain(self, ui: &Ui) -> El {
        self.build(ui, true)
    }

    /// [`plain`](Self::plain) with the field's `prefix` before the text, in `ink` and the text's font. It isn't
    /// part of the value or the selection. Too long, its end is cut, with all of it on hover, and the text
    /// keeps [`TYPING`] points.
    pub fn plain_after(self, ui: &Ui, prefix: &str, ink: Color) -> El {
        let (inset, font) = (self.inset, self.font.unwrap_or(ui.k.ty.ui_compact));
        let strip = self.plain(ui);
        if prefix.is_empty() {
            return strip;
        }
        let before = text(prefix.to_owned()).font(font).color(ink).truncate().help_when_truncated(prefix);
        let before = row().key("prefix").min_w(0.0).shrink().pl(inset).child(before);
        // The strip starts its own inset before its text, over the prefix's end.
        let strip = el().child(strip).grow(1.0).min_w(TYPING + 2.0 * inset).ml(-inset);
        row().w_full().min_w(0.0).center_y().child(before).child(strip)
    }

    fn build(self, ui: &Ui, plain: bool) -> El {
        let inner = if plain { self.inner.plain() } else { self.inner };
        let inset = inset_kit(&ui.k, self.inset);
        if self.ink.is_none() && self.selection.is_none() {
            return inner.build(inset.as_ref().unwrap_or(&ui.k));
        }
        let mut k = inset.unwrap_or_else(|| ui.k.clone());
        if let Some(ink) = self.ink {
            k.c.text_base = ink;
        }
        if let Some(selection) = self.selection {
            k.c.text_accent = selection;
        }
        inner.build(&k)
    }
}

/// The least a text keeps of its field's width beside a prefix: some fourteen letters.
pub const TYPING: f32 = 96.0;

/// `k` with its field's text starting `inset` in, and ending as far from the right: `None` when it
/// already does (Phantom's 8 points, the kit's own), so the field is built as it always was.
fn inset_kit(k: &Kit, inset: f32) -> Option<Kit> {
    let metrics = k.metrics.field.unwrap_or_else(|| FieldMetrics::kit(k));
    (metrics.padding_x != inset).then(|| {
        let mut k = k.clone();
        k.metrics.field = Some(FieldMetrics { padding_x: inset, ..metrics });
        k
    })
}

impl Ui {
    /// Whether `placeholder` fits a field `width` points wide, whole.
    pub fn placeholder_fits(&self, placeholder: &str, width: f32) -> bool {
        rune::text::measure(placeholder, &[], self.k.ty.ui_compact, None).0 <= width - 2.0 * PLACEHOLDER_INSET
    }

    /// `label` names the field for accessibility; `edit` is its text in the app's state.
    pub fn text_field(&self, key: impl Into<String>, edit: &TextEdit, label: &str) -> TextField<'_> {
        TextField {
            ui: self,
            key: key.into(),
            edit: edit.clone(),
            placeholder: String::new(),
            width: None,
            height: None,
            inner: TextInput::new(edit).label(label).width(None),
            plain: false,
            font: None,
            prefix: String::new(),
            refused: false,
            disabled: false,
            label: label.to_owned(),
            kit_edit: None,
            kit_change: None,
            kit_submit: None,
        }
    }
}

impl TextField<'_> {
    /// Shown while the field is empty.
    pub fn placeholder(mut self, text: &str) -> Self {
        self.placeholder = text.to_owned();
        self
    }

    /// Exactly this wide, as a setting's field is, whatever its text.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Its text set in `style` (the caret and selection follow it), in place of the kit's, and of
    /// the style's: for a field that stands in for a text in that style.
    pub fn text_style(mut self, style: rune::TextStyle) -> Self {
        self.inner = self.inner.text_style(style);
        self.font = Some(style);
        self
    }

    /// What stands before the text, inside the field ([`FieldData::prefix`]).
    pub fn prefix(mut self, prefix: &str) -> Self {
        self.prefix = prefix.to_owned();
        self
    }

    /// No box of its own: no fill, border or focus ring, the caret and selection only. For a field
    /// that sits in something else, which draws how it shows the focus.
    pub fn plain(mut self) -> Self {
        self.inner = self.inner.plain();
        self.plain = true;
        self
    }

    /// Exactly this tall, in place of the kit's 28 points.
    pub fn height(mut self, height: f32) -> Self {
        self.inner = self.inner.height(height);
        self.height = Some(height);
        self
    }

    /// What's in it was refused, and the screen says why in a note of its own.
    pub fn refused(mut self, refused: bool) -> Self {
        self.refused = refused;
        self
    }

    /// It's off, with no service to add to: it takes no focus, typing or press, and its style draws
    /// it so ([`FieldFlags::disabled`]).
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Where the field's text lives in the app's state.
    pub fn on_edit<S: 'static>(mut self, f: impl for<'a> Fn(&'a mut S) -> &'a mut TextEdit + 'static) -> Self {
        let f = Rc::new(f);
        let g = f.clone();
        self.inner = self.inner.on_edit(move |s: &mut S| g(s));
        self.kit_edit = Some(Rc::new(f as Edit<S>));
        self
    }

    /// Return was pressed in the field.
    pub fn on_submit<S: 'static>(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        let f = Rc::new(f);
        let g = f.clone();
        self.inner = self.inner.on_submit(move |s: &mut S, tx: &mut Tx| g(s, tx));
        self.kit_submit = Some(handler(move |s: &mut S, tx: &mut Tx| f(s, tx)));
        self
    }

    /// A key pressed in the field, before the rest of the app sees it; whether it took it.
    pub fn on_key<S: 'static>(mut self, f: impl Fn(&mut S, &rune::KeyEvent, &mut Tx) -> bool + 'static) -> Self {
        self.inner = self.inner.on_key(f);
        self
    }

    /// Called after the text changes, with the app's state already holding it.
    pub fn on_change<S: 'static>(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        let f = Rc::new(f);
        let g = f.clone();
        self.inner = self.inner.on_change(move |s: &mut S, tx: &mut Tx| g(s, tx));
        self.kit_change = Some(handler(move |s: &mut S, tx: &mut Tx| f(s, tx)));
        self
    }

    pub fn build(self) -> El {
        let width = self.width;
        let field = self.field();
        match width {
            Some(width) => row().w(width).child(field.grow(1.0).min_w(0.0)),
            None => field,
        }
    }

    fn field(self) -> El {
        let ui = self.ui;
        if self.plain {
            let k = inset_kit(&ui.k, ui.spacing.field_text);
            return el().key(self.key).child(self.inner.build(k.as_ref().unwrap_or(&ui.k)));
        }
        let data = FieldData {
            key: &self.key,
            placeholder: &self.placeholder,
            prefix: &self.prefix,
            height: self.height,
            flags: FieldFlags {
                focused: self.edit.focused,
                refused: self.refused,
                empty: self.edit.text.is_empty(),
                disabled: self.disabled,
            },
        };
        #[cfg(test)]
        BUILT.with(|b| b.borrow_mut().push((self.key.clone(), data.flags)));
        let parts = Parts {
            key: self.key.clone(),
            label: self.label,
            disabled: self.disabled,
            press: None,
            when_disabled: None,
            first_focus: false,
            tab_stop: false,
            default: false,
            on_part: None,
        };
        let text = Text::new(self.edit.text.clone(), self.kit_edit, self.kit_change, self.kit_submit);
        let wiring = FieldWiring::new(text, parts, ui.local::<Tracked>(&self.key), ui.locals.clone());
        let editor = Editor {
            inner: self.inner,
            inset: ui.spacing.field_text,
            font: self.font,
            screens_font: self.font.is_some(),
            ink: None,
            selection: None,
        };
        let drawn = (ui.blocks.field)(ui, &data, editor, &wiring);
        assert!(
            !wiring.left_in_hand(),
            "control {}: a kit component was given the field's parts and not put in place with `hand_over`",
            self.key
        );
        // Phantom attaches nothing to a field: its editor takes the focus and the keys. Off, it
        // takes nothing at all, whatever the slot drew.
        let drawn = if wiring.claimed() { drawn } else { drawn.key(self.key.clone()) };
        if self.disabled { drawn.inert() } else { drawn }
    }
}

#[cfg(test)]
thread_local! {
    /// Each field built, by its key, with the flags its slot was handed.
    pub static BUILT: std::cell::RefCell<Vec<(String, FieldFlags)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Phantom's field ([`super::blocks::Field`]): rune-kit's box with a sheen and, focused, a ring
/// around it, and its placeholder; in a chosen row ([`in_row`]), no box. Refused, it draws as it does otherwise: the screen's note says
/// why. Off, it's all at half its opacity.
pub fn phantom(ui: &Ui, d: &FieldData, editor: Editor, w: &FieldWiring) -> El {
    // A prefix comes only with a name in a row, and the box has no place for one.
    let field = if ui.ground() == Ground::Chosen || !d.prefix.is_empty() { in_row(ui, d, editor) } else { phantom_on(ui, d, editor, w) };
    if d.flags.disabled { field.opacity(0.5) } else { field }
}

fn phantom_on(ui: &Ui, d: &FieldData, editor: Editor, _: &FieldWiring) -> El {
    let k = &ui.k;
    // The kit's field is flat, its focus ring inside its edge; Phantom's keeps a sheen, and its
    // ring around it.
    let mut inner = editor.boxed(ui).gradient(ui.colors.field_sheen.0, ui.colors.field_sheen.1);
    if d.flags.focused {
        inner = inner.outline(1.0, 0.0, k.c.border_focus);
    }
    let field = el().child(inner);
    if !d.flags.empty || d.placeholder.is_empty() {
        return field;
    }
    // Drawn here rather than by the kit's field, whose placeholder wraps onto a second line and
    // spills out of the field when it's narrower than the text. Lines up with the text the field
    // would draw (its 2-point spacer and 6-point gap), and lets presses through.
    let hint = text(d.placeholder.to_owned()).font(k.ty.ui_compact).color(k.c.text_faint).truncate();
    field.child(row().pin(Some(PLACEHOLDER_INSET), Some(0.0), Some(PLACEHOLDER_INSET), Some(0.0)).center_y().inert().child(hint))
}

/// Where the placeholder starts and ends in Phantom's field, where its text starts.
const PLACEHOLDER_INSET: f32 = 8.0;

/// Phantom's field in a list's chosen row: the row's own fill, so the name's letters stay where they were on it,
/// and an accent line under the text. Opaque: the row's fill is see-through in some themes.
fn in_row(ui: &Ui, d: &FieldData, editor: Editor) -> El {
    let k = &ui.k;
    let c = &k.c;
    let radius = k.radius.sm;
    let text = editor.plain_after(ui, d.prefix, c.text_muted).grow(1.0).min_w(0.0);
    // Under the text, not the whole box: from the text's start to the field's end, less the same
    // inset there.
    let inset = ui.spacing.field_text;
    let line = el().pin(Some(inset), None, Some(inset), Some(3.0)).h(1.5).fill(c.text_accent).inert();
    let face = row().w_full().h_full().radius(radius).fill(ui.selected_fill());
    row().radius(radius).fill(c.bg_base).child(face.child(text).child(line))
}
