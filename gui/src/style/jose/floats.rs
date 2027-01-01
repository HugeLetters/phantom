//! What floats over a window but for its menus ([`super::menu`]): tooltips ([`super::tip`]), the notices' popover and the
//! color picker ([`super::popover`]), and the command palette ([`super::finder`]). Here is what they share: how one comes, and their letters. Menus, their keys and the
//! glass are [`super::menu`]'s.

use std::cell::RefCell;
use std::rc::Rc;

use rune::{Color, El, Live, Shape, text};

use kit::{Amount, BackdropData, Cut, Figures, Ground, Moves, Moving, Plain, Role, TextData, TextSize, Tokens, Tone, Ui};

use super::backdrop::behind;
use super::finder;
use super::fonts::{face, figures};
use super::palette::{CREAM, ERROR, LEMON, NAVY, PALE};
use super::shapes::ease;
use super::sway::swaying;

/// How much of a float's content shows while it comes; and for a menu or a sign, which come as one piece, its size and how
/// far it's turned.
#[derive(Clone, Copy)]
pub struct Pose {
    pub shows: f32,
    pub grown: f32,
    pub turn: f32,
}

impl Pose {
    pub const REST: Pose = Pose { shows: 1.0, grown: 1.0, turn: 0.0 };
}

/// A float on its way in: how long ago it came, and how much of its content shows by then.
#[derive(Clone)]
pub struct Comes {
    still: bool,
    lasts: f32,
    pose: Option<fn(f32) -> Pose>,
    began: Option<f64>,
    pub secs: f32,
    pub shows: Live<f32>,
    pub grown: Live<f32>,
    pub turn: Live<f32>,
}

impl Default for Comes {
    fn default() -> Comes {
        let [shows, grown, turn] = [1.0, 1.0, 0.0].map(Live::new);
        Comes { still: false, lasts: 0.0, pose: None, began: None, secs: 0.0, shows, grown, turn }
    }
}

impl Comes {
    /// Where it is now.
    pub fn pose(&self) -> Pose {
        self.pose.filter(|_| self.secs < self.lasts).map_or(Pose::REST, |pose| pose(self.secs))
    }
}

impl Moves for Comes {
    fn step(&mut self, now: f64) -> bool {
        // Come under Reduce Motion, it doesn't come again once that's off.
        if self.still {
            self.began = Some(f64::NEG_INFINITY);
        }
        self.secs = ((now - *self.began.get_or_insert(now)) as f32).min(self.lasts);
        let pose = self.pose();
        // Never quite 0: Rune takes what's at 0 as hidden, and the focus would miss it.
        self.shows.set(pose.shows.clamp(0.001, 1.0));
        self.grown.set(pose.grown);
        self.turn.set(pose.turn);
        self.secs < self.lasts
    }
}

/// What comes under `key`, moved as it's painted: `lasts` seconds, as `pose` has it that long in. With Reduce Motion it's
/// there at once.
pub fn comes(ui: &Ui, key: &str, lasts: f32, pose: fn(f32) -> Pose) -> Rc<RefCell<Moving<Comes>>> {
    let still = ui.reduced_motion();
    ui.moves::<Comes>(key, |c| (c.still, c.lasts, c.pose) = (still, lasts, Some(pose)))
}

/// A float being drawn: how it comes, and how far it's gone.
pub struct Coming {
    way: Rc<RefCell<Moving<Comes>>>,
    gone: Amount,
    lasts: f32,
}

impl Coming {
    /// The float `d`, which takes `lasts` seconds to come, its content as `pose` has it that long in. With Reduce Motion
    /// it's there at once.
    pub fn new(ui: &Ui, d: &BackdropData, lasts: f32, pose: fn(f32) -> Pose) -> Coming {
        Coming { way: comes(ui, d.key, lasts, pose), gone: d.gone.clone(), lasts }
    }

    /// How many seconds in it was at the last frame.
    pub fn secs(&self) -> f32 {
        self.way.borrow().secs
    }

    /// `el` where it is now.
    pub fn carried(&self, el: El) -> El {
        let way = self.way.borrow();
        el.instant_changes().live_opacity(&way.shows)
    }

    /// `el`, all of the float, fading as it leaves. Its opacity is its leaving's alone: `boxed`, what's in it has one of its own.
    pub fn leaves(&self, el: El, boxed: bool) -> El {
        if self.gone.rests() {
            return el;
        }
        let el = if boxed { rune::col().shrink().min_h(0.0).child(el).instant_changes() } else { el };
        // Never quite 0, as above.
        el.live_opacity(&self.gone.live(|gone| (1.0 - gone).max(0.001)))
    }

    /// What `draw` draws behind it from its size, the time, how many seconds in it is and how far gone, swaying while it
    /// `sways`. Once it has come, `secs` is past anything it waits for.
    pub fn drawn(&self, ui: &Ui, sways: bool, draw: impl Fn([f32; 2], f64, At, Shape) -> Shape + 'static) -> El {
        let (way, gone, lasts) = (self.way.clone(), self.gone.live(|gone| gone), self.lasts);
        behind(swaying(
            ui,
            move || sways,
            move |size, t, shape| {
                let secs = way.borrow().secs;
                draw(size, t, At { secs: if secs >= lasts { 99.0 } else { secs }, gone: gone.get() }, shape)
            },
        ))
    }
}

/// When a drawing is.
#[derive(Clone, Copy)]
pub struct At {
    pub secs: f32,
    pub gone: f32,
}

impl At {
    /// How far something is that starts `from` seconds in and takes `takes`, eased.
    pub fn along(self, from: f32, takes: f32) -> f32 {
        ease(from, from + takes, self.secs)
    }
}

/// Whether a note says why something isn't allowed: it has the error's sign before its words. (The kit doesn't tell yet.)
pub fn refuses(el: &El) -> bool {
    el.children.iter().any(|line| line.children.len() == 2)
}

/// The tokens of what floats: on a panel, `raised`.
pub fn raised(mut raised: Tokens) -> Tokens {
    let ty = &mut raised.kit.ty;
    ty.text_small = face(13.6).lh(ty.text_small.line_height);
    ty.text_small_medium = face(15.0).lh(ty.text_small_medium.line_height);
    ty.ui_compact = face(14.0).lh(ty.ui_compact.line_height);
    raised.kit.c.text_strong = Color::srgb(LEMON);
    // What a heading of the palette lies on while it's stuck.
    raised.kit.c.layer_01 = Color::srgb(finder::STUCK);
    raised
}

/// Whether the letters of `d` are set here.
pub fn sets(ui: &Ui) -> bool {
    matches!(ui.ground(), Ground::Raised | Ground::Slip)
}

/// The face and the ink of `d` on what floats; `line`, how tall its parent's line is.
pub fn plain(ui: &Ui, d: &TextData, line: f32) -> Plain {
    let font = match d.role {
        Role::Text if ui.ground() == Ground::Slip => face(14.0),
        Role::Text => face(15.0),
        Role::Heading => face(12.5),
        Role::Detail if d.size == TextSize::Small => face(12.5),
        Role::Value if d.figures == Figures::Free => face(13.5),
        Role::Value => figures(13.5),
        _ => face(13.6),
    };
    let ink = match d.tone {
        _ if d.role == Role::Heading && ui.ground() == Ground::Raised => NAVY,
        Tone::Error => ERROR,
        Tone::Warning => LEMON,
        _ if d.quiet || matches!(d.role, Role::Detail) => PALE,
        _ => CREAM,
    };
    Plain { font: font.lh(d.line.unwrap_or(line)), ink: Color::srgb(ink) }
}

/// `shown`, on what floats. A tooltip of several lines has a title: the first, in lemon.
pub fn draw(ui: &Ui, d: &TextData, shown: &str, plain: Plain) -> El {
    let Plain { font, ink } = plain;
    if d.role == Role::Heading && ui.ground() == Ground::Raised {
        return finder::heading(shown, font, ink);
    }
    let set = |words: &str, ink: Color| {
        let words = text(words.to_owned()).font(font).color(ink);
        match d.cut {
            Cut::Never => words,
            Cut::Wrap => words.wrap(),
            Cut::End => words.truncate(),
            Cut::Middle | Cut::Path => words.truncate_middle(),
        }
    };
    if let (Ground::Slip, Some((title, rest))) = (ui.ground(), shown.split_once('\n')) {
        return rune::col().items_start().child(set(title, Color::srgb(LEMON))).child(set(rest, ink));
    }
    if d.role == Role::Value && d.cut == Cut::Never { ui.signed(shown, font, ink) } else { set(shown, ink) }
}
