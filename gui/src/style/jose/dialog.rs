//! Dialogs ([SPEC: Dialog](../../../../design/persona5/SPEC.md#dialog-1)): one of the shop's signs, hung on two cords from a
//! gold crescent. It's the menus' glass in a cream rim; a lemon sheet cuts through the rim on a slant and holds the question.
//! It swings as it's hung. While it's open the lemon sheets wave slowly and the stars bob, each at its own pace; no word
//! moves. Settings' sheets are the parent's.

use std::rc::Rc;

use rune::{Color, El, FillRule, LineCap, Path, Shape, TextStyle, Transition, canvas_with, col, el, row, text};
use rune_kit::{ControlSize, IconButton, IconButtonVariant};

use kit::{Level, Room, ScrimData, Surface, SurfaceData, SurfaceParts, SurfaceWiring, Ui, shorten_middle};

use super::backdrop::behind;
use super::button::rim;
use super::fonts::face;
use super::menu::{crescent, glass, shadow};
use super::palette::{CREAM, INK, LEMON_GLOW, SMOKE};
use super::shapes::{Outline, clipped, glow, inflate, noise, rounded, soft, star, wave};
use super::sway::swaying;

/// The sign's lemon sheets, the peach one behind, and the gold of its moon and stars.
const SHEET: u32 = 0xfbf25a;
const UNDER: u32 = 0xffc56b;
const GOLD: u32 = 0xffec1f;
const AMBER: u32 = 0xffd02e;
const PALE: u32 = 0xfff27a;

/// The widest the sign gets, and what stays free at each side of it (its sheet and stars reach there).
const WIDTH: f32 = 604.0;
const SIDE: f32 = 32.0;
const CORNER: f32 = 9.0;
const RIM: f32 = 5.0;
/// Its content's room from its sides.
const PAD: f32 = 28.0;
/// Where the words start, how far they lean (up to the right), and what they keep from the sign's right side: the ×.
const WORDS: f32 = 34.0;
const LEAN: f32 = 0.038;
const CLEAR: f32 = 134.0;
/// The moon and its cords, over the sign; a window with less room than this has them smaller.
const MOON: f32 = 150.0;
/// A row of buttons.
const BUTTONS: f32 = 30.0;
/// The × button's side, and how far in from the sign's top right corner.
const DISMISS: f32 = 20.0;
const DISMISS_AT: [f32; 2] = [20.0, 17.0];
/// How long it swings as it comes, and takes to leave.
const COMES: f32 = 0.9;
const CLOSES: f32 = 0.15;
const SCRIM: f32 = 0.45;

/// The Surface's slot: dialogs are the shop's, sheets the `parent`'s.
pub fn slot(parent: &Surface) -> Surface {
    let [draws, scrims, rooms] = [parent.clone(), parent.clone(), parent.clone()];
    Surface {
        draw: Rc::new(move |ui, data, parts, wiring| match data.level {
            Level::Dialog => dialog(ui, data, parts, wiring),
            Level::Sheet => {
                let drawn = (draws.draw)(ui, data, parts, wiring);
                // The style keeps what leaves, so a sheet fades out here.
                if data.gone > 0.0 { drawn.into_iter().map(|el| el.opacity(1.0 - data.gone)).collect() } else { drawn }
            }
        }),
        scrim: Rc::new(move |ui, data| match data.level {
            Level::Dialog => scrim(data),
            Level::Sheet => (scrims.scrim)(ui, data).opacity(1.0 - data.gone),
        }),
        room: Rc::new(move |ui, data| match data.level {
            Level::Dialog => room(data),
            Level::Sheet => (rooms.room)(ui, data),
        }),
        exit: Some(CLOSES),
    }
}

fn scrim(data: &ScrimData) -> El {
    el().fill(Color::srgb(SMOKE).alpha(SCRIM)).opacity(1.0 - data.gone).instant_changes()
}

/// How the sign is laid out in a window, before its body's height is known.
struct Frame {
    w: f32,
    title: Title,
    /// What stays free over and under it.
    margin: f32,
    /// Where the words start.
    top: f32,
    /// Between the sheet and the body, and between the body and the buttons; and under the buttons.
    gap: f32,
    foot: f32,
}

impl Frame {
    fn of(data: &SurfaceData) -> Frame {
        // Its first view may come before the window's size does.
        let (win_w, win_h) = data.window.unwrap_or((960.0, 600.0));
        let w = data.width.unwrap_or(WIDTH).min(win_w - 2.0 * SIDE);
        let low = win_h < 440.0;
        let title = Title::fit(data, w - CLEAR, low);
        let [margin, top, gap, foot] = if low { [20.0, 14.0, 10.0, 16.0] } else { [24.0, 26.0, 16.0, 28.0] };
        Frame { w, title, margin, top, gap, foot }
    }

    /// The lemon sheet's foot at its left end, under the words as they lean.
    fn sheet_foot(&self) -> f32 {
        let under = if self.margin < 24.0 { 8.0 } else { 13.0 };
        self.top + self.title.height() + under + LEAN * (WORDS + self.title.w / 2.0 + 12.0)
    }

    /// What the sheet takes of the sign's height.
    fn head(&self) -> f32 {
        self.sheet_foot() + 4.0
    }
}

fn room(data: &SurfaceData) -> Room {
    let f = Frame::of(data);
    Room { width: f.w - 2.0 * PAD, taken: 2.0 * f.margin + f.head() + 2.0 * f.gap + BUTTONS + f.foot }
}

/// The question as it's set: a name it starts with on a small line of its own over the rest in large letters, or else all of
/// it large. A name too long is cut in its middle.
struct Title {
    name: Option<String>,
    said: String,
    small: TextStyle,
    big: TextStyle,
    /// The room it has, and how wide and high the large words come out.
    w: f32,
    said_h: f32,
}

impl Title {
    fn fit(data: &SurfaceData, room: f32, low: bool) -> Title {
        /// The large words' sizes, their lines, and how many of those each may take.
        const SIZES: [(f32, f32, usize); 4] = [(29.0, 32.0, 2), (24.0, 27.0, 2), (20.0, 23.0, 3), (17.0, 20.0, 6)];
        /// The least of a name in the question before a smaller size is tried, in characters.
        const NAME: usize = 18;
        let small = face(if low { 14.0 } else { 16.5 }).lh(if low { 18.0 } else { 21.0 });
        let lines =
            |words: &str, font: TextStyle| (rune::text::measure(words, &[], font, Some(room)).1 / font.line_height).round() as usize;
        let leads = data.name_in_title.clone().filter(|at| at.start == 0 && at.end < data.title.len());
        let name = leads.as_ref().map(|at| {
            let fits = |t: &str| rune::text::advance(t, small) <= room;
            shorten_middle(&data.title[at.clone()], fits)
        });
        let whole = data.title[leads.as_ref().map_or(0, |at| at.end)..].trim_start();
        let inside = data.name_in_title.clone().filter(|_| leads.is_none()).map(|at| &data.title[at]);
        let mut set = (face(17.0), String::new());
        for (i, (size, line, most)) in SIZES.into_iter().enumerate().skip(usize::from(low)) {
            let font = face(size).lh(line);
            let last = i + 1 == SIZES.len();
            let said = match inside {
                Some(cut) if lines(whole, font) > most => {
                    let short = shorten_middle(cut, |t| lines(&whole.replacen(cut, t, 1), font) <= most);
                    if short.chars().count() < NAME.min(cut.chars().count()) && !last {
                        continue;
                    }
                    whole.replacen(cut, &short, 1)
                }
                _ => whole.to_owned(),
            };
            let fits = lines(&said, font) <= most;
            set = (font, said);
            if fits {
                break;
            }
        }
        let (big, said) = set;
        let (said_w, said_h) = rune::text::measure(&said, &[], big, Some(room));
        let name_w = name.as_ref().map_or(0.0, |name| rune::text::advance(name, small));
        let w = said_w.max(name_w).ceil();
        Title { name, said, small, big, w, said_h }
    }

    fn height(&self) -> f32 {
        self.said_h + self.name.as_ref().map_or(0.0, |_| self.small.line_height)
    }

    /// Its words, in black, leaning with the sheet's foot.
    fn draw(&self) -> El {
        let ink = Color::srgb(INK);
        let name = self.name.as_ref().map(|name| text(name.clone()).font(self.small).color(ink));
        let said = text(self.said.clone()).font(self.big).color(ink).wrap().w(self.w + 1.0);
        col().w(self.w + 1.0).children(name).child(said).rotate(-LEAN).instant_changes()
    }
}

/// What an open dialog keeps: when it opened.
#[derive(Default)]
struct Open {
    since: Option<f64>,
    landed: bool,
}

/// Eases out, past 1 and back.
fn snap(x: f32) -> f32 {
    let (x, over) = (x.clamp(0.0, 1.0) - 1.0, 1.9);
    1.0 + (over + 1.0) * x.powi(3) + over * x * x
}

/// How far in something is that starts `at` seconds after the sign does and takes `takes`.
fn pop(age: f32, at: f32, takes: f32) -> f32 {
    snap((age - at) / takes).max(0.0)
}

fn dialog(ui: &Ui, data: &SurfaceData, parts: SurfaceParts, wiring: &SurfaceWiring) -> Vec<El> {
    let key = data.key;
    let f = Rc::new(Frame::of(data));
    let still = ui.reduced_motion();
    let age = {
        let open = ui.local::<Open>(&format!("{key}\u{0}surface"));
        let mut open = open.borrow_mut();
        // The clock is read only until it has landed: after that no view is built for what moves.
        open.landed |= still;
        if open.landed {
            COMES
        } else {
            let now = ui.clock();
            let age = (now - *open.since.get_or_insert(now)) as f32;
            open.landed = age >= COMES;
            age.min(COMES)
        }
    };
    let k = ui.tokens();
    let close = wiring.close(|_| {
        IconButton::new(k.glyph.close).variant(IconButtonVariant::Ghost).control_size(ControlSize::Regular).build(k).size(DISMISS, DISMISS)
    });
    let title = f.title.draw().key(format!("{key}-title")).pin(Some(WORDS), Some(f.top), None, None);
    let w = f.w;
    let pane = glass(ui, 4100);
    let back = canvas_with(|[w, h], _| shadow(w, h)).blur(12.0);
    let sheets = {
        let f = f.clone();
        swaying(ui, || true, move |size, t, shape| sheets(&f, age, size, t, shape))
    };
    let stars = swaying(ui, || true, move |size, t, shape| foot_stars(age, size, t, shape));
    let body = col().w_full().shrink().min_h(0.0).px(PAD).child(parts.body);
    let sign = col()
        .w(w)
        .max_h(data.window.map_or(600.0, |(_, h)| h) - 2.0 * f.margin)
        .child(behind(back))
        .child(behind(pane))
        .child(behind(sheets))
        .child(el().w_full().h(f.head()))
        .child(el().h(f.gap))
        .child(body)
        .child(el().h(f.gap))
        .child(row().w_full().px(PAD).child(parts.buttons))
        .child(el().h(f.foot))
        .child(behind(stars).paint_order(1))
        .child(title)
        .children(close.map(|x| x.pin(None, Some(DISMISS_AT[1]), Some(DISMISS_AT[0]), None)));
    let moon = {
        let hung = swaying(ui, || true, move |size, t, shape| hung(age, size, t, shape));
        // It gives way first where the window is low.
        el().w(w).h(MOON).shrink().min_h(0.0).child(behind(hung))
    };
    // It swings on its moon as it's hung, and drops off it as it goes.
    let swing = if age < COMES { -0.09 * (-age * 6.5).exp() * (age * 14.0).cos() } else { 0.0 };
    let shown = (age / 0.1).clamp(0.001, 1.0) * (1.0 - data.gone).max(0.001);
    wiring.shows(shown);
    let whole = col()
        .max_h(data.window.map_or(600.0, |(_, h)| h) - 2.0 * f.margin)
        .child(moon)
        .child(wiring.panel(sign))
        .origin((w - 104.0) / w, 0.0)
        .rotate(swing + 0.05 * data.gone)
        .scale(0.92 + 0.08 * snap(age / 0.34))
        .offset(0.0, 26.0 * data.gone * data.gone)
        .opacity(shown)
        .pixel_snap(false)
        .instant_changes()
        .transition(Transition::none());
    let layer = el().key(format!("{key}-layer")).absolute(0.0, 0.0).w_full().h_full().center().child(whole);
    vec![layer]
}

/// The glow round the rim, outside it only: under the glass it would tint it.
fn halo(mut shape: Shape, frame: &[[f32; 2]]) -> Shape {
    for k in 1..=5 {
        let mut ring = inflate(frame, 2.0 * k as f32 - 1.0);
        ring.push(ring[0]);
        shape = shape.stroke(ring, 2.0, Color::srgb(LEMON_GLOW).alpha(0.22 * (1.0 - k as f32 / 6.0)));
    }
    shape
}

/// A sheet of four corners that never rest, its long edges in a slow wave that runs along them.
fn waving(corners: [[f32; 2]; 4], t: f64, seed: u32, far: f32) -> Outline {
    const BENDS: usize = 14;
    let left = corners[0][0].min(corners[3][0]);
    let [a, b, c, d] = std::array::from_fn(|i| {
        let q = seed + i as u32 * 3;
        let (speed, phase) = (0.8 + 0.6 * noise(q), noise(q + 1) * 6.0);
        let off = [wave(t, speed, phase) * 5.0, wave(t, speed * 0.8, phase * 1.7 + 1.57) * 3.5];
        let [x, y] = corners[i];
        [left + (x - left + off[0]) * far, y + off[1]]
    });
    let along = |from: [f32; 2], to: [f32; 2], phase: f32| {
        (0..=BENDS).map(move |i| {
            let u = i as f32 / BENDS as f32;
            // Still at the corners.
            let swell = wave(t, 1.25, phase - u * 7.0) * 3.2 * (u * std::f32::consts::PI).sin();
            [from[0] + (to[0] - from[0]) * u, from[1] + (to[1] - from[1]) * u + swell]
        })
    };
    let outline: Outline = along(a, b, noise(seed + 20) * 6.0).chain(along(c, d, noise(seed + 21) * 6.0)).collect();
    soft(&outline, 2.5)
}

/// The sign's two sheets and its rim, black wherever the lemon one is behind it.
fn sheets(f: &Frame, age: f32, [w, h]: [f32; 2], t: f64, mut shape: Shape) -> Shape {
    let far = super::shapes::ease(0.08, 0.34, age);
    let low = f.sheet_foot();
    let high = low - LEAN * (0.8 * w + 12.0);
    // Its right end: past the words, short of the ×.
    let right = (WORDS + f.title.w + 26.0).max(0.66 * w).min(w - 82.0);
    // As wide at its foot as the × beside it lets it lean out.
    let slant = |at: f32, past: f32| {
        let clear = w - DISMISS_AT[0] - DISMISS - past;
        let down = (DISMISS_AT[1] + DISMISS + 16.0) / (high + 16.0);
        at.min((clear - right) / down + right)
    };
    let foot = slant(right + 0.1 * w, 8.0).min(w - 10.0);
    let sheet = waving([[-24.0, 13.0], [right, -15.0], [foot, high], [-12.0, low]], t, 11, far);
    let under = waving(
        [[0.3 * w, 2.0], [right + 8.0, -7.0], [(foot + 0.06 * w).min(w - 8.0), high + 10.0], [0.32 * w, high + 14.0]],
        t + 2.0,
        53,
        far,
    );
    let frame = rounded(w, h, CORNER);
    shape = halo(shape, &frame);
    if far > 0.01 {
        shape = glow(shape, &sheet, 7.0, Color::srgb(LEMON_GLOW), 0.3);
        shape = shape.fill(under, Color::srgb(UNDER)).fill(sheet.clone(), Color::srgb(SHEET));
    }
    let ring = Path::new().polygon(frame.clone()).polygon(inflate(&frame, -RIM));
    shape = shape.fill_path_with(&ring, FillRule::EvenOdd, Color::srgb(CREAM));
    if far > 0.01 {
        for piece in rim(&inflate(&frame, -RIM / 2.0), RIM) {
            let inked = clipped(&sheet, &inflate(&piece, 0.35));
            if inked.len() >= 3 {
                shape = shape.fill(inked, Color::srgb(INK));
            }
        }
    }
    shape
}

/// Where a star of its own `seed` has drifted to at `t` seconds, `reach` points round its place, and how it's turned.
fn bob(t: f64, seed: u32, reach: f32) -> ([f32; 2], f32) {
    let (speed, phase) = (1.0 + 0.8 * noise(seed), noise(seed + 1) * 6.0);
    let at = [wave(t, speed * 0.62, phase * 1.3 + 1.0) * reach * 0.7, wave(t, speed, phase) * reach];
    (at, wave(t, speed * 0.7, phase + 2.0) * 0.22)
}

/// A star `r` in radius with its glow.
fn gold_star(shape: Shape, at: [f32; 2], r: f32, turn: f32, color: u32) -> Shape {
    if r < 0.6 {
        return shape;
    }
    let points = star(at, r, turn);
    glow(shape, &points, 3.0 + r * 0.35, Color::srgb(LEMON_GLOW), 0.5).fill(points, Color::srgb(color))
}

/// The stars heaped on the sign's foot corner, floating.
fn foot_stars(age: f32, [w, h]: [f32; 2], t: f64, shape: Shape) -> Shape {
    let stars = [([1.0, -4.0], 23.0, 0.25, GOLD, 5.0), ([-40.0, 9.0], 13.0, -0.3, PALE, 4.5), ([17.0, -48.0], 11.0, 0.6, AMBER, 5.5)];
    stars.into_iter().zip(0..).fold(shape, |shape, (([x, y], r, turn, color, reach), i)| {
        let ([dx, dy], lean) = bob(t, 201 + i * 7, reach);
        gold_star(shape, [w + x + dx, h + y + dy], r * pop(age, 0.2 + 0.06 * i as f32, 0.36), turn + lean, color)
    })
}

/// The moon over a sign `w` wide, in the `room` the window leaves over it, its two cords down to the sign, and the stars
/// about it.
fn hung(age: f32, [w, room]: [f32; 2], t: f64, mut shape: Shape) -> Shape {
    // Full size with all its room, smaller with less, and gone where it would be a crumb.
    let k = (room / MOON).min(1.0);
    let grown = pop(age, 0.05, 0.36);
    let (mx, my) = (w - 104.0, room - 88.0 * k);
    let moon = k >= 0.34;
    let gold = Color::srgb(GOLD);
    // Each cord ends in a star on the rim, which bobs with it.
    let nails = [(-40.0, 46.0, w - 182.0), (36.0, 49.0, w - 26.0)];
    for ((from_x, from_y, to), i) in nails.into_iter().zip(0..) {
        let ([dx, dy], lean) = bob(t, 61 + i * 11, 2.6);
        let nail = [to + dx, room + 5.0 + dy];
        if moon {
            let from = [mx + from_x * k, my + from_y * k];
            shape = shape.line(from, nail, 1.6, LineCap::Round, Color::srgb(CREAM).alpha(grown.min(1.0)));
        }
        shape = gold_star(shape, nail, 8.5 * grown, lean * 1.5, AMBER);
    }
    if !moon {
        return shape;
    }
    let turn = -1.2 + wave(t, 0.5, 0.0) * 0.03;
    let r = 62.0 * k * grown;
    if r > 0.6 {
        for out in [7.0, 4.5, 2.0] {
            shape = shape.fill_path(&crescent([mx, my], r, turn, out), Color::srgb(LEMON_GLOW).alpha(0.17));
        }
        shape = shape.fill_path(&crescent([mx, my], r, turn, 0.0), gold);
    }
    let stars = [([12.0, -12.0], 15.0, 0.2, AMBER, 4.0), ([-92.0, 18.0], 9.0, -0.2, PALE, 5.5), ([66.0, -30.0], 6.5, 0.4, PALE, 5.0)];
    for (([x, y], size, turned, color, reach), i) in stars.into_iter().zip(0..) {
        let ([dx, dy], lean) = bob(t, 131 + i * 13, reach);
        let at = [mx + x * k + dx, my + y * k + dy];
        shape = gold_star(shape, at, size * k * pop(age, 0.18 + 0.04 * i as f32, 0.36), turned + lean, color);
    }
    shape
}
