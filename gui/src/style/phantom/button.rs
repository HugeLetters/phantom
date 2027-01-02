//! Phantom's button: rune-kit's, its focus ring 2.5 points out ([`ringed`]). A dropdown is rune-kit's `Select` trigger, and
//! one whose content is a picture is [`super::chip`]'s. A tiny one is a count's pill and ›, its own ([`pill`]).

use rune::{El, el, icon, row, text};
use rune_kit::{ButtonVariant, IconButton, IconButtonVariant, Kit, Select, State};

use super::chip::chip;
use kit::style::Colors;
use kit::wiring::Attach;
use kit::{After, ButtonData, ButtonWiring, Emphasis, Icon, Role, Size, Tone, Ui, marked};

/// How opaque a table row's button is while it's off.
const DISABLED: f32 = 0.5;

/// How its icon goes to full strength and back: as Rune eases an icon's color when a view changes it.
const LIGHTS: rune::Spring = rune::Spring::new(0.15, 0.0);

/// How strong a warning or error button's fill is, in that color.
const TINT: f32 = 0.18;

/// How much stronger a tiny button's pill is tinted under the pointer; pressed, twice as much.
const LIT_TINT: f32 = 0.08;

/// A tiny button's height.
const PILL: f32 = 16.0;

/// How far past a tiny button, all round, its focus ring begins.
const AREA: f32 = 2.0;

/// The color a button is drawn in, where it stands for something. One that asks before it takes something away is an error's
/// red while it does.
fn stands_for(b: &ButtonData) -> Option<Tone> {
    match b.emphasis {
        Emphasis::Destructive if b.asks.is_some_and(|asks| asks.now) => Some(Tone::Error),
        Emphasis::Warning => Some(Tone::Warning),
        Emphasis::Error => Some(Tone::Error),
        _ => None,
    }
}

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
        let label = text(b.label.to_owned()).font(k.ty.text_small).color(ink);
        let held = el().children(held);
        return match b.after {
            Some(After::Icon(glyph)) => {
                held.child(row().gap(ui.spacing().s2).center_y().child(label).child(ui.mark_of(glyph, k.ty.text_small, ink).key("after")))
            }
            _ => held.child(label),
        };
    }
    if let Some(icon) = b.icon.filter(|_| b.label.is_empty()) {
        return match b.size {
            Size::InRow(size) => in_row(ui, b, wiring, icon, size),
            _ => icon_only(ui, b, icon),
        };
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
    if let Some(tone) = stands_for(b) {
        let ink = ui.tone_color(tone);
        inner = inner.skin_with(move |skin| skin.fill(ink.alpha(TINT)).ink(ink).icon(ink));
    }
    let muted = (b.emphasis == (Emphasis::Quiet { muted: true })).then_some(k.c.text_muted);
    if muted.is_some() {
        inner = inner.variant(ButtonVariant::Ghost);
    }
    let other = b.asks.map(|asks| asks.other.to_owned());
    match b.after {
        Some(After::Icon(glyph)) => {
            let (label, ui) = (b.label.to_owned(), ui.clone());
            inner = inner.label_with(move |font, ink| {
                let ink = muted.unwrap_or(ink);
                let label = (!label.is_empty()).then(|| words(label, other, font, ink).key("label"));
                row().gap(ui.spacing().s2).center_y().children(label).child(ui.mark_of(glyph, font, ink).key("after"))
            });
        }
        Some(After::Keys(keys)) if muted.is_none() => {
            let (label, keys) = (b.label.to_owned(), keys.to_owned());
            let small = k.ty.text_xsmall;
            let gap = ui.spacing().s3;
            inner = inner.label_with(move |font, ink| {
                rune::row()
                    .gap(gap)
                    .center_y()
                    .child(words(label, other, font, ink))
                    .child(text(keys).key("notice-action-hint").font(small).color(ink.alpha(Colors::HINT_INK)))
            });
        }
        _ => {
            if muted.is_some() || other.is_some() {
                let label = b.label.to_owned();
                inner = inner.label_with(move |font, ink| words(label, other, font, muted.unwrap_or(ink)));
            }
        }
    }
    let built = ringed(inner.build(k), k);
    if b.fill { built.w_full() } else { built }
}

/// A button's `label`, in the room of the wider of it and its `other` ([`kit::AsksFirst`]).
fn words(label: String, other: Option<String>, font: rune::TextStyle, ink: rune::Color) -> El {
    let label = text(label).font(font).color(ink);
    let Some(other) = other else { return label };
    let room = text(other).font(font).opacity(0.0).a11y_hidden().inert().grid_cell(0);
    el().equal_columns(1).child(row().justify_center().child(label).grid_cell(0)).child(room)
}

/// A tiny button: its label in a pill, tinted by what it stands for, and the icon that stands after it beside it. Under
/// the pointer the pill's tint is stronger and the icon (the notice's ›) brighter, with no fill behind them; pressed, the
/// tint is stronger again. A lone icon only brightens. That's drawn from its flags, as the pointer may be on the words
/// that label it, where Rune doesn't light it. The focus ring goes round its own area.
fn pill(ui: &Ui, b: &ButtonData) -> El {
    let k = ui.tokens();
    let (ink, tint) = stands_for(b).map_or((k.c.text_base, 0.12), |tone| (ui.tone_color(tone), TINT));
    // How much stronger the pill's tint is for what the pointer or a key is doing.
    let lit = match (b.flags.pressed, b.flags.hovered) {
        _ if b.flags.disabled => None,
        (true, _) => Some(2.0 * LIT_TINT),
        (false, true) => Some(LIT_TINT),
        (false, false) => None,
    };
    let tint = tint + lit.unwrap_or(0.0);
    let pill = (!b.label.is_empty()).then(|| {
        let font = k.ty.text_xsmall_medium.features("'tnum' 1");
        let label = text(b.label.to_owned()).key("label").font(font).color(ink);
        let pill = el().key("pill").h(PILL).min_w(26.0).px(9.0).radius(k.radius.lg.min(PILL / 2.0)).center();
        pill.fill(k.alpha(ink, tint)).child(label)
    });
    let area = el().key("area").pin(Some(-AREA), Some(-AREA), Some(-AREA), Some(-AREA)).radius(k.radius.sm);
    let area = area.focus_ring(2.0, 0.0, k.c.border_focus);
    let after = match b.after {
        Some(After::Icon(glyph)) => {
            let beside = ui.text(Role::Detail, "");
            let ink = if lit.is_some() { k.c.text_base } else { beside.ink() };
            Some(ui.mark_of(glyph, beside.font(), ink).key("after"))
        }
        _ => None,
    };
    let button = row().h(PILL).gap(ui.spacing().s3).center().child(area).children(pill).children(after);
    let button = if b.fill { button.w_full() } else { button };
    if b.flags.disabled { button.opacity(DISABLED) } else { button }
}

/// A dropdown: rune-kit's `Select` trigger, which draws its own hover, press and
/// focus, so it's handed the press and put in place rather than wired over.
fn dropdown(ui: &Ui, b: &ButtonData, wiring: &ButtonWiring, open: bool) -> El {
    let disabled = b.flags.disabled;
    let mut select = Select::new(b.key, &[b.label]).current(Some(b.label)).open(open);
    if disabled {
        select = select.state(State::Disabled);
    }
    let mut trigger = select.trigger(ui.tokens());
    if let Some(press) = wiring.press().filter(|_| !disabled) {
        trigger = trigger.on_press(press);
    }
    wiring.hand_over(trigger)
}

/// A button whose content is an icon: rune-kit's icon button, muted.
fn icon_only(ui: &Ui, b: &ButtonData, glyph: Icon) -> El {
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
/// ([`Emphasis::Quiet`]) and while the pointer is on the row. Rune paints that, with no view built: the row's light is
/// the nearest over the icon, as it lies on the button and not in it, which has a light of its own.
fn in_row(ui: &Ui, b: &ButtonData, wiring: &ButtonWiring, glyph: Icon, [w, h]: [f32; 2]) -> El {
    let c = &ui.tokens().c;
    let icon = icon(ui.icon(glyph), 12.0);
    let icon = if b.emphasis == (Emphasis::Quiet { muted: true }) {
        icon.color(c.text_muted).group_color(c.text_base).group_motion(LIGHTS, LIGHTS)
    } else {
        icon.color(c.text_base)
    };
    let button = el()
        .size(w, h)
        .fill(c.bg_button_neutral)
        // Around the fill, not over it, so it takes in the row's own color (selected, hovered).
        .box_shadow(rune::Shadow { spread: 1.0, color: c.border_muted, ..Default::default() })
        .radius((ui.tokens().radius.sm - 1.0).max(0.0));
    let button = if b.flags.disabled { button } else { button.cursor(rune::Cursor::Pointer).hover(c.hover).press(c.pressed) };
    let button = wiring.attach_with(button, Attach { key: false, ..Attach::ALL });
    let icon = row().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().child(icon);
    // On its own fill, whatever its row is.
    let button = marked(el().key(wiring.key().to_owned()).size(w, h).child(button).child(icon), ui.ground());
    if b.flags.disabled { button.opacity(DISABLED) } else { button }
}

/// A kit button with its focus ring 2.5 points out (the kit's is 2).
fn ringed(button: El, k: &Kit) -> El {
    button.focus_ring(2.0, 2.5, k.c.border_focus)
}
