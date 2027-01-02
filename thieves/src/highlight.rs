//! The Phantom Thieves' Highlight ([SPEC: List](../../design/persona5/SPEC.md#list), and the
//! menu's and the tabs' designs on the desk), one design in all four shapes, drawn round the
//! content from amounts that spring toward what it's doing ([ADR 0010]), kept as its local state:
//! - **chosen** (selected, the palette's highlighted item, the segment picked): the red band, cut
//!   fresh each time, slams in from the left with an overshoot and draws back to the left, fading out at the end. On a row
//!   and an item it has a wedge at the left edge and a living cyan sliver under its right part,
//!   and tilts a little; on a tab or a segment it's a slanted slab, wiped in from its left end and
//!   out to it (the user, `fc196a2b`: a wipe, not a slide);
//! - **hovered** and not chosen: on a row or an item, a red shard points at it and a red zigzag
//!   runs under it (a list's row steps in 8 points too); on a tab or a segment, a short red zigzag
//!   under the label. The zigzag is the quiet button's ([`Zigzag`]). A press shows nothing of its
//!   own: it stays a hover (desk b78475dc: not every state needs telling);
//! - **focused** (the list's cursor, or the keyboard focus): on a row or an item, a cyan shard
//!   points at it (the user, `61155e8c`); on a tab or a segment, a cyan sliver runs along its foot
//!   (the user, `4db16bef` for tabs, `2f6e5a27` for both);
//! - **in use** and not chosen: nothing, as what's in the row says it (an App icon's chips; the user, 2026-12-28);
//! - **off**: no hover.
//!
//! The rows of a list also step right at random (0–7 points), as the game's lists do. A table's step whole, their
//! figures too, into the room it keeps empty at its right end; on a dialog a row's right end stays put.
//! A grid's rows, which step nowhere, keep room for the shard at their left ends instead.
//!
//! What a row or an item draws stays inside its box, or its list's edges would cut it flat (the user,
//! `131fadb7`: it mustn't look clipped), but for the slam's overshoot. On a panel the band's right end goes on
//! into the room the list leaves there ([`HighlightData::room`]), over the panel's black, so that it covers
//! the last column's text whole for all its slant. In a table that room is the row's own
//! ([`HighlightData::bleed`]: the torrent list and the Files list). An item of the palette's and a dialog's row reach
//! into their list's room at both ends, so the drawing starts clear of the first letter.
//!
//! The content takes the pointer all over its place whatever is drawn ([ADR 0016]): a row that steps
//! moves inside its place and reaches past both its ends, the drawing sits behind it and takes no
//! pointer, and the tilt turns only the drawing. The springs move without the view ([`Ui::moves`]).
//!
//! [ADR 0010]: ../../docs/adr/0010-component-state-as-eased-amounts.md
//! [ADR 0016]: ../../docs/adr/0016-styles-build-input-blocks.md

use rune::{El, Live, LiveRev, Shape as Drawing, canvas_with, canvas_with_live, el};

use super::palette::Palette;
use super::segments::plate;
use super::shapes::{Zigzag, activation_seed, blade, clip_convex, key_seed, living, moved, noise, nth_seed, tilt, turned};
use kit::{Glide, Ground, HighlightData, HighlightWiring, Moves, Shape, Spring, Ui};

/// The spec's springs: hover, selecting with an overshoot (the slam), deselecting quickly.
const HOVER: Spring = Spring { omega: 22.0, zeta: 1.0 };
const SELECT: Spring = Spring { omega: 20.0, zeta: 0.55 };
const DESELECT: Spring = Spring { omega: 30.0, zeta: 1.0 };
/// Focus comes and goes as the hover does.
const FOCUS: Spring = HOVER;
/// What the sketch moves the step, the nudge and the tilt on, after the amounts: a short spring
/// with a bounce (`Spring::new(0.28, 0.45)` in Rune's terms).
const KICK: Spring = Spring { omega: std::f32::consts::TAU / 0.28, zeta: 0.55 };

/// How far a hovered row steps in.
const NUDGE: f32 = 8.0;
/// How far the steps go: five levels from 0 to this.
const STEP: f32 = 7.0;
/// The room a table keeps for a row to step into: its step and the hover's.
pub(super) const ROW_STEP: f32 = STEP + NUDGE;
/// How far past its place's ends a row that steps reaches: further than it ever steps, overshoot and all.
const REACH: f32 = ROW_STEP + 5.0;
/// How far in from its left edge a row of a grid starts, at rest too: clear of its shard and its band's point.
pub(super) const GRID_ROOM: f32 = 22.0;
/// How far past an item's ends on a float, and a row's on a dialog, its drawing goes, left and right: inside the grey a dialog keeps round
/// its body ([`super::slabs`]).
const FLOATS: [f32; 2] = [12.0, 9.5];
/// How far in from its left edge a row of a dialog's list starts, before its step: in line with the title's words.
const LEAD: f32 = 14.0;
/// How far inside the row's left edge the band's wedge has its point, and how far inside its right edge, or
/// the end of its room there, the band and its sliver end at rest.
const WEDGE: f32 = 4.0;
const EDGE: f32 = 2.0;
/// How far past its row's box a menu's band reaches at rest, left and right, out over the menu's edge; and the room it
/// has there ([`kit::style::Spacing::menu_bleed`]), which its slam goes on into.
const PAST: [f32; 2] = [18.0, 14.0];
pub(super) const MENU_BLEED: f32 = 34.0;
/// The widest a row can be and have its band turn by its whole tilt: a wider one's turns less, so that its ends rise and
/// fall no further and the figures there stay on it.
const WIDE: f32 = 960.0;
/// How far a tab's slab reaches past its label, each side.
pub(super) const TAB_REACH: f32 = 8.0;

/// How many times it was chosen, and whether it was last frame: each one lands its shape afresh, and a count
/// repeats it. Its hovers are counted in its [`Springs`].
#[derive(Default)]
struct Activations {
    choices: u32,
    chosen: bool,
}

/// How far row `i` steps right: one of five levels, never the level of the row above or one next
/// to it, as the sketch steps them.
fn step(i: usize) -> f32 {
    let levels = 5u32;
    let mut prev = noise(11) as u32 % levels;
    for k in 1..=i {
        let r = (noise(1000 + k as u32) * levels as f32) as u32 % levels;
        prev = if r.abs_diff(prev) <= 1 { (prev + 2 + r % 2) % levels } else { r };
    }
    prev as f32 * STEP / (levels - 1) as f32
}

/// Where a row's or an item's band goes: its wedge's point at `left` at its leftmost, its right end `right` past the
/// box's right edge; and nothing of it is drawn past `room`, left of the box's left edge and right of its right.
#[derive(Clone, Copy)]
pub(super) struct Reach {
    left: f32,
    right: f32,
    room: [f32; 2],
}

impl Reach {
    /// In a list, whose edges cut what's drawn past them but for `out` points at the right: inside the box at the left.
    pub(super) fn within(out: f32) -> Reach {
        Reach { left: WEDGE, right: out - EDGE, room: [0.0, out - 1.0] }
    }

    /// In a menu, out over its edge, into the `room` it leaves there.
    fn over_edge(room: f32) -> Reach {
        let [left, right] = PAST;
        Reach { left: -left, right, room: [room; 2] }
    }

    fn past(self) -> bool {
        self.left < 0.0
    }
}

/// How it's cut, and its room.
#[derive(Clone, Copy)]
struct Cut {
    shape: Shape,
    band_seed: u32,
    /// Its hovers', each with its number ([`nth_seed`]).
    hover_seed: u32,
    focus_seed: u32,
    reach: Reach,
    /// How far in from the box's left edge the hover's zigzag starts: its round end keeps off the list's edge where the
    /// box reaches nearly to it.
    wave: f32,
    /// Which tab it is, where tabs lie on plates of their own ([`super::segments`]): it keeps inside its plate.
    plate: Option<usize>,
}

/// What it's doing, as the view or the pointer last said: what the springs go toward.
#[derive(Clone, Copy, Default)]
struct Doing {
    chosen: bool,
    hovered: bool,
    focused: bool,
    /// The window reduces motion: it's there at once.
    still: bool,
    /// How far the drawing turns while it's chosen.
    tilt: f32,
    /// Where its row stands at rest, in a list whose rows step.
    step: Option<f32>,
    /// The empty room at its row's right end ([`HighlightData::end_room`]).
    end_room: f32,
}

/// Its springs: what's drawn, and how far it's turned and its row has stepped, moved as it's painted
/// ([`Ui::moves`]).
#[derive(Clone)]
struct Springs {
    doing: Doing,
    hovered: Glide,
    chosen: Glide,
    focused: Glide,
    turn: Glide,
    inset: Glide,
    at: Shown,
    /// Moved on as `at` changes, to have it drawn again alone.
    rev: LiveRev,
    turned: Live<f32>,
    /// The room at its row's left end and at its right one ([`HighlightData::end_room`] together, if the row steps no further).
    left: Live<f32>,
    right: Live<f32>,
}

/// How much of each part shows, 0–1 (the band past 1 on its slam).
#[derive(Clone, Copy, Default, PartialEq)]
struct Shown {
    band: f32,
    /// How strong the band and its sliver are: less than 1 only at the end of drawing back ([`fades`]).
    strength: f32,
    hover: f32,
    /// How many times it was hovered.
    hovers: u32,
    focus: f32,
    /// How far all of it is turned, about its middle.
    turned: f32,
}

impl Default for Springs {
    fn default() -> Springs {
        let g = Glide::default;
        Springs {
            doing: Doing::default(),
            hovered: g(),
            chosen: g(),
            focused: g(),
            turn: g(),
            inset: g(),
            at: Shown::default(),
            rev: LiveRev::new(),
            turned: Live::new(0.0),
            left: Live::new(0.0),
            right: Live::new(0.0),
        }
    }
}

impl Springs {
    fn does(&mut self, doing: Doing) {
        self.at.hovers += u32::from(doing.hovered && !self.doing.hovered);
        self.doing = doing;
    }
}

impl Moves for Springs {
    fn step(&mut self, now: f64) -> bool {
        let (d, drawn) = (self.doing, self.at);
        let amount = |b: bool| f32::from(u8::from(b));
        let go = |g: &mut Glide, target: f32, spring: Spring| if d.still { g.land(target, now) } else { g.toward(target, spring, now) };
        self.at = Shown {
            hover: go(&mut self.hovered, amount(d.hovered), HOVER).clamp(0.0, 1.0),
            band: go(&mut self.chosen, amount(d.chosen), if d.chosen { SELECT } else { DESELECT }),
            focus: go(&mut self.focused, amount(d.focused), FOCUS).clamp(0.0, 1.0),
            strength: 1.0,
            ..self.at
        };
        self.at.strength = if d.chosen { 1.0 } else { fades(self.at.band) };
        let sk = self.at.band.clamp(0.0, 1.0);
        // Each follows its amount on a kick, as the sketch's offsets and turns do.
        self.at.turned = go(&mut self.turn, d.tilt * sk, KICK);
        self.turned.set(self.at.turned);
        if self.at != drawn {
            self.rev.bump();
        }
        if let Some(step) = d.step {
            let inset = go(&mut self.inset, step + NUDGE * self.at.hover * (1.0 - sk), KICK).max(0.0);
            self.left.set(inset);
            self.right.set((d.end_room - inset).max(0.0));
        }
        let springs = [&self.hovered, &self.chosen, &self.focused, &self.turn];
        !(springs.iter().all(|g| g.rests()) && (d.step.is_none() || self.inset.rests()))
    }
}

/// How strong a band is that draws back, `k` of its width left: whole till a third is, and gone before it's a thin
/// strip (the user, 2026-12-27: its last moments aren't seen).
fn fades(k: f32) -> f32 {
    let x = ((k - 0.05) / 0.3).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The drawing behind the content at `t` seconds, in a box `w` × `h`.
fn draw(pal: Palette, c: Cut, a: Shown, t: f32, w: f32, h: f32) -> Drawing {
    let mut d = Drawing::new();
    if let Some(i) = c.plate {
        return on_plate(pal, a, &plate(i, w), w, h);
    }
    match c.shape {
        Shape::Row | Shape::Item => {
            let level = |pts: Vec<[f32; 2]>| levelled(pts, a.turned, [w, h]);
            if a.band > 0.001 {
                // The band: its wedge's point at the left, its right end slanted back, cut fresh
                // each time; it stretches in from the wedge's point as `band` goes, past 1 on the
                // slam, and back. Under its right part, a cyan sliver that never rests, stretched
                // with it from the same point, so it comes and goes with it. Both reach into the room
                // past the list's right edge, and the slam's overshoot ends where the room does.
                let (k, [left, right]) = (a.band, c.reach.room);
                let room = [[-left, -h], [w + right, -h], [w + right, 2.0 * h], [-left, 2.0 * h]];
                let band = band(w, h, c.band_seed, c.reach);
                let from = band[0][0];
                let stretch = |p: [f32; 2]| [from + (p[0] - from) * k, p[1]];
                let band: Vec<[f32; 2]> = band.into_iter().map(stretch).collect();
                let sliver: Vec<[f32; 2]> = sliver(w, h, t, c.band_seed, c.reach).into_iter().map(stretch).collect();
                // The sliver goes ahead of the band, or it would show through it.
                d = d
                    .fill(level(clip_convex(&sliver, &room)), pal.cyan.alpha(a.strength.powi(4)))
                    .fill(level(clip_convex(&band, &room)), pal.primary.alpha(a.strength));
            }
            // The cursor: a cyan shard pointing at it, under the hover's red one.
            if a.focus > 0.001 {
                d = d.fill(level(shard(h, c.focus_seed)), pal.cyan.alpha(a.focus));
            }
            if a.hover > 0.001 {
                // A red shard points at the row or the item, and a zigzag runs under it, fading with
                // the hover.
                d = d.fill(shard(h, nth_seed(c.hover_seed, a.hovers)), pal.primary_on_black.alpha(a.hover));
                d = Zigzag { x0: c.wave, x1: w, y: h - 4.0, pitch: 8.0, amp: 3.0 }.draw(d, 2.2, pal.primary_on_black.alpha(a.hover));
            }
        }
        Shape::Tab | Shape::Segment | Shape::Heading => {
            // The box reaches past the label by `TAB_REACH` on a tab: the slab covers it, the
            // zigzag stays under the label.
            let (x0, x1) = if c.shape == Shape::Tab { (TAB_REACH, w - TAB_REACH) } else { (4.0, w - 4.0) };
            let lean = 2.4 + 3.2 * noise(c.band_seed);
            if a.band > 0.001 {
                // A red slanted slab, cut fresh each time, wiped in from its left end and out to it.
                d = d.fill(slab(w, h, lean, a.band), pal.primary.alpha(a.strength));
            }
            if a.hover > 0.001 {
                // A short red zigzag under the label. A folding title's box ends closer under its words, and the next card
                // lies over what's past it.
                let (y, amp) = if c.shape == Shape::Heading { (h - 2.0, 1.5) } else { (h - 6.0, 2.5) };
                d = Zigzag { x0, x1, y, pitch: 6.0, amp }.draw(d, 2.0, pal.primary_on_black.alpha(a.hover));
            }
            // The keyboard focus: a thin cyan sliver along the foot, from a little past its left
            // end to short of its right, thinning to the right. A folding title's is a row's cyan shard, beside the chevron.
            if a.focus > 0.001 {
                let mark = match c.shape {
                    Shape::Heading => title_shard(h, c.focus_seed),
                    _ => foot(w, h),
                };
                d = d.fill(mark, pal.cyan.alpha(a.focus));
            }
        }
    }
    d
}

/// `pts` in a `w` × `h` box that's turned by `by`, turned back as far as it's wider than [`WIDE`].
fn levelled(pts: Vec<[f32; 2]>, by: f32, [w, h]: [f32; 2]) -> Vec<[f32; 2]> {
    if w <= WIDE {
        return pts;
    }
    turned(&pts, by * (WIDE / w - 1.0), w / 2.0, h / 2.0)
}

/// A tab's drawing on its plate `q`: the red wiped over all of it from its left side, at the plate's own
/// lean; the zigzag under its label; the keyboard's sliver along its foot, clear of the edge.
fn on_plate(pal: Palette, a: Shown, q: &[[f32; 2]; 4], w: f32, h: f32) -> Drawing {
    let mut d = Drawing::new();
    if a.band > 0.001 {
        let at = -4.0 + (w + 12.0) * a.band.clamp(0.0, 1.0);
        let wiped = clip_convex(q, &[[-30.0, -8.0], [at + 4.0, -8.0], [at - 4.0, h + 8.0], [-30.0, h + 8.0]]);
        if wiped.len() > 2 {
            d = d.fill(wiped, pal.primary.alpha(a.strength));
        }
    }
    if a.hover > 0.001 {
        d = Zigzag { x0: 13.5, x1: w - 13.5, y: h - 6.5, pitch: 6.0, amp: 2.5 }.draw(d, 2.0, pal.primary_on_black.alpha(a.hover));
    }
    if a.focus > 0.001 {
        d = d.fill(vec![[5.0, h - 5.0], [w - 7.0, h - 5.5], [w - 8.0, h - 3.0], [4.5, h - 1.5]], pal.cyan.alpha(a.focus));
    }
    d
}

/// How much the sides of a row's or an item's band lean, for `seed`.
fn band_lean(seed: u32) -> f32 {
    3.2 + 4.8 * noise(seed)
}

/// Where the band's nose (its left point) is knocked to for `seed`: up to 2 points in from its
/// leftmost place, and up to 2.5 points above or below the middle's line.
fn nose(seed: u32) -> [f32; 2] {
    [2.0 * noise(seed.wrapping_add(101)), 5.0 * noise(seed.wrapping_add(211)) - 2.5]
}

/// A row's or an item's band over the `w` × `h` box at full stretch, cut as `seed` has it (its
/// sides' lean and its nose), as far out as `reach` says: its wedge's point, the leftmost of its corners, and
/// its right end, slanted
/// back by 6–11 points at its foot, so it still covers what sits at the row's right end (the last column's
/// text, a folder row's ›), which takes the band's ink. The band's small tilt keeps both whole.
pub(super) fn band(w: f32, h: f32, seed: u32, reach: Reach) -> [[f32; 2]; 5] {
    let (left, right) = (reach.left, w + reach.right);
    let (lean, [dx, dy]) = (band_lean(seed), nose(seed));
    [
        [left + dx, h / 2.0 + 2.0 + dy],
        [left + 12.0 + lean, 2.0],
        [right, 0.0],
        [right - 3.0 - lean, h - 3.0],
        [left + 10.0 + 0.3 * lean, h - 1.0],
    ]
}

/// The band's cyan sliver under its right part at the time `t`, its corners never resting, at full
/// stretch: its rightmost reach (the living quad's: 1.8 + 1.2 times 4 points) as far right as the
/// band's top corner ([`band`]).
fn sliver(w: f32, h: f32, t: f32, seed: u32, reach: Reach) -> Vec<[f32; 2]> {
    let out = 4.0;
    // In a menu it stands still, so it keeps clear of the band's top edge, where it would show as a stray hairline.
    let down = if reach.past() { 8.0 } else { 5.0 };
    moved(&living(w * 0.4 + reach.right - 3.0 * out, h - 10.0, out, t, seed), w * 0.6, down)
}

/// A shard pointing at a row from its left, `h` tall: its leftmost point is a point inside the row.
pub(super) fn shard(h: f32, seed: u32) -> Vec<[f32; 2]> {
    let shard = blade(10.0, h - 16.0, 3.2, seed);
    let left = shard.iter().map(|p| p[0]).fold(f32::MAX, f32::min);
    moved(&shard, 1.0 - left, 8.0)
}

/// A row's shard beside a folding title's chevron: its point in the `h` tall box's room before the chevron, and taller
/// than the box alone would have it.
fn title_shard(h: f32, seed: u32) -> Vec<[f32; 2]> {
    let shard = shard(h + 4.0, seed);
    let right = shard.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
    moved(&shard, 3.0 - right, -2.0)
}

/// A tab's or a segment's keyboard mark under the `w` × `h` box: a thin cyan sliver along its
/// foot, 4 points tall at its left end and 2 at its right, slanting up a little to the right.
fn foot(w: f32, h: f32) -> Vec<[f32; 2]> {
    vec![[-2.0, h + 0.5], [w - 6.0, h - 1.5], [w - 7.0, h + 2.5], [-3.0, h + 3.0]]
}

/// A tab's or a segment's slab over the `w` × `h` box, its sides leaning by `lean`, wiped in to
/// `k` (0–1, past 1 on the slam, which stretches it): the whole cut shown up to where the wipe is,
/// so however little shows, it keeps its shape and its sides never cross.
fn slab(w: f32, h: f32, lean: f32, k: f32) -> Vec<[f32; 2]> {
    let stretch = k.max(1.0);
    let cut: Vec<[f32; 2]> = [[6.0, 2.0], [w + 4.0 - lean, 0.0], [w - 4.0, h - 3.0], [-4.0 + lean * 0.2, h - 1.0]]
        .into_iter()
        .map(|p| [p[0] * stretch, p[1]])
        .collect();
    // From its leftmost point (-4 + lean / 5, lean at least 2.4) at 0 to past its rightmost (w + 1,
    // stretched on the slam) from 1.
    let edge = -4.0 + (w + 8.0) * k.max(0.0);
    clip_convex(&cut, &[[-8.0, -4.0], [edge, -4.0], [edge, h + 4.0], [-8.0, h + 4.0]])
}

/// The thin line between a row and the one above it, `side` points of the row being room past its list. It
/// stays put as the row steps, and lies under every band.
fn line(pal: Palette, side: f32) -> El {
    const IN: f32 = 10.0;
    super::backdrop::behind(el().key("line").h(1.0).fill(pal.row_line).pin(Some(side + IN), Some(0.0), Some(side + IN), None))
}

/// The Highlight's slot ([`kit::blocks::Highlight`]).
pub fn highlight(pal: Palette, ui: &Ui, h: &HighlightData, content: El, wiring: &HighlightWiring) -> El {
    let f = h.flags;
    let key = h.key;
    // What's chosen: the selected one. A segment whose group slides an indicator leaves its
    // selection to the indicator.
    let chosen = f.selected && !(h.slides && !h.indicator);
    // Whether the pointer shows on it.
    let hovers = !chosen && !f.off && !h.indicator;
    let band_seed = {
        let memory = ui.local::<Activations>(&format!("{key}\u{0}thieves-highlight"));
        let mut m = memory.borrow_mut();
        if chosen && !m.chosen {
            m.choices += 1;
        }
        m.chosen = chosen;
        activation_seed(&format!("{key}/band"), m.choices)
    };
    let in_list = matches!(h.shape, Shape::Row | Shape::Item);
    // The rows of a list step right as the game's lists do, and in on the hover. A grid's stay in their columns.
    let steps = h.shape == Shape::Row && h.index.is_some();
    let index = h.index.unwrap_or(0);
    let doing = Doing {
        chosen,
        hovered: f.hovered && hovers,
        focused: f.focused && !h.indicator,
        still: ui.reduced_motion(),
        tilt: if in_list { tilt(band_seed, 0.0032, 0.0096) } else { 0.0 },
        step: steps.then(|| step(index)),
        end_room: h.end_room,
    };
    let springs = ui.moves::<Springs>(key, |s| s.does(doing));
    // A table has many rows, and the pointer crosses them fast: it moves them with no view built.
    let table = steps && h.end_room > 0.0;
    if table {
        wiring.moves_on_hover(&springs, move |s, over| s.does(Doing { hovered: over && hovers, ..doing }));
    }
    // A row in a list that gives it room past its edges: its content's first and last `bleed`
    // points are that room, and the drawing is about the box inside them.
    let side = if h.shape == Shape::Row { h.bleed.max(0.0) } else { 0.0 };
    let reach = if h.over_edge {
        Reach::over_edge(h.room)
    } else {
        Reach::within(if ui.ground() == Ground::Panel { h.room.max(0.0) } else { 0.0 })
    };
    // On a float and on a dialog, where the words start near the left end, the drawing reaches past the item or the row,
    // into the room its list leaves it there; a menu's band does by itself ([`Reach::over_edge`]).
    let floats = in_list && ui.ground() != Ground::Panel && !reach.past();
    let past = |most: f32| if floats { h.room.clamp(0.0, most) } else { 0.0 };
    let [left, right] = FLOATS.map(|most| side - past(most));
    let cut = Cut {
        shape: h.shape,
        band_seed,
        hover_seed: key_seed(&format!("{key}/hover")),
        focus_seed: key_seed(key),
        reach,
        wave: if h.shape == Shape::Row && past(EDGE) > 0.0 { EDGE } else { 0.0 },
        plate: (h.shape == Shape::Tab && ui.ground() == Ground::Main).then_some(index),
    };

    // On a tab, from a little under the bar's top: the tab is as tall as the bar.
    let top = if h.shape == Shape::Tab && cut.plate.is_none() { 4.0 } else { 0.0 };
    // While it's on its way, it's drawn from its springs as it's painted, and the view isn't built again
    // for it; nor for the band's sliver, which moves for as long as the band shows, but stands still while
    // the window reduces motion or saves power, and in a menu, which is open for a moment. At rest it's a plain drawing, which costs nothing to keep;
    // a table's row, which the pointer may set off, is drawn again only as its own springs move.
    let on_its_way = springs.borrow().on_its_way();
    let sliver_moves = in_list && !ui.still() && !reach.past();
    let banded = chosen || springs.borrow().at.band > 0.001;
    let drawing = if table && !(banded && sliver_moves) {
        let now = springs.clone();
        canvas_with_live(&springs.borrow().rev, move |[w, h], _, _| draw(pal, cut, now.borrow().at, 0.0, w, h))
    } else if on_its_way || (sliver_moves && banded) {
        let (now, then) = (springs.clone(), springs.clone());
        let next = move |_| if sliver_moves && then.borrow().at.band > 0.001 { 0.0 } else { f64::INFINITY };
        ui.canvas_on_clock(next, move |[w, h], t, _| draw(pal, cut, now.borrow().at, if sliver_moves { t as f32 } else { 0.0 }, w, h))
    } else {
        let at = springs.borrow().at;
        canvas_with(move |[w, h], _| draw(pal, cut, at, 0.0, w, h))
    };
    // Behind the content, and never taking the pointer: the drawing, turned on a row or an item.
    let behind = el().pin(Some(left), Some(top), Some(right), Some(0.0)).instant_changes().paint_order(-1).inert();
    let behind = match &springs.borrow().turned {
        turned if on_its_way && in_list => behind.live_rotation(turned),
        turned => behind.rotate(turned.get()),
    };
    let behind = behind.child(drawing.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)));
    // The keyboard focus is the shard (a segment's and a tab's, the sliver), never Rune's ring.
    let content = if h.indicator { content } else { content.no_focus_ring() };
    match h.shape {
        // The whole row steps, over the empty room at its table's right end (SPEC: "Rows: step right at random
        // per row"), so its figures step with its name, and its cells stay as wide as the header's. The room at
        // each end is an element of its own, whose width Rune lays out again without the view, as it can't a padding. The content reaches
        // past both ends of its place, so it takes the pointer all over it however far it has stepped.
        Shape::Row if steps => {
            let end = |room: &Live<f32>| {
                let end = el().instant_changes();
                if on_its_way || table { end.live_width(room) } else { end.w(room.get()) }
            };
            // A row with no such room (a dialog's list) gives way at its right end, so what's there stays put.
            let lead = if floats { LEAD } else { 0.0 };
            let content = content.ml(-REACH).pl(REACH + lead).mr(-h.end_room).grow(1.0).instant_changes();
            let place = rune::row().w_full().instant_changes().a11y_clip();
            let place = match content.key_ref() {
                Some(key) => place.key(key.to_owned()),
                None => place,
            };
            let place = if ui.ground() == Ground::Panel && index > 0 { place.child(line(pal, side)) } else { place };
            let s = springs.borrow();
            // Each row is painted over the next one, whatever either is doing: a band's foot dips under its
            // row, over the next one's line.
            let place = place.paint_order(-i16::try_from(index).unwrap_or(i16::MAX));
            // Phantom's behaviour goes on the content, which is the row to accessibility, told as big as its
            // place (`a11y_clip`), so VoiceOver's outline stays put.
            let place = place.child(behind).child(end(&s.left)).child(wiring.attach(content));
            if h.end_room > 0.0 { place.child(end(&s.right)) } else { place }
        }
        // A grid's row can't step, or it would reach over the next column. So the room its shard and its band's point show
        // in is there at rest too.
        Shape::Row => content.pl(GRID_ROOM).child(behind),
        Shape::Item => content.child(behind),
        // The indicator slides between the segments as Phantom's does.
        Shape::Segment if h.indicator => content.token_motion(ui.tokens().motion.control).child(behind),
        Shape::Segment | Shape::Heading => content.child(behind),
        // As large as its plate already.
        Shape::Tab if cut.plate.is_some() => content.child(behind),
        // A tab's content is its label: the tab is the label over the bar's bottom, the drawing
        // reaching past it each side.
        Shape::Tab => rune::col().h_full().justify_end().pb(ui.spacing().tab_mark_gap + 2.0).px(TAB_REACH).child(behind).child(content),
    }
}

#[cfg(test)]
mod tests {
    use super::super::backdrop::BLACK;
    use super::*;

    /// Twice the polygon's signed area: its sign is its winding, which a cut turned inside out flips.
    fn area(pts: &[[f32; 2]]) -> f32 {
        (0..pts.len()).map(|i| pts[i][0] * pts[(i + 1) % pts.len()][1] - pts[(i + 1) % pts.len()][0] * pts[i][1]).sum()
    }

    /// The wedge's point is the band's leftmost corner, whatever its lean, and inside the row, so the list's
    /// edge never cuts it.
    #[test]
    fn a_bands_wedge_points_left_from_inside_the_row() {
        for seed in 0..64 {
            for out in [0.0, BLACK] {
                let b = band(600.0, 28.0, seed, Reach::within(out));
                assert!(b[1..].iter().all(|p| p[0] > b[0][0] + 1.0), "seed {seed}, room {out}: the point is the leftmost: {b:?}");
                assert!(b[0][0] > 0.0, "seed {seed}, room {out}: the point is inside the row: {b:?}");
            }
        }
    }

    /// On a panel the band covers its row to where the last column's text ends, down to the foot of its letters.
    #[test]
    fn a_band_on_a_panel_covers_the_last_columns_text() {
        let (w, h) = (600.0, 28.0);
        // Its letters end at least 6 points over the row's foot.
        let (text, foot) = (w - super::super::CELL_PAD, h - 6.0);
        for seed in 0..64 {
            let b = band(w, h, seed, Reach::within(BLACK));
            let end = b[2][0] + (b[3][0] - b[2][0]) * (foot - b[2][1]) / (b[3][1] - b[2][1]);
            assert!(b[2][0].min(end) >= text + 1.0, "seed {seed}: a text ending at {text} runs off {b:?}");
        }
    }

    /// What a row draws ends inside its box, and at the right inside the room its list gives it, so no edge
    /// cuts it flat (the user, `fc196a2b`): the band's ends, its sliver whatever the time, and the shards'
    /// left points.
    #[test]
    fn a_rows_band_sliver_and_shards_stay_inside_the_room_they_have() {
        let (w, h) = (600.0, 28.0);
        for seed in 0..64 {
            for out in [0.0, BLACK] {
                let at = format!("room {out}, seed {seed}");
                let b = band(w, h, seed, Reach::within(out));
                let right = b.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
                assert!(right <= w + out - EDGE + 1e-3, "{at}: the band reaches {right}");
                for t in [0.0, 0.3, 1.1, 2.7, 9.4] {
                    let right = sliver(w, h, t, seed, Reach::within(out)).iter().map(|p| p[0]).fold(f32::MIN, f32::max);
                    assert!(right <= w - EDGE + out + 1e-3, "{at}, t {t}: the sliver reaches {right}");
                }
            }
            let left = shard(h, seed).iter().map(|p| p[0]).fold(f32::MAX, f32::min);
            assert!((left - 1.0).abs() < 1e-3, "seed {seed}: the shard reaches {left}");
        }
    }

    /// In a window wider than usual the band's ends rise and fall no more than in the usual one, whatever the tilt and
    /// whichever way, so the figures at its right end keep off its edge (#1864).
    #[test]
    fn a_wide_rows_band_rises_no_further_than_a_usual_ones() {
        let h = 28.0;
        for seed in 0..64 {
            let by = tilt(seed, 0.0032, 0.0096);
            let corners = |w: f32| {
                let drawn = levelled(band(w, h, seed, Reach::within(BLACK)).to_vec(), by, [w, h]);
                turned(&drawn, by, w / 2.0, h / 2.0)
            };
            let usual = corners(WIDE);
            assert_eq!(usual, turned(&band(WIDE, h, seed, Reach::within(BLACK)), by, WIDE / 2.0, h / 2.0), "seed {seed}: as it was");
            for w in [1200.0, 1600.0, 2560.0] {
                for (i, (wide, usual)) in corners(w).iter().zip(&usual).enumerate() {
                    assert!((wide[1] - usual[1]).abs() < 0.2, "seed {seed}, {w} wide, corner {i}: {wide:?}, {usual:?}");
                }
            }
        }
    }

    /// A band comes in at full strength from its first point, and is gone before it's a thin strip as it draws back
    /// (the user, 2026-12-27).
    #[test]
    fn a_band_slams_in_whole_and_fades_only_at_the_end_of_drawing_back() {
        let mut s = Springs::default();
        let mut now = 0.0;
        let mut run = |s: &mut Springs, chosen: bool| {
            s.doing.chosen = chosen;
            let mut seen = Vec::new();
            for _ in 0..90 {
                now += 1.0 / 120.0;
                s.step(now);
                seen.push((s.at.band, s.at.strength));
            }
            seen
        };
        assert!(run(&mut s, true).iter().all(|&(_, strength)| strength == 1.0), "it comes in whole");
        let back = run(&mut s, false);
        for &(band, strength) in &back {
            assert!(band < 0.35 || strength == 1.0, "{band} of it left: still whole, not {strength}");
            assert!(band > 0.05 || strength == 0.0, "{band} of it left: gone, not {strength}");
        }
        assert!(back.iter().any(|&(_, strength)| strength > 0.0 && strength < 1.0), "it fades, it doesn't just go");
    }

    /// The glitch the user saw on Info: the slab drawing back ran past its tab's left edge, turned
    /// inside out, as its corners' offsets didn't shrink with it.
    #[test]
    fn a_slab_wiping_in_or_out_keeps_its_shape_and_never_turns_inside_out() {
        let (w, h) = (56.0, 24.0);
        for lean in [2.4, 4.0, 5.6] {
            let whole = slab(w, h, lean, 1.0);
            assert_eq!(slab(w, h, lean, 1.2).len(), 4, "lean {lean}: the slam stretches it, whole");
            for i in 0..=120 {
                let k = i as f32 / 100.0;
                let shown = slab(w, h, lean, k);
                if shown.len() < 3 {
                    continue;
                }
                assert!(area(&shown) * area(&whole) > 0.0, "lean {lean}, k {k}: turned inside out: {shown:?}");
                let left = shown.iter().map(|p| p[0]).fold(f32::MAX, f32::min);
                let right = shown.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
                assert!(left >= -4.0 * k.max(1.0), "lean {lean}, k {k}: past the tab's left edge at {left}");
                assert!(right <= -4.0 + (w + 8.0) * k + 1e-3, "lean {lean}, k {k}: ahead of the wipe at {right}");
            }
            assert!(slab(w, h, lean, 0.0).len() < 3, "lean {lean}: nothing at 0");
        }
    }
}
