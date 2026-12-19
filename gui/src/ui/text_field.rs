//! Single-line text field: `ui.text_field("magnet-field", &s.magnet, "Magnet link").on_edit(…)
//! .on_submit(…).build()`. It's as wide as its text unless it grows in its row (`.grow(1.0)` on
//! what's built) or is given a [`width`](TextField::width), which it fills whatever its text.
//!
//! A boxed field is a block a style draws itself ([ADR 0016]): `build` hands the style's field
//! slot the field's data ([`FieldData`]) and its [`Editor`], Rune's text editing with Phantom's
//! handlers on it. The slot draws the frame, the focus and the refused state around the editor and
//! may set the text's font and colors; the editing (typing, the caret, selection, IME, what the
//! value is) stays Rune's and Phantom's. [`phantom`] is Phantom's own: rune-kit's box with a sheen
//! and, focused, a ring. A field [`plain`](TextField::plain) sits in something else, which shows
//! its focus ([`Ui::in_place`]), and goes through no slot.
//!
//! [ADR 0016]: ../../../docs/adr/0016-styles-build-input-blocks.md

use rune::{Color, El, TextEdit, TextStyle, Tx, el, row, text};
use rune_kit::TextInput;

use super::Ui;

pub struct TextField<'a> {
    ui: &'a Ui,
    key: String,
    edit: TextEdit,
    placeholder: String,
    width: Option<f32>,
    height: Option<f32>,
    inner: TextInput,
    plain: bool,
    /// The screen set the text's font: it matches a text the field stands in for.
    font: bool,
    refused: bool,
}

/// What a style's field slot draws ([`super::blocks::Field`]): the field's data, and what it's
/// doing now.
pub struct FieldData<'a> {
    #[cfg_attr(not(any(test, debug_assertions)), allow(dead_code, reason = "Phantom Thieves' alone so far, begun in debug builds only"))]
    /// What tests find it by, and the key of its local state ([`Ui::local`]). Phantom puts it on
    /// the element the slot returns.
    pub key: &'a str,
    /// Shown while the field is empty, which the slot draws itself, inert, cut to one line
    /// ([`FieldFlags::empty`]).
    pub placeholder: &'a str,
    #[cfg_attr(not(any(test, debug_assertions)), allow(dead_code, reason = "Phantom Thieves' alone so far, begun in debug builds only"))]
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
}

/// Rune's text editing with Phantom's handlers on it, for a field slot to place, once: the text,
/// typing, the caret, selection, IME and the value are theirs. A style may set how the text looks
/// ([`font`](Self::font), [`ink`](Self::ink), [`selection`](Self::selection)), never how it
/// behaves, and builds it [`boxed`](Self::boxed) in rune-kit's box or [`plain`](Self::plain) for a
/// frame of its own. Either way the text starts [`TEXT_INSET`] in from its left and sits in the
/// middle of its height, so a field opened over a text leaves it where it was.
pub struct Editor {
    inner: TextInput,
    font: bool,
    ink: Option<Color>,
    selection: Option<Color>,
}

#[cfg_attr(not(any(test, debug_assertions)), allow(dead_code, reason = "Phantom Thieves' alone so far, begun in debug builds only"))]
impl Editor {
    /// The text's font (the caret and selection follow it), unless the screen set one to match
    /// a text the field stands in for (Rename's heading), which stays.
    pub fn font(mut self, style: TextStyle) -> Self {
        if !self.font {
            self.inner = self.inner.text_style(style);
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

    fn build(self, ui: &Ui, plain: bool) -> El {
        let inner = if plain { self.inner.plain() } else { self.inner };
        if self.ink.is_none() && self.selection.is_none() {
            return inner.build(&ui.k);
        }
        let mut k = ui.k.clone();
        if let Some(ink) = self.ink {
            k.c.text_base = ink;
        }
        if let Some(selection) = self.selection {
            k.c.text_accent = selection;
        }
        inner.build(&k)
    }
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
            font: false,
            refused: false,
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
        self.font = true;
        self
    }

    /// No box of its own: no fill, border or focus ring, the caret and selection only. For a field
    /// that sits in something else, which draws how it shows the focus ([`Ui::in_place`]).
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

    /// Where the field's text lives in the app's state.
    pub fn on_edit<S: 'static>(mut self, f: impl for<'a> Fn(&'a mut S) -> &'a mut TextEdit + 'static) -> Self {
        self.inner = self.inner.on_edit(f);
        self
    }

    /// Return was pressed in the field.
    pub fn on_submit<S: 'static>(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.inner = self.inner.on_submit(f);
        self
    }

    /// A key pressed in the field, before the rest of the app sees it; whether it took it.
    pub fn on_key<S: 'static>(mut self, f: impl Fn(&mut S, &rune::KeyEvent, &mut Tx) -> bool + 'static) -> Self {
        self.inner = self.inner.on_key(f);
        self
    }

    /// Called after the text changes, with the app's state already holding it.
    pub fn on_change<S: 'static>(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.inner = self.inner.on_change(f);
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
            return el().key(self.key).child(self.inner.build(&ui.k));
        }
        let data = FieldData {
            key: &self.key,
            placeholder: &self.placeholder,
            height: self.height,
            flags: FieldFlags { focused: self.edit.focused, refused: self.refused, empty: self.edit.text.is_empty() },
        };
        #[cfg(test)]
        BUILT.with(|b| b.borrow_mut().push((self.key.clone(), data.flags)));
        let editor = Editor { inner: self.inner, font: self.font, ink: None, selection: None };
        (ui.blocks.field)(ui, &data, editor).key(self.key.clone())
    }
}

#[cfg(test)]
thread_local! {
    /// Each field built, by its key, with the flags its slot was handed.
    pub static BUILT: std::cell::RefCell<Vec<(String, FieldFlags)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Phantom's field ([`super::blocks::Field`]): rune-kit's box with a sheen and, focused, a ring
/// around it, and its placeholder. Refused, it draws as it does otherwise: the screen's note says
/// why.
pub fn phantom(ui: &Ui, d: &FieldData, editor: Editor) -> El {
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

/// Where the placeholder starts and ends in its field.
const PLACEHOLDER_INSET: f32 = 8.0;
/// Where a field puts its text's first character: its 2-point spacer and 6-point gap. A field
/// edited in place starts this far left of the text it replaces, so the text doesn't move.
pub const TEXT_INSET: f32 = 8.0;

/// How a field edited in place (the details pane's name) shows that it has the focus, drawn over
/// `behind`, the color of what it sits on: Phantom's [`Blocks::field_focus`](super::Blocks) slot,
/// an accent line under the text and nothing around it. Opaque: it covers the cell's own text, in
/// the color of the row it's in.
pub fn phantom_focus(ui: &Ui, field: El, behind: rune::Color) -> El {
    let k = &ui.k;
    let c = &k.c;
    let radius = k.radius.sm;
    let base = row().radius(radius).fill(c.bg_base);
    let face = row().w_full().h_full().radius(radius).fill(behind);
    // Under the text, not the whole box: from the text's start to the field's end, less the same
    // inset there.
    let line = el().pin(Some(TEXT_INSET), None, Some(TEXT_INSET), Some(3.0)).h(1.5).fill(c.text_accent).inert();
    base.key("focus-look").child(face.child(field).child(line))
}

impl Ui {
    /// `field`, built [`plain`](TextField::plain), as the look draws a field edited in place, over
    /// `behind`: the style's [`Blocks::field_focus`](super::Blocks).
    pub fn in_place(&self, field: El, behind: rune::Color) -> El {
        (self.blocks.field_focus)(self, field, behind)
    }

    /// A [`heading`](Self::heading)'s text style and the panel's color, for a field in place of a
    /// heading (the details pane's name).
    pub fn heading_field_look(&self) -> (rune::TextStyle, rune::Color) {
        (self.k.ty.ui_medium, self.k.c.bg_base)
    }
}
