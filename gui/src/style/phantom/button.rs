//! Phantom's button: rune-kit's, its focus ring 2.5 points out ([`ringed`]). A dropdown is rune-kit's `Select` trigger, and
//! one whose content is a picture is [`super::chip`]'s. A tiny one is a pill of its own ([`pill`]).

use rune::{El, el, icon, row, text};
use rune_kit::{ButtonVariant, IconButton, IconButtonVariant, Kit, Select, State};

use super::chip::chip;
use kit::style::Colors;
use kit::{ButtonData, ButtonWiring, Emphasis, Icon, Size, Ui, marked};

/// How opaque a table row's button is while it's off.
const DISABLED: f32 = 0.5;

/// How strong a toned button's fill is, in its tone's color.
const TINT: f32 = 0.18;

/// A tiny button's height.
const PILL: f32 = 16.0;

/// It leaves the wiring to be attached to all of it, but for a dropdown's.
pub fn button(ui: &Ui, b: &ButtonData, wiring: &ButtonWiring) -> El {
    let k = ui.tokens();
    if let Some(open) = b.opens {
        return dropdown(ui, b, wiring, open);
    }
    if let Some(picture) = b.picture {
        return chip(ui, b, picture);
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
    if b.size == Size::Tiny {
        return pill(ui, b);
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
    if let Some(tone) = b.tone {
        let ink = ui.tone_color(tone.into());
        inner = inner.skin_with(move |skin| skin.fill(ink.alpha(TINT)).ink(ink).icon(ink));
    }
    if b.more {
        let (label, ui) = (b.label.to_owned(), ui.clone());
        inner = inner.label_with(move |font, ink| {
            let label = (!label.is_empty()).then(|| text(label).key("label").font(font).color(ink));
            row().gap(ui.spacing().s2).center_y().children(label).child(ui.mark_of(Icon::Into, font, ink).key("more"))
        });
    }
    if let Some(hint) = b.hint {
        let (label, hint) = (b.label.to_owned(), hint.to_owned());
        let muted = k.ty.text_xsmall;
        let gap = ui.spacing().s3;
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
    let built = ringed(inner.build(k), k);
    if b.fill { built.w_full() } else { built }
}

/// A tiny button: a pill, tinted by its tone, which deepens under the pointer and more while it's held. Its tint is drawn
/// from its flags, as the pointer may be on the words that label it, where Rune doesn't light it.
fn pill(ui: &Ui, b: &ButtonData) -> El {
    let k = ui.tokens();
    let (ink, rest) = b.tone.map_or((k.c.text_base, 0.12), |tone| (ui.tone_color(tone.into()), TINT));
    let deeper = match (b.flags.hovered, b.flags.pressed) {
        _ if b.flags.disabled => 0.0,
        (true, true) => 0.16,
        (true, false) => 0.08,
        _ => 0.0,
    };
    let font = k.ty.text_xsmall_medium.features("'tnum' 1");
    // The wiring says the label to a screen reader.
    let label = (!b.label.is_empty()).then(|| text(b.label.to_owned()).key("label").font(font).color(ink).a11y_hidden());
    let more = b.more.then(|| ui.mark_of(Icon::Into, font, ink).key("more"));
    let pill = row().h(PILL).min_w(26.0).px(9.0).gap(ui.spacing().s2).center().radius(PILL / 2.0).fill(ink.alpha(rest + deeper));
    let pill = pill.focus_ring(2.0, 2.0, k.c.border_focus).children(label).children(more);
    let pill = if b.fill { pill.w_full() } else { pill };
    if b.flags.disabled { pill.opacity(DISABLED) } else { pill }
}

/// A dropdown: rune-kit's `Select` trigger, which draws its own hover, press and
/// focus, so it's handed the press and put in place rather than wired over.
fn dropdown(ui: &Ui, b: &ButtonData, wiring: &ButtonWiring, open: bool) -> El {
    let disabled = b.flags.disabled;
    let mut select = Select::new(b.key, &[b.label]).label(b.label).current(Some(b.label)).open(open);
    if disabled {
        select = select.state(State::Disabled);
    }
    let mut trigger = select.trigger(ui.tokens());
    if let Some(press) = wiring.press().filter(|_| !disabled) {
        trigger = trigger.on_press(press);
    }
    wiring.hand_over(trigger)
}

/// A button whose content is an icon: rune-kit's icon button, muted, or for a table row's
/// own, a small neutral button.
fn icon_only(ui: &Ui, b: &ButtonData, glyph: Icon) -> El {
    if let Size::InRow(size) = b.size {
        return in_row(ui, b, glyph, size);
    }
    let k = ui.tokens();
    let (variant, size) = match b.size {
        Size::Small | Size::Tiny => (IconButtonVariant::GhostMuted, rune_kit::ControlSize::Small),
        _ => (IconButtonVariant::Ghost, rune_kit::ControlSize::Regular),
    };
    // Rune lights a muted button's icon under the pointer, toward `icon_base`; these stay muted.
    let mut muted = k.clone();
    muted.c.icon_base = muted.c.icon_muted;
    let button = IconButton::new(ui.icon(glyph)).variant(variant).control_size(size).disabled(b.flags.disabled);
    ringed(button.build(&muted), k)
}

/// A table row's button (#33): its icon in a small rounded button, the
/// look's neutral button fill at rest, a step stronger on hover, stronger again pressed; off, the
/// same button greyed. The icon is muted, or in full strength where the button isn't
/// ([`Emphasis::Quiet`]).
fn in_row(ui: &Ui, b: &ButtonData, glyph: Icon, [w, h]: [f32; 2]) -> El {
    let c = &ui.tokens().c;
    let color = if b.emphasis == (Emphasis::Quiet { muted: true }) { c.text_muted } else { c.text_base };
    let button = row()
        .size(w, h)
        .center()
        .fill(c.bg_button_neutral)
        // Around the fill, not over it, so it takes in the row's own color (selected, hovered).
        .box_shadow(rune::Shadow { spread: 1.0, color: c.border_muted, ..Default::default() })
        .radius((ui.tokens().radius.sm - 1.0).max(0.0))
        .child(icon(ui.icon(glyph), 12.0).color(color));
    // On its own fill, whatever its row is.
    let button = marked(button, ui.ground());
    if b.flags.disabled { button.opacity(DISABLED) } else { button.cursor(rune::Cursor::Pointer).hover(c.hover).press(c.pressed) }
}

/// A kit button with its focus ring 2.5 points out (the kit's is 2).
fn ringed(button: El, k: &Kit) -> El {
    button.focus_ring(2.0, 2.5, k.c.border_focus)
}
