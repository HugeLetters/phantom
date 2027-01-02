//! The details pane's ground, and how the pane comes and goes (`design/persona3/SPEC.md`, Details pane). It opens with a wave in
//! Full Moon and a gust of small feathers in Dark Hour, which come from the left and reach out of the pane over the list, and
//! with the thin strip along its top, which shoots out from under the end of its title bar ([`super::way`]). It closes in its
//! place over the list, as two circles eat it away.
//!
//! The splash is eight drawings, fifteen a second, as the game's is; the title bar and the strip move on every frame. All
//! are drawn as they're painted, with no view built. The pane is laid out and takes presses from the first frame. It
//! shows behind the splash's front, all of it from 0.2 s on, and the list's rows show ahead of that ([`rows_kept`]). From
//! then on what's left of the splash is under the text.
//!
//! It's new each time: one seed for an opening, the same in all its layers and drawings ([`Field`]). How far the front has come
//! and when is always the same, and what the mockup placed by hand is moved, sized and bent within bounds.
//!
//! It plays each time the pane opens: not for another torrent in an open pane, not for a pane that's there as the
//! window opens, and not with Reduce Motion.
//!
//! What closes is a picture ([`Ui::with_exit`]), so a press goes to the row that shows, or is about to.
//!
//! Everything is opaque and in one color a layer, so shapes may overlap and are cut into triangles here, which costs much
//! less than having Rune cut their outline.

use std::cell::{Cell, RefCell};
use std::f32::consts::{PI, TAU};
use std::rc::Rc;

use rune::{BlendMode, Color, El, Shape, Transition, el};

use super::circles::{Eaten, Hole, farthest};
use super::palette::{Look, Palette};
use super::scenery::{AS_ONE, HIDDEN, Pace, filling};
use super::shades::Plunge;
use super::text::{EDGE, SLANT};
use super::tris::{self, Quill, Tris, chance, noise};
use super::way;
use kit::{Amount, Ui};

/// Drawings a second, how many have the pane's ground on its way, and how many there are.
const RATE: f64 = 15.0;
const FRONTS: usize = 3;
const DRAWINGS: usize = 8;
/// How long the whole of it takes, in seconds.
pub const OVER: f64 = DRAWINGS as f64 / RATE;
/// How long the pane takes to close, in seconds.
const CLOSES: f32 = 1.0 / 3.0;
/// How thick the strip is at the window's left side and at its right.
const THICK: [f32; 2] = [1.5, 6.0];
/// The pane the splash is drawn for (the mockup's); it's laid on one of another size by [`Field`].
const MOCK: [f32; 2] = [960.0, 206.0];
/// How far past its box what's drawn of it may go.
const PAST: f32 = 48.0;
/// How far down the pane's header goes.
const HEADER: f32 = 62.0;

/// That a window has been drawn, so a pane that comes now is one that opens.
const DRAWN: &str = "main\u{0}drawn";
const FOOT: &str = "main\u{0}foot";

/// What scrolls in the pane: its files, or what Info says.
const SCROLLS: [&str; 2] = ["files/viewport", "info"];

/// Where an element of this style was last laid out in the window, as it says itself.
#[derive(Clone, Default)]
struct Place(Rc<Cell<Option<[f32; 4]>>>);

impl Place {
    /// `el`, which tells this where it is.
    fn of(&self, el: El) -> El {
        let place = self.0.clone();
        el.on_layout_any_exact(move |at, tx| {
            place.set(Some(at));
            tx.live_only();
        })
    }
}

/// The rows of the list as last drawn with no pane, for the pane to come over.
#[derive(Default)]
struct Foot {
    /// The list's panel, and each row in it.
    list: Place,
    rows: Vec<(Place, El)>,
    /// A pane is in the view being built, or in the one last built; or one is leaving.
    comes: bool,
    there: bool,
    /// The pane's ground.
    pane: Place,
    /// How far what scrolls in a closing pane is scrolled ([`SCROLLS`]).
    scrolled: Rc<Cell<[[f32; 2]; 2]>>,
}

/// The main window was drawn, its pane, if it has one, included. Its rows are yet to be.
pub fn window_drawn(ui: &Ui) {
    *ui.local::<bool>(DRAWN).borrow_mut() = true;
    let foot = ui.local::<Foot>(FOOT);
    let mut foot = foot.borrow_mut();
    foot.rows.clear();
    foot.there = std::mem::take(&mut foot.comes);
}

/// `list`, the list's panel.
pub fn list_drawn(ui: &Ui, list: El) -> El {
    // An element of its own says it: the view may have the panel itself tell it something.
    list.child(ui.local::<Foot>(FOOT).borrow().list.of(filling(el()).inert().a11y_hidden()))
}

/// `row`, a table's keyed `key`, kept as it's drawn while there's no pane. As it's scrolled, the scenery is told.
pub fn row_kept(ui: &Ui, key: &str, row: El) -> El {
    let pace = Pace::of(ui);
    let foot = ui.local::<Foot>(FOOT);
    let mut foot = foot.borrow_mut();
    if !foot.there && !ui.reduced_motion() {
        let place = ui.local::<Place>(key).borrow().clone();
        // What's kept is a picture, which doesn't say where the row is.
        foot.rows.push((place.clone(), row.clone()));
        return row.on_layout_any_exact(move |at, tx| {
            place.0.set(Some(at));
            pace.moves(tx.clock());
            tx.live_only();
        });
    }
    row.on_layout_any_exact(move |_, tx| {
        pace.moves(tx.clock());
        tx.live_only();
    })
}

impl Foot {
    /// Its rows where they were, from the foot of what they're put in, which is where the list's was.
    fn placed(&self, margin: f32) -> Vec<El> {
        let Some([x, y, _, h]) = self.list.0.get() else { return Vec::new() };
        let (left, foot) = (x - margin, y + h);
        let placed = |(place, row): &(Place, El)| {
            let [x, top, w, h] = place.0.get()?;
            let place = el().pin(Some(x - left), None, None, Some(foot - top - h)).w(w).h(h);
            (top < foot && top + h > y).then(|| place.child(row.clone().w(w).h(h)))
        };
        self.rows.iter().filter_map(placed).collect()
    }
}

/// How far a pane is with opening.
#[derive(Default)]
struct Opening {
    known: bool,
    /// The list's rows it comes over.
    rows: Vec<El>,
    /// What its splash comes from, the same in all its layers and drawings.
    seed: u32,
    /// All of the pane is there, and nothing is over its text any more; and nothing is left of the splash.
    whole: Rc<Cell<bool>>,
    over: Rc<Cell<bool>>,
}

/// `el`, the details pane keyed `key`, on its ground, which goes from one side of the window to the other, and with the
/// splash as it opens. Once it's closed the window draws it on its way out.
pub fn pane(ui: &Ui, key: &str, el: El, pal: &Rc<Palette>) -> El {
    let laid = {
        let foot = ui.local::<Foot>(FOOT);
        let mut foot = foot.borrow_mut();
        foot.comes = true;
        foot.pane.clone()
    };
    let (whole, shown) = (el.clone(), Cell::new(Some(opening(ui, key, el, pal))));
    let (own, name, pal) = (ui.clone(), key.to_owned(), pal.clone());
    // Where it last was, and how far gone it was when it was closed: one opened as it left
    // still comes back by the window's count.
    let was = Cell::new(None);
    let drawn = ui.with_exit(&format!("{key}\u{0}closes"), CLOSES, move |gone| match shown.take() {
        Some(el) => vec![el],
        None => {
            let room = own.window_size();
            let now = gone.live(|gone| gone).get();
            let (at, from, then) = was.get().unwrap_or_else(|| (laid.0.get(), now, room));
            was.set(Some((at, from, then)));
            let first = now <= from;
            if first {
                // The next frame has another view, and from there all of it follows with none.
                gone.get();
            }
            // It stays at the window's foot, from side to side, as the window is resized.
            let [wider, taller] = then.zip(room).map_or([0.0; 2], |(then, now)| [now.0 - then.0, now.1 - then.1]);
            let at = at.map(|[x, y, w, h]| [x, y + taller, (w + wider).max(0.0), h]);
            let gone = gone.map(move |gone, _| ((gone - from) / (1.0 - from).max(1e-3)).clamp(0.0, 1.0));
            at.map(|at| closing(&own, &name, whole.clone(), &pal, (&gone, first), at)).into_iter().collect()
        }
    });
    drawn.into_iter().next().unwrap_or_else(rune::el)
}

fn opening(ui: &Ui, key: &str, el: El, pal: &Rc<Palette>) -> El {
    let drawn = *ui.local::<bool>(DRAWN).borrow();
    let opening = ui.local::<Opening>(&format!("{key}\u{0}plunge"));
    // Gone once the pane is on its way out, still drawn: no view is built for that.
    let open = Rc::downgrade(&opening);
    let mut opening = opening.borrow_mut();
    let opens = !std::mem::replace(&mut opening.known, true);
    if opens && drawn && !ui.reduced_motion() {
        way::opens(ui);
        opening.seed = tris::seed();
        opening.rows = ui.local::<Foot>(FOOT).borrow().placed(ui.spacing().margin);
    } else if opens || ui.reduced_motion() {
        way::is_there(ui);
        opening.whole.set(true);
        opening.over.set(true);
    }
    let way = way::of(ui);
    let (ground, strip) = grounded(ui, pal, pal.shares.pane);
    let laid = ui.local::<Foot>(FOOT).borrow().pane.clone();
    let ground = laid.of(ground);
    if opening.over.get() {
        return el.child(ground.child(strip));
    }
    let at = {
        let way = way.clone();
        move || way.borrow().since()
    };
    // The view is built once more, by reading its clock, when the layers over the text have nothing more to draw, and once
    // when it's all over.
    let tell = {
        let (at, ui, pace) = (at.clone(), ui.clone(), Pace::of(ui));
        let (whole, over) = (opening.whole.clone(), opening.over.clone());
        move || {
            if open.strong_count() == 0 {
                return;
            }
            pace.moves(ui.clocks()[0]);
            let k = drawing(at());
            let is_new = |done: &Cell<bool>, is: bool| is && !done.replace(true);
            if is_new(&whole, k.is_none_or(|k| k >= FRONTS)) | is_new(&over, k.is_none()) {
                ui.clock();
            }
        }
    };
    // `then` is drawn over it on every frame.
    let seed = opening.seed;
    let on_clock = |draw: fn(Shape, &Plunge, Look, usize, &Field) -> Shape, then: Option<fn(Shape, &way::Way) -> Shape>| {
        let (at, tell, pal, way) = (at.clone(), tell.clone(), pal.clone(), way.clone());
        // A drawing is worked out once, however many frames show it.
        let last = RefCell::new(None);
        let canvas = moving(ui, move |size, shape| {
            tell();
            let Some(k) = drawing(at()) else { return shape };
            let of = (k, size);
            let mut last = last.borrow_mut();
            let shape = match &*last {
                Some((drawn, shape)) if *drawn == of => Shape::clone(shape),
                _ => last.insert((of, draw(shape, &pal.plunge, pal.look, k, &Field::new(pal.look, size, seed)))).1.clone(),
            };
            then.map_or(shape.clone(), |then| then(shape, &way.borrow()))
        });
        filling(canvas)
    };
    // It's there at once: the splash is how it comes.
    let el = el.child(ground.child(on_clock(under, None)).child(strip)).mount_whole();
    if opening.whole.get() {
        opening.rows = Vec::new();
        return el;
    }
    // Each of these is a picture as large as the pane, on every frame: there are no more of them than it takes.
    // What's there of the pane: what's behind the front, and of the title bar, which the front doesn't wait for. The rest of it
    // is cleared.
    let there = || on_clock(behind, Some(titled));
    let pane = layer(ui, 1).clip_rounded(0.0).blend_mode(BlendMode::DstIn).child(there());
    let rows = layer(ui, 2).clip_rounded(0.0).children(opening.rows.clone());
    let rows = rows.child(there().blend_mode(BlendMode::DstOut)).blend_mode(BlendMode::DstOver);
    let way = way.clone();
    // The title bar is over the splash, so that's erased there: only as far down as a pane's header goes.
    let title = moving(ui, move |_, shape| titled(shape, &way.borrow())).pin(Some(0.0), Some(0.0), Some(0.0), None).h(HEADER);
    let title = title.instant_changes().transition(Transition::none()).blend_mode(BlendMode::DstOut);
    let art = layer(ui, 3).child(on_clock(over_text, None)).child(title).layer_opacity(AS_ONE);
    el.child(pane).child(rows).child(art).blend_mode(BlendMode::SrcAtop)
}

/// The pane's ground, this opaque, and the strip along its top.
fn grounded(ui: &Ui, pal: &Palette, opaque: f32) -> (El, El) {
    let (way, ink) = (way::of(ui), pal.plunge.strip);
    let strip = moving(ui, move |[w, _], shape| match way.borrow().strip(w) {
        Some(at) if at[1] > at[0] => shape.fill(strip_at(at, w), ink),
        _ => shape,
    });
    (layer(ui, -1).fill(pal.skin.panel.alpha(opaque)), filling(strip))
}

/// The pane as last shown, `gone` this far, at its place in the window; `first`: nothing of it is gone yet.
fn closing(ui: &Ui, key: &str, el: El, pal: &Rc<Palette>, (gone, first): (&Amount, bool), [x, y, w, h]: [f32; 4]) -> El {
    way::is_gone(ui, gone);
    // Its files' rows aren't the list's.
    let scrolled = {
        let foot = ui.local::<Foot>(FOOT);
        let mut foot = foot.borrow_mut();
        foot.there = true;
        foot.scrolled.clone()
    };
    let margin = ui.spacing().margin;
    // The rows are under it again, and would show through.
    let (ground, strip) = grounded(ui, pal, 1.0);
    let el = el.child(ground.child(strip)).pin(Some(margin), Some(0.0), None, None).w(w - 2.0 * margin).h(h);
    // Two elements: one that went from hidden to shown might be faded.
    let name = if first { "to leave" } else { "leaving" };
    let all =
        rune::el().key(format!("{key}\u{0}{name}")).absolute(x, y).w(w).h(h).transition(Transition::none()).mount_whole().instant_changes();
    if first {
        // The pane itself is still there in the first frame, and says how far it's scrolled.
        return all.child(el).layer_opacity(HIDDEN).on_mount_any(move |tx| {
            for (i, key) in SCROLLS.into_iter().enumerate() {
                let to = scrolled.clone();
                tx.read_scroll_offset_erased(key, move |_, at, tx| {
                    let mut all = to.get();
                    all[i] = at.map_or([0.0; 2], |at| at.offset);
                    to.set(all);
                    tx.live_only();
                });
            }
            tx.live_only();
        });
    }
    // The picture is a new element to Rune, which would show it from its top: it's told as this comes, before that's drawn.
    let tells = rune::el().key("scrolled").absolute(0.0, 0.0).size(0.0, 0.0).on_mount_any(move |tx| {
        for (key, [x, y]) in SCROLLS.into_iter().zip(scrolled.get()).filter(|(_, at)| *at != [0.0; 2]) {
            tx.scroll_to_instant(key, x, y);
        }
        tx.live_only();
    });
    let all = all.child(tells);
    let eaten = Eaten::new(ui, gone, holes);
    let cut = eaten.cut(filling(rune::el()).child(el), [PAST; 4], |_| 1.0);
    all.child(cut).child(filling(rune::el()).clip_rounded(0.0).child(filling(eaten.rims(pal))))
}

/// The two circles that eat a pane of `size`, `gone` this far: the mockup's, as much larger as this pane's furthest place is
/// from them.
fn holes(size: [f32; 2], gone: f32) -> [Hole; 2] {
    const AT: [[f32; 2]; 2] = [[250.0, 190.0], [740.0, 22.0]];
    const FROM_TO: [[f32; 2]; 2] = [[30.0, 400.0], [20.0, 440.0]];
    let at = AT.map(|at| [at[0] * size[0] / MOCK[0], at[1] * size[1] / MOCK[1]]);
    let unit = farthest(at, [0.0; 2], size) / farthest(AT, [0.0; 2], MOCK);
    let ease = |x: f32| x * x * (3.0 - 2.0 * x);
    let f = ease(gone * 0.55) / ease(0.55);
    std::array::from_fn(|i| (at[i], unit * (FROM_TO[i][0] + FROM_TO[i][1] * f)))
}

/// A layer of the pane, as wide as the window, taking no pointer.
fn layer(ui: &Ui, order: i16) -> El {
    let out = Some(-ui.spacing().margin);
    el().pin(out, Some(0.0), out, Some(0.0)).instant_changes().transition(Transition::none()).paint_order(order).inert().a11y_hidden()
}

/// Painted again on every frame something in the window is on its way ([`Ui::moves`]).
fn moving(ui: &Ui, draw: impl Fn([f32; 2], Shape) -> Shape + 'static) -> El {
    ui.canvas_on_clock(|_| f64::INFINITY, move |size, _, shape| draw(size, shape))
}

/// Which drawing is up `t` seconds in; `None` once it's over.
fn drawing(t: f64) -> Option<usize> {
    // A frame may fall a hair before the drawing it asked for is due.
    let k = (t * RATE + 1e-3).max(0.0) as usize;
    (k < DRAWINGS).then_some(k)
}

/// The strip from `from` to `to` in a pane `w` wide: flat on top, its foot slanting down to the right, its moving end cut.
fn strip_at([from, to]: [f32; 2], w: f32) -> Vec<[f32; 2]> {
    let foot = |x: f32| THICK[0] + (THICK[1] - THICK[0]) * x / w.max(1.0);
    let end = if to < w { (to - 8.0).max(from) } else { to };
    vec![[from, 0.0], [to, 0.0], [end, foot(end)], [from, foot(from)]]
}

/// The title bar and the edge behind it, where they are now.
fn titled(shape: Shape, way: &way::Way) -> Shape {
    let Some([across, down]) = way.end() else { return shape };
    let [bar, edge] = way.off();
    let quad = |to: f32, up: f32| [[0.0, -up], [to, -up], [to - SLANT, down - up], [0.0, down - up]];
    [(across - EDGE[0] - bar, 0.0), (across - edge, EDGE[1])]
        .into_iter()
        .filter(|(to, _)| *to > SLANT)
        .fold(shape, |shape, (to, up)| shape.fill(quad(to, up), Color::BLACK))
}

/// What's of the pane in drawing `k`: what's behind the front.
fn behind(shape: Shape, _: &Plunge, look: Look, k: usize, f: &Field) -> Shape {
    match k {
        FRONTS.. => shape.rect([0.0, 0.0, f.size[0], f.size[1]], Color::BLACK),
        _ => match look {
            Look::FullMoon => water::behind(shape, k, f),
            Look::DarkHour => wind::behind(shape, k, f),
        },
    }
}

/// What's of the splash under the pane's text in drawing `k`.
fn under(shape: Shape, c: &Plunge, look: Look, k: usize, f: &Field) -> Shape {
    match look {
        Look::FullMoon => water::under(shape, c, k, f),
        Look::DarkHour => wind::under(shape, c, k, f),
    }
}

/// What of it is over the text.
fn over_text(shape: Shape, c: &Plunge, look: Look, k: usize, f: &Field) -> Shape {
    match look {
        _ if k >= FRONTS => shape,
        Look::FullMoon => water::over(shape, c, k, f),
        Look::DarkHour => wind::over(shape, c, k, f),
    }
}

/// How the mockup's pane is put on one of another size: places in it spread over the pane, and what's drawn there keeps its
/// shape, `unit` points to one of the mockup's.
struct Field {
    /// This opening's own.
    seed: i64,
    size: [f32; 2],
    unit: f32,
    /// How many things there are for each of the mockup's, where they're strewn all over.
    many: f32,
}

impl Field {
    fn new(look: Look, size: [f32; 2], seed: u32) -> Field {
        let [least, most] = match look {
            Look::FullMoon => [0.5, 1.6],
            Look::DarkHour => [0.75, 1.15],
        };
        let area = size[0] * size[1] / (MOCK[0] * MOCK[1]);
        let unit = area.sqrt().clamp(least, most);
        Field { seed: seed.into(), size, unit, many: (area / (unit * unit)).clamp(0.3, 2.5) }
    }

    /// [`chance`], this opening's own.
    fn chance(&self, i: i64, by: i64) -> f32 {
        chance(self.seed + i, by)
    }

    /// The same, from `least` to `most`: what an opening may make of a number of the mockup's.
    fn varied(&self, [least, most]: [f32; 2], i: i64, by: i64) -> f32 {
        least + (most - least) * self.chance(i, by)
    }

    /// A place in the mockup's pane, in the units shapes are drawn in.
    fn at(&self, x: f32, y: f32) -> [f32; 2] {
        [x * self.size[0] / MOCK[0] / self.unit, y * self.size[1] / MOCK[1] / self.unit]
    }

    fn count(&self, n: usize) -> usize {
        (n as f32 * self.many).round() as usize
    }

    /// Puts `layer` in `shape`.
    fn put(&self, shape: Shape, layer: Tris, color: Color) -> Shape {
        shape.triangles(layer.points.into_iter().map(|p| p.map(|v| v * self.unit)).collect::<Vec<_>>(), [color])
    }
}

impl Tris {
    /// A jet: thick and round at its start, thinner, then a round head at its end, its middle pushed to its side.
    fn jet(&mut self, &Jet { from, to, thick: [r0, r1], bend, seed }: &Jet) {
        let [dx, dy] = [to[0] - from[0], to[1] - from[1]];
        let long = dx.hypot(dy).max(1.0);
        let (nx, ny) = (-dy / long, dx / long);
        let wide = |u: f32| r0 + (r1 * 0.55 - r0) * u.powf(0.6);
        let bent = |u: f32| bend * (u * PI * 0.75).sin();
        let side = |sign: f32, first: i64| {
            let at = move |i: usize| {
                let u = i as f32 / 7.0;
                let by = bent(u) + sign * wide(u) * (0.75 + 0.5 * chance(seed, i as i64 + first));
                [from[0] + dx * u + nx * by, from[1] + dy * u + ny * by]
            };
            (0..=7).map(at).collect::<Vec<_>>()
        };
        self.between(&side(1.0, 0), &side(-1.0, 20));
        self.blob(from, r0 * 1.05, seed + 4, 0.08);
        let end = bent(1.0);
        self.blob([to[0] + nx * end, to[1] + ny * end], r1 * 0.62, seed + 3, 0.1);
        for i in 0..5 {
            let u = 0.12 + 0.17 * i as f32;
            let by = bent(u) + if i % 2 == 1 { 1.0 } else { -1.0 } * wide(u) * 0.75;
            let r = wide(u) * (0.45 + 0.4 * chance(seed, i + 50));
            self.blob([from[0] + dx * u + nx * by, from[1] + dy * u + ny * by], r, seed + i + 60, 0.08);
        }
    }
}

struct Jet {
    from: [f32; 2],
    to: [f32; 2],
    thick: [f32; 2],
    bend: f32,
    seed: i64,
}

/// Full Moon's: a wave that plunges in from the left. Its front is all foam, highest there, and throws spray ahead; the pane's
/// ground is behind it, with the bubbles it breaks into, which drift on after it.
mod water {
    use super::*;

    /// How far the front has come at the pane's top in each drawing, and how much less at its foot.
    const FRONT: [f32; FRONTS] = [200.0, 530.0, 860.0];
    const LAG: [f32; FRONTS] = [250.0, 170.0, 150.0];
    /// How high out of the pane its crest is, and how far behind it that comes down.
    const HIGH: [f32; FRONTS] = [58.0, 84.0, 84.0];
    const BACK: [f32; FRONTS] = [190.0, 400.0, 520.0];
    /// How many bubbles the wave drags behind it, in all.
    const DRAGGED: i64 = 20;
    /// The foam it tears off its back and drags along, a lump each: in which drawing it comes off, how far down and how large
    /// it is then, how far it falls behind in a drawing, and the shred it pulls to the left: how long, in the lump's own
    /// radius, and how much of that it hangs down.
    const TORN: [[f32; 6]; 14] = [
        [-0.45, 46.0, 22.0, 110.0, 4.6, 0.12],
        [-0.20, -30.0, 18.0, 150.0, 5.0, 0.24],
        [-0.10, 128.0, 17.0, 160.0, 3.0, 0.05],
        [0.35, 112.0, 27.0, 120.0, 4.4, 0.16],
        [0.30, 34.0, 21.0, 165.0, 2.6, -0.12],
        [0.55, 176.0, 22.0, 75.0, 0.0, 0.0],
        [0.75, 72.0, 27.0, 130.0, 7.0, 0.16],
        [0.85, 138.0, 22.0, 170.0, 2.6, 0.12],
        [1.35, 92.0, 28.0, 110.0, 5.2, 0.17],
        [1.40, -20.0, 20.0, 260.0, 3.0, 0.10],
        [1.60, 30.0, 34.0, 75.0, 5.2, 0.06],
        [1.65, 148.0, 25.0, 90.0, 6.0, 0.10],
        [1.80, -26.0, 24.0, 330.0, 2.0, 0.10],
        [2.10, -44.0, 17.0, 340.0, 0.0, 0.0],
    ];
    /// How many drawings a torn lump lasts.
    const LASTS: f32 = 2.6;
    /// How far its darker twin lies under the foam.
    const TWIN: [f32; 2] = [5.0, 6.0];

    #[derive(Default)]
    struct Bubbles {
        twins: Tris,
        rims: Tris,
        insides: Tris,
        glints: Tris,
    }

    impl Bubbles {
        fn add(&mut self, f: &Field, [x, y]: [f32; 2], r: f32, seed: i64) {
            if r < 1.0 {
                return;
            }
            let seed = f.seed + seed;
            self.twins.blob([x + r * 0.28, y + r * 0.34], r, seed, 0.09);
            self.rims.blob([x, y], r, seed, 0.08);
            if r >= 4.2 {
                self.insides.blob([x + r * 0.1, y - r * 0.12], r * 0.66, seed + 9, 0.1);
                self.glints.blob([x - r * 0.3, y - r * 0.36], r * 0.17, seed + 4, 0.05);
            }
        }

        fn put(self, shape: Shape, c: &Plunge, f: &Field) -> Shape {
            let layers = [(self.twins, c.twin), (self.rims, c.rim), (self.insides, c.inside), (self.glints, c.core)];
            layers.into_iter().fold(shape, |shape, (layer, color)| f.put(shape, layer, color))
        }
    }

    /// Where a lump is, how large, and its seed.
    type Lump = ([f32; 2], f32, i64);

    fn foam(shape: Shape, c: &Plunge, f: &Field, (lumps, jets): (Vec<Lump>, Vec<Jet>)) -> Shape {
        // The largest first, which others may be hidden in.
        let mut lumps: Vec<Lump> = lumps.into_iter().map(|(at, r, seed)| (at, r, f.seed + seed)).collect();
        let jets: Vec<_> = jets.into_iter().map(|jet| Jet { seed: f.seed + jet.seed, ..jet }).collect();
        lumps.sort_by(|a, b| b.1.total_cmp(&a.1));
        let all = |foam: &mut Tris, [dx, dy]: [f32; 2]| {
            lumps.iter().for_each(|&([x, y], r, seed)| foam.lump([x + dx, y + dy], r, seed));
            for &Jet { from, to, thick, bend, seed } in &jets {
                let [from, to] = [from, to].map(|[x, y]| [x + dx, y + dy]);
                foam.jet(&Jet { from, to, thick, bend, seed });
            }
        };
        let (mut foam, mut core) = (Tris::default(), Tris::default());
        all(&mut foam, [0.0; 2]);
        // Only what shows from under the foam.
        let mut twin = Tris { full: foam.full.clone(), ..Tris::default() };
        all(&mut twin, TWIN);
        for &([x, y], r, seed) in &lumps {
            if r > 9.0 {
                core.blob([x - r * 0.12, y - r * 0.2], r * 0.66, seed + 5, 0.1);
            }
        }
        for Jet { from: [x, y], to, thick: [r0, r1], bend, seed } in jets {
            if r0 > 9.0 {
                let to = [x + (to[0] - x) * 0.72, y + (to[1] - y) * 0.72];
                core.jet(&Jet { from: [x, y], to, thick: [r0 * 0.5, r1 * 0.3], bend: bend * 0.8, seed: seed + 70 });
            }
        }
        [(twin, c.twin), (foam, c.foam), (core, c.core)].into_iter().fold(shape, |s, (layer, color)| f.put(s, layer, color))
    }

    /// A place on the front of drawing `k`, `down` of the way to the pane's foot, and `ahead` of it.
    fn front(f: &Field, k: usize, down: f32, ahead: f32) -> [f32; 2] {
        let (lag, bends, turns) = (LAG[k] * f.varied([0.85, 1.15], 0, 401), f.varied([22.0, 44.0], 0, 402), f.varied([3.6, 5.4], 0, 403));
        let x = FRONT[k] - lag * down.powf(1.6) + bends * (down * turns).sin() + ahead;
        f.at(x.max(-10.0), MOCK[1] * down)
    }

    /// The front of drawing `k`: big billows with thin places between them, never an even string, and less to its foot.
    fn billows(f: &Field, k: usize) -> Vec<Lump> {
        let (seed, many) = (k as i64, [6, 9, 9][k]);
        let from = 4000.0 * f.chance(seed, 431);
        let billow = |i: i64| {
            let (down, big) = (i as f32 / many as f32 * 0.93, noise(i as f32 * 0.8 + from, 4.4).max(0.3));
            let r = [30.0, 35.0, 35.0][k] * (0.2 + 1.5 * big.powf(1.5)) * (1.0 - 0.45 * down);
            (front(f, k, down, 18.0 * (f.chance(i, 6 + seed) - 0.5) - 0.5 * r), r, i * 53 + seed * 7)
        };
        (0..=many).map(billow).collect()
    }

    /// What there is of [`TORN`] in drawing `k`: each lump goes along slower than the front, rises and wears away.
    fn torn(f: &Field, k: usize) -> (Vec<Lump>, Vec<Jet>) {
        let (mut lumps, mut shreds) = (Vec::new(), Vec::new());
        for ([off, y, r, lag, long, hangs], i) in TORN.into_iter().zip(0..) {
            let more = |by: i64, range: [f32; 2]| f.varied(range, i, by);
            let (off, y, hangs) = (off + more(411, [-0.15, 0.15]), y + more(412, [-16.0, 16.0]), hangs + more(413, [-0.06, 0.06]));
            let [r, lag, long] = [(r, 414), (lag, 415), (long, 416)].map(|(v, by)| v * more(by, [0.8, 1.2]));
            let age = k as f32 - off;
            if !(0.0..LASTS).contains(&age) {
                continue;
            }
            let (y, r) = (y - 13.0 * age, r * (1.0 - age / LASTS).powf(0.8));
            // The front goes on past the pane, and is further back the lower it is.
            let front = FRONT[0] + (FRONT[1] - FRONT[0]) * k as f32 - 170.0 * (y / MOCK[1]).max(0.0).powf(1.6);
            let at = f.at(front - 34.0 - lag * age, y);
            // None is under the text once that's clear.
            if r < 3.0 || (k >= FRONTS && (at[1] + 1.5 * r) * f.unit > 0.0) {
                continue;
            }
            let seed = i * 37 + 2100;
            lumps.push((at, r, seed));
            // The shred is longest as it's torn off, and is drawn into its lump.
            let long = long * r * (1.0 - age / 1.5);
            if long > r {
                let to = [at[0] - long, at[1] + long * hangs];
                shreds.push(Jet { from: at, to, thick: [r * 0.7, r * 0.45], bend: r * (f.chance(i, 355) - 0.5), seed: seed + 7 });
            }
        }
        (lumps, shreds)
    }

    pub fn behind(shape: Shape, k: usize, f: &Field) -> Shape {
        // Its edge goes from one billow's middle to the next's, so they hide it.
        let mut edge: Vec<_> = billows(f, k).into_iter().map(|(at, ..)| at).collect();
        let [foot, top] = [f.at(0.0, MOCK[1])[1], 0.0];
        edge.insert(0, [edge[0][0], top]);
        edge.push([edge[edge.len() - 1][0], foot]);
        let side: Vec<_> = edge.iter().map(|&[_, y]| [f.at(-10.0, 0.0)[0], y]).collect();
        let mut pane = Tris::default();
        pane.between(&side, &edge);
        f.put(shape, pane, Color::BLACK)
    }

    pub fn under(shape: Shape, c: &Plunge, k: usize, f: &Field) -> Shape {
        // The last of the crest, over the list as it leaves by the pane's right end: the size there is under it.
        let last: &[_] = match k {
            3 => &[([770.0, -9.0], 8.0, 31), ([826.0, -17.0], 13.0, 32), ([876.0, -29.0], 20.0, 33), ([930.0, -40.0], 27.0, 34)],
            4 => &[([900.0, -14.0], 8.0, 42), ([946.0, -30.0], 14.0, 43)],
            _ => &[],
        };
        let own = |&([x, y], r, seed): &Lump| {
            // Its foot stays over the pane's title.
            let larger = r * f.varied([-0.25, 0.15], seed, 421);
            ([f.at(x + f.varied([-14.0, 14.0], seed, 422), 0.0)[0], y - 3.0 - larger.max(0.0) * 1.3], r + larger, seed)
        };
        let mut last: Vec<_> = last.iter().map(own).collect();
        let (lumps, shreds) = if k < FRONTS { Default::default() } else { torn(f, k) };
        last.extend(lumps);
        let shape = foam(shape, c, f, (last, shreds));
        // How long the front has been past `x`, in drawings.
        let since = |x: f32| k as f32 - (x - FRONT[0]) / (FRONT[1] - FRONT[0]) - 0.35;
        // Each goes on to the right and up, slower and slower, and is gone after some four drawings.
        let drifts = |age: f32| 1.0 - (1.0 - age / 5.0).max(0.0).powf(1.7);
        let left = |i: i64, age: f32| (1.0 - (age - 0.8 - 1.2 * f.chance(i, 55)) / 2.2).clamp(0.0, 1.0);
        let mut bubbles = Bubbles::default();
        for i in 0..44 {
            let x = MOCK[0] * f.chance(i, 51);
            let age = since(x);
            if age < 0.0 {
                continue;
            }
            let y = 200.0 - 120.0 * f.chance(i, 52) - (40.0 + 60.0 * f.chance(i, 53)) * drifts(age);
            let r = (2.4 + 17.0 * f.chance(i, 54) * f.chance(i, 56)) * left(i, age);
            let place = f.at(x + 120.0 * drifts(age), y);
            if k < FRONTS || clear_of_text(place.map(|v| v * f.unit), r * f.unit * 1.4, f.size) {
                bubbles.add(f, place, r, i * 13 + k as i64);
            }
        }
        // Out of the pane, over the list.
        for i in 0..24 {
            let x = MOCK[0] * f.chance(i, 151);
            let age = since(x);
            if age < 0.0 {
                continue;
            }
            let y = -14.0 - 62.0 * f.chance(i, 152) - 34.0 * drifts(age);
            let r = (2.0 + 11.0 * f.chance(i, 154) * f.chance(i, 156)) * left(i, age);
            bubbles.add(f, f.at(x + 130.0 * drifts(age), y), r, i * 17 + 300 + k as i64);
        }
        // What the wave drags along: a tail that starts against its foam, narrow and large there, and spreads, thins out and
        // gets smaller to the left. It rises, each bubble falls further back in every drawing after the second, and the
        // larger ones have a wake of their own.
        for i in 0..DRAGGED {
            let [far, up, size, lag, life] = [251, 252, 253, 254, 255].map(|by| f.chance(i, by));
            // One in four is over the list.
            let y = if i % 4 == 3 { -10.0 - 72.0 * up } else { 112.0 + (up - 0.5) * (70.0 + 110.0 * far) } - 13.0 * k as f32;
            // The front goes on past the pane, and is further back the lower it is.
            let front = FRONT[0] + (FRONT[1] - FRONT[0]) * k as f32 - 190.0 * (y / MOCK[1]).max(0.0).powf(1.6);
            let x = front - 70.0 - 360.0 * far.powf(1.6) - (40.0 + 90.0 * lag) * k.saturating_sub(1) as f32;
            let left = ((2.4 + 2.6 * life - k as f32) / 1.2).min(1.0);
            let r = (7.0 + 11.0 * size) * (1.0 - 0.55 * far) * left;
            // It, and two behind and below it, where it came from.
            let wake: &[[f32; 3]] = if size > 0.5 { &[[0.0, 0.0, 1.0], [-2.2, 0.8, 0.55], [-3.8, 1.3, 0.34]] } else { &[[0.0, 0.0, 1.0]] };
            for (&[dx, dy, part], n) in wake.iter().zip(0..) {
                let (place, r) = (f.at(x + dx * r, y + dy * r), r * part);
                let [px, py, pr] = [place[0], place[1], r].map(|v| v * f.unit);
                if k < FRONTS || py + pr < 0.0 || clear_of_text([px, py], pr * 1.4, f.size) {
                    bubbles.add(f, place, r, i * 19 + 500 + n + k as i64);
                }
            }
        }
        bubbles.put(shape, c, f)
    }

    /// Whether a bubble `r` round `(x, y)` is off what a pane of `size` has in words: its header, its tabs, and the first
    /// and the last columns of its files.
    pub fn clear_of_text([x, y]: [f32; 2], r: f32, [w, h]: [f32; 2]) -> bool {
        y - r > HEADER && y + r < h && x - r > 0.34 * w && x + r < 0.67 * w
    }

    pub fn over(shape: Shape, c: &Plunge, k: usize, f: &Field) -> Shape {
        let seed = k as i64;
        let mut lumps = billows(f, k);
        // Its crest, over the list: highest at the front, and lower, thinner and more broken up behind.
        let (high, back) = (HIGH[k] * f.varied([0.85, 1.15], 0, 432), BACK[k] * f.varied([0.85, 1.15], 0, 433));
        let many = [5, 9, 11][k];
        for i in 0..=many {
            let u = (i as f32 + 0.8 * (f.chance(i, 61 + seed) - 0.5)).max(0.0) / many as f32;
            let big = f.chance(i, 64 + seed).max(0.9 - 3.0 * u);
            let y = -high * (1.0 - u).max(0.0).powf(1.5) * (0.3 + 0.4 * big) - 5.0 * f.chance(i, 67);
            let r = [24.0, 32.0, 31.0][k] * (1.0 - 0.7 * u) * (0.12 + 1.1 * big.powf(1.3));
            if r >= 3.0 {
                lumps.push((f.at(FRONT[k] - 12.0 - back * u.powf(1.25), y), r, i * 41 + 1300 + seed));
            }
        }
        // What came off it, on its way to bubbles.
        for i in 0..[0, 4, 6][k] {
            let x = FRONT[k] - 110.0 - (back - 120.0) * f.chance(i, 21 + seed);
            lumps.push((f.at(x, 74.0 + 116.0 * f.chance(i, 24 + seed)), 5.0 + 9.0 * f.chance(i, 27), i * 9 + 990));
        }
        // Thrown ahead, and most of them up: from, to, how thick at each end, and how bent.
        let ahead: &[([f32; 4], [f32; 2], f32)] = &[
            ([-34.0, -14.0, 62.0, -92.0], [30.0, 13.0], -12.0),
            ([-10.0, 6.0, 112.0, -36.0], [30.0, 14.0], -14.0),
            ([-6.0, 62.0, 92.0, 48.0], [26.0, 13.0], -12.0),
            ([-74.0, 128.0, 12.0, 136.0], [20.0, 10.0], -8.0),
        ];
        let long = [0.7, 1.0, 1.0][k];
        let jet = |(&([x0, y0, x1, y1], thick, bend), i): (&([f32; 4], [f32; 2], f32), i64)| {
            let more = |by: i64, range: [f32; 2]| f.varied(range, i, by);
            let (x0, y0) = (x0 + more(441, [-14.0, 14.0]), y0 + more(442, [-14.0, 14.0]));
            let (sin, cos) = more(443, [-0.3, 0.3]).sin_cos();
            let (far, thicker) = (long * more(444, [0.75, 1.2]), long * more(445, [0.8, 1.15]));
            let (dx, dy) = ((x1 - x0) * far, (y1 - y0) * far);
            Jet {
                from: f.at(FRONT[k] + x0, y0),
                to: f.at(FRONT[k] + x0 + dx * cos - dy * sin, y0 + dx * sin + dy * cos),
                thick: thick.map(|r| r * thicker),
                bend: bend * more(446, [-1.0, 1.4]),
                seed: 61 + 5 * i + seed,
            }
        };
        let mut jets: Vec<_> = ahead.iter().zip(0..).map(jet).collect();
        let (torn, shreds) = torn(f, k);
        lumps.extend(torn);
        jets.extend(shreds);
        let shape = foam(shape, c, f, (lumps, jets));
        // Spray, the further the smaller.
        let mut spray = Bubbles::default();
        for i in 0..30 {
            let (a, far) = (-1.25 + 1.6 * f.chance(i, 31), f.chance(i, 32));
            let past = (76.0 + 120.0 * far) * long;
            let place = f.at(FRONT[k] + a.cos() * past, 14.0 + a.sin() * past);
            spray.add(f, place, 2.5 + 10.0 * f.chance(i, 33) * (1.0 - 0.6 * far), i * 7 + seed);
        }
        spray.put(shape, c, f)
    }
}

/// Dark Hour's: a gust from the left with a flock of small black feathers in it, the pane's ground behind it.
mod wind {
    use super::*;

    /// How far the gust has come in each drawing; where the light behind it ends, and how far its edge and the brighter one
    /// in it bend back.
    const FRONT: [f32; DRAWINGS] = [190.0, 520.0, 850.0, 1200.0, 1400.0, 1560.0, 1700.0, 1800.0];
    const LIGHT: [f32; 3] = [90.0, 330.0, 560.0];
    const BENDS: [f32; 3] = [34.0, 58.0, 52.0];
    const BRIGHT: [f32; 3] = [24.0, 40.0, 36.0];
    /// The streams the flakes ride: how far down each is, and how far it swings.
    const STREAMS: [[f32; 2]; 5] = [[18.0, 14.0], [58.0, 24.0], [102.0, 20.0], [150.0, 26.0], [190.0, 12.0]];

    /// The line from the pane's top to its foot that a front at `x` is, `by` moved and `bend` bent, no nearer than its side.
    fn line(f: &Field, x: f32, by: f32, bend: f32) -> Vec<[f32; 2]> {
        let at = |i: usize| {
            let y = MOCK[1] * i as f32 / 34.0;
            let x =
                x - y * 0.42 + 34.0 * (y / 62.0 + x / 210.0 + f.varied([-0.9, 0.9], 0, 451)).sin() + by + bend * (y / MOCK[1] * PI).sin();
            f.at(x.max(-10.0), y)
        };
        (0..=34).map(at).collect()
    }

    /// Where the pane's ground ends in drawing `k`.
    fn edge(f: &Field, k: usize) -> Vec<[f32; 2]> {
        line(f, FRONT[k], -8.0, -BENDS[k] * f.varied([0.8, 1.2], 0, 452))
    }

    pub fn under(shape: Shape, c: &Plunge, k: usize, f: &Field) -> Shape {
        if k >= FRONTS {
            // Black, so the text reads the better for it.
            return f.put(shape, flock(f, k), c.foam);
        }
        let mut light = Tris::default();
        light.between(&line(f, LIGHT[k], 0.0, -46.0), &edge(f, k));
        f.put(shape, light, c.inside)
    }

    pub fn behind(shape: Shape, k: usize, f: &Field) -> Shape {
        let mut pane = Tris::default();
        let side: Vec<_> = (0..=34).map(|i| f.at(-10.0, MOCK[1] * i as f32 / 34.0)).collect();
        pane.between(&side, &edge(f, k));
        f.put(shape, pane, Color::BLACK)
    }

    pub fn over(shape: Shape, c: &Plunge, k: usize, f: &Field) -> Shape {
        let (mut moon, mut bright) = (Tris::default(), Tris::default());
        moon.between(&edge(f, k), &line(f, FRONT[k], 0.0, 0.0));
        bright.between(&edge(f, k), &line(f, FRONT[k], -6.0, -BRIGHT[k] * f.varied([0.8, 1.2], 0, 452)));
        [(moon, c.rim), (bright, c.core), (flock(f, k), c.foam)].into_iter().fold(shape, |shape, (layer, color)| f.put(shape, layer, color))
    }

    /// How far down flake `i` is at `x`, on its stream.
    fn streams(f: &Field, i: i64, x: f32, step: f32) -> f32 {
        let stream = ((f.chance(i, 71) * 5.0) as usize).min(4);
        let ([down, swing], s) = (STREAMS[stream], stream as i64);
        let (down, swing) = (down + f.varied([-9.0, 9.0], s, 453), swing * f.varied([0.75, 1.25], s, 454));
        down + swing * (x / 150.0 + TAU * f.chance(s, 455) + step * 0.35).sin() + (f.chance(i, 75) - 0.5) * 34.0
    }

    /// How far down a feather in the pane is, `z` of the way.
    fn within(f: &Field, i: i64, x: f32, z: f32) -> f32 {
        12.0 + 184.0 * z + (f.chance(i, 85) - 0.5) * 16.0 + 8.0 * (x / 90.0 + i as f32).sin()
    }

    /// The same of one that flies out of it, over the list: the higher the fewer.
    fn over_it(f: &Field, i: i64, z: f32) -> f32 {
        8.0 - 96.0 * z.powf(1.5) + (f.chance(i, 85) - 0.5) * 12.0
    }

    /// The feathers and flakes of drawing `k`.
    fn flock(f: &Field, k: usize) -> Tris {
        let (mut all, step, front) = (Tris::default(), k as f32, FRONT[k]);
        // After the gust has passed they thin out.
        let gone = |i: i64, by: f32, of: i64| k >= FRONTS && step > 3.0 + by * f.chance(i, of);
        for i in 0..f.count(230) as i64 {
            let r = 1.3 + 6.4 * f.chance(i, 78) * f.chance(i, 79);
            if gone(i, 4.4, 77) || r < 0.4 {
                continue;
            }
            let ahead = f.chance(i, 72);
            let far = if ahead < 0.72 { -330.0 * f.chance(i, 73).powf(1.5) } else { 120.0 * f.chance(i, 73) };
            let x = front * (1.0 - 0.34 * f.chance(i, 74)) + far + 20.0;
            if (-10.0..=970.0).contains(&x) {
                all.flake(f.at(x, streams(f, i, x, step)), r, f.seed + i + 40, f.chance(i, 80) * 6.0 + step * 0.9);
            }
        }
        let inside = f.count(130) as i64;
        for i in 0..inside + f.count(48) as i64 {
            if gone(i, 4.6, 89) {
                continue;
            }
            // Evenly strewn, so no two tangle.
            let strewn = |by: f64, from: f32| ((i as f64 * by + f64::from(from)) % 1.0) as f32;
            let (u, z) = (strewn(0.618_034, f.chance(0, 456)), strewn(0.754_878, f.chance(0, 457)));
            let far = 75.0 - 330.0 * u.powf(1.15);
            let x = front * (1.0 - 0.55 * f.chance(i, 84) * if k > 1 { 1.0 } else { 0.4 }) + far;
            let y = if i < inside { within(f, i, x, z) } else { over_it(f, i, z) };
            if !(-60.0..=1020.0).contains(&x) {
                continue;
            }
            let long = 9.0 + 14.0 * f.chance(i, 88).powf(1.6);
            let turn = (z - 0.5) * 0.5 + (f.chance(i, 90) - 0.5) * 1.15 + step * 0.3 * (f.chance(i, 91) - 0.5);
            let open = 0.8 + 0.35 * (i as f32 + step * 0.7).cos().abs();
            feather(&mut all, f.at(x, y), long, turn, f.seed + i * 11 + 700, open);
        }
        all
    }

    /// A feather of the gust's, half as long as `long`. `open`: 1 flat, less as it's turned edge on.
    fn feather(all: &mut Tris, at: [f32; 2], long: f32, turn: f32, seed: i64, open: f32) {
        let bend = (0.16 + 0.4 * chance(seed, 1)) * if chance(seed, 2) > 0.5 { 1.0 } else { -1.0 };
        all.feather(at, &Quill { long, turn, bend, open, seed });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::reload::BOTH;
    use rune::shape::Op;

    const SIZES: [[f32; 2]; 4] = [[720.0, 130.0], [960.0, 206.0], [1200.0, 300.0], [1728.0, 420.0]];

    type Draws = fn(Shape, &Plunge, Look, usize, &Field) -> Shape;

    fn drawn(draw: Draws, look: Look, k: usize, size: [f32; 2], seed: u32) -> Vec<[[f32; 2]; 3]> {
        let style = BOTH.into_iter().find(|style| style.look == look).expect("a style");
        let pal = Palette::from_settings(look, &crate::style::ThemeHalf::defaults(style).settings);
        let shape = draw(Shape::new(), &pal.plunge, look, k, &Field::new(look, size, seed));
        let points = |op: &Op| match op {
            Op::Tris(tris) => tris.points.clone(),
            _ => Vec::new(),
        };
        shape.ops.iter().flat_map(points).collect::<Vec<_>>().as_chunks::<3>().0.to_vec()
    }

    /// Any numbers, always the same.
    fn seeds(n: u32) -> impl Iterator<Item = u32> {
        (0..n).map(|i| i.wrapping_mul(2_654_435_761))
    }

    #[test]
    fn a_seed_is_one_picture_and_another_is_another() {
        for look in [Look::FullMoon, Look::DarkHour] {
            for (draw, drawings) in [(under as Draws, 0..DRAWINGS), (over_text, 0..FRONTS), (behind, 0..FRONTS)] {
                for k in drawings {
                    let of = |seed: u32| drawn(draw, look, k, MOCK, seed);
                    assert_eq!(of(7), of(7), "{look:?} {k}");
                    // The last of it may be gone.
                    assert!(of(7) != of(8) || of(7).is_empty(), "{look:?} {k}");
                }
            }
        }
    }

    /// The pane's words are clear once its ground is whole. Feathers are darker than that and lie under them.
    #[test]
    fn after_the_front_no_foam_is_on_the_text() {
        for size in SIZES {
            for (seed, k) in seeds(60).flat_map(|seed| (FRONTS..DRAWINGS).map(move |k| (seed, k))) {
                for [x, y] in drawn(under, Look::FullMoon, k, size, seed).into_iter().flatten() {
                    // The header's words begin further down than that.
                    let off = y < 7.0 || x < 0.0 || x > size[0] || water::clear_of_text([x, y], 0.0, size);
                    assert!(off, "{size:?}, seed {seed}, drawing {k}: at {x}, {y}");
                }
            }
        }
    }

    /// Where the pane's ground ends is hidden, but for short stretches between two billows.
    #[test]
    fn the_front_hides_the_panes_edge() {
        let side = |a: [f32; 2], b: [f32; 2], p: [f32; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        let is_in = |t: &[[f32; 2]; 3], p: [f32; 2]| {
            let s = [side(t[0], t[1], p), side(t[1], t[2], p), side(t[2], t[0], p)];
            s.iter().all(|s| *s >= 0.0) || s.iter().all(|s| *s <= 0.0)
        };
        for (look, size) in [Look::FullMoon, Look::DarkHour].into_iter().flat_map(|look| SIZES.map(|size| (look, size))) {
            for (seed, k) in seeds(20).flat_map(|seed| (0..FRONTS).map(move |k| (seed, k))) {
                let (pane, art) = (drawn(behind, look, k, size, seed), drawn(over_text, look, k, size, seed));
                const ROWS: usize = 60;
                let mut bare = 0;
                for row in 0..ROWS {
                    let y = (row as f32 + 0.5) / ROWS as f32 * size[1];
                    let ends = pane.iter().flat_map(|t| [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]]);
                    let ends = ends.filter(|[a, b]| (a[1] <= y) != (b[1] <= y));
                    let x = ends.map(|[a, b]| a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1])).fold(f32::MIN, f32::max);
                    // A hair to either side: the gust's edge is the same line.
                    let hidden = x < 1.0 || [-0.5, 0.5].iter().any(|by| art.iter().any(|t| is_in(t, [x + by, y])));
                    bare = if hidden { 0 } else { bare + 1 };
                    assert!(bare * 6 <= ROWS, "{look:?} {size:?}, seed {seed}, drawing {k}: at {x}, {y}");
                }
            }
        }
    }

    /// None is much more to draw than another, or goes much further over the list.
    #[test]
    fn every_opening_is_about_as_large() {
        for (look, many, up) in [(Look::FullMoon, 25_000..34_000, 95.0..185.0), (Look::DarkHour, 44_000..54_000, 80.0..125.0)] {
            for seed in seeds(60) {
                let all: Vec<_> = (0..DRAWINGS)
                    .flat_map(|k| [under as Draws, over_text, behind].map(|draw| drawn(draw, look, k, MOCK, seed)))
                    .flatten()
                    .collect();
                assert!(many.contains(&all.len()), "{look:?}, seed {seed}: {} triangles", all.len());
                let top = -all.iter().flatten().map(|p| p[1]).fold(f32::MAX, f32::min);
                assert!(up.contains(&top), "{look:?}, seed {seed}: {top} over the list");
            }
        }
    }
}
