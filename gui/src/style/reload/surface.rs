//! A dialog or a sheet: a flat panel with a thin edge, a slab of the look's strongest color across its top left corner and
//! a smaller one across its bottom right, over a dimmed window. One that asks has a big outlined "?" hanging off its
//! corner; one whose action puts something in the Trash has a "!" there, and its bottom right corner is brick. The mark
//! is filled for a moment as it shutters ([`super::shutter`]). One with no mark, and a sheet, has its title in large capitals,
//! which shutter.
//!
//! It closes as two circles eat it away, each with a bright rim, and the dimming goes with it. With Reduce Motion it
//! goes at once.
//!
//! [`draw`] returns one element as large as the window, with the panel in it, and while it opens the opening's layers behind
//! the panel and in front of it ([`super::opening`]).

use std::cell::Cell;
use std::rc::Rc;

use rune::text::measure;
use rune::{Color, El, LineCap, Path, Shadow, Shape, TextCase, TextStyle, Transition, canvas_with, col, el, icon, row, text};

use super::capsule::{Body, Inks, SHADOW_SMALL};
use super::circles::{Eaten, Hole, eaten};
use super::fonts;
use super::motion::{Doing, Motion, drawn, smooth};
use super::opening::{self, Modal, Opening};
use super::palette::Palette;
use super::shutter::{self, Place, Train, When};
use super::slabs::Slabs;
use kit::wiring::Flags;
use kit::{Cut, Icon, Level, ModalKind, Role, Room, ScrimData, Surface, SurfaceData, SurfaceParts, SurfaceWiring, Ui, shorten_middle};

/// The block, in `pal`.
pub fn block(pal: &Rc<Palette>) -> Surface {
    let pal = pal.clone();
    Surface {
        draw: Rc::new(move |ui, data, parts, wiring| draw(ui, data, parts, wiring, &pal)),
        scrim: Rc::new(scrim),
        room: Rc::new(room),
        exit: Some(CLOSES),
    }
}

/// How long it takes to close, in seconds.
const CLOSES: f32 = 0.24;

/// The widest it gets that asks for no width.
const WIDTH: f32 = 520.0;
/// A dialog's padding: over, right, under, left.
const PADDING: [f32; 4] = [15.0, 18.0, 16.0, 20.0];
/// Between its title and its body, and between that and its buttons.
const GAPS: [f32; 2] = [8.0, 15.0];
/// A line of a title, two at most, and a row of buttons.
const LINE: f32 = 24.0;
/// How large a sheet's title is, and one of a dialog with no mark, which has one line; and a line of either.
const LARGE: [f32; 2] = [40.0, 30.0];
const LARGE_LINE: [f32; 2] = [44.0, 34.0];
const BUTTONS: f32 = 28.0;
/// What a dialog leaves of the window at each side, and over and under it at least.
const SIDE: f32 = 30.0;
const MARGIN: f32 = 16.0;
/// The ×: its box, its drawing, and the room it takes beside the title, 12 points clear of its box.
const CLOSE: [f32; 3] = [26.0, 16.0, 33.0];
/// A sheet's title line; over and under its buttons; what it leaves of the window at each side, and under it.
const SHEET_TITLE: f32 = 60.0;
const SHEET_BUTTONS: f32 = 10.0;
const SHEET_SIDE: f32 = 16.0;
const SHEET_FOOT: f32 = 20.0;

/// Where it is in its window.
struct Frame {
    w: f32,
    /// The window's height, when known, and what's free of the panel at its top and foot.
    win_h: Option<f32>,
    free: [f32; 2],
}

impl Frame {
    fn of(data: &SurfaceData) -> Frame {
        let (sheet, width) = (data.level == Level::Sheet, data.width.unwrap_or(WIDTH));
        let (side, free) = if sheet { (SHEET_SIDE, [data.top, SHEET_FOOT]) } else { (SIDE, [data.top + MARGIN, MARGIN]) };
        Frame { w: data.window.map_or(width, |(w, _)| width.min(w - 2.0 * side)), win_h: data.window.map(|(_, h)| h), free }
    }

    /// The panel's top in its window, `h` high.
    fn top(&self, h: f32) -> f32 {
        let [over, under] = self.free;
        self.win_h.map_or(over, |win| over + (win - over - under - h) / 2.0)
    }
}

fn room(ui: &Ui, data: &SurfaceData) -> Room {
    let frame = Frame::of(data);
    let [over, right, under, left] = PADDING;
    match data.level {
        Level::Dialog => Room {
            width: frame.w - left - right,
            taken: frame.free.iter().sum::<f32>() + over + under + 2.0 * LINE + GAPS.iter().sum::<f32>() + BUTTONS,
        },
        Level::Sheet => Room {
            width: frame.w - 2.0 * ui.spacing().s7,
            taken: frame.free.iter().sum::<f32>() + SHEET_TITLE + 2.0 * SHEET_BUTTONS + BUTTONS,
        },
    }
}

/// Whether `title` fits two lines `w` wide. A name without a space may be wider than a line, which then runs past it.
fn fits(title: &str, font: TextStyle, w: f32) -> bool {
    let (wide, high) = measure(title, &[], font, Some(w));
    wide <= w && high < 2.5 * LINE
}

/// `data`'s title, the name in it cut in its middle where the whole of it doesn't fit.
fn fitted(data: &SurfaceData, fits: impl Fn(&str) -> bool) -> String {
    let whole = data.title;
    match &data.name_in_title {
        Some(name) if !fits(whole) => {
            let (before, after) = (&whole[..name.start], &whole[name.end..]);
            let set = |name: &str| format!("{before}{name}{after}");
            set(&shorten_middle(&whole[name.clone()], |name| fits(&set(name))))
        }
        _ => whole.to_owned(),
    }
}

/// `title` with the break between its two lines put at the space that leaves them closest in length, so a file's name
/// isn't cut at a hyphen. As it is where it fits one line, or no space will do.
fn broken(title: &str, font: TextStyle, w: f32) -> String {
    let wide = |t: &str| measure(t, &[], font, None).0;
    if wide(title) <= w {
        return title.to_owned();
    }
    let breaks = title.match_indices(' ').map(|(i, _)| (&title[..i], &title[i + 1..]));
    let longer = breaks.map(|(first, second)| (wide(first).max(wide(second)), first, second));
    match longer.min_by(|a, b| a.0.total_cmp(&b.0)) {
        Some((longer, first, second)) if longer <= w => format!("{first}\n{second}"),
        _ => title.to_owned(),
    }
}

/// `data`'s title in large capitals, one line `w` wide at most, which shutters: a sheet's, cut at its end, or a dialog's that
/// has no mark, cut in its name.
fn large(ui: &Ui, data: &SurfaceData, w: f32) -> El {
    let i = usize::from(data.level != Level::Sheet);
    let font = fonts::title(LARGE[i], 0.022).lh(LARGE_LINE[i]);
    let wide = |t: &str| measure(&t.to_uppercase(), &[], font, None).0;
    let whole = data.title;
    let shown = fitted(data, |t| wide(t) <= w);
    let ink = ui.text(Role::Title, "").ink();
    let words = text(shown.clone()).font(font).color(ink).text_case(TextCase::Uppercase).truncate();
    let key = format!("{}-title", data.key);
    let shutters = shutter::letters(ui, &format!("{key}\u{0}shutter"), When::Modal, words, LARGE[i], wide(&shown));
    let shutters = shutters.key(key);
    if wide(whole) <= w { shutters } else { shutters.help(whole.to_owned()) }
}

/// `data`'s title `w` wide, in two lines at most.
fn title(ui: &Ui, data: &SurfaceData, w: f32) -> El {
    if data.kind.is_none() {
        return large(ui, data, w);
    }
    let font = ui.text(Role::Title, "").line(LINE).font();
    let (whole, shown) = (data.title, fitted(data, |t| fits(t, font, w)));
    let text = ui.text(Role::Title, &broken(&shown, font, w)).cut(Cut::Wrap).room(w).line(LINE).build();
    let text = text.key(format!("{}-title", data.key));
    if shown == whole { text } else { text.help(whole.to_owned()) }
}

fn draw(ui: &Ui, data: &SurfaceData, parts: SurfaceParts, wiring: &SurfaceWiring, pal: &Rc<Palette>) -> Vec<El> {
    let frame = Frame::of(data);
    let key = data.key;
    let c = &pal.modal;
    let leaves = !data.gone.rests();
    shutter::under_a_modal(ui, leaves);
    // As last laid out: a closing panel is cut from outside it.
    let height = ui.local::<Rc<Cell<f32>>>(&format!("{key}\u{0}surface")).borrow().clone();
    let laid = height.clone();
    let (sheet, trashes) = (data.level == Level::Sheet, data.kind == Some(ModalKind::Destructive));
    let (w, window, free, h) = (frame.w, data.window, frame.free, height.clone());
    let mut opening = opening::of(ui, &Modal { key, panel: &panel_key(data), pal, sheet, w, window, free, h, gone: &data.gone });
    let was_laid_out = opening.as_ref().map(Opening::laid_out);
    let panel = col().w_full().shrink().min_h(0.0).fill(pal.skin.panel).on_layout_any(move |[_, _, _, h], tx| {
        laid.set(h);
        tx.live_only();
        if let Some(was_laid_out) = &was_laid_out {
            was_laid_out(h, tx);
        }
    });
    let whole = Some(0.0);
    let colors = pal.clone();
    let corners = canvas_with(move |size, _| corners(size, sheet, trashes, &colors)).pin(whole, whole, whole, whole).inert().a11y_hidden();
    let panel = panel.child(corners);
    let panel = if sheet { in_sheet(ui, data, parts, panel, frame.w) } else { in_dialog(ui, data, parts, wiring, panel, &frame, pal) };
    let mark = data.kind.zip(frame.win_h).map(|(kind, _)| {
        let (over, ink) = (frame.free, if trashes { c.mark_brick } else { c.mark });
        let (w, win_h) = (frame.w, frame.win_h);
        let top = move |h: f32| Frame { w, win_h, free: over }.top(h);
        let mark = canvas_with(move |[_, h], _| marked(kind, top(h), ink));
        let mark = mark.pin(whole, whole, whole, whole).inert().a11y_hidden();
        let mark = opening.as_ref().map_or(mark.clone(), |opening| opening.mark(mark));
        shutter::hollow(ui, &format!("{key}\u{0}mark"), When::Modal, mark, move |[_, h]| mark_shutters(kind, top(h)))
    });
    let shadow = Shadow { y: 6.0, blur: 18.0, color: pal.skin.shadow.alpha(pal.shares.shadow), ..Default::default() };
    let panel = wiring.panel(panel.children(mark.into_iter().flatten()));
    let panel = match &mut opening {
        Some(opening) => opening.panel(panel, shadow),
        None => panel.box_shadow(shadow),
    };

    let shade = opening.as_mut().and_then(|opening| opening.shade.take());
    let eaten = leaves.then(|| {
        let of = Frame { w: frame.w, win_h: frame.win_h, free: frame.free };
        Eaten::new(ui, &data.gone, move |[w, h], gone| holes([w, h], of.top(h), gone))
    });
    let (panel, shade, rims) = match eaten {
        None => (panel, shade, None),
        Some(eaten) => {
            let cut = |el: El| eaten.cut(el, PAST, |gone| 1.0 - smooth((gone - 0.8) / 0.2));
            let drawn = eaten.rims(pal).pin(whole, whole, whole, whole);
            // Only over the panel's place, and there at once: Rune fades in what a key or a press brings.
            let rims = el().pin(whole, whole, whole, whole).clip_rounded(0.0).child(drawn).inert().a11y_hidden();
            (cut(panel), shade.map(cut), Some(rims.transition(Transition::none()).instant_changes()))
        }
    };
    // What's anchored in it goes before the circles are far.
    wiring.shows(&data.gone.live(|gone| 1.0 - smooth(3.0 * gone)));
    let opens = opening.is_some();
    let (behind, front) = opening.map(|o| (o.behind, o.front)).unwrap_or_default();
    let place = col().w(frame.w).shrink().min_h(0.0).children(shade).children(behind).child(panel).children(rims).children(front);
    let place = match frame.win_h {
        Some(win_h) => place.max_h((win_h - frame.free.iter().sum::<f32>()).max(0.0)),
        None => place,
    };
    let [over, under] = frame.free;
    let whole = col()
        .key(format!("{key}-layer"))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .pt(over)
        .pb(under)
        .justify_center()
        .items_center()
        .child(place)
        .transition(if opens { Transition::none() } else { comes(leaves) });
    vec![if opens { whole.mount_whole() } else { whole }]
}

/// The key the wiring gives the panel.
fn panel_key(data: &SurfaceData) -> String {
    format!("{}-{}", data.key, if data.level == Level::Sheet { "sheet" } else { "dialog" })
}

/// It comes as the parent's does, and once it `leaves` is dropped with no more of a fade: Rune fades whatever has an
/// entrance, so the two can't be said at once.
fn comes(leaves: bool) -> Transition {
    if leaves { Transition::none() } else { Transition::opacity() }
}

fn in_dialog(ui: &Ui, data: &SurfaceData, parts: SurfaceParts, wiring: &SurfaceWiring, panel: El, frame: &Frame, pal: &Rc<Palette>) -> El {
    let [over, right, under, left] = PADDING;
    let [hit, _, beside] = CLOSE;
    let beside = if data.closes { beside } else { 0.0 };
    let out = -(hit - CLOSE[1]) / 2.0;
    let close = wiring.close(|flags| cross(ui, flags, pal)).map(|x| x.pin(None, Some(4.0 + out), Some(out), None));
    let title = title(ui, data, frame.w - left - right - beside);
    let head = row().key("header").w_full().pr(beside).child(col().grow(1.0).min_w(0.0).child(title)).children(close);
    let [to_body, to_buttons] = GAPS;
    panel
        .pt(over)
        .pr(right)
        .pb(under)
        .pl(left)
        .child(head)
        .child(el().h(to_body))
        .child(parts.body)
        .child(el().h(to_buttons))
        .child(parts.buttons)
}

fn in_sheet(ui: &Ui, data: &SurfaceData, parts: SurfaceParts, panel: El, w: f32) -> El {
    let s7 = ui.spacing().s7;
    let head = row().key("header").w_full().h(SHEET_TITLE).px(s7).center_y().child(large(ui, data, w - 2.0 * s7));
    panel.child(head).child(parts.body).child(col().w_full().px(s7).py(SHEET_BUTTONS).child(parts.buttons))
}

/// The ×: bare at rest, and as any other control under the pointer and with the keyboard's focus.
fn cross(ui: &Ui, flags: Flags, pal: &Rc<Palette>) -> El {
    let [hit, size, _] = CLOSE;
    let doing = Doing { hovered: flags.hovered, pressed: flags.pressed, focused: flags.focused, onto: SHADOW_SMALL, ..Default::default() };
    let motion = Motion::of(ui, "close", doing);
    let body = Body { edge: None, bare: true, out: SHADOW_SMALL, ..Body::pill(&Inks::of(ui, pal)) };
    let whole = Some(0.0);
    let glyph = icon(ui.icon(Icon::Close), size).color(pal.skin.ink).a11y_hidden();
    let moving = motion.borrow().carried(row().pin(whole, whole, whole, whole).center()).child(glyph).inert();
    el().size(hit, hit).radius(hit / 2.0).child(drawn(ui, &motion, move |m, size| body.draw(m.at, size)).paint_order(-1)).child(moving)
}

/// The slabs across a `w` by `h` panel's corners, and its thin edge over them. Both slabs' edges lie at one angle, the one
/// that takes the smaller across the foot; the larger is as large as a title needs behind it.
fn corners([w, h]: [f32; 2], sheet: bool, trashes: bool, pal: &Palette) -> Shape {
    let c = &pal.modal;
    let (wide, high, foot) = if sheet { (250.0, 84.0, 210.0) } else { (216.0, (0.72 * h).min(92.0), 200.0) };
    let rise = (0.3 * h).min(48.0);
    let slope = rise / foot;
    let along = ((wide * high * 0.52 + (wide - 34.0) * high) / slope).sqrt().min(w).min(h / slope);
    let slabs = Slabs { along, foot, slope };
    slabs.on(Shape::new(), [w, h], c.slab, if trashes { c.brick } else { c.slab }).stroke_with(
        [[0.5, 0.5], [w - 0.5, 0.5], [w - 0.5, h - 0.5], [0.5, h - 0.5]],
        true,
        1.0,
        LineCap::Butt,
        c.edge,
    )
}

/// A mark's shape: each contour's start, then its curves, a point they lean to and their end. In thousandths of
/// its size, from its start on the line it stands on. They're Inter Tight Black Italic's.
type Outline = [&'static [[f32; 2]]; 2];

#[rustfmt::skip]
const QUESTION: Outline = [
    &[
        [174.3, -227.5], [174.3, -227.5], [176.8, -244.1], [186.5, -302.7], [201.4, -337.6], [216.3, -372.6], [238.0, -393.6],
        [259.8, -414.6], [289.1, -431.6], [326.7, -454.1], [352.8, -474.9], [378.9, -495.6], [383.8, -525.4],
        [388.2, -552.2], [372.3, -568.6], [356.4, -585.0], [330.1, -585.0], [311.0, -585.0], [293.2, -576.2],
        [275.4, -567.4], [262.9, -551.8], [250.5, -536.1], [247.1, -515.6], [247.1, -515.6], [65.4, -515.6],
        [78.6, -593.8], [121.3, -642.6], [164.1, -691.4], [225.6, -714.4], [287.1, -737.3], [356.0, -737.3],
        [432.1, -737.3], [488.3, -715.1], [544.4, -692.9], [571.8, -648.4], [599.1, -604.0], [587.9, -537.1],
        [577.1, -472.2], [537.8, -430.9], [498.5, -389.6], [440.9, -359.4], [413.1, -344.2], [393.1, -328.4],
        [373.0, -312.5], [360.8, -292.5], [348.6, -272.5], [343.8, -244.1], [343.8, -244.1], [341.3, -227.5],
    ],
    &[
        [217.8, 11.7], [170.4, 11.7], [146.2, -14.4], [122.1, -40.5], [129.4, -85.4], [137.2, -130.4], [169.9, -156.5],
        [202.6, -182.6], [250.0, -182.6], [297.9, -182.6], [322.0, -156.5], [346.2, -130.4], [338.4, -85.4],
        [331.1, -40.5], [298.3, -14.4], [265.6, 11.7], [217.8, 11.7],
    ],
];
#[rustfmt::skip]
const EXCLAMATION: Outline = [
    &[
        [81.5, -227.5], [81.5, -227.5], [149.4, -727.5], [149.4, -727.5], [356.4, -727.5], [356.4, -727.5], [259.3, -227.5],
    ],
    &[
        [140.6, 11.7], [89.4, 11.7], [62.7, -18.3], [36.1, -48.3], [44.4, -98.1], [51.3, -138.7], [80.1, -160.6],
        [108.9, -182.6], [152.8, -182.6], [204.1, -182.6], [230.7, -152.6], [257.3, -122.6], [249.0, -72.8],
        [242.7, -32.7], [213.6, -10.5], [184.6, 11.7], [140.6, 11.7],
    ],
];

/// A mark's size, its turn, how far under the panel's top each stands, and how far left of its side it starts: the "?" hangs
/// further out, clear of the title.
const MARK: f32 = 150.0;
const TURN: f32 = 8.0 * std::f32::consts::PI / 180.0;
const STANDS: [f32; 2] = [49.0, 58.0];
const LEFT: [f32; 2] = [67.0, 38.0];
/// Its stripes: six, narrower than the game's, as it's one letter; and from where on it, to where.
const STRIPES: u32 = 6;
const NARROWER: f32 = 0.4;
const FROM: [f32; 2] = [48.0, 30.0];
const TO: f32 = 134.0;
/// The least it's drawn, of its size: in a window with less room over the panel there's none.
const LEAST: f32 = 0.55;

fn of_kind<T: Copy>(kind: ModalKind, of: [T; 2]) -> T {
    match kind {
        ModalKind::Question => of[0],
        ModalKind::Destructive => of[1],
    }
}

/// How large the mark of a panel `top` under its window's top is, of its size: smaller where there's less room over it.
fn mark_scale(top: f32) -> f32 {
    ((top - 6.0) / 66.0).clamp(0.0, 1.0)
}

/// What the shutter of that mark goes through.
fn mark_shutters(kind: ModalKind, top: f32) -> Place {
    let k = mark_scale(top);
    let (left, high) = (-of_kind(kind, LEFT), shutter::CAPITALS * MARK);
    Place {
        left: k * (left + of_kind(kind, FROM)),
        right: k * (left + TO),
        top: k * (of_kind(kind, STANDS) - high - 7.0),
        high: k * (high + 23.0),
        train: Train { stripes: STRIPES, unit: NARROWER * k * high },
        line: shutter::line(k * high),
    }
}

/// That mark, in the panel's points, filled: its outline is found in it as it's drawn ([`shutter::hollow`]).
fn marked(kind: ModalKind, top: f32, ink: Color) -> Shape {
    let k = mark_scale(top);
    if k < LEAST {
        return Shape::new();
    }
    let (outline, left, stands) = (of_kind(kind, [QUESTION, EXCLAMATION]), of_kind(kind, LEFT), of_kind(kind, STANDS));
    let (sin, cos) = TURN.sin_cos();
    let place = |[x, y]: [f32; 2]| {
        let (x, y) = (x * MARK / 1000.0, y * MARK / 1000.0);
        [k * (x * cos - y * sin - left), k * (x * sin + y * cos + stands)]
    };
    outline.iter().fold(Shape::new(), |shape, contour| {
        let start = Path::new().move_to(place(contour[0]));
        let path = contour[1..].as_chunks().0.iter().fold(start, |path, &[to, end]| path.quad_to(place(to), place(end)));
        shape.fill_path(&path.close(), ink)
    })
}

/// The dimming, in the look's own color ([`super::tokens::tokens`]).
fn scrim(ui: &Ui, data: &ScrimData) -> El {
    let scrim = el().fill(ui.tokens().c.scrim).transition(comes(!data.gone.rests()));
    if data.gone.rests() { scrim } else { scrim.live_opacity(&data.gone.live(|gone| 1.0 - smooth(gone))).instant_changes() }
}

/// How far past its box what's drawn of a panel may go, its mark and its shadow: over it, right, under it and left.
const PAST: [f32; 4] = [96.0, 36.0, 40.0, 87.0];

/// The two circles ([`eaten`]) in a `w` by `h` panel `top` under its window's top, `gone` this far. At the end they cover
/// all of it, its mark and its shadow.
fn holes([w, h]: [f32; 2], top: f32, gone: f32) -> [Hole; 2] {
    /// How far past the panel's top, right, foot and left it can be seen.
    const SEEN: [f32; 4] = [95.0, 20.0, 20.0, 87.0];
    let [above, right, under, left] = SEEN;
    let from = [-left, -top.clamp(0.0, above)];
    let size = [w + right - from[0], h + under - from[1]];
    eaten([w, h], from, size, gone)
}

#[cfg(test)]
mod tests {
    use super::super::circles::outside;
    use super::*;
    use kit::Level;

    fn data(title: &str, window: (f32, f32)) -> SurfaceData<'_> {
        SurfaceData {
            key: "t",
            level: Level::Dialog,
            kind: Some(ModalKind::Question),
            window: Some(window),
            top: 0.0,
            width: None,
            closes: true,
            title,
            name_in_title: None,
            gone: Default::default(),
        }
    }

    /// At the end nothing of a panel, its mark or its shadow is left, whatever its size: the last frame before Phantom
    /// drops it shows no corner of it.
    #[test]
    fn the_circles_eat_all_of_it() {
        for (w, h, top) in [(520.0, 131.0, 234.0), (520.0, 300.0, 10.0), (760.0, 528.0, 52.0), (440.0, 90.0, 115.0)] {
            let holes = holes([w, h], top, 1.0);
            for x in (-87..=(w as i32 + 20)).step_by(3) {
                for y in (-(top.min(95.0) as i32)..=(h as i32 + 20)).step_by(3) {
                    let (x, y) = (x as f32, y as f32);
                    assert!(holes.iter().any(|(c, r)| (x - c[0]).hypot(y - c[1]) <= *r), "{w}×{h}: {x},{y} is left of it");
                }
            }
        }
    }

    /// Each rim is drawn only where the other circle hasn't eaten.
    #[test]
    fn a_rim_stops_at_the_other_circle() {
        for gone in [0.2, 0.4, 0.5, 0.6, 0.7, 0.8] {
            let holes = holes([520.0, 131.0], 234.0, gone);
            for (i, (at, r)) in holes.into_iter().enumerate() {
                let (other, of) = holes[1 - i];
                let inside = |a: f32| (at[0] + r * a.cos() - other[0]).hypot(at[1] + r * a.sin() - other[1]) < of - 0.01;
                let Some([from, to]) = outside(at, r, holes[1 - i]) else {
                    assert!((0..60).all(|n| inside(n as f32 * 0.1)), "{gone}: some of it shows");
                    continue;
                };
                assert!((0..=60).all(|n| !inside(from + (to - from) * n as f32 / 60.0)), "{gone}: some of it is in the other");
                // None where it's all drawn, the circles being apart.
                let rest = std::f32::consts::TAU - (to - from);
                assert!(rest < 0.01 || (1..60).all(|n| inside(to + rest * n as f32 / 60.0)), "{gone}: some of it is missing");
            }
        }
    }

    /// A name as long as a file's may be, without a space to break at, stays in its two lines.
    #[test]
    fn a_long_name_is_cut_to_two_lines() {
        let ui = crate::style::Look::phantom(true).ui;
        let font = ui.text(Role::Title, "").line(LINE).font();
        let whole = format!("{} is already in Clash", "The.Long.Way.Home.".repeat(12));
        let name = 0..whole.len() - " is already in Clash".len();
        let data = SurfaceData { name_in_title: Some(name), ..data(&whole, (640.0, 320.0)) };
        let shown = fitted(&data, |t| fits(t, font, 449.0));
        assert!(shown.contains('…') && shown.ends_with(" is already in Clash") && fits(&shown, font, 449.0), "{shown}");
    }

    #[test]
    fn a_title_breaks_at_a_space_not_in_a_name() {
        let ui = crate::style::Look::phantom(true).ui;
        let font = ui.text(Role::Title, "").line(LINE).font();
        let title = "ubuntu-24.04.3-desktop-amd64.iso is already in Clash";
        let [first, second] = broken(title, font, 300.0).split('\n').map(str::to_owned).collect::<Vec<_>>().try_into().expect("two lines");
        assert!(first.starts_with("ubuntu-24.04.3-desktop-amd64.iso") && format!("{first} {second}") == title, "{first} / {second}");
    }

    #[test]
    fn a_dialog_has_room_for_a_list_in_the_smallest_window() {
        let room = room(&crate::style::Look::phantom(true).ui, &data("Move poster.jpg to", (640.0, 320.0)));
        assert!(320.0 - room.taken >= 110.0, "{} left for the body", 320.0 - room.taken);
    }
}
