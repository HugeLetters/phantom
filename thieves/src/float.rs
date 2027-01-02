//! What floats over a window in Phantom Thieves ([SPEC: Floating](../../design/persona5/SPEC.md#floating)):
//! the notices' popover and the color picker a sheet of the black paper ([`super::paper`]) in its off-white
//! rim, which pops out of its tail; the command palette a more ragged one, which drops from behind its tilted
//! search bar; a tooltip a tilted off-white slip, torn all round, that drops into place; a menu a straight black
//! panel with two corners cut, which its lit row's band reaches out of ([`super::highlight`]).

use std::cell::Cell;
use std::rc::Rc;

use rune::{El, Live, Shadow, Shape, Transition};

use super::backdrop::kept;
use super::cut::Cut;
use super::palette::Palette;
use super::paper::{Edge, Paper, RIM, Side, depth};
use super::shapes::{inflate, key_seed, loose, moved};
use super::surface;
use kit::style::spacing::PaletteRoom;
use kit::{BackdropData, Float, Moves, PaletteParts, Ui};
use kit::{Tokens, style::Sides};

/// How long one takes to leave.
pub const CLOSES: f32 = 0.12;
/// How far the popover's tail reaches below it, its rim included.
pub const TAIL: f32 = 20.0;
/// How wide a slip's words get: as many letters to a line as Phantom's, which are narrower.
pub const NOTE: f32 = 340.0;
/// How far apart a slip's bends are.
const TORN: f32 = 9.0;
/// How a slip lies, up to this wide. A wider one lies flatter: its end rises no further, clear of its control.
const TILT: f32 = -0.03;
const TILTED: f32 = 400.0;

/// What's on the black paper: off-white, as on a dialog. A box Rune draws there itself is a straight black one in an
/// off-white line.
pub fn raised(pal: Palette, tokens: Tokens) -> Tokens {
    let mut t = surface::tokens(pal, tokens);
    let k = &mut t.kit;
    (k.c.surface_raised, k.c.std_border) = (pal.black, pal.paper);
    // The palette's sheet: what a stuck heading lies on.
    k.c.layer_01 = pal.black;
    (k.c.text_weak, k.c.text_muted, k.c.text_faint) = (pal.raised_muted, pal.raised_muted, pal.raised_muted);
    (k.radius.sm, k.radius.md, k.radius.lg) = (0.0, 0.0, 0.0);
    // A menu's separators, its ticks and arrows.
    (k.c.border_muted, t.colors.menu_marks) = (pal.menu_rule, Some(pal.primary_on_black));
    let shadow = vec![Shadow { x: 8.0, y: 8.0, color: pal.black, ..Default::default() }];
    (k.elevation.md, k.elevation.overlay) = (shadow.clone(), shadow);
    (t.colors.raised_fill, t.colors.raised_edge, t.colors.border_on_page) = (pal.black, pal.paper, pal.paper);
    t
}

/// What's on a slip: black.
pub fn slip(pal: Palette, tokens: Tokens) -> Tokens {
    let mut t = surface::tokens(pal, tokens);
    let c = &mut t.kit.c;
    (c.text_strong, c.text_base, c.icon_base) = (pal.black, pal.black, pal.black);
    (c.text_weak, c.text_muted, c.text_faint) = (pal.slip_muted, pal.slip_muted, pal.slip_muted);
    (c.danger.icon, c.danger.fg) = (pal.wrong, pal.error_on_paper);
    // The yellow can't be read on off-white.
    (c.warning.icon, c.warning.fg) = (pal.black, pal.black);
    t
}

/// How one lies on its way in and out: Rune moves it as it's painted, with no view built for it.
#[derive(Clone)]
struct Pose {
    by: Live<[f32; 2]>,
    shows: Live<f32>,
    scale: Live<f32>,
    turn: Live<f32>,
    /// The palette's search bar's own.
    bar_by: Live<[f32; 2]>,
    bar_shows: Live<f32>,
}

impl Default for Pose {
    fn default() -> Pose {
        let [by, bar_by] = [(); 2].map(|()| Live::new([0.0; 2]));
        let [shows, scale, turn, bar_shows] = [1.0, 1.0, 0.0, 1.0].map(Live::new);
        Pose { by, shows, scale, turn, bar_by, bar_shows }
    }
}

/// One on its way in since it came, and how far gone it is, and what lays it as it is so many seconds after it came and so far gone.
#[derive(Clone, Default)]
struct Coming {
    since: Option<f64>,
    u: f32,
    gone: Rc<Cell<f32>>,
    pose: Pose,
    lay: Option<Lay>,
}

type Lay = Rc<dyn Fn(&Pose, f32, f32)>;

impl Coming {
    fn laid(&self) {
        if let Some(lay) = &self.lay {
            lay(&self.pose, self.u, self.gone.get());
        }
    }
}

impl Moves for Coming {
    fn step(&mut self, now: f64) -> bool {
        if self.u < COMES {
            self.u = (now - *self.since.get_or_insert(now)) as f32;
        }
        self.laid();
        self.u < COMES
    }
}

/// Moves `d` on, in and out: `lay` lays it as it is so many seconds after it came and so far gone, from now on. Its pose, and
/// whether it's still coming.
fn come(ui: &Ui, d: &BackdropData, lay: impl Fn(&Pose, f32, f32) + 'static) -> (Pose, bool) {
    let coming = ui.moves::<Coming>(d.key, |c| {
        if ui.reduced_motion() {
            c.u = COMES;
        }
        c.lay = Some(Rc::new(lay));
    });
    let leaves = coming.clone();
    d.gone.follow(move |gone| {
        let coming = leaves.borrow();
        coming.gone.set(gone);
        coming.laid();
    });
    let coming = coming.borrow();
    (coming.pose.clone(), coming.on_its_way())
}

/// How the palette lies: its search bar 36 points tall, 17 wider than the sheet each side and 4 higher, its icon and
/// its text where the sketch has them; then the rows, 12 points in from the sheet's edges, and in each heading's line a
/// strip 23 tall, half a point below the middle so that its loose edges stay in the line.
pub const PALETTE_ROOM: PaletteRoom = PaletteRoom {
    search: 36.0,
    search_past: Sides { left: 17.0, top: 4.0, right: 17.0, bottom: 0.0 },
    search_pad: Sides { left: 14.0, top: 0.0, right: 20.0, bottom: 0.0 },
    search_gap: 0.0,
    list: Sides { left: 0.0, top: 10.0, right: 0.0, bottom: 10.0 },
    rows: Sides { left: 12.0, top: 5.0, right: 12.0, bottom: 0.0 },
    heading: Sides { left: 14.0, top: 0.5, right: 14.0, bottom: 0.0 },
    under: 34.0,
};

/// How long one takes to come, at most.
const COMES: f32 = 0.28;

/// A menu's cut corners, its rim, and where its shadow falls.
const CORNER: f32 = 10.0;
const MENU_RIM: f32 = 2.5;
const MENU_SHADOW: [f32; 2] = [7.0, 6.0];
/// A menu's room over its first row and under its last, and round a separator: over and under it, and at its ends.
pub const MENU_PAD: f32 = 6.0;
pub const MENU_RULE: [f32; 2] = [4.0, 10.0];
/// How far that separator is turned: about 2 points over the width of a menu.
pub const MENU_RULE_TURN: f32 = -0.007;
/// Under a scale bound to a value, Rune sets type at the nearest of a few sizes: from here up at its own, as under one that
/// the view gives. Until then the view is built for each frame.
const SET: f32 = 0.92;
/// How far a submenu slides as it comes and goes.
const SUB_SLIDE: f32 = 14.0;

/// `el` on its paper, as it lies now.
pub fn float(pal: Palette, ui: &Ui, d: &BackdropData, kind: Float, el: El) -> El {
    if kind == Float::Palette {
        return palette(pal, ui, d, el);
    }
    let seed = key_seed(d.key);
    let sheet = kept(pal, ui, d.key, move |w, h| match kind {
        Float::Popover { tail } => sheet(pal, w, h, seed, tail),
        Float::Menu { .. } => panel(pal, w, h),
        Float::Palette | Float::Tip => torn(pal, w, h, seed),
    });
    let flat = d.width.map_or(1.0, |w| (TILTED / w).min(1.0));
    // A popover alone shrinks as it leaves.
    let shrunk = move |gone: f32| if matches!(kind, Float::Popover { .. }) { 1.0 - 0.06 * ease_out(gone) } else { 1.0 };
    let (pose, coming) = come(ui, d, move |pose, u, gone| {
        let (shrunk, gone) = (shrunk(gone), ease_out(gone));
        // Never quite 0: Rune takes what's at 0 as hidden, and the focus would miss it.
        pose.shows.set((ease_out(u / 0.06) * (1.0 - gone)).max(0.001));
        match kind {
            // One that had come shrinks by a value of its own, below, and this one rests at 1: what's left of it in a sheet
            // that leaves is still bound to it, and goes by the sheet's alone.
            Float::Popover { .. } => {
                let rests = u >= COMES && pose.scale.get() == 1.0;
                pose.scale.set(if rests { 1.0 } else { (0.6 + 0.4 * snap(u / COMES)) * shrunk })
            }
            Float::Menu { sub: false, .. } => pose.scale.set(0.86 + 0.14 * snap(u / 0.22)),
            Float::Menu { sub: true, left, .. } => {
                let from = if left { SUB_SLIDE } else { -SUB_SLIDE };
                pose.by.set([from * (1.0 - ease_out(u / 0.14) * (1.0 - gone)), 0.0])
            }
            Float::Palette | Float::Tip => {
                let to_go = 1.0 - snap(u / 0.26);
                pose.by.set([0.0, -6.0 * to_go]);
                pose.turn.set((TILT - 0.06 * to_go) * flat)
            }
        };
    });
    let el = el.child(sheet).live_opacity(&pose.shows).instant_changes().transition(Transition::none()).pixel_snap(false);
    let scaled = |el: El| {
        let (k, leaves) = (pose.scale.get(), !d.gone.rests());
        if leaves && !coming {
            return el.live_scale(&d.gone.live(shrunk));
        }
        // Closed as it still came, it may shrink past `SET` again.
        if coming && (leaves || k < SET) {
            ui.clock();
        }
        if coming && k >= SET {
            return el.live_scale(&pose.scale);
        }
        el.scale(k)
    };
    // In a box of its own, whose scale is what it hangs on's: a dialog that opens carries its popups along.
    let el = match kind {
        // It grows from its tail's tip, near its left end, or from its middle.
        Float::Popover { tail } => {
            let (x, y) = if tail.is_some() { (0.045, 1.0) } else { (0.5, 0.5) };
            scaled(el.origin(x, y))
        }
        // Out of its corner.
        Float::Menu { sub: false, .. } => scaled(el.origin(0.0, 0.0)),
        // Sideways over its item, from the item's side, and back.
        Float::Menu { sub: true, .. } => el.live_offset(&pose.by),
        Float::Palette | Float::Tip => el.origin(0.1, 0.0).live_offset(&pose.by).live_rotation(&pose.turn),
    };
    rune::el().child(el)
}

fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

/// Eases out, past 1 by a tenth and back.
fn snap(x: f32) -> f32 {
    let (x, over) = (x.clamp(0.0, 1.0) - 1.0, 1.9);
    1.0 + (over + 1.0) * x.powi(3) + over * x * x
}

/// Paper over a `w` × `h` box, its edges wandering as far into the box as out of it.
fn cut(w: f32, h: f32, every: f32, seed: u32, up_from: Option<f32>) -> Paper {
    let half = depth(1.0) / 2.0;
    let edges = Side::ALL.map(|side| Edge { every, ..Edge::of(seed, side) });
    Paper { ragged: 1.0, left: half, right: w - half, top: [half; 2], foot: h - half, edges, up_from }
}

/// A popover's sheet, the tip of its tail, if it has one, `tail` in from its left end.
fn sheet(pal: Palette, w: f32, h: f32, seed: u32, tail: Option<f32>) -> Shape {
    // One with a tail grows up from it.
    let outline = cut(w, h, Edge::EVERY, seed, tail.map(|_| h)).outline();
    let point = tail.map(|tip| [[tip - 16.0, h - 4.0], [tip + 16.0, h - 4.0], [tip, h + 18.0]]);
    let shape = Shape::new().cut(moved(&outline.face, 8.0, 7.0), pal.black);
    let shape = point.iter().fold(shape, |shape, point| shape.fill(inflate(point, RIM), pal.paper));
    let shape = shape.cut(inflate(&outline.face, RIM / 2.0), pal.black);
    let shape = Side::ALL.into_iter().fold(shape, |shape, side| outline.band(shape, side, [0.0, RIM], pal.paper));
    point.into_iter().fold(shape, |shape, point| shape.fill(point.to_vec(), pal.black))
}

/// A menu's panel: straight, its top left and bottom right corners cut.
fn panel(pal: Palette, w: f32, h: f32) -> Shape {
    let c = CORNER;
    let face = [[c, 0.0], [w, 0.0], [w, h - c], [w - c, h], [0.0, h], [0.0, c]];
    // Only what shows past the panel: what's under it would be shaded for nothing.
    let [dx, dy] = MENU_SHADOW;
    let past = [[w, dy], [w + dx, dy], [w + dx, h + dy - c], [w + dx - c, h + dy], [dx, h + dy], [dx, h], [w - c, h], [w, h - c]];
    Shape::new().fill(past.to_vec(), pal.menu_shadow).cut(inflate(&face, MENU_RIM), pal.paper).cut(face.to_vec(), pal.black)
}

fn torn(pal: Palette, w: f32, h: f32, seed: u32) -> Shape {
    let face = cut(w, h, TORN, seed, None).outline().face;
    Shape::new().cut(moved(&face, 3.0, 3.0), pal.black).cut(face, pal.paper)
}

/// How ragged the palette's sheet is: as the panes.
const PALETTE: f32 = 1.6;
/// How far over its rows the sheet starts, behind the search bar's middle, and how far under the bar's middle
/// what shows of it is cut off while it moves.
const BEHIND: f32 = 15.0;
const FROM: f32 = 20.0;
/// The room round the sheet that isn't cut: its rim and its shadow.
const CLEAR: f32 = 40.0;
/// How the search bar lies.
const BAR: f32 = -0.012;

/// The palette: the search bar slides in from the left, the sheet drops from behind it; and back, the sheet first.
fn palette(pal: Palette, ui: &Ui, d: &BackdropData, el: El) -> El {
    let seed = key_seed(d.key);
    let PaletteParts { frame, search, rows, height } = PaletteParts::of(el);
    // Nothing of the sheet shows in its first frame, which lays it out: the next one's view knows how tall it is.
    let tall = height.unwrap_or_else(|| {
        ui.clock();
        300.0
    });
    let (pose, coming) = come(ui, d, move |pose, u, gone| {
        // Seconds after it was closed.
        let v = gone * CLOSES;
        let shown = |opacity: f32| opacity.clamp(0.001, 1.0);
        pose.bar_by.set([-46.0 * (1.0 - snap(u / 0.13)) - 30.0 * (v / 0.11).min(1.0).powi(2), 0.0]);
        pose.bar_shows.set(shown(ease_out(u / 0.04) * (1.0 - ease_out((v - 0.04) / 0.07))));
        let up = 1.0 - snap((u - 0.02) / 0.17) + (v / 0.09).min(1.0).powi(2);
        pose.by.set([0.0, -0.3 * tall * up]);
        pose.shows.set(shown(ease_out((u - 0.02) / 0.05) * (1.0 - v / 0.09)));
    });
    let bar = {
        // Over the sheet, though it's before it to the keys and to a screen reader.
        rune::col()
            .self_stretch()
            .child(search)
            .live_offset(&pose.bar_by)
            .live_opacity(&pose.bar_shows)
            .paint_order(1)
            .instant_changes()
            .transition(Transition::none())
    };
    let sheet = kept(pal, ui, d.key, move |w, h| dropped(pal, w, h, seed)).pin(Some(0.0), Some(-BEHIND), Some(0.0), Some(0.0));
    let rows = rune::col().w_full().min_h(0.0).shrink().child(sheet).child(rows);
    let rows = rows.live_offset(&pose.by).live_opacity(&pose.shows).instant_changes().transition(Transition::none());
    // It comes from behind the bar: nothing of it shows over the bar's middle.
    let behind = rune::col().self_stretch().min_h(0.0).shrink().transition(Transition::none());
    let behind = behind.mx(-CLEAR).px(CLEAR).mt(-FROM).pt(FROM).mb(-CLEAR).pb(CLEAR);
    let behind = if coming || !d.gone.rests() { behind.clip_rounded(0.0) } else { behind };
    frame.child(bar).child(behind.child(rows)).transition(Transition::none()).pixel_snap(false)
}

/// The palette's sheet.
fn dropped(pal: Palette, w: f32, h: f32, seed: u32) -> Shape {
    let half = depth(PALETTE) / 2.0;
    let edges = Side::ALL.map(|side| Edge::of(seed, side));
    let outline = Paper { ragged: PALETTE, left: half, right: w - half, top: [half; 2], foot: h - half, edges, up_from: None }.outline();
    // Its shadow is see-through, so only what shows of it is drawn, past the right side and under the foot, in two
    // pieces that don't overlap: all of it would shade the sheet's box a dozen times over (`cut.rs`).
    let (inside, shadow) = ((w - 12.0).round(), pal.black.alpha(0.8));
    let mut side = moved(&outline.side(Side::Right, 0.0), 9.0, 8.0);
    let [first, last] = [side[0][1], side[side.len() - 1][1]];
    side.extend([[inside, last], [inside, first]]);
    let mut foot: Vec<_> = moved(&outline.side(Side::Foot, 0.0), 9.0, 8.0).into_iter().filter(|p| p[0] < inside).collect();
    let end = foot[foot.len() - 1][0];
    foot.extend([[end, h - 6.0], [inside, h - 6.0], [inside, last]]);
    let shape = Shape::new().fill(side, shadow).fill(foot, shadow).cut(inflate(&outline.face, RIM / 2.0), pal.black);
    Side::ALL.into_iter().fold(shape, |shape, side| outline.band(shape, side, [0.0, RIM], pal.paper))
}

/// The palette's search row `el` on its bar: the text field's slab ([`super::field`]), larger, turned with what's in
/// it. Rune finds the letter under the pointer in it as it's drawn (`tests/shaped.rs`).
pub fn search(pal: Palette, ui: &Ui, d: &BackdropData, el: El) -> El {
    let slab = kept(pal, ui, d.key, move |w, h| {
        let slab = loose(w, h, 7.0, 41);
        let shape = Shape::new().cut(moved(&slab, 6.0, 5.0), pal.cyan).cut(inflate(&slab, 2.5), pal.black);
        shape.cut(slab, pal.paper)
    });
    el.child(slab).rotate(BAR)
}
#[cfg(test)]
mod tests {
    use super::*;

    /// A popover as tall as its notice: as it grows up from its tail no bend moves, seen from its foot.
    #[test]
    fn a_popover_grows_up_from_its_tail_and_moves_no_bend() {
        let kept = |h: f32| -> Vec<[f32; 2]> {
            let face = cut(400.0, h, Edge::EVERY, 7, Some(h)).outline().face;
            // Clear of the top, whose corners take bends in.
            face.into_iter().map(|[x, y]| [x, h - y]).filter(|p| p[1] < 90.0).collect()
        };
        let first = kept(140.0);
        assert!(first.len() > 14, "{first:?}");
        for h in 141..400 {
            let now = kept(h as f32);
            assert_eq!(now.len(), first.len(), "{h} tall");
            for (a, b) in first.iter().zip(&now) {
                assert!((a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01, "{h} tall: {a:?} went to {b:?}");
            }
        }
    }
}
