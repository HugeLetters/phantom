//! The buttons, each a pill ([`super::capsule`]): the one that leads white (dark by day), one that puts something in the Trash
//! brick with a big "!" breaking out of its top, the rest dark (white by day). One whose content is an icon is round, and a dropdown is
//! a dark pill with a chevron, white with the chevron turned up while its list is open. A tiny one is a small pill ([`tiny`]), or
//! with no label only the icon after it. A press in a line
//! of text (a folder of a path) is its letters alone ([`inline`]).

use std::rc::Rc;

use rune::{Color, El, LineCap, Shape, canvas_with, el, icon, row, text};

use super::capsule::{Body, Inks, Presses, SHADOW_SMALL, counted, reach};
use super::keys;
use super::motion::{Doing, Motion, PAD, drawn};
use super::palette::Palette;
use super::{On, disc, fonts, on};
use kit::wiring::Attach;
use kit::{After, ButtonData, ButtonWiring, Emphasis, Ground, Icon, Role, Size, Tone, Ui, natural_width};

/// A button's height, its letters' size and the room either side of them.
const REGULAR: [f32; 3] = [28.0, 17.0, 16.0];
const SMALL: [f32; 3] = [22.0, 14.5, 11.0];
/// The room the "!" takes before the letters, of their size, and where it starts, of the room at the side.
const BANG: [f32; 2] = [0.98, 0.62];
/// The room between a label and what stands after it, its shortcut or an icon.
const HINT_GAP: f32 = 7.0;
/// The room after a shortcut's last ring, at a button's end.
const KEYS_END: f32 = 4.0;
/// How wide a round button is, and its icon: a row's own, a small one, and any other.
const ROUND: [[f32; 2]; 3] = [[22.0, 12.0], [22.0, 12.0], [26.0, 14.0]];
/// The box of a dropdown's chevron.
const CHEVRON: f32 = 14.0;
/// A dropdown's room before its value, and after it for the chevron.
const VALUE: [f32; 2] = [15.0, 35.0];

/// The color of what a button stands for, where it needs attention or went wrong: its letters' and its edge's.
fn stands_for(ui: &Ui, emphasis: Emphasis) -> Option<Color> {
    match emphasis {
        Emphasis::Warning => Some(ui.tone_color(Tone::Warning)),
        Emphasis::Error => Some(ui.tone_color(Tone::Error)),
        Emphasis::Primary | Emphasis::Secondary | Emphasis::Quiet { .. } | Emphasis::Destructive => None,
    }
}

/// The button's slot, in `pal`.
pub fn button(ui: &Ui, b: &ButtonData, wiring: &ButtonWiring, pal: &Rc<Palette>) -> El {
    if let Some(picture) = b.picture {
        return disc::chip(ui, b, picture, wiring, pal);
    }
    if b.size == Size::Tiny && b.icon.is_none() {
        return tiny(ui, b, wiring, pal);
    }
    if b.size == Size::Inline {
        return inline(ui, b);
    }
    if b.opens.is_some() {
        return popup(ui, b, wiring, pal);
    }
    if let Some(glyph) = b.icon {
        return round(ui, b, wiring, pal, glyph);
    }
    let inks = Inks::of(ui, pal);
    let c = &pal.controls;
    let off = b.flags.disabled;
    let trashes = b.emphasis == Emphasis::Destructive;
    let pill = Body::pill(&inks);
    let (body, ink) = match b.emphasis {
        Emphasis::Primary => (Body { fill: c.chosen, pressed: c.chosen_pressed, edge: None, ..pill }, c.on_chosen),
        Emphasis::Secondary => (pill, c.label),
        Emphasis::Quiet { muted } => (Body { edge: None, bare: true, ..pill }, if muted { c.muted } else { c.label }),
        Emphasis::Destructive => {
            let shadow = c.shadow_destructive;
            let (fill, pressed, edge) = (c.brick, c.brick_pressed, Some(c.brick_edge));
            let edge_hovered = Some(c.brick_edge_hovered);
            (Body { fill, pressed, edge, edge_hovered, shadow, ..pill }, c.on_brick)
        }
        Emphasis::Warning | Emphasis::Error => {
            let stands = stands_for(ui, b.emphasis);
            (Body { edge: stands, ..pill }, stands.unwrap_or(c.label))
        }
    };
    let (body, ink) = if off { (body.off(c), c.off_ink) } else { (body, ink) };

    let [h, size, side] = if b.size == Size::Small { SMALL } else { REGULAR };
    let font = fonts::control(size).lh(h);
    let bang = if trashes { size * BANG[0] } else { 0.0 };
    let label = (!b.label.is_empty()).then(|| text(b.label.to_owned()).font(font).color(ink).truncate().a11y_hidden());
    // A shortcut is in the letters' ink where the body is lit or colored by what the button does, else in the look's.
    let plain = matches!(b.emphasis, Emphasis::Secondary | Emphasis::Quiet { .. }) && !off;
    let shortcut_ink = if plain { pal.skin.ink } else { ink };
    let after = b.after.map(|after| follows(ui, after, [size, h], [ink, shortcut_ink]));
    let gap = if label.is_some() { HINT_GAP } else { 0.0 };
    let after_room = after.as_ref().map_or(0.0, |after| gap + natural_width(after));
    // A ring at the end stands closer to it than letters do.
    let end = if matches!(b.after, Some(After::Keys(_))) { KEYS_END } else { side };
    let wide = |label: &str, bang: f32| rune::text::measure(label, &[], font, None).0 + bang;
    // One that asks first has the room of either label from the start: it's brick, with its "!", only while it asks.
    let other = b.asks.map_or(0.0, |asks| wide(asks.other, if asks.now { 0.0 } else { size * BANG[0] }));
    let w = (wide(b.label, bang).max(other) + side + end + after_room).ceil();
    let letters = row().gap(HINT_GAP).center_y().min_w(0.0).children(label).children(after);
    let letters = row().pin(Some(side + bang), Some(0.0), Some(end), Some(0.0)).center().child(letters);
    let part = row().w(w).h(h).min_w(0.0).shrink();
    let part = if b.fill { part.w_full() } else { part.grow(1.0) };
    pressable(ui, b, wiring, body, h / 2.0, Attach::ALL, move |motion| {
        let mark = trashes.then(|| canvas_with(move |[_, h], _| exclaims(side * BANG[1], h, ink, body.fill)));
        let whole = Some(0.0);
        let mark = mark.map(|m| m.pin(whole, Some(-PAD), whole, Some(-PAD)).a11y_hidden());
        let moving = motion.carried(row().pin(whole, whole, whole, whole));
        part.child(moving.child(letters).children(mark).inert())
    })
}

/// A press in a line of text: muted, it takes the text's full color under the pointer; held, there's a fill behind it.
fn inline(ui: &Ui, b: &ButtonData) -> El {
    let k = ui.tokens();
    let lit = b.flags.hovered || b.flags.pressed;
    let ink = if b.emphasis == (Emphasis::Quiet { muted: true }) && !lit { k.c.text_muted } else { k.c.text_base };
    let font = fonts::button(k.ty.text_small);
    let held = b.flags.pressed.then(|| el().pin(Some(-4.0), Some(-2.0), Some(-4.0), Some(-2.0)).radius(k.radius.sm).fill(k.c.pressed));
    let label = text(b.label.to_owned()).font(font).color(ink);
    el().children(held).child(match b.after {
        Some(After::Icon(glyph)) => row().gap(ui.spacing().s2).center_y().child(label).child(ui.mark_of(glyph, font, ink).key("after")),
        _ => label,
    })
}

/// What stands after a label whose letters are `size` large in a line `h` high: an icon in the letters' ink, or a
/// shortcut in its own.
fn follows(ui: &Ui, after: After, [size, h]: [f32; 2], [ink, shortcut_ink]: [Color; 2]) -> El {
    match after {
        After::Keys(written) => keys::drawn(ui, written, keys::IN_BUTTON, shortcut_ink).key("notice-action-hint").a11y_hidden(),
        After::Icon(glyph) => ui.mark_of(glyph, fonts::control(size).lh(h), ink).key("after"),
    }
}

/// A tiny button's height, its letters' size, and the room before them, before what's after them and at its end.
const TINY: [f32; 2] = [18.0, 14.5];
const TINY_ROOM: [f32; 3] = [8.0, 3.0, 5.0];
/// The sign of a tiny button that stands for something wrong, before its letters: its box, the middle of that from the
/// button's left and over its middle, and the room it takes. The "!" breaks out of the top.
const FAILS: ([f32; 3], f32) = ([21.8, 10.8, 1.6], 11.0);
const WARNS: ([f32; 3], f32) = ([15.3, 13.4, 0.5], 15.0);
/// A lone sign's box, over its own width, and its height.
const LONE: [f32; 2] = [1.0, 12.0];

/// A tiny button: its label and what's after it in a small pill, filled and with a sign where it stands for
/// something wrong. With no label it's what's after it alone, with no body: under the pointer the colored copy comes out from
/// under that.
fn tiny(ui: &Ui, b: &ButtonData, wiring: &ButtonWiring, pal: &Rc<Palette>) -> El {
    let inks = Inks::of(ui, pal);
    let c = &pal.controls;
    let off = b.flags.disabled;
    let whole = Some(0.0);
    let pill = Body { out: SHADOW_SMALL, ..Body::pill(&inks) };
    let lit = !off && (b.flags.hovered || b.flags.pressed);
    if let (true, Some(After::Icon(glyph))) = (b.label.is_empty(), b.after) {
        let none = Color::TRANSPARENT;
        let beside = ui.text(Role::Detail, "");
        let font = beside.font();
        let rest = if off { c.off_ink } else { beside.ink() };
        let body = Body { fill: none, pressed: none, edge: None, shadow: none, ..pill };
        let mark = |ink: Color| ui.mark_of(glyph, font, ink);
        let wide = natural_width(&mark(rest));
        let [past, h] = LONE;
        let (round, shadow) = ((wide + past) / 2.0, c.shadow);
        let part = moving(ui, b, body, Some([rest, pal.skin.ink]), round, |motion| {
            let [copy, sign] = motion.sign(mark, shadow);
            let middle = || row().pin(whole, whole, whole, whole).center();
            // In the middle of the part, however tall the sign's own box is.
            // Its room is the sign's own.
            row().w(wide + past).h(h).mx(-past / 2.0).child(middle().child(el().child(copy).child(sign.key("after"))).inert())
        });
        let reach = lit.then(|| reach(wiring, body.out, round));
        return wiring.attach(part.children(reach));
    }
    let (body, ink, sign) = match b.emphasis {
        Emphasis::Warning => {
            (Body { fill: c.warns, pressed: c.warns_pressed, edge: None, ..pill }, c.on_warns, Some((Icon::Warning, WARNS)))
        }
        Emphasis::Error => (Body { fill: c.fails, pressed: c.fails_pressed, edge: None, ..pill }, c.on_fails, Some((Icon::Error, FAILS))),
        _ => (pill, c.chosen, None),
    };
    let body = if sign.is_some() { Body { shadow: c.shadow_destructive, ..body } } else { body };
    let (body, ink) = if off { (body.off(c), c.off_ink) } else { (body, ink) };
    let after_ink = if sign.is_some() || off { ink } else { c.label };
    let [h, size] = TINY;
    let [before, gap, end] = TINY_ROOM;
    let room = sign.map_or(0.0, |(_, (_, room))| room);
    let font = fonts::control(size).lh(h);
    let label = text(b.label.to_owned()).key("label").font(font).color(ink).a11y_hidden();
    let shortcut_ink = if sign.is_some() || off { ink } else { pal.skin.ink };
    let after = b.after.map(|after| follows(ui, after, [size, h], [after_ink, shortcut_ink]));
    let after_room = after.as_ref().map_or(before - end, |after| gap + natural_width(after));
    let end = if matches!(b.after, Some(After::Keys(_))) { KEYS_END } else { end };
    let w = (before + room + rune::text::measure(b.label, &[], font, None).0 + after_room + end).ceil();
    let sign = sign.map(|(of, ([side, x, up], _))| {
        let drawn = icon(ui.icon(of), side).color(ink).key("sign").a11y_hidden();
        drawn.pin(Some(x - side / 2.0), Some(h / 2.0 - up - side / 2.0), None, None)
    });
    let part = moving(ui, b, body, None, h / 2.0, |motion| {
        let letters = row().pin(Some(before + room), whole, Some(end), whole).gap(gap).center_y().child(label).children(after);
        let moving = motion.carried(row().pin(whole, whole, whole, whole));
        let part = row().w(w).h(h).key("pill");
        part.child(moving.children(sign).child(letters).inert())
    });
    let reach = lit.then(|| reach(wiring, body.out, h / 2.0));
    wiring.attach(part.children(reach))
}

/// A button's part, which `content` builds from how it moves, over its `body`: the pointer's, the keyboard's, and pressed.
pub fn pressable(
    ui: &Ui,
    b: &ButtonData,
    wiring: &ButtonWiring,
    body: Body,
    round: f32,
    attach: Attach,
    content: impl FnOnce(&Motion) -> El,
) -> El {
    let f = b.flags;
    let part = moving(ui, b, body, None, round, content);
    // Off, the wiring's own press says why.
    let Some(press) = wiring.press().filter(|_| !f.disabled).map(|press| counted(ui, b.key, press)) else {
        return wiring.attach_with(part, attach);
    };
    // It's there at rest too, no larger than the button: both clicks of a double-click have to land on the same element.
    let out = if (f.hovered || f.pressed) && !shown_white(b) { body.out } else { 0.0 };
    let past = reach(wiring, out, round).on_press(press.clone());
    wiring.attach_with(part.child(past).on_press(press), Attach { press: false, ..attach })
}

/// It's white because what it stands for is in use, or its list is open: the pointer brings nothing out from under it.
fn shown_white(b: &ButtonData) -> bool {
    b.selected || b.opens == Some(true)
}

/// What `content` builds over its `body`, both moving as every button does: the one motion there is for all of them. With
/// `inks`, what's in it is lit by it.
fn moving(ui: &Ui, b: &ButtonData, body: Body, inks: Option<[Color; 2]>, round: f32, content: impl FnOnce(&Motion) -> El) -> El {
    let f = b.flags;
    let pops = b.opens.is_some();
    let doing = Doing {
        hovered: f.hovered && !f.disabled && !shown_white(b),
        pressed: f.pressed && !f.disabled && !pops && !b.selected,
        presses: if pops { 0 } else { ui.local::<Presses>(b.key).borrow().0 },
        focused: f.focused && !f.disabled,
        onto: body.out,
        inks,
        ..Default::default()
    };
    let motion = Motion::of(ui, b.key, doing);
    let part = content(&motion.borrow());
    let behind = drawn(ui, &motion, move |m, size| body.draw(m.at, size)).paint_order(-1);
    part.radius(round).child(behind)
}

/// The big outlined "!", in a drawing as tall as a button `h - 2 PAD` tall and [`PAD`] more over and under it.
fn exclaims(x: f32, h: f32, ink: Color, fill: Color) -> Shape {
    let k = (h - 2.0 * PAD) / 28.0;
    let place = |pts: [[f32; 2]; 4]| pts.map(|[px, py]| [x + px * k, PAD + py * k]);
    let stem = place([[4.0, -4.5], [12.0, -7.0], [6.8, 17.4], [1.8, 17.0]]);
    let dot = place([[0.9, 20.0], [6.0, 20.3], [4.6, 25.4], [-0.7, 25.0]]);
    [stem, dot].into_iter().fold(Shape::new(), |d, q| {
        let around = rune::Path::new().polygon(q);
        d.fill(q, fill).stroke_path(&around, 1.25, LineCap::Butt, ink)
    })
}

/// A round button round its `glyph`.
fn round(ui: &Ui, b: &ButtonData, wiring: &ButtonWiring, pal: &Rc<Palette>, glyph: Icon) -> El {
    let inks = Inks::of(ui, pal);
    let c = &pal.controls;
    let in_row = match b.size {
        Size::InRow(room) => Some(room),
        _ => None,
    };
    let pill = Body { out: SHADOW_SMALL, ..Body::pill(&inks) };
    let (body, ink) = if in_row.is_some() {
        // The scenery is behind a list's rows. On the white bar it's as dark as the letters there.
        let dark = (ui.ground() != Ground::Raised).then(|| pal.skin.deep);
        let on_bar = on(ui) == On::Bar;
        let [fill, pressed, glyph] =
            if on_bar { [c.on_chosen, c.on_row_pressed, c.glyph_on_bar] } else { [c.round, c.round_pressed, c.glyph] };
        (Body { fill, pressed, edge: None, dark, ..pill }, glyph)
    } else {
        match b.emphasis {
            Emphasis::Primary => (Body { fill: c.chosen, pressed: c.chosen_pressed, edge: None, ..pill }, c.on_chosen),
            Emphasis::Quiet { muted: true } => (pill, c.muted),
            _ => (pill, stands_for(ui, b.emphasis).unwrap_or(c.label)),
        }
    };
    let (body, ink) = if b.flags.disabled { (body.off(c), c.off_ink) } else { (body, ink) };
    let [wide, size] = ROUND[match b.size {
        Size::InRow(_) => 0,
        Size::Small | Size::Tiny => 1,
        Size::Regular | Size::Inline => 2,
    }];
    let drawing = icon(ui.icon(glyph), size).color(ink).a11y_hidden();
    let drawing = if in_row.is_some() { drawing.key("toggle-glyph") } else { drawing };
    let button = pressable(ui, b, wiring, body, wide / 2.0, Attach::ALL, move |motion| {
        let whole = Some(0.0);
        let moving = motion.carried(row().pin(whole, whole, whole, whole).center());
        row().size(wide, wide).child(moving.child(drawing).inert())
    });
    match in_row {
        // It reaches a little over its place.
        Some([w, h]) => row().size(w, h).center().child(button),
        None => button,
    }
}

/// A dropdown: it shows no press, as its list opens on it.
fn popup(ui: &Ui, b: &ButtonData, wiring: &ButtonWiring, pal: &Rc<Palette>) -> El {
    let inks = Inks::of(ui, pal);
    let c = &pal.controls;
    let off = b.flags.disabled;
    let open = b.opens == Some(true);
    let pill = Body::pill(&inks);
    let (body, ink) = if open { (Body { fill: c.chosen, edge: None, ..pill }, c.on_chosen) } else { (pill, c.label) };
    let (body, ink) = if off { (body.off(c), c.off_ink) } else { (body, ink) };
    let [h, size, _] = REGULAR;
    let font = fonts::control(size).lh(h);
    let [before, after] = VALUE;
    let w = (rune::text::measure(b.label, &[], font, None).0 + before + after).ceil();
    let value = text(b.label.to_owned()).key("value").font(font).color(ink).truncate().a11y_hidden();
    let words = row().pin(Some(before), Some(0.0), Some(after - 8.0), Some(0.0)).center_y().child(value).instant_changes().inert();
    let chevron = icon(ui.icon(Icon::Unfolded), CHEVRON).color(ink);
    let chevron = if open { chevron.rotate(std::f32::consts::PI) } else { chevron };
    let chevron = chevron.pin(None, Some((h - CHEVRON) / 2.0), Some(16.0 - CHEVRON / 2.0), None).instant_changes().inert().a11y_hidden();
    let attach = Attach { key: false, ..Attach::ALL };
    let part = row().w(w).h(h).min_w(0.0).shrink().child(words).child(chevron);
    pressable(ui, b, wiring, body, h / 2.0, attach, move |_| part).key(wiring.key().to_owned())
}
