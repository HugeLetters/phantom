//! Phantom's text field: rune-kit's box with a sheen and, focused, a ring around it, and its placeholder; in a chosen
//! row ([`in_row`]), no box. Refused, it draws as it does otherwise: the screen's note says why. Off, it's all at half its
//! opacity.

use rune::{El, el, row, text};

use crate::ui::{Editor, FieldData, FieldWiring, Ground, PLACEHOLDER_INSET, Ui};

pub fn field(ui: &Ui, d: &FieldData, editor: Editor, _: &FieldWiring) -> El {
    // A prefix comes only with a name in a row, and the box has no place for one.
    let field = if ui.ground() == Ground::Chosen || !d.prefix.is_empty() { in_row(ui, d, editor) } else { boxed(ui, d, editor) };
    if d.flags.disabled { field.opacity(0.5) } else { field }
}

fn boxed(ui: &Ui, d: &FieldData, editor: Editor) -> El {
    let k = ui.tokens();
    // The kit's field is flat, its focus ring inside its edge; this one keeps a sheen, and its
    // ring around it.
    let mut inner = editor.boxed(ui).gradient(ui.colors().field_sheen.0, ui.colors().field_sheen.1);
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

/// The field in a list's chosen row: the row's own fill, so the name's letters stay where they were on it,
/// and an accent line under the text. Opaque: the row's fill is see-through in some themes.
fn in_row(ui: &Ui, d: &FieldData, editor: Editor) -> El {
    let k = ui.tokens();
    let c = &k.c;
    let radius = k.radius.sm;
    let text = editor.plain_after(ui, d.prefix, c.text_muted).grow(1.0).min_w(0.0);
    // Under the text, not the whole box: from the text's start to the field's end, less the same
    // inset there.
    let inset = ui.spacing().field_text;
    let line = el().pin(Some(inset), None, Some(inset), Some(3.0)).h(1.5).fill(c.text_accent).inert();
    let face = row().w_full().h_full().radius(radius).fill(ui.selected_fill());
    row().radius(radius).fill(c.bg_base).child(face.child(text).child(line))
}
