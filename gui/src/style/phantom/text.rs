//! Phantom's texts: each one face, one ink.

use std::rc::Rc;

use rune::{El, text};

use kit::{Cut, Figures, Ground, Plain, Role, TextData, TextSize, TextSlot, Tone, Ui, signed_size};

pub fn block() -> TextSlot {
    TextSlot { draw: Rc::new(draw), measure: Rc::new(measure), plain: Rc::new(plain) }
}

fn draw(ui: &Ui, d: &TextData, shown: &str) -> El {
    let Plain { font, ink } = plain(ui, d);
    let set = |t: &str| match d.role {
        // A figure's words are Phantom's own, its signs drawn; a name's are the person's.
        Role::Value => ui.signed(t, font, ink),
        _ => text(t.to_owned()).font(font).color(ink),
    };
    let drawn = match d.cut {
        Cut::Never => set(shown),
        Cut::Wrap => set(shown).wrap(),
        // Cut as it's laid out, so a column being dragged has no gap at its end.
        Cut::End => set(d.text).truncate(),
        // Cut again only where its box is narrower than the room it was given.
        Cut::Middle | Cut::Path => set(shown).truncate_middle(),
    };
    match before(ui, d) {
        0.0 => drawn,
        room => drawn.ml(room),
    }
}

/// The room before a text: a key's, after the one it's pressed with.
fn before(ui: &Ui, d: &TextData) -> f32 {
    if d.role == Role::Key && d.index > 0 { ui.spacing().s2 } else { 0.0 }
}

fn measure(ui: &Ui, d: &TextData, shown: &str, wrap: Option<f32>) -> (f32, f32) {
    let font = plain(ui, d).font;
    let (w, h) = match d.role {
        Role::Value => signed_size(shown, font, wrap),
        _ => rune::text::measure(shown, &[], font, wrap),
    };
    (w + before(ui, d), h)
}

fn plain(ui: &Ui, d: &TextData) -> Plain {
    let ty = &ui.tokens().ty;
    // The palette's: a heading over a group, and a row's place and key.
    let raised = matches!(d.role, Role::Heading | Role::Message) && ui.ground() == Ground::Raised;
    if (d.role, d.size) == (Role::Detail, TextSize::Small) || raised {
        let font = ty.small_medium;
        return Plain { font: d.line.map_or(font, |line| font.lh(line)), ink: ui.tokens().c.text_faint };
    }
    let font = match (d.role, d.size) {
        (Role::Message, _) => ty.body_medium,
        (Role::Title | Role::Heading, _) => ty.ui_medium,
        (Role::Text, TextSize::Large) => ty.ui,
        (Role::Column, _) => ui.table_style().header_font,
        (Role::Value, _) => match d.figures {
            Figures::Free => ty.text_small,
            Figures::Equal => ty.text_small.features("'tnum' 1"),
            Figures::Column => ui.table_style().mono,
        },
        (Role::Name | Role::State | Role::Text | Role::Detail | Role::Status | Role::Key, _) => ty.text_small,
    };
    let ink = match d.tone {
        // The grey of what's off for quiet too. A `Detail` is quiet beside what it's the place of; the one a list is
        // asking about isn't.
        Tone::Normal if d.quiet || (d.role == Role::Detail && ui.ground() != Ground::Chosen) => ui.tokens().c.text_muted,
        tone => ui.tone_color(tone),
    };
    Plain { font: d.line.map_or(font, |line| font.lh(line)), ink }
}
