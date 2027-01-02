//! Dialogs ([SPEC: Dialog](../../../../design/persona5/SPEC.md#dialog-1)): one of the shop's signs, hung on two cords from a
//! gold crescent. It's the menus' glass in a cream rim; a lemon sheet cuts through the rim on a slant and holds the question.
//! It swings as it's hung. While it's open the lemon sheets wave slowly and the stars bob, each at its own pace; no word
//! moves. A sheet of Settings is the same sign, as wide as its rows ask, its title on one line and without a ×.

use std::rc::Rc;

use rune::{Color, El, FillRule, LineCap, Live, Path, Shape, TextStyle, Transition, canvas_with, col, el, icon, row, text};

use kit::{Level, Room, Surface, SurfaceData, SurfaceParts, SurfaceWiring, Ui, shorten_middle};

use super::backdrop::behind;
use super::button::rim;
use super::floats::{Pose, comes};
use super::fonts::face;
use super::menu::{crescent, glass, shadow};
use super::palette::{CREAM, INK, LEMON_GLOW, SMOKE};
use super::shapes::{Outline, clipped, flat, glow, inflate, noise, rounded, soft, star, wave};
use super::stars::{MOON as MOONLIT, bob, foot, gold_star, over, pop, snap};
use super::sway::swaying;

/// The sign's lemon sheets, the peach one behind, and the moon's.
const SHEET: u32 = 0xfbf25a;
const UNDER: u32 = 0xffc56b;

/// The widest a dialog's sign gets.
const WIDTH: f32 = 604.0;
/// What stays free at each side of a dialog's sign, where its lemon sheet and stars reach, and its content's room from its sides; and a
/// Settings sheet's, a page of rows, which its narrow window leaves less.
const DIALOG: [f32; 2] = [32.0, 28.0];
const PAGE: [f32; 2] = [24.0, 20.0];
const CORNER: f32 = 9.0;
const RIM: f32 = 5.0;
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
/// How big its glyph is.
const CROSS: f32 = 14.0;
/// How long it swings as it comes, and takes to leave.
const COMES: f32 = 0.9;
const CLOSES: f32 = 0.15;
const DIM: f32 = 0.45;

/// The Surface's slot: a dialog and a sheet of Settings are one window.
pub fn slot() -> Surface {
    Surface {
        draw: Rc::new(sign),
        scrim: Rc::new(|_, data| {
            el().fill(Color::srgb(SMOKE).alpha(DIM)).live_opacity(&data.gone.live(|gone| 1.0 - gone)).instant_changes()
        }),
        room: Rc::new(|_, data| room(data)),
        exit: Some(CLOSES),
    }
}

/// How the sign is laid out in a window, before its body's height is known.
struct Frame {
    w: f32,
    title: Title,
    /// What stays free at each side of it.
    side: f32,
    /// Its content's room from its sides.
    pad: f32,
    /// What stays free under it, and over it where its moon has no room: no less than the window's own title band.
    margin: f32,
    over: f32,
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
        let page = data.level == Level::Sheet;
        let [side, pad] = if page { PAGE } else { DIALOG };
        let w = data.width.unwrap_or(WIDTH).min(win_w - 2.0 * side);
        // A page's title only names it: the room is its rows'.
        let low = page || win_h < 440.0;
        let title = if page { Title::line(data.title, w - CLEAR) } else { Title::fit(data, w - CLEAR, low) };
        let [margin, top, gap, foot] = if low { [20.0, 14.0, 10.0, 16.0] } else { [24.0, 26.0, 10.0, 28.0] };
        Frame { w, title, side, pad, margin, over: margin.max(data.top), top, gap, foot }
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
    Room { width: f.w - 2.0 * f.pad, taken: f.over + f.margin + f.head() + 2.0 * f.gap + BUTTONS + f.foot }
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
    /// A page's: one line, smaller where it's long, and cut in its middle where that isn't enough.
    fn line(title: &str, room: f32) -> Title {
        let font = |size: f32| face(size).lh(size + 3.0);
        let big = [24.0, 20.0].map(font).into_iter().find(|font| rune::text::advance(title, *font) <= room).unwrap_or(font(17.0));
        let said = shorten_middle(title, |t| rune::text::advance(t, big) <= room);
        let w = rune::text::advance(&said, big).ceil();
        Title { name: None, said, small: big, big, w, said_h: big.line_height }
    }

    fn fit(data: &SurfaceData, room: f32, low: bool) -> Title {
        /// The large words' sizes, their lines, and how many of those each may take.
        const SIZES: [(f32, f32, usize); 4] = [(29.0, 32.0, 2), (24.0, 27.0, 2), (20.0, 23.0, 3), (17.0, 20.0, 6)];
        /// The least of a name in the question before a smaller size is tried, in characters.
        const NAME: usize = 18;
        let small = face(if low { 14.0 } else { 16.5 }).lh(if low { 18.0 } else { 21.0 });
        let lines =
            |words: &str, font: TextStyle| (rune::text::measure(words, &[], font, Some(room)).1 / font.line_height).round() as usize;
        // "x.mkv / of Album is already in Films" would read as two things.
        let leads =
            data.name_in_title.clone().filter(|at| at.start == 0 && at.end < data.title.len() && !data.title[at.end..].starts_with(" of "));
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
                // The larger sizes hold a whole name or none: a smaller one is better than a cut name.
                Some(_) if lines(whole, font) > most && i < 2 => continue,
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

fn sign(ui: &Ui, data: &SurfaceData, parts: SurfaceParts, wiring: &SurfaceWiring) -> Vec<El> {
    let key = data.key;
    let f = Rc::new(Frame::of(data));
    let coming = comes(ui, &format!("{key}\u{0}surface"), COMES, opening);
    let k = ui.tokens();
    let close = wiring.close(|_| {
        let cross = icon(k.glyph.close, CROSS).color(k.c.text_base);
        el().size(DISMISS, DISMISS).radius(k.radius.sm).center().hover(k.c.hover).focus_ring(2.0, 1.0, k.c.border_focus).child(cross)
    });
    let title = f.title.draw().key(format!("{key}-title")).pin(Some(WORDS), Some(f.top), None, None);
    let w = f.w;
    let pane = glass(ui, 4100);
    let back = canvas_with(|[w, h], _| shadow(w, h)).blur(12.0);
    let sheets = {
        let (f, way) = (f.clone(), coming.clone());
        swaying(ui, || true, move |size, t, shape| sheets(&f, way.borrow().secs, size, t, shape))
    };
    let way = coming.clone();
    let stars = swaying(
        ui,
        || true,
        move |size, t, shape| {
            let age = way.borrow().secs;
            foot(age, size, t, nails(age, size[0], t, shape))
        },
    );
    let body = col().w_full().shrink().min_h(0.0).px((f.pad - parts.body_pad).max(0.0)).child(parts.body);
    let high = data.window.map_or(600.0, |(_, h)| h) - 2.0 * f.margin;
    let sign = col()
        .w(w)
        .max_h(high - (f.over - f.margin))
        .child(behind(back))
        .child(behind(pane))
        .child(behind(sheets))
        // Before the choices, as it's read.
        .children(close.map(|x| x.pin(None, Some(DISMISS_AT[1]), Some(DISMISS_AT[0]), None)))
        .child(el().w_full().h(f.head()))
        .child(el().h(f.gap))
        .child(body)
        .child(el().h(f.gap))
        .child(row().w_full().px(f.pad).child(parts.buttons))
        .child(el().h(f.foot))
        .child(behind(stars).paint_order(1))
        .child(title);
    let moon = {
        let way = coming.clone();
        let hung = swaying(ui, || true, move |size, t, shape| hung(way.borrow().secs, size, t, shape));
        // It gives way first where the window is low.
        el().w(w).h(MOON).shrink().min_h(f.over - f.margin).child(behind(hung))
    };
    // It swings on its moon as it's hung, and drops off it as it goes. On its way in it's moved as it's painted; one that's
    // closed before it has landed, or that holds a popup then, is built for each frame.
    let way = coming.borrow();
    let pose = way.pose();
    let on_its_way = way.secs < COMES && data.gone.rests() && !wiring.holds_popups();
    let shown = if on_its_way {
        way.shows.clone()
    } else {
        if way.secs < COMES {
            ui.clock();
        }
        data.gone.live(move |gone| pose.shows * (1.0 - gone).max(0.001))
    };
    wiring.shows(&shown);
    let whole = col()
        .max_h(high)
        .child(moon)
        .child(wiring.panel(sign))
        .origin((w - 104.0) / w, 0.0)
        .live_opacity(&shown)
        .pixel_snap(false)
        .instant_changes()
        .transition(Transition::none());
    let whole = if on_its_way {
        whole.live_scale(&way.grown).live_rotation(&way.turn)
    } else if data.gone.rests() {
        whole.scale(pose.grown).rotate(pose.turn)
    } else if wiring.holds_popups() {
        // A popup anchored in it goes along with no movement that's bound: the view is built for each frame.
        let gone = data.gone.get();
        whole.scale(pose.grown).rotate(pose.turn + 0.05 * gone).offset(0.0, 26.0 * gone * gone)
    } else {
        let drops = Live::new([0.0; 2]);
        let by = drops.clone();
        data.gone.follow(move |gone| {
            by.set([0.0, 26.0 * gone * gone]);
        });
        whole.scale(pose.grown).live_rotation(&data.gone.live(move |gone| pose.turn + 0.05 * gone)).live_offset(&drops)
    };
    let layer = el().key(format!("{key}-layer")).absolute(0.0, 0.0).w_full().h_full().center().child(whole);
    vec![layer]
}

/// How much of a sign shows `secs` into its hanging, its size and its swing.
fn opening(secs: f32) -> Pose {
    let swing = if secs < COMES { -0.09 * (-secs * 6.5).exp() * (secs * 14.0).cos() } else { 0.0 };
    Pose { shows: (secs / 0.1).clamp(0.001, 1.0), grown: 0.92 + 0.08 * snap(secs / 0.34), turn: swing }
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
    // Its corners wander 5 points: its left end stays 3 inside the window.
    let out = f.side - 8.0;
    let sheet = waving([[-out, 13.0], [right, -15.0], [foot, high], [-0.5 * out, low]], t, 11, far);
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
        shape = shape.fill_gradient(under, flat(Color::srgb(UNDER))).fill_gradient(sheet.clone(), flat(Color::srgb(SHEET)));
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

/// The sign's two nails, where its cords end: how far each cord starts from the moon's middle, where its nail is on a sign
/// `w` wide, and where the star on it has bobbed to and turned.
fn nail(i: u32, w: f32, t: f64) -> ([f32; 2], [f32; 2], f32) {
    let (from, at) = if i == 0 { ([-40.0, 46.0], w - 182.0) } else { ([36.0, 49.0], w - 26.0) };
    let ([dx, dy], lean) = bob(t, 61 + i * 11, 2.6);
    (from, [at + dx, 4.0 + dy], lean * 1.5)
}

/// The stars on the nails, each with a shadow that parts it from the lemon.
fn nails(age: f32, w: f32, t: f64, shape: Shape) -> Shape {
    (0..2).fold(shape, |shape, i| {
        let (_, [x, y], turn) = nail(i, w, t);
        let r = 9.0 * pop(age, 0.05, 0.36);
        let shape = if r < 0.6 { shape } else { shape.fill(star([x + 1.5, y + 2.0], r, turn), Color::srgb(INK).alpha(0.4)) };
        gold_star(shape, [x, y], r, turn, MOONLIT)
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
    let gold = Color::srgb(MOONLIT);
    for i in 0..2 {
        if moon {
            let ([x, y], [to_x, to_y], _) = nail(i, w, t);
            let from = [mx + x * k, my + y * k];
            shape = shape.line(from, [to_x, room + to_y], 1.6, LineCap::Round, Color::srgb(CREAM).alpha(grown.min(1.0)));
        }
    }
    if !moon {
        return shape;
    }
    let turn = -1.2 + wave(t, 0.5, 0.0) * 0.03;
    let r = 62.0 * k * grown;
    if r > 0.6 {
        // Grown further, its horns would meet and ring its mouth.
        for out in [3.0, 1.5] {
            shape = shape.fill_path(&crescent([mx, my], r, turn, out), Color::srgb(LEMON_GLOW).alpha(0.25));
        }
        shape = shape.fill_path(&crescent([mx, my], r, turn, 0.0), gold);
    }
    over(age, [mx, my], k, t, shape)
}
