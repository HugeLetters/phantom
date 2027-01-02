//! The grounds: the sky behind each window, and over it cards of navy smoke in a lemon rim, a hand's cut in their edges. The
//! list's is thin in the middle, so the sky shows; what has more to read on it is thicker. What floats is the parent's.

use rune::{BlendMode, Color, El, LiveRev, Shape, ShapeGradient, canvas_with, canvas_with_live, el};

use super::column_title;
use super::menu;
use super::palette::{LEMON_GLOW, NIGHT, PALE_LEMON, SMOKE, TAPE};
use super::shapes::{Outline, flat, glow, jagged, moved, wave};
use super::sky::sky;
use super::{finder, floats, popover, tip};
use kit::backdrop::DrawBackdrop;
use kit::{BackdropData, Backing, Float, Ground, PanelPlace, Ui};

/// How thick a card's smoke is from its top to its foot: thicker behind the titles, thin over the sky, thick again over the heap,
/// so rows there read. The list's while the details are open below it and it ends over the sky, the list's when it's all there
/// is and ends over the heap, and that under the details, which lie over the heap nearly whole.
const LIST: &[(f32, f32)] = &[(0.0, 0.46), (0.3, 0.31), (0.6, 0.16), (0.8, 0.16), (1.0, 0.53)];
const WHOLE: &[(f32, f32)] = &[(0.0, 0.46), (0.3, 0.31), (0.5, 0.21), (0.6, 0.34), (0.8, 0.71), (1.0, 0.71)];
const DETAILS: &[(f32, f32)] = &[(0.0, 0.46), (0.12, 0.4), (0.27, 0.56), (0.42, 0.71), (1.0, 0.71)];
/// Under a card of Settings: the night shows through it.
pub(super) const CARD: f32 = 0.38;
/// The most each channel of what's behind a card shows. The night is darker but for its stars; the heap is dimmed to what words can be
/// read on, wherever the card is scrolled to.
pub(super) const BRIGHTEST: u32 = 0x9696c8;

/// The Backdrop's slot; the parent's, `floats`, draws what floats.
pub fn backdrop(ui: &Ui, d: &BackdropData, el: El, floats: &DrawBackdrop) -> El {
    let smoke = Color::srgb(SMOKE);
    match d.backing {
        Backing::Window(_) => el.fill(Color::srgb(NIGHT)).child(sky(ui, d.key)),
        Backing::Panel(place @ (PanelPlace::Above | PanelPlace::Below)) => {
            let el = if d.bleeds { el } else { el.clip_rounded(0.0) };
            // With only the toolbar and the status bar's room to spare, the list is alone in its window.
            let high = ui.window_size().map_or(600.0, |size| <[f32; 2]>::from(size)[1]);
            let smoke = match place {
                PanelPlace::Below => smoky(|_| DETAILS),
                _ => smoky(move |h| if high - h < 120.0 { WHOLE } else { LIST }),
            };
            el.child(smoke).child(rim(ui, d.key, !d.bleeds))
        }
        Backing::Panel(PanelPlace::Foot) => el.child(foot(ui)),
        // A theme's editor's rows lie on the sheet's own glass.
        Backing::Card if d.beside.is_some() => el,
        Backing::Card => {
            let dimmed = rune::el().fill(Color::srgb(BRIGHTEST)).blend_mode(BlendMode::Darken);
            let smoke = rune::el().fill(smoke.alpha(CARD));
            el.child(behind(dimmed).paint_order(-3)).child(behind(smoke).paint_order(-2)).child(rim(ui, d.key, false))
        }
        Backing::Row | Backing::Joined { .. } | Backing::Heading | Backing::Cut { .. } => el,
        Backing::ScrollThumb => menu::thumb(el),
        Backing::Header => el.child(behind(canvas_with(|size, _| column_title::strip(size)))),
        Backing::Rule if ui.ground() == Ground::Raised => menu::rule(el),
        Backing::Float(Float::Menu { sub, holds_sub, .. }) => menu::pane(ui, d, el, [sub, holds_sub]),
        // A tooltip. A note that says why something isn't allowed is the parent's.
        Backing::Float(Float::Tip) if d.key.starts_with("hover-tip") || !floats::refuses(&el) => tip::tip(ui, d, el),
        Backing::Float(Float::Popover { tail }) => popover::popover(ui, d, el, tail),
        Backing::Float(Float::Palette) => finder::panel(ui, d, el),
        Backing::Search => finder::search(ui, el),
        // What else floats is the parent's, which has no exit of its own: it fades out here.
        Backing::Float(_) if !d.gone.rests() => floats(ui, d, el).live_opacity(&d.gone.live(|gone| 1.0 - gone)),
        Backing::Rule | Backing::Float(_) => floats(ui, d, el),
    }
}

/// Smoke as thick at each height of a card as `stops` for how high it is say. Each stretch between two of them is a gradient of its own, only as
/// high as it is: Rune draws one gradient of many stops as a sheet for each two, every one as large as the card.
fn smoky(stops: impl Fn(f32) -> &'static [(f32, f32)] + 'static) -> El {
    let thick = |thick: f32| Color::srgb(SMOKE).alpha(thick);
    behind(canvas_with(move |[w, h], _| {
        stops(h).windows(2).fold(Shape::new(), |shape, two| {
            // They meet between whole points, so that neither lies over the other.
            let [from, to] = [two[0].0, two[1].0].map(|at| if at < 1.0 { (h * at).round() } else { h });
            shape.rect_gradient([0.0, from, w, to - from], ShapeGradient::vertical(thick(two[0].1), thick(two[1].1)))
        })
    }))
}
/// How far a rim wanders from its box's edge, and how far apart its bends are.
const WANDER: f32 = 1.2;
const BENDS: f32 = 40.0;

/// How far a rim's glow reaches either side of it, and how strong it is there.
const GLOW: f32 = 14.0;
const STRONG: f32 = 0.22;

/// A card's rim of pale lemon and its glow, round what it's put in. The same element each time the view is built, so its
/// shape is cut again only for another size. One that `cuts` what's past its edges has its rim just within them. Each side is
/// drawn alone, and its glow in lines a point wide: one line all round, or a blurred one, would shade the whole card.
fn rim(ui: &Ui, key: &str, cuts: bool) -> El {
    let kept = ui.local::<Option<El>>(&format!("{key}\u{0}rim"));
    let mut kept = kept.borrow_mut();
    let within = if cuts { WANDER } else { 0.0 };
    kept.get_or_insert_with(|| {
        behind(canvas_with(move |[w, h], _| {
            let lines = 2 * GLOW as usize;
            let shape = (0..lines).fold(Shape::new(), |shape, line| {
                let off = line as f32 - GLOW;
                let strong = STRONG * (-(off + 0.5).powi(2) / 40.0).exp();
                let glow = Color::srgb(LEMON_GLOW).alpha(strong);
                // A ring a point wide, `at` in from the edge.
                let at = within + off;
                shape
                    .rect([at, at, w - 2.0 * at, 1.0], glow)
                    .rect([at, h - at - 1.0, w - 2.0 * at, 1.0], glow)
                    .rect([at, at + 1.0, 1.0, h - 2.0 * at - 2.0], glow)
                    .rect([w - at - 1.0, at + 1.0, 1.0, h - 2.0 * at - 2.0], glow)
            });
            let (ring, corners) = jagged(w - 2.0 * within, h - 2.0 * within, WANDER, BENDS, 77);
            let ring: Vec<[f32; 2]> = ring.into_iter().map(|at| at.map(|at| at + within)).collect();
            corners
                .windows(2)
                .map(|side| ring[side[0]..=side[1]].to_vec())
                .fold(shape, |shape, side| shape.stroke(side, 1.4, Color::srgb(PALE_LEMON)))
        }))
    })
    .clone()
}

/// The status bar's flag of cream tape, a swallowtail at its left and a point at its right: how high it is, and how far in from the
/// window's sides.
const FLAG: f32 = 26.0;
const FLAG_IN: f32 = 13.0;

/// It sways at half the pace of a chosen row's, and half as far.
fn foot(ui: &Ui) -> El {
    /// Seconds once through its loop, a whole number of its waves, and from one picture to the next, the sky's.
    const LOOP: f64 = 40.0 * std::f64::consts::TAU / 1.3;
    const PICTURE: f64 = 1.0 / 30.0;
    behind(ui.turning("foot-flag", el(), [LOOP, PICTURE], |at, _| {
        // Its outline is another in each picture, cut as it's painted. The bar is as tall as what's in it, and Rune can't build
        // the flag alone in a box like that while a menu or a tooltip is open: it would build the whole view.
        let (now, rev) = (at.live(|at| at), LiveRev::new());
        let drawn_anew = rev.clone();
        at.follow(move |_| _ = drawn_anew.bump());
        let drawn = canvas_with_live(&rev, move |[w, h], _, shape| {
            let t = f64::from(now.get()) * LOOP;
            let flag = moved(&flag(t, w - 2.0 * FLAG_IN), FLAG_IN, (h - FLAG) / 2.0 - 1.0);
            glow(shape, &flag, 6.0, Color::srgb(TAPE), 0.2).fill_gradient(flag, flat(Color::srgb(TAPE).alpha(0.88)))
        });
        drawn.w_full().h_full()
    }))
}

fn flag(t: f64, w: f32) -> Outline {
    const BENDS: usize = 20;
    const TAIL: f32 = 14.0;
    let bow = |x: f32| -3.0 * (1.0 - (2.0 * (x / w) - 1.0).powi(2));
    let edge = |y: f32, phase: f32| {
        (0..=BENDS).map(move |i| (w - 10.0) * i as f32 / BENDS as f32).map(move |x| [x, y + wave(t, 1.3, x * 0.008 + phase) + bow(x)])
    };
    let mut points: Outline = edge(1.0, 0.0).collect();
    points.push([w, FLAG * 0.5]);
    points.extend(edge(FLAG - 1.0, 1.3).rev());
    points.push([TAIL, FLAG * 0.5]);
    points
}

/// `drawing` under what else is in its parent and as large as it, taking no pointer and unheard.
pub(super) fn behind(drawing: El) -> El {
    let all = Some(0.0);
    drawing.pin(all, all, all, all).instant_changes().paint_order(-1).inert().a11y_hidden()
}
