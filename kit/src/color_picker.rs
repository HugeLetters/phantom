//! A color setting's swatch, and the popup picker it opens beside it: an Okhsl square (hue across,
//! lightness down) and a bar of saturation beside it, each drawn as an image generated for what it
//! shows and kept until that changes, so a gradient never bands; under them a hex field and a
//! button, then lines of warnings, which scroll when the window is too short for the popup.
//!
//! Okhsl is measured against the gamut the window's screen shows ([`Gamut`]): on a wide-color
//! screen Display P3's, on an sRGB screen sRGB's, as before P3. Dragging in the square or the bar
//! picks as it goes; arrows nudge a focused one; a press outside or Escape closes it.

use std::cell::RefCell;
use std::rc::Rc;

use rune::{Align, BoolHandler, Drag, El, Key, KeyEvent, Phase, ScrollSpec, Side, Tx, col, el, row, text};
use rune_kit::Placement;

use super::either::{EitherOf, EitherOption};
use super::float::{At, Beside, Close, Floating, Placing};
use super::sheet::{natural_width, widest};
use super::wiring::Attach;
use super::{ButtonData, ButtonWiring, Cut, Float, Ground, PictureData, Pictured, Role, Swatch, Tone, Ui};
use crate::style::oklab::{Gamut, Hue, Okhsl, encode, encoded_byte};
use crate::style::setting::Space;

/// How big a swatch is, and the place it keeps in its row: room for what a style draws round it, so
/// a row doesn't move when that appears.
pub(super) const SWATCH: f32 = 22.0;
const PLACE: f32 = SWATCH + 7.0;

/// The square's size and the bar's width, and the room around and between them: a popup 360
/// wide.
const SQUARE: (f32, f32) = (304.0, 168.0);
const BAR: f32 = 16.0;
const PAD: f32 = 12.0;
const GAP: f32 = 8.0;
/// How far the window keeps a popup from its edge.
const WINDOW_MARGIN: f32 = 8.0;
/// The popup's tallest, before it's been measured: the square, the field and two warnings.
const ESTIMATE: f32 = 290.0;
pub const POPUP_WIDTH: f32 = SQUARE.0 + 2.0 * GAP + BAR + 2.0 * PAD;

/// How tall the hex field is: a regular button's height, as its Follow or Reset beside it.
pub const FIELD_HEIGHT: f32 = 24.0;

/// What the switch beside the hex field says.
const SPACES: [&str; 2] = ["sRGB", "P3"];

/// The room a field keeps for the caret after its text.
const CARET: f32 = 2.0;

/// How far an arrow nudges: hue and lightness in the square, saturation in the bar.
const NUDGE: f32 = 0.01;

/// What the picker hears: a color picked, as the pointer goes down, moves and comes up (a key's
/// nudge is a press and a release in one), or a drag called off, which puts back what was there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    Down(Okhsl),
    Move(Okhsl),
    Up(Okhsl),
    Cancelled,
}

/// Which of the picker's two fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerField {
    /// Hue across, lightness down.
    Square,
    /// Saturation, the most at the top.
    Bar,
}

/// What a style's picker slot draws from, for one field.
pub struct PickerData<'a> {
    /// The field's key: the key of the slot's local state ([`Ui::local`]).
    pub key: &'a str,
    pub field: PickerField,
    pub size: (f32, f32),
    /// Where the picked color is in it, from its top left; across the bar, its middle.
    pub at: (f32, f32),
    /// It has the keyboard.
    pub focused: bool,
}

/// Draws one of a color picker's fields. It gets the field, an element of [`PickerData::size`] with the colors, the
/// pointer and the keys on it, and returns it with the mark at the picked color, its frame and its focus. It returns an
/// element of the same size, and may draw past it.
pub type Picker = Rc<dyn Fn(&Ui, &PickerData, El) -> El>;

/// The popup's parts that aren't the picker's own: what's under it.
pub struct PopupParts {
    /// The hex field.
    pub field: El,
    /// The `sRGB | P3` switch beside it ([`Ui::space_switch`]), on a wide screen.
    pub switch: Option<El>,
    /// Follow <Base> or Reset, or both. It's on a row of its own under the field (and switch) where it leaves the
    /// field no room for a whole code beside it.
    pub button: El,
    /// Lines under them, each in its tone, and its key: the warnings.
    pub lines: Vec<(String, Tone, String)>,
    /// The most lines there could be, each as long as it could be: where the popup goes is
    /// worked out for them, so it never moves whatever `lines` holds.
    pub most: Vec<String>,
}

impl Ui {
    /// How wide a hex field is that shows any code whole, with the caret after it.
    fn code_width(&self) -> f32 {
        let code = |digit: char| format!("#{}", String::from(digit).repeat(6));
        let width = |digit: char| rune::text::measure(&code(digit), &[], self.k.ty.ui_compact, None).0;
        "0123456789abcdefABCDEF".chars().map(width).fold(0.0, f32::max) + 2.0 * self.spacing.field_text + CARET
    }

    /// A color setting's swatch, keyed `key`: `color`, pressed to open its picker, as the look's
    /// Picture draws it. Screen readers hear `label`; the pointer resting on it shows `help`. Tab
    /// reaches it with Full Keyboard Access off.
    pub fn color_swatch<S: 'static>(
        &self,
        key: String,
        color: Swatch,
        label: &str,
        help: String,
        on_press: impl Fn(&mut S) + 'static,
    ) -> El {
        let draw = move |ui: &Ui, b: &ButtonData, wiring: &ButtonWiring| {
            let flags = b.flags;
            let shows = Pictured::Color(Swatch { pressed: flags.pressed, focused: flags.focused, ..color });
            let data = PictureData { key: b.key, shows, side: Some(SWATCH), active: flags.hovered };
            // Keyed on the part itself: it's what the popup opens beside, and what a tooltip is of.
            wiring.attach_with((ui.blocks.picture)(ui, &data), Attach { key: false, ..Attach::ALL }).key(wiring.key().to_owned())
        };
        let swatch = self.button(key, "").accessible(label).tab_stop().on_press(on_press);
        let swatch = swatch.on_part(move |part| part.description(help.clone()).help(help)).drawn_by(draw).build();
        row().size(PLACE, PLACE).center().child(swatch)
    }

    /// How wide [`Ui::space_switch`] is: equal columns, each the wider word and its padding.
    fn space_width(&self) -> f32 {
        match self.either_width(SPACES) {
            Some(width) => self.spacing.s2 + width,
            None => 2.0 * (widest(&SPACES, self.space_font()) + 2.0 * self.spacing.s3),
        }
    }

    fn space_font(&self) -> rune::TextStyle {
        rune::TextStyle { line_height: 13.0, ..self.k.ty.ui }
    }

    /// The `sRGB | P3` switch beside a picker's hex field, keyed `key`: which space the hex is in,
    /// `space` shown, a press on the other calling `on_pick`. Small, as tall as the field; each
    /// segment is keyed `<key>-srgb` and `<key>-p3`.
    pub fn space_switch<S: 'static>(&self, key: &str, space: Space, on_pick: impl Fn(&mut S, Space) + Clone + 'static) -> El {
        /// What it chooses, for a screen reader.
        const LABEL: &str = "Hex is in";
        let k = &self.k;
        let c = &k.c;
        let font = self.space_font();
        let spaces = [(SPACES[0], Space::Srgb), (SPACES[1], Space::P3)];
        let either = EitherOf {
            key: key.to_owned(),
            label: LABEL,
            options: spaces.map(|(word, value)| EitherOption { key: format!("{key}-{}", word.to_lowercase()), word, value }),
            chosen: space,
            first_focus: false,
            disabled: false,
        };
        if let Some(drawn) = self.either(either, on_pick.clone()) {
            // Its big word breaks out of its end, toward the field's focus mark.
            return row().h(FIELD_HEIGHT).pl(self.spacing.s2).center_y().child(drawn);
        }
        // The selection: an indicator sliding between the segments, as the segmented choice's. The
        // popup lands every change at once (rune-kit's `popover::anchored`), so the indicator moves
        // on its own motion again; it comes with the popup, no fade of its own.
        let picked = spaces.iter().position(|(_, this)| *this == space).unwrap_or(0);
        let indicator =
            el().key("indicator").h(FIELD_HEIGHT).a11y_hidden().grid_cell(picked).animated_changes().transition(rune::Transition::none());
        let indicator =
            self.highlight(format!("{key}\u{0}indicator"), super::Shape::Segment).selected(true).slides().indicator().build(|_| indicator);
        let mut group = row()
            .key(key.to_owned())
            .role("radiogroup")
            .focus_group()
            .label(LABEL.to_owned())
            .h(FIELD_HEIGHT)
            .center_y()
            .radius(k.radius.md)
            .fill(c.layer_01)
            .box_shadow(rune::Shadow { spread: 0.5, color: c.border_base, ..Default::default() })
            .equal_columns(spaces.len())
            .child(indicator);
        for (i, (name, this)) in spaces.into_iter().enumerate() {
            let on = this == space;
            let mut label = text(name.to_owned()).key("label").font(font).color(if on { c.text_base } else { c.text_muted }).a11y_hidden();
            if !on {
                label = label.group_color(c.text_base);
            }
            let on_pick = on_pick.clone();
            let segment_key = format!("{key}-{}", name.to_lowercase());
            let segment = row()
                .key(segment_key.clone())
                .role("radio")
                .focusable(true)
                .focus_selected(on)
                .label(name.to_owned())
                .position_in_set(i + 1, 2)
                .grow(1.0)
                .shrink()
                .h(FIELD_HEIGHT)
                .px(self.spacing.s3)
                .center()
                .grid_cell(i)
                .child(label);
            let segment = self
                .highlight(segment_key, super::Shape::Segment)
                .index(i)
                .selected(on)
                .slides()
                .takes_focus()
                .on_select(rune::TxHandler::new(move |s: &mut S, _: &mut rune::Tx| on_pick(s, this)))
                .build(|_| super::tab_stop(segment));
            group = group.child(segment);
        }
        group
    }

    /// The picker of `at`, measured against `gamut`, in a popup beside the element keyed `anchor`
    /// (its swatch), keyed `<key>-popup`, with the `parts` built with its own `Ui`; it goes into `layer`, modal. `on_pick` hears what's picked, `on_close` a press
    /// outside, `on_escape` Escape. The square is keyed `<key>-square`, the bar `<key>-bar`.
    #[allow(clippy::too_many_arguments)]
    pub fn color_popup<S: 'static>(
        &self,
        key: &str,
        anchor: &str,
        at: Okhsl,
        gamut: Gamut,
        parts: impl FnOnce(&Ui) -> PopupParts,
        on_pick: impl Fn(&mut S, Pick) + Clone + 'static,
        on_close: impl Fn(&mut S) + 'static,
        on_escape: impl Fn(&mut S) + 'static,
        layer: &mut Vec<El>,
    ) {
        // The kit's tokens for it are the same on every `Ui` of its ground, so it's measured by its own.
        let raised = self.on(Ground::Raised);
        let parts = parts(&raised);
        let (body, place) = raised.popup(key, anchor, at, gamut, parts, on_pick);
        self.floats(
            Floating { key, kind: Float::Popover { tail: None }, at: At::Own(place) },
            Close::Modal { press: Rc::new(on_close), escape: Rc::new(on_escape) },
            |_| body,
            layer,
        );
    }

    /// `el`, the picker's `field` keyed `key`, as the look draws it, told whether it has the keyboard.
    fn picker_field(&self, key: &str, field: PickerField, size: (f32, f32), at: (f32, f32), el: El) -> El {
        let focus = self.local::<bool>(&format!("{key}-focused"));
        let focused = *focus.borrow();
        let heard = BoolHandler::any(move |on, tx| *focus.borrow_mut() = on && tx.focus_visible());
        let el = el.chain_on_focus_change_handler(heard);
        (self.blocks.picker)(self, &PickerData { key, field, size, at, focused }, el)
    }

    /// [`Ui::color_popup`]'s popup, on the ground it makes, and what places it.
    #[allow(clippy::too_many_arguments)]
    fn popup<S: 'static>(
        &self,
        key: &str,
        anchor: &str,
        at: Okhsl,
        gamut: Gamut,
        parts: PopupParts,
        on_pick: impl Fn(&mut S, Pick) + Clone + 'static,
    ) -> (El, Placing) {
        let k = &self.k;
        let (w, h) = SQUARE;
        let square_px = image("square", gamut, (w as u32, h as u32), (quantized(at.s), 0, 0), square_at(at.s));
        let bar_px = image("bar", gamut, (BAR as u32, h as u32), (quantized(at.h), quantized(at.l), 1), bar_at(at));
        let pick = on_pick.clone();
        let square = el()
            .key(format!("{key}-square"))
            .size(w, h)
            .radius(k.radius.sm)
            .clip_rounded(k.radius.sm)
            .pixels(&square_px)
            .role("slider")
            .label("Hue and lightness".to_owned())
            .description(format!("Hue {:.0}°, lightness {:.0}%", at.h * 360.0, at.l * 100.0))
            .focusable(true)
            .cursor(rune::Cursor::Crosshair)
            .on_drag(move |s: &mut S, d: &mut Drag, _: &mut Tx| {
                let (x, y) = held(d);
                let picked = square_pick(at.s, (x, y), (d.w, d.h));
                pick(s, phase(d, picked));
            })
            .on_key({
                let pick = on_pick.clone();
                move |s: &mut S, ev: &KeyEvent, _: &mut Tx| {
                    let (dh, dl) = match ev.key {
                        Key::Left => (-NUDGE, 0.0),
                        Key::Right => (NUDGE, 0.0),
                        Key::Up => (0.0, NUDGE),
                        Key::Down => (0.0, -NUDGE),
                        _ => return false,
                    };
                    let picked = Okhsl { h: (at.h + dh).rem_euclid(1.0), s: at.s, l: (at.l + dl).clamp(0.0, 1.0) };
                    pick(s, Pick::Down(picked));
                    pick(s, Pick::Up(picked));
                    true
                }
            });
        let picked = (at.h * w, (1.0 - at.l) * h);
        let square = self.picker_field(&format!("{key}-square"), PickerField::Square, SQUARE, picked, square);
        let pick = on_pick.clone();
        let bar = el()
            .key(format!("{key}-bar"))
            .size(BAR, h)
            .radius(k.radius.sm)
            .clip_rounded(k.radius.sm)
            .pixels(&bar_px)
            .role("slider")
            .label("Saturation".to_owned())
            .description(format!("{:.0}%", at.s * 100.0))
            .focusable(true)
            .on_drag(move |s: &mut S, d: &mut Drag, _: &mut Tx| {
                let picked = bar_pick(at, held(d).1, d.h);
                pick(s, phase(d, picked));
            })
            .on_key(move |s: &mut S, ev: &KeyEvent, _: &mut Tx| {
                let ds = match ev.key {
                    Key::Up => NUDGE,
                    Key::Down => -NUDGE,
                    _ => return false,
                };
                let picked = Okhsl { s: (at.s + ds).clamp(0.0, 1.0), ..at };
                on_pick(s, Pick::Down(picked));
                on_pick(s, Pick::Up(picked));
                true
            });
        let picked = (BAR / 2.0, (1.0 - at.s) * h);
        let bar = self.picker_field(&format!("{key}-bar"), PickerField::Bar, (BAR, h), picked, bar);
        let PopupParts { field, switch, button, lines, most } = parts;
        let beside = GAP + natural_width(&button) + switch.as_ref().map_or(0.0, |_| GAP + self.space_width());
        let button_below = POPUP_WIDTH - 2.0 * PAD - beside < self.code_width();
        let line = |line: String| self.text(Role::Text, &line).cut(Cut::Wrap).build();
        // The field takes the row's room after the buttons, which keep their size.
        let field = field.grow(1.0).min_w(0.0);
        let mut body = col()
            .key(format!("{key}-content"))
            .w(POPUP_WIDTH)
            .padding(PAD)
            .gap(GAP + 2.0)
            .child(row().gap(GAP + GAP).child(square).child(bar))
            .child(match button_below {
                false => row().gap(GAP).items_stretch().child(field).children(switch).child(button),
                true => col().gap(GAP + 2.0).child(row().gap(GAP).items_stretch().child(field).children(switch)).child(button),
            });
        // The lines under the picker scroll where the window is too short for them: the popup
        // keeps its margin off the window's edges, and the square and the field stay.
        let window = rune::memo::window_layout(&format!("{key}-layer"));
        // The height of the field's row, and the buttons' under it if they're on their own.
        let controls = if button_below { 2.0 * FIELD_HEIGHT + GAP + 2.0 } else { FIELD_HEIGHT };
        if !lines.is_empty() {
            let fixed = 2.0 * PAD + SQUARE.1 + controls + 2.0 * (GAP + 2.0) + 2.0;
            let lines_key = format!("{key}-lines");
            let mut list = col().key(lines_key.clone()).gap(GAP + 2.0);
            for (text, tone, line_key) in lines {
                list = list.child(line(text).key(line_key).color(self.tone_color(tone)));
            }
            if let Some(w) = window {
                list = list.shrink().min_h(0.0).max_h((w[3] - 2.0 * WINDOW_MARGIN - fixed).max(FIELD_HEIGHT));
            }
            body = body.child(self.leaves_scrolled(list.scroll(ScrollSpec { stick_bottom: false }), &lines_key));
        }
        let body = body.key(format!("{key}-popup")).role("dialog").label("Color".to_owned());
        // The popup as tall as it could get, unseen: beside the swatch, top edges level if it
        // fits below, else bottom edges level. The popup takes the same place and keeps that
        // edge, so warnings coming and going grow and shrink it away from it, never moving it.
        let tallest = col()
            .w(POPUP_WIDTH)
            .padding(PAD)
            .gap(GAP + 2.0)
            .child(el().h(SQUARE.1))
            .child(el().h(controls))
            .children(most.into_iter().map(|l| line(l).color(rune::Color::TRANSPARENT)))
            .border(1.0, rune::Color::TRANSPARENT);
        // How far it stands off its swatch, as far as the look's swatch and popup reach.
        let apart = self.spacing.picker_apart;
        // Beside the swatch if the popup's width fits on either side of it; else, as the window is
        // too narrow for that, below it, or above if it doesn't fit below (shifted to stay inside
        // the window, never narrowed). In a window too short for either, it takes the window's
        // middle, over the swatch, its top edge kept. It depends on the window's size, the
        // swatch and the popup's tallest alone, so the choice never changes while it's open.
        let layer_key = format!("{key}-layer");
        let room_key = format!("{key}-room");
        let tall = rune::memo::layout_size(&room_key).map_or(ESTIMATE, |s| s[1]);
        let (a, w) = (rune::memo::window_layout(anchor), rune::memo::window_layout(&layer_key));
        let (over, middle) = match (a, w) {
            (Some(a), Some(w)) => {
                let need = POPUP_WIDTH + apart + WINDOW_MARGIN;
                let over = a[0] + a[2] + need > w[0] + w[2] && a[0] - need < w[0];
                let below = a[1] + a[3] + apart + tall + WINDOW_MARGIN <= w[1] + w[3];
                let above = a[1] - apart - tall - WINDOW_MARGIN >= w[1];
                (over, over && !below && !above)
            }
            _ => (false, false),
        };
        let first = if over { (Side::Bottom, Align::Start) } else { (Side::Right, Align::Start) };
        // A side kept from before the probe said otherwise (the window was resized) isn't one.
        let (side, align) =
            rune::memo::anchor_placement(&room_key).filter(|(s, _)| over == matches!(s, Side::Top | Side::Bottom)).unwrap_or(first);
        let placement = match (side, align) {
            (Side::Left, Align::End) => Placement::LeftEnd,
            (Side::Left, _) => Placement::LeftStart,
            (Side::Top, Align::End) => Placement::TopEnd,
            (Side::Top, _) => Placement::TopStart,
            (Side::Bottom, Align::End) => Placement::BottomEnd,
            (Side::Bottom, _) => Placement::BottomStart,
            (_, Align::End) => Placement::RightEnd,
            _ => Placement::RightStart,
        };
        let room = tallest.key(room_key).anchored(anchor, first.0, first.1, apart).a11y_hidden().inert();
        // Over the sheet, its scrim inside what's modal: a press outside closes it as `on_close` says,
        // Escape as `on_escape` does.
        let middle = w.filter(|_| middle).map(|w| ((w[2] - POPUP_WIDTH) / 2.0, (w[3] - tall) / 2.0));
        let beside = Beside::new(anchor, placement, apart);
        let place = move |ui: &Ui, popup: El, scrim: Option<El>| {
            let leaving = scrim.is_none();
            el().key(layer_key.clone()).absolute(0.0, 0.0).w_full().h_full().children(scrim).child(room.clone()).child(match middle {
                Some((x, y)) => popup.absolute(x.max(WINDOW_MARGIN), y.max(WINDOW_MARGIN)),
                None => beside.place(ui, popup, leaving),
            })
        };
        (body, Rc::new(place))
    }
}

/// Where the pointer is in the element as the press found it: where it went down plus how far
/// it's travelled, so the pick never jumps should the popup move under it.
fn held(d: &Drag) -> (f32, f32) {
    (d.start_x + d.dx, d.start_y + d.dy)
}

/// What a drag's phase picks.
fn phase(d: &Drag, picked: Okhsl) -> Pick {
    match d.phase {
        Phase::Down => Pick::Down(picked),
        Phase::Move => Pick::Move(picked),
        Phase::Up if d.cancelled() => Pick::Cancelled,
        Phase::Up => Pick::Up(picked),
    }
}

/// What a field shows at fraction (x, y) from its top left: a column's hue, by x, and a row's saturation and
/// lightness, by y.
struct Shows<H, R> {
    hue: H,
    row: R,
}

/// What the square shows, at saturation `s`.
fn square_at(s: f32) -> Shows<impl Fn(f32) -> f32, impl Fn(f32) -> (f32, f32)> {
    Shows { hue: |x| x, row: move |y| (s, 1.0 - y) }
}

/// What the bar shows, at `at`'s hue and lightness.
fn bar_at(at: Okhsl) -> Shows<impl Fn(f32) -> f32, impl Fn(f32) -> (f32, f32)> {
    Shows { hue: move |_| at.h, row: move |y| (1.0 - y, at.l) }
}

/// What a pointer at `(x, y)` in a square of `size` picks, at saturation `s`.
fn square_pick(s: f32, (x, y): (f32, f32), (w, h): (f32, f32)) -> Okhsl {
    Okhsl { h: (x / w).clamp(0.0, 0.999), s, l: (1.0 - y / h).clamp(0.0, 1.0) }
}

/// What a pointer `y` down a bar of height `h` picks, from `at`.
fn bar_pick(at: Okhsl, y: f32, h: f32) -> Okhsl {
    Okhsl { s: (1.0 - y / h).clamp(0.0, 1.0), ..at }
}

/// `x` to a thousandth, as an image's key holds it: finer than a pixel of the square.
fn quantized(x: f32) -> u32 {
    (x.clamp(0.0, 1.0) * 1000.0).round() as u32
}

/// The RGBA bytes of an image of `size` pixels, each what `shows` has at its middle: in sRGB, the bytes `Rgb::of`
/// makes of the color, as a pick's `#rrggbb` is; in Display P3, its encoded P3 channels.
fn rgba(size: (u32, u32), gamut: Gamut, shows: Shows<impl Fn(f32) -> f32, impl Fn(f32) -> (f32, f32)>) -> Vec<u8> {
    let (w, h) = size;
    let hues: Vec<Hue> = (0..w).map(|x| Hue::new(gamut, (shows.hue)((x as f32 + 0.5) / w as f32))).collect();
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let (s, l) = (shows.row)((y as f32 + 0.5) / h as f32);
        for hue in &hues {
            let [r, g, b] = match gamut {
                Gamut::Srgb => hue.linear(s, l).map(|c| (encode(c as f32) * 255.0).round() as u8),
                Gamut::P3 => hue.linear(s, l).map(encoded_byte),
            };
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }
    rgba
}

/// An image of `size` pixels of what `shows` has, measured against `gamut`, generated once for `inputs` and kept
/// while they're the same: the last few of each `what`.
fn image(
    what: &'static str,
    gamut: Gamut,
    size: (u32, u32),
    inputs: (u32, u32, u8),
    shows: Shows<impl Fn(f32) -> f32, impl Fn(f32) -> (f32, f32)>,
) -> rune::Pixels {
    type Kept = Vec<((&'static str, Gamut, (u32, u32, u8)), rune::Pixels)>;
    thread_local! {
        static KEPT: RefCell<Kept> = const { RefCell::new(Vec::new()) };
    }
    let id = (what, gamut, inputs);
    if let Some(p) = KEPT.with(|k| k.borrow().iter().find(|(i, _)| *i == id).map(|(_, p)| p.clone())) {
        return p;
    }
    let (w, h) = size;
    let rgba = rgba(size, gamut, shows);
    let pixels = rune::Pixels::new();
    match gamut {
        Gamut::Srgb => pixels.set(w, h, rgba),
        Gamut::P3 => pixels.set_gamut(w, h, rgba, rune::ColorGamut::DisplayP3),
    }
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        k.push((id, pixels.clone()));
        let mine = k.iter().filter(|(i, _)| i.0 == what).count();
        if mine > 3 {
            let first = k.iter().position(|(i, _)| i.0 == what).expect("one of its own");
            k.remove(first);
        }
    });
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::setting::Rgb;

    /// The pixel at (px, py) of `rgba`, as `#rrggbb`.
    fn pixel(rgba: &[u8], w: u32, (px, py): (u32, u32)) -> String {
        let i = ((py * w + px) * 4) as usize;
        Rgb::Srgb([rgba[i], rgba[i + 1], rgba[i + 2]]).hex()
    }

    /// The square and the bar, every pixel at 2x, as they were before P3 Okhsl (#470): one hash
    /// over the square at every twentieth of saturation and those [`SATURATIONS`] tries, and the bar at a grid of hues and
    /// lightnesses. Linux only: the math goes through the platform's `powf` and `cbrt`.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_pickers_pixels_are_as_they_were() {
        let mut pixels = Vec::new();
        let size = ((SQUARE.0 * 2.0) as u32, (SQUARE.1 * 2.0) as u32);
        for s in (0..=20).map(|i| i as f32 / 20.0).chain(SATURATIONS) {
            pixels.extend(rgba(size, Gamut::Srgb, square_at(s)));
        }
        for hue in (0..24).map(|i| i as f32 / 24.0) {
            for l in (0..=10).map(|i| i as f32 / 10.0) {
                pixels.extend(rgba(((BAR * 2.0) as u32, size.1), Gamut::Srgb, bar_at(Okhsl { h: hue, s: 0.5, l })));
            }
        }
        // FNV-1a: the same in every build, unlike std's hasher.
        let hash = pixels.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3));
        assert_eq!(hash, 2_744_965_027_777_189_292, "the picker's pixels");
    }

    /// The saturations tried, the eased band round pure blue among the hues.
    const SATURATIONS: [f32; 8] = [0.0, 0.1, 0.5, 0.79, 0.8, 0.95, 0.999, 1.0];

    #[test]
    fn the_square_shows_what_a_click_in_it_sets() {
        let (w, h) = SQUARE;
        let size = (w as u32, h as u32);
        for s in SATURATIONS {
            let rgba = rgba(size, Gamut::Srgb, square_at(s));
            // Every 3rd column and 2nd row, and every column of the band around pure blue
            // (hue about 0.73).
            for px in (0..size.0).filter(|px| px % 3 == 0 || (200..250).contains(px)) {
                for py in (0..size.1).filter(|py| py % 2 == 0) {
                    let at = (px as f32 + 0.5, py as f32 + 0.5);
                    let picked = square_pick(s, at, SQUARE);
                    assert_eq!(pixel(&rgba, size.0, (px, py)), Rgb::of(picked.color()).hex(), "square at ({px}, {py}), saturation {s}");
                }
            }
        }
    }

    /// On a wide-color screen the square shows, at each pixel, the P3 color a click there stores.
    #[test]
    fn the_p3_square_shows_what_a_click_sets() {
        let (w, h) = SQUARE;
        let size = (w as u32, h as u32);
        for s in [0.1, 0.5, 0.9, 1.0] {
            let rgba = rgba(size, Gamut::P3, square_at(s));
            for px in (0..size.0).step_by(3) {
                for py in (0..size.1).step_by(2) {
                    let picked = square_pick(s, (px as f32 + 0.5, py as f32 + 0.5), SQUARE);
                    let i = ((py * size.0 + px) * 4) as usize;
                    let shown = [rgba[i], rgba[i + 1], rgba[i + 2]];
                    let stored = picked.rgb(Gamut::P3);
                    let want = stored.p3_bytes().map(i32::from);
                    for (a, b) in shown.iter().zip(want) {
                        assert!(
                            (i32::from(*a) - b).abs() <= 2,
                            "square at ({px}, {py}), saturation {s}: {shown:?}, a click stores {stored:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_bar_shows_what_a_click_in_it_sets() {
        let size = (BAR as u32, SQUARE.1 as u32);
        for (h, l) in [(0.0, 0.5), (0.73, 0.45), (0.73, 0.3), (0.7, 0.6), (0.73, 0.9), (0.9, 0.1), (0.5, 1.0)] {
            let at = Okhsl { h, s: 0.5, l };
            let rgba = rgba(size, Gamut::Srgb, bar_at(at));
            for py in 0..size.1 {
                let picked = bar_pick(at, py as f32 + 0.5, SQUARE.1);
                for px in [0, size.0 - 1] {
                    assert_eq!(pixel(&rgba, size.0, (px, py)), Rgb::of(picked.color()).hex(), "bar at y {py}, hue {h}, lightness {l}");
                }
            }
        }
    }
}
