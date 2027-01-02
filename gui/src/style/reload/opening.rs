//! How a modal opens (`design/persona3/SPEC.md`, Dialogs and sheets). In Full Moon it falls into the water, dips and comes back
//! up, and foam bursts round it, floats up in pieces and opens to clear bubbles ([`super::foam`]). In Dark Hour it's uncovered
//! where a flock of feathers crosses ([`super::flock`]).
//!
//! It plays each time a modal opens: not for one that asks its next question, not for one that was there before this style
//! was, and not with Reduce Motion or while the look saves power. No view is built for it but the last, which drops what it
//! drew with. The art lies behind the panel and in front of it, reaches out of it, and takes no pointer; the panel is itself
//! all along, with its focus and its keys, and is pressed where it's drawn.
//!
//! The foam is new each time, from a seed of its own, the panel's size and where its buttons and words are; those are known
//! once its first frame is laid out. It's worked out on a thread of its own as the panel falls, and the feathers, new each
//! time too, are as the modal opens; whoever draws first waits for them, if they aren't done by then.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::thread::JoinHandle;

use rune::{BlendMode, Color, El, ElementInfo, Live, Shadow, Shape, ShapeGradient, el};

use super::flock::{self, Flock};
use super::foam::{self, Place, Pose, smooth};
use super::palette::{Look, Palette};
use super::scenery::{AS_ONE, HIDDEN, Pace, filling};
use super::tris;
use super::water::{Drawn, Moment, SHADE, Water};
use kit::{Amount, Moves, Ui};

/// How fast its art goes once it's closed while it opens.
const GOES: f32 = 1.6;

/// The panel falls for so long and hits the water; the foam's clock starts at the first frame from there on.
const FALLS: f64 = 131.25;
const HITS: f64 = 133.0;
/// It goes down for so long, comes up for so long, and is level again after so long.
const DOWN: f64 = 95.0;
const UP: f64 = 200.0;
const LEVELS: f64 = 150.0;
/// A panel whose height isn't known after so many frames opens without: a window may have no room for any of it.
const WAITS: u32 = 10;
/// The foam that bursts is held for a fifteenth of a second at a time, and moves with the panel, until it lets go.
const HELD: f64 = 1000.0 / 15.0;
const LETS_GO: f64 = 117.0;
/// When the mark comes and how long it takes: Full Moon's and Dark Hour's; and Dark Hour's shadow.
const MARK: [[f64; 2]; 2] = [[215.0, 90.0], [190.0, 170.0]];
const SHADOW: [f64; 2] = [90.0, 140.0];
/// A window lower than this has smaller feathers, and fewer.
const LOW: f32 = 400.0;

/// Whether the window was laid out in this style, kept while it's drawn in it.
#[derive(Default)]
struct Here(Rc<Cell<bool>>);

const HERE: &str = "window\u{0}here";

/// `window`, the ground of a window, which says once it's laid out in this style.
pub fn window_drawn(ui: &Ui, window: El) -> El {
    let here = ui.local::<Here>(HERE).borrow().0.clone();
    // An element of its own says it: the window's may be there from another style, and is laid out no more.
    let says = filling(el()).key("here").inert().a11y_hidden();
    window.child(says.on_layout_any_exact(move |_, tx| {
        here.set(true);
        tx.live_only();
    }))
}

/// A modal that may be opening.
pub struct Modal<'a> {
    pub key: &'a str,
    /// The key of its panel.
    pub panel: &'a str,
    pub pal: &'a Rc<Palette>,
    pub sheet: bool,
    /// How wide it is, the window it's in, and what's free of it over and under it.
    pub w: f32,
    pub window: Option<(f32, f32)>,
    pub free: [f32; 2],
    /// How high it was last laid out.
    pub h: Rc<Cell<f32>>,
    pub gone: &'a Amount,
}

/// Where a modal is in its window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Frame {
    w: f32,
    h: f32,
    window: [f32; 2],
    free: [f32; 2],
}

impl Frame {
    fn left(&self) -> f32 {
        (self.window[0] - self.w) / 2.0
    }

    fn top(&self) -> f32 {
        let [over, under] = self.free;
        over + (self.window[1] - over - under - self.h) / 2.0
    }

    /// The window, in the panel's points: from where to where.
    fn seen(&self) -> [f64; 4] {
        let [x, y] = [-self.left(), -self.top()];
        [x, y, x + self.window[0], y + self.window[1]].map(f64::from)
    }

    /// A panel higher than half the window falls from less high, tilts less and dips less.
    fn tall(&self) -> bool {
        self.h > self.window[1] / 2.0
    }

    fn dips(&self) -> f64 {
        if self.tall() { 18.0 } else { 28.0 }
    }

    /// The falling panel `t` ms in: its pose, and how opaque it is.
    fn pose(&self, t: f64) -> (Pose, f64) {
        let tilt = if self.tall() { 0.7 } else { 3.2 };
        if t < FALLS {
            let u = t / FALLS;
            let whole = f64::from(self.top() + self.h) + 30.0;
            let from = if self.tall() { whole.min(96.0) } else { whole };
            let shows = if from < whole { (0.15 + u * 2.4).min(1.0) } else { 1.0 };
            return (Pose { tilt: tilt * (1.25 - 0.25 * u), dip: -from * (1.0 - (0.35 * u + 0.65 * u * u)) }, shows);
        }
        let a = t - FALLS;
        let down = if a < DOWN { 1.0 - (1.0 - a / DOWN).powf(2.2) } else { 1.0 - smooth((a - DOWN) / UP) };
        (Pose { tilt: tilt * (1.0 - smooth(a / LEVELS)), dip: self.dips() * down }, 1.0)
    }
}

/// What a modal's opening keeps from one view to the next.
#[derive(Default)]
struct Kept {
    known: bool,
    /// Nothing of it is left.
    over: Rc<Cell<bool>>,
    art: Rc<RefCell<Art>>,
}

/// What it's drawn from.
#[derive(Default)]
enum Art {
    /// It waits for the panel to be laid out.
    #[default]
    None,
    /// The foam, and how it was last drawn.
    Foam(Made<Water>, Option<(f64, Frame, Rc<Drawn>)>),
    Flock(Made<Flock>),
}

/// Worked out on a thread of its own, or done.
enum Made<T> {
    OnItsWay(Option<JoinHandle<T>>),
    Done(T),
}

impl<T: Send + 'static> Made<T> {
    fn new(name: &str, make: impl FnOnce() -> T + Clone + Send + 'static) -> Made<T> {
        let here = make.clone();
        match std::thread::Builder::new().name(name.to_owned()).spawn(make) {
            Ok(thread) => Made::OnItsWay(Some(thread)),
            // No thread to be had.
            Err(_) => Made::Done(here()),
        }
    }

    /// It, waited for if need be; `None` if making it failed.
    fn get(&mut self) -> Option<&T> {
        if let Made::OnItsWay(thread) = self {
            *self = Made::Done(thread.take()?.join().ok()?);
        }
        match self {
            Made::Done(made) => Some(made),
            Made::OnItsWay(_) => None,
        }
    }
}

/// How far a modal is with opening.
#[derive(Clone, Default)]
struct Way {
    /// What it's asked to be: the look it opened in and its colors, though others be picked in it.
    pal: Option<Rc<Palette>>,
    frame: Frame,
    h: Rc<Cell<f32>>,
    /// The frame it was asked for in: the panel is laid out in that one, and has its room from the next. It begins once its
    /// height is known.
    first: Option<f64>,
    began: Option<f64>,
    /// How long ago that is, in milliseconds.
    since: Option<f64>,
    /// How many frames it has waited for its panel's height.
    waited: u32,
    carried: Carried,
}

/// Where the panel is from its place, and how much there is of it, its mark and its shadow.
#[derive(Clone)]
struct Carried {
    by: Live<[f32; 2]>,
    tilt: Live<f32>,
    shows: Live<f32>,
    mark: Live<f32>,
    shade: Live<f32>,
}

impl Default for Carried {
    fn default() -> Carried {
        let whole = || Live::new(1.0);
        Carried { by: Live::new([0.0; 2]), tilt: Live::new(0.0), shows: whole(), mark: whole(), shade: whole() }
    }
}

impl Way {
    fn frame(&self) -> Frame {
        Frame { h: self.h.get(), ..self.frame }
    }

    fn lasts(&self) -> f64 {
        match self.pal.as_ref().map(|pal| pal.look) {
            None => 0.0,
            Some(Look::FullMoon) => HITS + foam::OVER,
            Some(Look::DarkHour) => flock::OVER,
        }
    }
}

impl Moves for Way {
    fn step(&mut self, now: f64) -> bool {
        let Some(look) = self.pal.as_ref().map(|pal| pal.look) else { return false };
        if now > *self.first.get_or_insert(now) {
            self.waited += 1;
        }
        // How far it falls takes its height, which may come a frame later still: without, its foot showed at the window's
        // top for one frame.
        if self.began.is_some() || self.waited > 0 && self.h.get() > 0.0 || self.waited > WAITS {
            self.since = Some((now - *self.began.get_or_insert(now)) * 1000.0);
        }
        let t = self.since.unwrap_or(0.0);
        let along = |[from, takes]: [f64; 2]| smooth((t - from) / takes).max(f64::from(HIDDEN)) as f32;
        let Carried { by, tilt, shows, mark, shade } = &self.carried;
        match look {
            Look::FullMoon => {
                let (pose, opaque) = self.frame().pose(t);
                // Before it sets off it stands in its place, unseen, to be laid out.
                let (pose, opaque) = if self.since.is_some() { (pose, opaque) } else { (Pose::default(), 0.0) };
                by.set([0.0, pose.dip as f32]);
                tilt.set(pose.tilt.to_radians() as f32);
                shows.set((opaque as f32).clamp(HIDDEN, 1.0));
                mark.set(along(MARK[0]));
            }
            Look::DarkHour => {
                mark.set(along(MARK[1]));
                shade.set(along(SHADOW));
            }
        }
        t < self.lasts()
    }
}

/// A modal on its way in: what its panel is drawn with, and what goes behind it and in front.
pub struct Opening {
    look: Look,
    way: Carried,
    /// What of the panel is still covered, over all else in it.
    cover: Option<El>,
    /// Its shadow, where that comes after it: it lies right behind it, and is cut as it is.
    pub shade: Option<El>,
    pub behind: Vec<El>,
    pub front: Vec<El>,
    art: Rc<RefCell<Art>>,
    key: String,
    panel: String,
    sheet: bool,
    frame: Frame,
}

/// `modal`'s opening, while it's on; `None` for one that's open.
pub fn of(ui: &Ui, modal: &Modal) -> Option<Opening> {
    let kept = ui.local::<Kept>(&format!("{}\u{0}opens", modal.key));
    let mut kept = kept.borrow_mut();
    if !std::mem::replace(&mut kept.known, true) {
        // One that's there before the window was laid out in this style was opened in another.
        let was_there = !ui.local::<Here>(HERE).borrow().0.get();
        kept.over.set(was_there || !modal.gone.rests() || modal.window.is_none() || ui.reduced_motion());
    } else if ui.reduced_motion() {
        kept.over.set(true);
    }
    let (window, false) = (modal.window?, kept.over.get()) else { return None };
    let frame = Frame { w: modal.w, h: modal.h.get(), window: window.into(), free: modal.free };
    let way = ui.moves::<Way>(&format!("{}\u{0}way in", modal.key), |way| {
        way.pal.get_or_insert_with(|| modal.pal.clone());
        (way.frame, way.h) = (frame, modal.h.clone());
    });
    let pal = way.borrow().pal.clone().unwrap_or_else(|| modal.pal.clone());
    let look = pal.look;
    let time = {
        let (way, over, ui, pace) = (way.clone(), kept.over.clone(), ui.clone(), Pace::of(ui));
        move || {
            pace.moves(ui.clocks()[0]);
            let way = way.borrow();
            let t = way.since?;
            if t >= way.lasts() {
                // The view is built once more, without any of this.
                // This frame still has all of it, so it's drawn as it ends: the cover with nothing left to cover.
                if !over.replace(true) {
                    ui.clock();
                }
            }
            Some((t, way.frame()))
        }
    };
    let stage = Stage { ui, pal, time: Rc::new(time), art: kept.art.clone(), gone: modal.gone };
    let (behind, front, cover) = match look {
        Look::FullMoon => stage.foam(),
        Look::DarkHour => stage.flock(),
    };
    let carried = way.borrow().carried.clone();
    let (key, panel) = (modal.key.to_owned(), modal.panel.to_owned());
    Some(Opening { look, way: carried, cover, shade: None, behind, front, art: kept.art.clone(), key, panel, sheet: modal.sheet, frame })
}

impl Opening {
    /// The panel, with its `shadow`, where it is now.
    pub fn panel(&mut self, panel: El, shadow: Shadow) -> El {
        let way = &self.way;
        match self.look {
            Look::FullMoon => {
                let panel = panel.box_shadow(shadow).live_offset(&way.by).pixel_snap_offset(false);
                panel.live_rotation(&way.tilt).live_opacity(&way.shows)
            }
            Look::DarkHour => {
                let shade = filling(el()).key("shade").box_shadow(shadow).live_opacity(&way.shade).inert().a11y_hidden();
                self.shade = Some(shade);
                panel.children(self.cover.take()).layer_opacity(AS_ONE)
            }
        }
    }

    pub fn mark(&self, mark: El) -> El {
        mark.live_opacity(&self.way.mark)
    }

    /// The panel was laid out: its art is made for it, once, and the foam for what's in it.
    pub fn laid_out(&self) -> impl Fn(f32, &mut rune::Tx) + 'static {
        let (look, sheet, frame) = (self.look, self.sheet, self.frame);
        let (art, key, panel) = (self.art.clone(), self.key.clone(), self.panel.clone());
        move |h, tx| {
            if !matches!(*art.borrow(), Art::None) {
                return;
            }
            let frame = Frame { h, ..frame };
            if look == Look::DarkHour {
                let seed = tris::seed();
                let room = flock::Room { w: f64::from(frame.w), h: f64::from(h), sheet, low: frame.window[1] < LOW };
                *art.borrow_mut() = Art::Flock(Made::new("phantom-feathers", move || Flock::new(room, seed)));
                return;
            }
            let (art, title, panel) = (art.clone(), format!("{key}-title"), panel.clone());
            tx.read_elements_erased(move |_, all, tx| {
                if matches!(*art.borrow(), Art::None) {
                    let room = room(&frame, all, &panel, &title);
                    let seed = tris::seed();
                    *art.borrow_mut() = Art::Foam(Made::new("phantom-foam", move || Water::new(seed, room)), None);
                }
                tx.live_only();
            });
        }
    }
}

/// What the foam is made for: the panel keyed `panel` in `frame`, and what's in it.
fn room(frame: &Frame, all: &[ElementInfo], panel: &str, title: &str) -> foam::Room {
    let below = f64::from(frame.window[1] - frame.top() - frame.h);
    let mut room = foam::Room {
        w: f64::from(frame.w),
        h: f64::from(frame.h),
        sink: frame.dips(),
        below,
        side: f64::from(frame.left()),
        ..foam::Room::default()
    };
    let Some(panel) = all.iter().find(|e| e.key.as_deref() == Some(panel) && !e.exiting) else { return room };
    let within = format!("{}/", panel.path);
    let place = |e: &ElementInfo| {
        let [x, y, w, h] = e.target;
        // A text's own width, not its place's.
        let w = e.text_size.map_or(w, |[wide, _]| w.min(wide));
        let (x, y) = (x - panel.target[0], y - panel.target[1]);
        let (right, foot) = ((x + w).min(frame.w), (y + h).min(frame.h));
        let (x, y) = (x.max(0.0), y.max(0.0));
        let [x, y, w, h] = [x, y, right - x, foot - y].map(f64::from);
        (w > 2.0 && h > 4.0).then_some(Place { x, y, w, h })
    };
    let row = room.h - 62.0;
    let mut buttons: Vec<(Place, bool)> = Vec::new();
    for e in all.iter().filter(|e| e.path.starts_with(&within) && !e.exiting) {
        let Some(at) = place(e) else { continue };
        if e.role == "button" && at.y + at.h / 2.0 > row {
            buttons.push((at, e.focused));
        } else if e.text.is_some() || e.focusable || e.key.as_deref() == Some(title) {
            room.words.push(at);
        }
    }
    // The one Return presses has the focus, or it's the last of the row.
    let last = (0..buttons.len()).max_by(|&a, &b| buttons[a].0.x.total_cmp(&buttons[b].0.x));
    if let Some(i) = buttons.iter().position(|(_, focused)| *focused).or(last) {
        room.default = Some(buttons.remove(i).0);
    }
    room.others = buttons.into_iter().map(|(at, _)| at).collect();
    let row: Vec<_> = room.default.into_iter().chain(room.others.iter().copied()).collect();
    // A button's own words are cleared with it.
    let of_the_row = |word: &Place| row.iter().any(|b| word.x >= b.x && word.y >= b.y && word.x < b.x + b.w && word.y < b.y + b.h);
    room.words.retain(|word| !of_the_row(word));
    room
}

/// When something is drawn, and where the panel is by then; `None` before it begins.
type Time = Rc<dyn Fn() -> Option<(f64, Frame)>>;

/// What the art's layers are built from.
struct Stage<'a> {
    ui: &'a Ui,
    pal: Rc<Palette>,
    time: Time,
    art: Rc<RefCell<Art>>,
    gone: &'a Amount,
}

type Layers = (Vec<El>, Vec<El>, Option<El>);

impl Stage<'_> {
    /// Drawn again on every frame something in the window is on its way ([`Ui::moves`]).
    fn canvas(&self, draw: impl Fn(&mut Art, f64, &Frame, Shape) -> Shape + 'static) -> El {
        let (time, art) = (self.time.clone(), self.art.clone());
        filling(self.ui.canvas_on_clock(
            |_| f64::INFINITY,
            move |[w, h], _, shape| match time() {
                Some((t, frame)) => draw(&mut art.borrow_mut(), t, &Frame { w, h, ..frame }, shape),
                None => shape,
            },
        ))
        // Each part goes its own way, by less than a pixel at a time.
        .pixel_snap(false)
    }

    fn layer(&self, key: &'static str, opaque: f32) -> El {
        filling(el()).key(key).layer_opacity(opaque).inert().a11y_hidden()
    }

    /// The same, which goes with a modal that's closed while it opens.
    fn going(&self, key: &'static str, opaque: f32) -> El {
        let layer = self.layer(key, opaque);
        if self.gone.rests() {
            return layer;
        }
        layer.live_opacity(&self.gone.live(|gone| (1.0 - smooth(f64::from(gone * GOES)) as f32).max(HIDDEN)))
    }

    fn foam(&self) -> Layers {
        let part = |part: fn(&Drawn, Shape) -> Shape| {
            let pal = self.pal.clone();
            self.canvas(move |art, t, frame, shape| match foam_drawn(art, t, frame, &pal) {
                Some(drawn) => part(&drawn, shape),
                None => shape,
            })
        };
        /// The parts of a layer of balls: the shadows under them, the balls, what's cut out of those that have opened, and
        /// the light in them.
        macro_rules! balls {
            ($key:literal, $layer:ident) => {{
                let shadows = self.layer("shadows", SHADE).child(part(|d, s| d.$layer.shadows(s)));
                let cut = part(|d, s| d.$layer.cut(s)).blend_mode(BlendMode::DstOut);
                let balls = part(|d, s| d.$layer.balls(s));
                let light = part(|d, s| d.$layer.light(s));
                self.going($key, AS_ONE).child(shadows).child(balls).child(cut).child(light)
            }};
        }
        let bubbles = self.going("bubbles", 1.0).child(part(|d, _| d.bubbles.put()));
        let glass = self.going("glass", 1.0).child(part(|d, _| d.glass.put()));
        let behind = vec![balls!("far foam", behind_far), balls!("foam", behind), bubbles];
        (behind, vec![glass, balls!("far foam in front", front_far), balls!("foam in front", front)], None)
    }

    fn flock(&self) -> Layers {
        fn flock(art: &mut Art) -> Option<&Flock> {
            match art {
                Art::Flock(made) => made.get(),
                _ => None,
            }
        }
        let (ink, color) = (self.pal.plunge.foam, self.pal.modal.lit);
        let light = self.canvas(move |art, t, frame, shape| {
            /// Its middle's color, how opaque it is from there out, and how wide and how high of that it reaches.
            const STOPS: [(f32, f32); 5] = [(0.0, 0.62), (0.35, 0.52), (0.65, 0.24), (0.85, 0.07), (1.0, 0.0)];
            let shows = flock(art).map_or(0.0, |f| f.light(t)) as f32;
            if shows <= 0.0 {
                return shape;
            }
            let wide = if frame.window[1] < LOW { 170.0 } else { 250.0 };
            let ([x, y], [rx, ry]) = ([frame.w / 2.0, frame.h / 2.0], [wide, wide * 0.62]);
            let stops = STOPS.map(|(at, opaque)| (at, color.alpha(opaque * shows)));
            shape.rect_gradient([x - rx, y - ry, 2.0 * rx, 2.0 * ry], ShapeGradient::radial([x, y], [rx, ry], stops))
        });
        let feathers = |front: bool| {
            self.canvas(move |art, t, frame, shape| {
                let Some(flock) = flock(art) else { return shape };
                let shape = if front { shape.triangles(flock.strands(t).points, [ink]) } else { shape };
                flock.feathers(t, front, frame.seen()).iter().fold(shape, |shape, feather| shape.fill_area(feather, ink))
            })
        };
        let hole = self.canvas(|art, t, frame, shape| match flock(art).map(|f| f.hole(t)) {
            Some(Some(hole)) => shape.triangles(hole.points, [Color::BLACK]),
            Some(None) => shape.rect([0.0, 0.0, frame.w, frame.h], Color::BLACK),
            None => shape,
        });
        // Only what's in the hole is left of the panel. The mark hangs out of it, so nothing past its sides is cleared.
        let cover = filling(el()).key("cover").clip_rounded(0.0).blend_mode(BlendMode::DstIn).inert().a11y_hidden().child(hole);
        let behind = self.going("feathers behind", 1.0).child(light).child(feathers(false));
        (vec![behind], vec![self.going("feathers", 1.0).child(feathers(true))], Some(cover))
    }
}

/// The foam `t` ms in, worked out once for a frame.
fn foam_drawn(art: &mut Art, t: f64, frame: &Frame, pal: &Palette) -> Option<Rc<Drawn>> {
    let Art::Foam(made, last) = art else { return None };
    let now = t - HITS;
    if now < 0.0 {
        return None;
    }
    if let Some((at, of, drawn)) = &*last
        && (*at, of) == (t, frame)
    {
        return Some(drawn.clone());
    }
    let pose = |t: f64| frame.pose(HITS + t).0;
    let drawing = (now / HELD + 1e-3).floor() * HELD;
    let held = if drawing < LETS_GO { drawing } else { now };
    let poses = [pose(held), pose(now)];
    let moment = Moment {
        held,
        now,
        poses,
        carried: poses[1].dip - poses[0].dip,
        pose: &pose,
        window: frame.seen(),
        size: [f64::from(frame.w), f64::from(frame.h)],
    };
    let drawn = Rc::new(made.get()?.drawn(&moment, &pal.foam));
    *last = Some((t, *frame, drawn.clone()));
    Some(drawn)
}
