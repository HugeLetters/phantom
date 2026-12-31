//! The Phantom Thieves' App icon pictures ([SPEC: App icon pictures](../../design/persona5/SPEC.md#app-icon-pictures)):
//! each a photo card, its off-white paper cut unevenly and turned a little, over a black shadow.
//! - **a pair** is one card while its row rests. Under the pointer, with the keyboard or chosen, it parts along the
//!   diagonal: its halves slide past each other, each with a white edge of its own along the cut;
//! - **the place for one more** is a card with no photo, the sheet showing through, and a plus in it that turns a
//!   quarter and grows while its row is pointed at or has the keyboard;
//! - **beside a setting** the light one and the dark one lean toward each other, each with a small tag, ☀ or ☾;
//! - **a color** ([SPEC: Color swatches](../../design/persona5/SPEC.md#color-swatches)) is a smaller card with
//!   the color flat in its window.
//!
//! A picture is cut out of its icon once, into pixels already turned ([`Cutting`]), and kept until the icon changes. So
//! a card is a shape and an image: a turned element would cost a layer each while the sheet scrolls.

use rune::{Color, ColorGamut, El, FillRule, Image, Live, Path, Pixels, Shape, canvas, el, icon};

use super::palette::Palette;
use super::shapes::{clip_convex, inflate, key_seed, moved, noise, turned};
use super::sprung::{Springs, sprung};
use kit::{Art, Glide, Icon, InAppearance, Moves, PictureData, Pictured, Spring, Swatch, Ui};

type Pts = Vec<[f32; 2]>;

/// A card's box at its size in a list, and the point it's turned about.
const CARD: f32 = 58.0;
const MID: [f32; 2] = [28.0, 27.5];
/// How far down and right its shadow falls.
const SHADOW: f32 = 3.2;
/// How far a picture goes on under the frame: more than the half pixel its image may be moved by to start on a whole one.
const UNDER_FRAME: f32 = 0.6;
/// How wide an icon's drawing is: a little more than the window, 38 high, and what's under the frame, so none of its
/// edges show.
const ART: f32 = 39.8;
/// Pixels a point: what a card has at the largest zoom, 200%, on a 2x display.
const FINE: f32 = 4.0;

/// How far each half slides along the cut, how far it then stands off it, and how wide its white edge is.
const SLIDE: f32 = 2.8;
const APART: f32 = 0.55;
const EDGE: f32 = 1.35;
/// A pair parts with a small bounce, and closes with none.
const PARTS: Spring = Spring { omega: 17.0, zeta: 0.62 };
const CLOSES: Spring = Spring { omega: 16.0, zeta: 1.0 };
/// By how far apart the whole card has gone and only the halves show.
const MEET: f32 = 0.12;

/// Beside a setting: how large a card is, how it leans in degrees (the light one's, the dark one's), how far apart
/// the two are, its box's height, and where its tag is and how large.
const SMALL: f32 = 0.92;
const LEANS: [f32; 2] = [10.0, -7.5];
/// How much more than the row's gap stands between the two, which the light one's box takes: they're 6 apart.
const APART_MORE: f32 = 2.0;
const SMALL_H: f32 = 54.0;
const TAG: [f32; 2] = [44.5, 44.0];
const TAG_K: f32 = 0.66;

/// The Picture's slot ([`kit::picture::Picture`]).
pub fn picture(pal: Palette, ui: &Ui, d: &PictureData) -> El {
    let small = |art: &Art, of: Option<InAppearance>| {
        let seed = key_seed(art.id);
        let dark = of.map(|of| of.dark);
        let angle = dark.map_or_else(|| lean(seed), |dark| LEANS[usize::from(dark)].to_radians());
        let card = Card::new(seed, SMALL, angle);
        let drawn = whole(pal, ui, d.key, &card, &[*art]);
        let width = if dark == Some(false) { CARD + APART_MORE } else { CARD };
        let tag = dark.map(|dark| tag(pal, ui, dark, seed));
        // The one icon and either of two are other cards, not one that changes.
        el().size(width, SMALL_H).child(at(drawn, 2.0, 1.0)).children(tag)
    };
    // In the middle of a row's place for it, a little past which it reaches.
    let placed = |card: El| match d.side {
        Some(side) => el().size(side, side).child(at(card, side / 2.0 - MID[0], side / 2.0 - MID[1])),
        None => card,
    };
    match &d.shows {
        Pictured::Color(swatch) => color(pal, ui, d, swatch),
        Pictured::Vacant => {
            let seed = key_seed(d.key);
            placed(vacant(pal, ui, d, &Card::new(seed, 1.0, lean(seed))))
        }
        Pictured::One(art, of) => match (d.side, of) {
            (None, of) => small(art, *of),
            (Some(_), None) => {
                let seed = key_seed(art.id);
                placed(whole(pal, ui, d.key, &Card::new(seed, 1.0, lean(seed)), &[*art]))
            }
            // Where it's edited: as beside a setting, but as large as its place has room for, and with no tag, as the
            // heading over it says which it is. Its paper starts where what's under it does.
            (Some(side), Some(of)) => {
                let card = Card::new(key_seed(art.id), side / CARD, LEANS[usize::from(of.dark)].to_radians());
                let left = card.paper.iter().fold(f32::MAX, |left, p| left.min(p[0]));
                el().size(side, side).child(at(whole(pal, ui, d.key, &card, &[*art]), -left, 0.0))
            }
        },
        Pictured::Pair { light, dark } => {
            let seed = key_seed(light.id) ^ key_seed(dark.id).rotate_left(7);
            placed(pair(pal, ui, d, &Card::new(seed, 1.0, lean(seed)), [*light, *dark]))
        }
    }
}

fn at(el: El, x: f32, y: f32) -> El {
    el.pin(Some(x), Some(y), None, None)
}

/// `drawing` over a card's whole box.
fn over(drawing: El, card: &Card) -> El {
    at(drawing.size(CARD * card.k, CARD * card.k), 0.0, 0.0).instant_changes().inert()
}

/// A card's lean in a list, in radians: 2 to 6.5 degrees, either way, always the same for an icon.
fn lean(seed: u32) -> f32 {
    let far = 2.0 + 4.5 * noise(seed.wrapping_mul(131).wrapping_add(1));
    if noise(seed.wrapping_mul(977).wrapping_add(5)) < 0.5 { -far.to_radians() } else { far.to_radians() }
}

/// How a card is cut: its paper, the window its picture shows in, and the cut a pair's parts along.
#[derive(Clone, PartialEq)]
struct Card {
    /// Its size against a list's.
    k: f32,
    angle: f32,
    paper: Pts,
    window: Pts,
    mid: [f32; 2],
    /// Along the cut, up and to the right.
    dir: [f32; 2],
}

impl Card {
    fn new(seed: u32, k: f32, angle: f32) -> Card {
        let r = |n: u32| noise(seed.wrapping_mul(131).wrapping_add(n));
        let mid = MID.map(|v| v * k);
        let placed = |pts: [[f32; 2]; 4]| turned(&pts.map(|[x, y]| [mid[0] + x * k, mid[1] + y * k]), angle, mid[0], mid[1]);
        // From the bottom left to the top right, a little steeper or flatter on each card.
        let cut = angle - (47.0 + 9.0 * (r(7) - 0.5)).to_radians();
        Card {
            k,
            angle,
            paper: placed([[-20.0 - r(3), -23.0], [21.0, -21.5 - r(4)], [19.5 + r(5), 22.5], [-21.0, 21.5 + r(6)]]),
            window: placed([[-17.0, -19.0], [17.5, -18.5], [17.0, 18.5], [-17.5, 19.0]]),
            mid,
            dir: [cut.cos(), cut.sin()],
        }
    }

    /// What lies on one side of the cut, from `from` to `to` points off it.
    fn beside(&self, dark: bool, from: f32, to: f32) -> Pts {
        const FAR: f32 = 200.0;
        let [x, y] = self.dir;
        let n = if dark { [-y, x] } else { [y, -x] };
        let p = |along: f32, off: f32| [self.mid[0] + x * along + n[0] * off, self.mid[1] + y * along + n[1] * off];
        vec![p(-FAR, from), p(FAR, from), p(FAR, to), p(-FAR, to)]
    }

    fn half(&self, pts: &[[f32; 2]], dark: bool) -> Pts {
        clip_convex(pts, &self.beside(dark, 0.0, 200.0))
    }

    /// Where a half is, `open` of the way apart.
    fn moved_by(&self, dark: bool, open: f32) -> [f32; 2] {
        let [x, y] = self.dir;
        let (along, off) = (SLIDE * open * self.k, APART * open * self.k);
        if dark { [-x * along - y * off, -y * along + x * off] } else { [x * along + y * off, y * along - x * off] }
    }

    /// The window and a little past it, which the frame covers: a picture fills this, so the frame's edge is what cuts it
    /// off, and none of it lies on the paper, whichever pixel its image starts on.
    fn behind(&self) -> Pts {
        inflate(&self.window, UNDER_FRAME * self.k)
    }

    /// Under the pictures: the shadow, and the black that shows where a picture is see-through, or isn't read yet.
    fn under(&self, pal: Palette) -> Shape {
        Shape::new().fill(self.shadow(&self.paper), pal.black).fill(self.behind(), pal.black)
    }

    /// Over the pictures: the paper round the window.
    fn over(&self, pal: Palette) -> Shape {
        framed(pal, &self.paper, &self.window, Shape::new())
    }

    fn shadow(&self, paper: &[[f32; 2]]) -> Pts {
        moved(paper, SHADOW * self.k, SHADOW * self.k)
    }

    /// The same of the two halves, `open` of the way apart.
    fn under_halves(&self, pal: Palette, open: f32, shape: Shape) -> Shape {
        let halves = |pts: Pts| {
            [false, true].map(|dark| {
                let [x, y] = self.moved_by(dark, open);
                moved(&self.half(&pts, dark), x, y)
            })
        };
        let shape = halves(self.paper.clone()).iter().fold(shape, |shape, half| shape.fill(self.shadow(half), pal.black));
        halves(self.behind()).into_iter().fold(shape, |shape, half| shape.fill(half, pal.black))
    }

    /// Each half's paper, its white edge along the cut with it.
    fn over_halves(&self, pal: Palette, open: f32, shape: Shape) -> Shape {
        [false, true].into_iter().fold(shape, |shape, dark| {
            let [x, y] = self.moved_by(dark, open);
            let window = clip_convex(&self.window, &self.beside(dark, EDGE * open.max(0.0) * self.k, 200.0));
            framed(pal, &moved(&self.half(&self.paper, dark), x, y), &moved(&window, x, y), shape)
        })
    }
}

/// `paper` with `window` cut out of it.
fn framed(pal: Palette, paper: &[[f32; 2]], window: &[[f32; 2]], shape: Shape) -> Shape {
    shape.fill_path_with(&Path::new().polygon(paper).polygon(window), FillRule::EvenOdd, pal.paper)
}
// ------------------------------------------------------------------ a color

/// A color's card against a list's: its window is about as big as Phantom's swatch.
const COLOR_K: f32 = 0.68;
/// How far one set by hand leans, in radians, the light one's to the right and the dark one's to the left, as the
/// icons over them do; its card leans a little over half of that.
const COLOR_LEAN: f32 = 0.16;
/// What takes the pointer: the card's paper.
pub const COLOR: [f32; 2] = [32.0, 34.0];
/// How far the picker stands off that: its box starts 31 points from the card's middle, past the pencil's tag, which
/// reaches 23, and the sheet's rim and shadow, which reach 9 past the box.
pub const PICKER_APART: f32 = 31.0 - COLOR[0] / 2.0;

/// A color's card: flat and whole in the window, in a thin black line that parts white from the paper. Under the
/// pointer it has the cyan and red copies, with the keyboard the cyan one, and while its picker is open its paper is
/// red, as a pressed button's. One set by hand has a pencil on a small tag at its corner.
fn color(pal: Palette, ui: &Ui, d: &PictureData, c: &Swatch) -> El {
    let ([w, h], c) = (COLOR, *c);
    let doing = (d.active || d.open, d.pressed || d.open, d.focused);
    el().size(w, h).child(sprung(ui, d.key, el().size(w, h), move |s| colored(pal, s, &c, doing))).no_focus_ring()
}

/// A color's card, which is lit, pressed and focused as it says.
fn colored(pal: Palette, s: &Springs, c: &Swatch, (lit, pressed, focused): (bool, bool, bool)) -> El {
    let ui = s.ui;
    let spring = |name, on: bool, spring: Spring| {
        let to = f32::from(u8::from(on));
        if ui.reduced_motion() { to } else { s.spring(name, to, spring) }
    };
    let hovered = spring("hovered", lit, if lit { PARTS } else { CLOSES }).max(0.0);
    let pressed = spring("pressed", pressed, CLOSES).clamp(0.0, 1.0);
    let focused = spring("focused", focused, PARTS).max(0.0) * (1.0 - hovered.min(1.0));
    let by_hand = spring("by hand", c.by_hand, PARTS).max(0.0);
    let (name, lean) = if c.dark { ("dark", -COLOR_LEAN) } else { ("light", COLOR_LEAN) };
    let card = Card::new(key_seed(name), COLOR_K, 0.6 * lean);
    let copy = |x: f32, y: f32| moved(&card.paper, x, y);
    let mut s = Shape::new();
    if focused > 0.01 {
        s = s.fill(copy(3.2 * focused, 3.2 * focused), pal.cyan);
    }
    if hovered > 0.01 {
        s = s.fill(copy(-2.6 * hovered, -2.0 * hovered), pal.cyan).fill(copy(2.6 * hovered, 2.4 * hovered), pal.primary);
    }
    let s = s
        .fill(card.paper.clone(), pal.paper.mix(pal.primary, pressed))
        .fill(card.window.clone(), pal.black)
        .fill(inflate(&card.window, -0.9), c.color);
    let pencil = (by_hand > 0.01).then(|| pencil(pal, ui, card.paper[2], by_hand));
    let drawn = el().size(CARD * COLOR_K, CARD * COLOR_K).child(over(canvas(s), &card)).children(pencil);
    let [w, h] = COLOR;
    el().size(w, h).child(at(drawn, w / 2.0 - card.mid[0], h / 2.0 - card.mid[1]))
}

/// The tag over a card's lower right `corner`, `come` of the way there: a pencil, on black.
fn pencil(pal: Palette, ui: &Ui, corner: [f32; 2], come: f32) -> El {
    const SIDE: f32 = 20.0;
    let seed = key_seed("pencil");
    let r = |n: u32| noise(seed.wrapping_mul(37).wrapping_add(n));
    let cut = [[-10.5 + r(1), -9.0 - r(2)], [11.0, -10.0 + 2.0 * r(3)], [9.5 + r(4), 9.0 + r(5)], [-11.0, 10.0 - 1.5 * r(6)]];
    let cut: Pts = cut.iter().map(|p| p.map(|v| SIDE / 2.0 + v * 0.54 * come)).collect();
    let face = Shape::new().fill(inflate(&cut, 1.1), pal.paper).fill(cut, pal.black);
    let glyph = icon(ui.icon(Icon::Rename), 9.0).color(pal.paper).opacity(come.min(1.0));
    let tag = el().size(SIDE, SIDE).center().child(at(canvas(face).size(SIDE, SIDE), 0.0, 0.0)).child(glyph);
    at(tag, corner[0] - SIDE / 2.0 + 0.6, corner[1] - SIDE / 2.0 - 3.4)
}

// ------------------------------------------------------------------ a pair's motion

/// A pair on its way apart or together.
#[derive(Clone)]
struct Parting {
    apart: bool,
    at_once: bool,
    dirs: [[f32; 2]; 2],
    glide: Glide,
    /// 0 whole, 1 apart, a little past it on the bounce.
    open: f32,
    /// Where the halves are, the light one's first, and how much of the whole card still shows.
    halves: [Live<[f32; 2]>; 2],
    whole: Live<f32>,
}

impl Default for Parting {
    fn default() -> Parting {
        Parting {
            apart: false,
            at_once: false,
            dirs: [[0.0; 2]; 2],
            glide: Glide::default(),
            open: 0.0,
            halves: [Live::new([0.0; 2]), Live::new([0.0; 2])],
            whole: Live::new(1.0),
        }
    }
}

impl Moves for Parting {
    fn step(&mut self, now: f64) -> bool {
        let to = f32::from(u8::from(self.apart));
        self.open =
            if self.at_once { self.glide.land(to, now) } else { self.glide.toward(to, if self.apart { PARTS } else { CLOSES }, now) }
                .max(0.0);
        for (half, [x, y]) in self.halves.iter().zip(self.dirs) {
            half.set([x * self.open, y * self.open]);
        }
        self.whole.set((1.0 - self.open / MEET).max(0.0));
        !self.glide.rests()
    }
}

/// A pair's card, whole or parted.
fn pair(pal: Palette, ui: &Ui, d: &PictureData, card: &Card, arts: [Art; 2]) -> El {
    let dirs = [false, true].map(|dark| card.moved_by(dark, 1.0));
    let (apart, at_once) = (d.active, ui.reduced_motion());
    let moving = ui.moves::<Parting>(d.key, |p| (p.apart, p.at_once, p.dirs) = (apart, at_once, dirs));
    let (on_its_way, open) = (moving.borrow().on_its_way(), moving.borrow().open);
    // At rest it's plain drawings. On its way it's drawn from its spring as it's painted, with no view built for it.
    if !on_its_way && open <= 0.0 {
        return whole(pal, ui, d.key, card, &arts);
    }
    let shape = |draw: fn(&Card, Palette, f32, Shape) -> Shape| {
        let drawing = if on_its_way {
            let (now, card) = (moving.clone(), card.clone());
            ui.canvas_on_clock(|_| f64::INFINITY, move |_, _, shape| draw(&card, pal, now.borrow().open, shape))
        } else {
            canvas(draw(card, pal, open, Shape::new()))
        };
        over(drawing, card)
    };
    let half = |dark: bool| {
        let i = usize::from(dark);
        let name = if dark { "dark" } else { "light" };
        let cut = cutting(ui, &format!("{}\u{0}{name}", d.key), card, &arts[i..=i], Some(dark));
        cut.map(|cut| if on_its_way { cut.live_offset(&moving.borrow().halves[i]) } else { offset(cut, dirs[i], open) }.key(name))
    };
    let joined = on_its_way.then(|| whole(pal, ui, d.key, card, &arts).live_opacity(&moving.borrow().whole).key("joined"));
    let side = CARD * card.k;
    el().size(side, side)
        .child(shape(Card::under_halves))
        .children(half(false))
        .children(half(true))
        .child(shape(Card::over_halves))
        .children(joined)
}

fn offset(cut: El, [x, y]: [f32; 2], open: f32) -> El {
    cut.offset(x * open, y * open)
}

/// A card in one piece, of one icon or of a pair's two.
fn whole(pal: Palette, ui: &Ui, key: &str, card: &Card, arts: &[Art]) -> El {
    let side = CARD * card.k;
    let picture = cutting(ui, key, card, arts, None);
    el().size(side, side).child(over(canvas(card.under(pal)), card)).children(picture).child(over(canvas(card.over(pal)), card))
}

// ------------------------------------------------------------------ the pictures

/// A picture cut out of its icon, or a pair's two, and the ones it's cut from next.
#[derive(Default)]
struct Cutting {
    cut: Option<Cut>,
    /// Being read or rendered. No other starts meanwhile, so a color being dragged doesn't pile them up.
    coming: Option<Vec<Picture>>,
}

struct Cut {
    /// The icons, by their signatures.
    of: Vec<(u64, u64)>,
    card: Card,
    drawn: Option<El>,
    /// Kept while it shows, so a pair's halves are cut from what the whole one was, with nothing rendered again.
    _from: Vec<Picture>,
}

/// What an icon's picture is cut from: its drawing, or a person's own image.
struct Picture {
    image: Image,
    /// A drawing's number, and what its pixels are in.
    drawing: Option<(u64, ColorGamut)>,
}

impl Picture {
    fn of(art: &Art) -> Option<Picture> {
        match art.drawing {
            Some(drawing) => Some(Picture { image: drawing.image(), drawing: Some((drawing.id(), drawing.gamut())) }),
            None => art.image.map(|image| Picture { image: image.clone(), drawing: None }),
        }
    }

    fn signature(&self) -> (u64, u64) {
        self.drawing.map_or_else(|| self.image.pixels().signature(), |(id, _)| (id, 0))
    }
}

/// The picture of `arts` in `card`, or only the half on one side of the cut. Cut once, and again only for another
/// icon: a build with nothing new makes no pixels. None until every icon is read; one in new colors is what it was until
/// they're rendered.
fn cutting(ui: &Ui, key: &str, card: &Card, arts: &[Art], half: Option<bool>) -> Option<El> {
    let of = arts.iter().map(|art| art.drawing.map(|d| (d.id(), 0)).or_else(|| art.image.map(|i| i.pixels().signature())));
    let of = of.collect::<Option<Vec<_>>>()?;
    let kept = ui.local::<Cutting>(&format!("{key}\u{0}cutting"));
    let mut kept = kept.borrow_mut();
    let is_new = |cut: &Option<Cut>| cut.as_ref().is_none_or(|cut| cut.of != of || cut.card != *card);
    if is_new(&kept.cut) {
        if kept.coming.is_none() {
            kept.coming = arts.iter().map(Picture::of).collect();
        }
        if let Some(from) = kept.coming.take_if(|coming| coming.iter().all(|picture| picture.image.is_ready())) {
            let sources: Option<Vec<_>> = from.iter().map(Source::read).collect();
            let drawn = sources.map(|sources| cut_out(card, &sources, half));
            kept.cut = Some(Cut { of: from.iter().map(Picture::signature).collect(), card: card.clone(), drawn, _from: from });
        }
        if is_new(&kept.cut) {
            // Drawn again until it is: a matter of milliseconds.
            ui.clock();
        }
    }
    kept.cut.as_ref().filter(|cut| cut.card == *card).and_then(|cut| cut.drawn.clone())
}
/// An icon's pixels, straight alpha.
struct Source {
    w: usize,
    h: usize,
    rgba: Vec<u8>,
    gamut: ColorGamut,
    added: bool,
}

impl Source {
    fn read(Picture { image, drawing }: &Picture) -> Option<Source> {
        // An icon drawn in Display P3 has its pixels set, not decoded.
        let pixels = image.pixels();
        let set = pixels.with_rgba(|w, h, rgba| (w, h, rgba.to_vec(), pixels.gamut()));
        let decoded = || image.with_mip(0, |w, h, mip| (w, h, straight(mip), image.gamut()));
        let (w, h, rgba, gamut) = set.or_else(decoded)?;
        (w > 0 && h > 0).then_some(Source {
            w: w as usize,
            h: h as usize,
            rgba,
            gamut: drawing.map_or(gamut, |(_, gamut)| gamut),
            added: drawing.is_none(),
        })
    }

    /// Points a pixel. A drawing fills the window, to a little past it; an image a person added is all inside it.
    fn scale(&self) -> f32 {
        let (w, h) = (self.w as f32, self.h as f32);
        if self.added { (34.0 / w).min(37.0 / h) } else { ART / w.max(h) }
    }

    /// Its colour `x`, `y` points from its middle, multiplied by its alpha; nothing outside it.
    fn at(&self, x: f32, y: f32, scale: f32) -> [f32; 4] {
        let (x, y) = (x / scale + self.w as f32 / 2.0 - 0.5, y / scale + self.h as f32 / 2.0 - 0.5);
        let mut sum = [0.0; 4];
        for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let (px, py) = (x.floor() + dx, y.floor() + dy);
            if px < 0.0 || py < 0.0 || px >= self.w as f32 || py >= self.h as f32 {
                continue;
            }
            let i = (py as usize * self.w + px as usize) * 4;
            let part = (1.0 - (x - px).abs()) * (1.0 - (y - py).abs()) * f32::from(self.rgba[i + 3]) / 255.0;
            for (c, sum) in sum[..3].iter_mut().enumerate() {
                *sum += part * f32::from(self.rgba[i + c]);
            }
            sum[3] += part;
        }
        sum
    }
}

/// A decoded image's pixels with straight alpha: it keeps them multiplied by it, in linear light. Nearly all are
/// opaque, or not there, and stay as they are.
fn straight(mip: &[u8]) -> Vec<u8> {
    let mut rgba = mip.to_vec();
    for px in rgba.as_chunks_mut::<4>().0 {
        let [color @ .., alpha] = px;
        if (1..255).contains(alpha) {
            let part = f32::from(*alpha) / 255.0;
            for c in color {
                let linear = rune::color::extended_srgb_decode(f32::from(*c) / 255.0) / part;
                *c = (rune::color::extended_srgb_encode(linear.min(1.0)) * 255.0).round() as u8;
            }
        }
    }
    rgba
}

/// How much of a pixel at `p` the convex `poly` covers.
fn covered(poly: &[[f32; 2]], p: [f32; 2]) -> f32 {
    // Clockwise on the screen, as every shape here: inside is to the right of each side.
    let sides = poly.iter().zip(poly.iter().cycle().skip(1)).map(|(a, b)| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        (dx * (p[1] - a[1]) - dy * (p[0] - a[0])) / dx.hypot(dy).max(1e-4)
    });
    (sides.fold(f32::INFINITY, f32::min) * FINE + 0.5).clamp(0.0, 1.0)
}

#[cfg(any(test, feature = "harness"))]
thread_local! {
    /// How many pictures were cut out.
    pub static CUTS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// `sources` cut to the card's window, to a little under its frame, and turned with it, as an image in the card's box.
fn cut_out(card: &Card, sources: &[Source], half: Option<bool>) -> El {
    #[cfg(any(test, feature = "harness"))]
    CUTS.with(|cuts| cuts.set(cuts.get() + 1));
    let window = half.map_or_else(|| card.behind(), |dark| card.half(&card.behind(), dark));
    let ends = |i: usize| window.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[i]), hi.max(p[i])));
    let ((x0, x1), (y0, y1)) = (ends(0), ends(1));
    let (x0, y0, x1, y1) = (x0.floor() - 1.0, y0.floor() - 1.0, x1.ceil() + 1.0, y1.ceil() + 1.0);
    let (w, h) = (((x1 - x0) * FINE) as u32, ((y1 - y0) * FINE) as u32);
    let (sin, cos) = card.angle.sin_cos();
    let scales: Vec<f32> = sources.iter().map(|s| s.scale() * card.k).collect();
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for i in 0..w * h {
        let p = [x0 + ((i % w) as f32 + 0.5) / FINE, y0 + ((i / w) as f32 + 0.5) / FINE];
        let covered = covered(&window, p);
        let mut color = [0.0; 4];
        if covered > 0.0 {
            let (x, y) = (p[0] - card.mid[0], p[1] - card.mid[1]);
            // Past the cut is a pair's dark one.
            let dark = card.dir[0] * y - card.dir[1] * x > 0.0;
            let which = usize::from(dark).min(sources.len() - 1);
            color = sources[which].at(x * cos + y * sin, y * cos - x * sin, scales[which]);
        }
        let [r, g, b, alpha] = color;
        rgba.extend([r, g, b].map(|c| (c / alpha.max(1e-4)).round() as u8));
        rgba.push((covered * alpha * 255.0).round() as u8);
    }
    let pixels = Pixels::new();
    pixels.set_gamut(w, h, rgba, sources[0].gamut);
    at(el().size(x1 - x0, y1 - y0).pixels(&pixels), x0, y0).instant_changes().inert()
}

// ------------------------------------------------------------------ the tags

/// A small chip's card over the picture's lower right corner: ☀ on paper, ☾ on black.
fn tag(pal: Palette, ui: &Ui, dark: bool, seed: u32) -> El {
    let r = |n: u32| noise(seed.wrapping_mul(37).wrapping_add(n));
    let cut = [[-10.5 + r(1), -9.0 - r(2)], [11.0, -10.0 + 2.0 * r(3)], [9.5 + r(4), 9.0 + r(5)], [-11.0, 10.0 - 1.5 * r(6)]];
    const SIDE: f32 = 24.0;
    let placed: Pts = turned(&cut, (r(9) - 0.5) * 0.24, 0.0, 0.0).into_iter().map(|p| p.map(|v| SIDE / 2.0 + v * TAG_K)).collect();
    let (page, ink): (Color, Color) = if dark { (pal.black, pal.paper) } else { (pal.paper, pal.black) };
    let shape = Shape::new()
        .fill(moved(&inflate(&placed, TAG_K), 2.6 * TAG_K, 2.6 * TAG_K), pal.black)
        .fill(inflate(&placed, 1.4 * TAG_K), pal.paper)
        .fill(placed, page);
    let glyph = icon(ui.icon(if dark { Icon::Dark } else { Icon::Light }), 10.5).color(ink);
    let face = canvas(shape).size(SIDE, SIDE);
    at(el().size(SIDE, SIDE).center().child(at(face, 0.0, 0.0)).child(glyph), TAG[0] - SIDE / 2.0, TAG[1] - SIDE / 2.0)
}

// ------------------------------------------------------------------ the place for one more

/// The icon set's plus (`thieves-plus`) as two bars, each convex, on its 24-point box: across, then down.
const PLUS: [[[f32; 2]; 4]; 2] =
    [[[2.43, 10.2], [21.71, 8.8], [21.55, 14.4], [2.31, 14.6]], [[10.78, 2.33], [15.17, 2.47], [13.82, 21.69], [8.24, 21.51]]];

/// The plus on its way to being pointed at, or back.
#[derive(Clone, Default)]
struct Inviting {
    active: bool,
    at_once: bool,
    glide: Glide,
    /// 0 at rest, 1 under the pointer or with the keyboard, a little past it on the bounce.
    open: f32,
}

impl Moves for Inviting {
    fn step(&mut self, now: f64) -> bool {
        let to = f32::from(u8::from(self.active));
        self.open =
            if self.at_once { self.glide.land(to, now) } else { self.glide.toward(to, if self.active { PARTS } else { CLOSES }, now) };
        !self.glide.rests()
    }
}

/// The card with no photo. Like a pair's, its motion is painted from its spring, with no view built for it.
fn vacant(pal: Palette, ui: &Ui, d: &PictureData, card: &Card) -> El {
    let (active, at_once) = (d.active, ui.reduced_motion());
    let moving = ui.moves::<Inviting>(d.key, |p| (p.active, p.at_once) = (active, at_once));
    let (on_its_way, open) = (moving.borrow().on_its_way(), moving.borrow().open);
    let drawing = if on_its_way {
        let (now, card) = (moving.clone(), card.clone());
        ui.canvas_on_clock(|_| f64::INFINITY, move |_, _, shape| empty(pal, &card, now.borrow().open, shape))
    } else {
        canvas(empty(pal, card, open, Shape::new()))
    };
    el().size(CARD, CARD).child(over(drawing, card))
}

/// The frame alone, the sheet and the frame's own shadow showing through it, and the plus, `open` of its quarter turn.
fn empty(pal: Palette, card: &Card, open: f32, shape: Shape) -> Shape {
    let through = clip_convex(&card.window, &moved(&card.window, SHADOW, SHADOW));
    let shape = shape.fill(card.shadow(&card.paper), pal.black).fill(card.paper.clone(), pal.paper).fill(card.window.clone(), pal.black);
    let shape = shape.fill(through, pal.surface);
    let k = (25.0 + 4.0 * open) / 24.0;
    let bars = PLUS.map(|bar| {
        let bar = bar.map(|[x, y]| [card.mid[0] + (x - 12.0) * k, card.mid[1] + (y - 12.0) * k]);
        turned(&inflate(&bar, 0.3), card.angle + std::f32::consts::FRAC_PI_2 * open, card.mid[0], card.mid[1])
    });
    // Its shadow falls down and right however it's turned.
    let shape = bars.iter().fold(shape, |shape, bar| shape.fill(moved(bar, 2.0, 2.0), pal.black));
    bars.into_iter().fold(shape, |shape, bar| shape.fill(bar, pal.paper))
}

#[cfg(test)]
mod tests {
    use super::super::shapes::inside;
    use super::*;

    fn cards() -> impl Iterator<Item = Card> {
        (0..400).map(|seed| Card::new(seed, 1.0, lean(seed)))
    }

    fn ends(pts: &[[f32; 2]], i: usize) -> (f32, f32) {
        pts.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[i]), hi.max(p[i])))
    }

    /// An image a person added is whole in its card's window, whatever its shape.
    #[test]
    fn an_added_image_lies_whole_in_the_window() {
        for (w, h) in [(256, 256), (256, 40), (40, 256), (256, 200)] {
            let source = Source { w, h, rgba: Vec::new(), gamut: rune::ColorGamut::Srgb, added: true };
            let (x, y) = (w as f32 * source.scale() / 2.0, h as f32 * source.scale() / 2.0);
            for card in cards() {
                let corners =
                    turned(&[[-x, -y], [x, -y], [x, y], [-x, y]].map(|[x, y]| [MID[0] + x, MID[1] + y]), card.angle, MID[0], MID[1]);
                assert!(corners.iter().all(|p| inside(&inflate(&card.window, 0.02), *p)), "{w} by {h}: {corners:?} in {:?}", card.window);
            }
        }
    }

    /// A picture goes on under its frame by more than its image may be moved to start on a whole pixel, on every side of the
    /// window, and never out from under the paper: whole, or a pair's half.
    #[test]
    fn a_picture_ends_under_its_frame() {
        // Half a pixel on a 1x screen at 100%.
        const MOVED: f32 = 0.5;
        for card in cards() {
            let behind = card.behind();
            assert!(inflate(&card.window, MOVED).iter().all(|p| inside(&behind, *p)), "{behind:?} round {:?}", card.window);
            assert!(inflate(&behind, MOVED).iter().all(|p| inside(&card.paper, *p)), "{behind:?} in {:?}", card.paper);
            for dark in [false, true] {
                // The cut has an edge of its own.
                let (half, paper) = (card.half(&behind, dark), card.half(&card.paper, dark));
                assert!(half.iter().all(|p| inside(&inflate(&paper, 0.02), *p)), "{half:?} in {paper:?}");
            }
        }
    }

    /// A card with its shadow, parted too, stays in its row and clear of the name beside it.
    #[test]
    fn a_card_stays_in_its_row_and_clear_of_its_name() {
        let side = kit::ROW_PIC;
        let row = side + 2.0 * kit::ROW_PAD;
        for card in cards() {
            for open in [0.0, 1.0, 1.1] {
                for dark in [false, true] {
                    let [x, y] = card.moved_by(dark, open);
                    let half = moved(&card.half(&card.paper, dark), x + side / 2.0 - MID[0], y + side / 2.0 - MID[1]);
                    let (across, down) = (ends(&half, 0), ends(&half, 1));
                    // The name starts 10 points past the picture's place.
                    assert!(across.0 > -kit::ROW_PAD - 3.0 && across.1 + SHADOW < side + 9.0, "across {across:?}");
                    let over = (row - side) / 2.0;
                    // Rows are 6 points apart.
                    assert!(down.0 > -over - 4.0 && down.1 + SHADOW < side + over + 4.0, "down {down:?}");
                }
            }
        }
    }

    /// A list's card stands clear of what points at its row from the left, whole or parted: the band's point and
    /// nearly all of a shard, whichever way each is cut.
    #[test]
    fn a_card_stands_clear_of_its_rows_shard_and_its_bands_point() {
        let area = |pts: &[[f32; 2]]| {
            let next = pts.iter().cycle().skip(1);
            pts.iter().zip(next).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f32>().abs() / 2.0
        };
        let (h, side) = (kit::ROW_PIC + 2.0 * kit::ROW_PAD, kit::ROW_PIC);
        for (i, card) in cards().enumerate() {
            for open in [0.0, 1.0, 1.1] {
                let [x, y] = card.moved_by(true, open);
                let at = [super::super::highlight::GRID_ROOM + side / 2.0 - MID[0] + x, h / 2.0 - MID[1] + y];
                let paper = moved(&card.half(&card.paper, true), at[0], at[1]);
                let shard = super::super::highlight::shard(h, i as u32);
                let under = clip_convex(&shard, &paper);
                let hidden = if under.len() < 3 { 0.0 } else { area(&under) / area(&shard) };
                assert!(hidden < 0.1, "card {i}, {open} open: {hidden} of {shard:?} under {paper:?}");
                let point = super::super::highlight::band(300.0, h, i as u32, super::super::highlight::Reach::within(0.0))[0];
                assert!(ends(&paper, 0).0 > point[0] + 8.0, "card {i}, {open} open: {point:?} by {paper:?}");
            }
        }
    }

    /// Apart, the halves don't meet: their edges stand off the cut on either side.
    #[test]
    fn parted_halves_stand_apart() {
        for card in cards() {
            let [light, dark] = [false, true].map(|dark| {
                let [x, y] = card.moved_by(dark, 1.0);
                moved(&card.half(&card.paper, dark), x, y)
            });
            assert!(clip_convex(&light, &dark).len() < 3, "{light:?} over {dark:?}");
        }
    }
}
