//! The foundation parts every later surface uses (#1012, step 1 of the gap inventory): the dialog
//! frame, the menu panel, the popover panel with its tail, the tooltip, and tabs. Each part has a
//! few numbered options per theme, drawn over the sketch's window with today's Phantom content
//! and layout (`gui/src/ui/{dialog,menu,popover,notice,tabs}.rs`); only the look and the motion
//! differ. A scene is `<theme>-<part>-<n>`; its pointer script is `scripts/<part>.json`.
//!
//! Every element is drawn from eased amounts (ADR 0010) or from the time since its panel opened
//! or closed, and keeps all its layers at every state: a closed panel is still in the tree, at
//! zero opacity and inert.

pub mod text_r1;
pub mod text_r4;
mod titled;

use rune::{Color, El, Family, LineCap, Shape, TextStyle, col, el, row, text};

use crate::common::*;
use crate::motion::*;
use crate::noise::*;
use crate::paint::*;
use crate::phantom_thieves::*;
use crate::shapes::*;
use crate::themes::list_font;
use crate::{BAR_H, H, Parts, W, button_w};

/// The parts this module draws.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Dialog,
    Menu,
    Popover,
    Tooltip,
    Tabs,
}

impl Part {
    pub const ALL: [Part; 5] = [Part::Dialog, Part::Menu, Part::Popover, Part::Tooltip, Part::Tabs];

    pub fn name(self) -> &'static str {
        match self {
            Part::Dialog => "dialog",
            Part::Menu => "menu",
            Part::Popover => "popover",
            Part::Tooltip => "tooltip",
            Part::Tabs => "tabs",
        }
    }

    /// How many options each theme has for it.
    pub fn options(self) -> u8 {
        match self {
            // Phantom Thieves has 27, Jose's shop 8 (round 2 added 5–10 and 5–8, round 3 PT's 11,
            // round 4 PT's 12–20, round 5 PT's 21–24, round 6 PT's 25–27).
            Part::Dialog => 27,
            _ => 3,
        }
    }
}

/// A part's stage: which option, and its panel's life.
#[derive(Clone)]
pub struct Stage {
    pub part: Part,
    pub opt: u8,
    /// When the panel last opened; before it, it's closed.
    pub opened_at: f32,
    /// When it last closed, if it's closed now.
    pub closed_at: Option<f32>,
    /// How many times it has closed: the menu's second opening is the file menu.
    pub closes: u32,
    /// A greyed item's or a disabled button's reason, as a tooltip under it: its key, since when.
    pub tip: Option<(String, f32)>,
    /// When the tip last went.
    pub tip_gone: f32,
    /// The submenu: open since, or closed since.
    pub sub: (bool, f32),
    /// The selected tab, the one before it, and when it changed.
    pub tab: usize,
    pub tab_was: usize,
    pub tab_at: f32,
    /// Since when the pointer has rested on the explained control (tooltips).
    pub rest: Option<(String, f32)>,
    /// The destructive button's option Replace is drawn as; none for a normal button.
    pub destructive: Option<u8>,
    /// The dialog is Resume's (Files don't match) instead of the clash dialog.
    pub resume: bool,
}

impl Stage {
    pub fn new(part: Part, opt: u8) -> Stage {
        Stage {
            part,
            opt,
            opened_at: match part {
                Part::Popover => 99.0,
                _ => 0.5,
            },
            closed_at: None,
            closes: 0,
            tip: None,
            tip_gone: -10.0,
            sub: (false, -10.0),
            tab: 0,
            tab_was: 0,
            tab_at: -10.0,
            rest: None,
            destructive: None,
            resume: false,
        }
    }
}

/// How long a dialog or menu stays closed before the walk opens it again.
const REOPEN: f32 = 1.0;

/// Runs every frame: reopens a closed dialog or menu, opens and closes the submenu as the pointer
/// moves, and notes where the pointer rests.
pub fn tick(s: &mut S) {
    let t = s.t;
    let hovered = s.hovered.clone();
    let Some(st) = s.stage.as_mut() else { return };
    // Round 6's clip of six openings: the dialog closes by itself and comes back soon.
    let cycle = st.part == Part::Dialog && env("P5_CYCLE").is_some();
    let reopen = if cycle { 0.35 } else { REOPEN };
    if cycle && st.closed_at.is_none() && t >= st.opened_at + 0.95 {
        st.closed_at = Some(t);
    }
    if matches!(st.part, Part::Dialog | Part::Menu)
        && let Some(c) = st.closed_at
        && t >= c + reopen
    {
        st.opened_at = c + reopen;
        st.closed_at = None;
        st.closes += 1;
        st.sub = (false, -10.0);
    }
    if st.part == Part::Menu {
        let h = hovered.as_deref().unwrap_or("");
        let on_parent = h == "m-move" || h == "m-priority";
        let in_sub = h.starts_with("m-sub-");
        let want = (on_parent || in_sub || (st.sub.0 && h.is_empty())) && st.closed_at.is_none();
        if want != st.sub.0 {
            st.sub = (want, t);
        }
    }
    // A greyed item's tip goes when the pointer leaves for another control.
    if let Some((k, _)) = &st.tip
        && hovered.as_deref().is_some_and(|h| h != k)
    {
        st.tip = None;
        st.tip_gone = t;
    }
    match (&st.rest, &hovered) {
        (Some((k, _)), Some(h)) if k == h => {}
        (_, Some(h)) => st.rest = Some((h.clone(), t)),
        (_, None) => st.rest = None,
    }
}

/// The scenes: `<theme>-<part>-<n>`.
pub fn scene(s: &mut S, theme: Theme, part: Part, opt: u8) {
    set_theme(theme);
    s.stage = Some(Stage::new(part, opt));
    s.selected = Some(1);
    if part == Part::Tooltip {
        // Paused, so Pause is greyed and says why on a press.
        s.selected = Some(3);
    }
}

/// Dialog option `opt` with Replace as the destructive button's option (`P5_DESTR`): the clash
/// dialog, or Resume's.
pub fn destructive_scene(s: &mut S, opt: u8, resume: bool) {
    scene(s, Theme::PhantomThieves, Part::Dialog, opt);
    let st = s.stage.as_mut().expect("a stage");
    st.destructive = Some(crate::destructive::option());
    st.resume = resume;
}

pub fn view(s: &S, p: &Parts) -> El {
    let st = s.stage.as_ref().expect("a stage");
    let base = crate::window(s, p);
    let over = match st.part {
        Part::Dialog if pt() && st.opt >= 25 => titled::view(s, p, st),
        Part::Dialog if pt() && st.opt >= 12 => dialog_r4(s, p, st),
        Part::Dialog => dialog(s, p, st),
        Part::Menu => menu(s, st),
        Part::Popover => popover(s, p, st),
        Part::Tooltip => tooltips(s, st),
        Part::Tabs => tabs(s, st),
    };
    let (w, h) = crate::win();
    el().w(w).h(h).child(base).child(over.pin(Some(0.0), Some(0.0), None, None))
}

// ------------------------------------------------------------------ shared

fn pt() -> bool {
    !jose_shop()
}

/// The part's own UI text: the list face, Optima-like for Phantom Thieves, rounded for Jose's.
fn ui(size: f32, weight: f32) -> TextStyle {
    list_font(size, weight)
}

/// Jose's lemon and navy.
fn navy() -> Color {
    hex("#0b1f5c")
}
fn glass() -> Color {
    hex("#020a2c")
}
fn cream() -> Color {
    hex("#fff6c8")
}

/// An amount easing toward `goal` on a spring: `up` (ω, ζ) as it rises, `down` as it falls.
pub(crate) fn eased(s: &S, key: &str, goal: f32, up: (f32, f32), down: (f32, f32)) -> f32 {
    thread_local! {
        static ST: std::cell::RefCell<std::collections::HashMap<String, (f32, f32, f32)>> = Default::default();
    }
    ST.with(|st| {
        let mut st = st.borrow_mut();
        let (x, v, at) = st.entry(key.to_owned()).or_insert((goal, 0.0, s.t));
        if text_r4::reduced() {
            (*x, *v) = (goal, 0.0);
        }
        let mut left = (s.t - *at).clamp(0.0, 1.0);
        *at = s.t;
        while left > 0.0 {
            let dt = left.min(1.0 / 240.0);
            left -= dt;
            let (w, z) = if goal > *x { up } else { down };
            let a = w * w * (goal - *x) - 2.0 * z * w * *v;
            *v += a * dt;
            *x += *v * dt;
        }
        *x
    })
}

/// A control's hovered and pressed amounts (pressed counts as hovered).
fn hp(s: &S, key: &str) -> (f32, f32) {
    let hov = s.hovered.as_deref() == Some(key) || s.pressed.as_deref() == Some(key);
    let prs = s.pressed.as_deref() == Some(key);
    (
        eased(s, &format!("{key}#h"), if hov { 1.0 } else { 0.0 }, (17.0, 0.62), (16.0, 1.0)),
        eased(s, &format!("{key}#p"), if prs { 1.0 } else { 0.0 }, (24.0, 1.0), (24.0, 1.0)),
    )
}

fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

/// Where a panel is in its life: `Some(u)` open for `u` seconds, or `Err(v)` closed for `v`.
fn life(st: &Stage, t: f32) -> Result<f32, f32> {
    match st.closed_at {
        Some(c) => Err(t - c),
        None if t >= st.opened_at => Ok(t - st.opened_at),
        // Before it first opens: closed long ago.
        None => Err(99.0),
    }
}

/// A box with its top-left and bottom-right corners cut by `c`, as the window is.
fn cut_corners(w: f32, h: f32, c: f32) -> Vec<[f32; 2]> {
    vec![[c, 0.0], [w, 0.0], [w, h - c], [w - c, h], [0.0, h], [0.0, c]]
}

/// A zigzag under a label, as the list's hover draws it.
fn zigzag(x0: f32, x1: f32, y: f32, pitch: f32, amp: f32) -> Vec<[f32; 2]> {
    let n = ((x1 - x0) / pitch).max(1.0) as usize;
    (0..=n).map(|k| [x0 + k as f32 * pitch, y + if k % 2 == 0 { 0.0 } else { amp }]).collect()
}

/// Two copies of a label, `a` left of `x` and `b` right of it, so a swap of colors moves as a
/// wipe and never blends through low contrast. `w` × `h` is the label's box.
fn wiped(a: El, b: El, x: f32, w: f32, h: f32) -> El {
    let x = x.clamp(0.0, w);
    let left = el().pin(Some(0.0), Some(0.0), None, None).size(x, h).clip_rounded(0.0).child(a.pin(Some(0.0), Some(0.0), None, None));
    let right = el()
        .pin(Some(x), Some(0.0), None, None)
        .size(w - x, h)
        .clip_rounded(0.0)
        .child(el().size(w, h).pin(Some(-x), Some(0.0), None, None).child(b.pin(Some(0.0), Some(0.0), None, None)));
    el().size(w, h).child(left).child(right).instant_changes()
}

/// A small folder glyph with a magnifier: Show in Files.
fn folder_glyph(c: Color) -> El {
    let sh = Shape::new()
        .stroke(vec![[1.0, 4.0], [6.0, 4.0], [7.5, 6.0], [15.0, 6.0], [15.0, 14.0], [1.0, 14.0], [1.0, 4.0]], 1.4, c)
        .stroke(circle(11.0, 11.5, 2.4).into_iter().chain(std::iter::once([13.4, 11.5])).collect::<Vec<_>>(), 1.2, c)
        .line([12.8, 13.3], [14.6, 15.2], 1.2, LineCap::Round, c);
    el().size(16.0, 16.0).child(layer(sh, 16.0, 16.0))
}

/// The theme's button, hoverable and pressable, with `on_up` on a release inside.
fn button(s: &S, p: &Parts, key: &str, label: &str, primary: bool, on_up: impl Fn(&mut S) + 'static) -> El {
    let look = s.look(key, false);
    interactive((p.button)(s, key, label, primary, look), key.to_owned(), on_up)
}

/// How wide the theme's button box is for `label`.
fn button_box(label: &str) -> f32 {
    button_w(label) + 6.0
}

/// The keyboard focus on a button, drawn at its idle shape (the hit area never moves away): a
/// cyan cut outline for Phantom Thieves, a lemon glow for Jose's shop. `k` fades it.
fn focus_ring(label: &str, key: &str, k: f32) -> El {
    let w = button_w(label);
    let h = BAR_H - 6.0;
    let bw = button_box(label);
    if pt() {
        let slab = cut(w, h, 14.0, key_seed(key));
        let ring = inflate(&slab, 5.0);
        let sh = Shape::new().stroke(ring.iter().copied().chain(std::iter::once(ring[0])).collect::<Vec<_>>(), 2.2, cyan().alpha(k));
        return el().size(bw, BAR_H).child(layer(sh, bw, BAR_H).pin(Some(0.0), Some(3.0), None, None));
    }
    let w = w + 6.0;
    let r: Vec<[f32; 2]> = rounded(w + 6.0, h + 6.0, 9.0).into_iter().map(|q| [q[0] - 3.0, q[1] - 3.0]).collect();
    let ring = r.iter().copied().chain(std::iter::once(r[0])).collect::<Vec<_>>();
    let glow = layer(Shape::new().stroke(ring.clone(), 4.0, jose_shop_yellow_glow().alpha(0.6 * k)), w, h).blur(4.0);
    let line = layer(Shape::new().stroke(ring, 1.6, jose_shop_yellow().alpha(k)), w, h);
    el().size(bw, BAR_H).child(el().size(w, h).pin(Some(0.0), Some(3.0), None, None).child(glow).child(line))
}

// ------------------------------------------------------------------ the dialog frame

/// The clash dialog, today's content: the question as its title, the path there with its
/// Show in Files, then Replace and Use existing at the left (they don't answer the move as
/// asked), Cancel and Rename… (the default: focused, filled, Return) together at the right.
const D_W: f32 = 520.0;
/// Taller for Phantom Thieves, whose wider face wraps the title to two lines, as Phantom wraps it.
fn d_h() -> f32 {
    if pt() { 196.0 } else { 176.0 }
}
const D_TITLE: &str = "ubuntu-24.04.3-desktop-amd64.iso is already in Clash";
const D_PATH: &str = "/Volumes/Archive/Clash/ubuntu-24.04.3-desktop-amd64.iso";
/// Resume's question at Files don't match, and the person's file that goes to the Trash.
const R_TITLE: &str = "Replace your files with the torrent's? Yours go to the Trash.";
const R_PATH: &str = "ubuntu-24.04.3-desktop-amd64.iso";

fn close_dialog(s: &mut S) {
    let t = s.t;
    if let Some(st) = s.stage.as_mut()
        && st.closed_at.is_none()
    {
        st.closed_at = Some(t);
    }
}

fn dialog(s: &S, p: &Parts, st: &Stage) -> El {
    let n = st.opt;
    let lf = life(st, s.t);
    let (x0, y0) = ((W - D_W) / 2.0, (H - d_h()) / 2.0 + 10.0);
    // How the panel and the scrim are posed now: (opacity, dx, dy, scale, turn), and the scrim's.
    let (a, dx, dy, k, turn, scrim) = dialog_motion(pt(), n, lf);
    let open = lf.is_ok();
    let fg = dialog_ink(n);
    let muted = dialog_muted(n);

    // The title, wrapped, and the × at its right.
    let (ch, cp) = hp(s, "d-close");
    let x_mark = {
        let mut sh = Shape::new();
        if pt() {
            let slab = cut(24.0, 24.0, 6.0, 9);
            sh = sh.fill(slab, red().alpha(ch));
        } else {
            sh = sh.fill(circle(12.0, 12.0, 12.0), jose_shop_yellow().alpha(ch));
        }
        let ink = match (pt(), n) {
            (true, 2) => paper(),
            (true, _) => fg,
            (false, n) if jose_tape(n) => black(),
            (false, _) => fg.mix(black(), ch),
        };
        el().size(24.0, 24.0)
            .center()
            .child(layer(sh, 24.0, 24.0))
            .child(text("✕").font(TextStyle::new(14.0, 700.0)).color(ink))
            .scale(1.0 - 0.1 * cp)
            .instant_changes()
    };
    let x_mark = interactive(x_mark, "d-close".into(), close_dialog);
    let title_font = if pt() { ui(15.5, 800.0) } else { ui(16.0, 700.0) };
    let title_c = match (pt(), n) {
        (true, 2) => paper(),
        (false, n) if jose_tape(n) => black(),
        _ => fg,
    };
    let title = text(if st.resume { R_TITLE } else { D_TITLE }).font(title_font).color(title_c).wrap().w(D_W - 36.0 - 40.0);
    let head_h = if pt() { 62.0 } else { 44.0 };
    let head = row().w(D_W - 36.0).h(head_h).items_start().child(title).child(el().grow(1.0)).child(x_mark);
    // Jose's 5 and 6 carry the title's lemon strip with the title, so it moves as one piece and
    // the black title never sits on the glass.
    let head = match (pt(), n) {
        (false, 5 | 6) => {
            let (hdx, hdy, hk, hturn) = jose_head_pose(n, lf);
            el().size(D_W - 36.0, head_h)
                .child(jose_title_strip(n))
                .child(head.pin(Some(0.0), Some(0.0), None, None))
                .offset(hdx, hdy)
                .scale(hk)
                .rotate(hturn)
                .instant_changes()
        }
        _ => head,
    };
    let (rh, _) = hp(s, "d-reveal");
    let reveal = interactive(
        el().size(22.0, 22.0).center().child(folder_glyph(muted.mix(fg, rh))).scale(1.0 + 0.12 * rh).instant_changes(),
        "d-reveal".into(),
        |_| {},
    );
    let path = row()
        .w(D_W - 36.0)
        .items_center()
        .gap(8.0)
        .child(text(if st.resume { R_PATH } else { D_PATH }).font(ui(13.0, 600.0)).color(muted).truncate_middle().shrink().min_w(0.0))
        .child(el().grow(1.0))
        .child(reveal);
    // The default's focus, from the moment the dialog opens.
    let focus_k = if open { 1.0 } else { 0.0 };
    let rename = if st.destructive.is_some() {
        // The focus as #1304 builds it: the slab over its cyan copy.
        crate::destructive::default_button(s, "d-rename", "RENAME…", close_dialog)
    } else {
        el().size(button_box("RENAME…"), BAR_H)
            .child(focus_ring("RENAME…", "d-rename", focus_k).pin(Some(0.0), Some(0.0), None, None))
            .child(button(s, p, "d-rename", "RENAME…", true, close_dialog).pin(Some(0.0), Some(0.0), None, None))
    };
    let replace = match st.destructive {
        None => button(s, p, "d-replace", "REPLACE", false, |_| {}),
        Some(n) => crate::destructive::live(s, "d-replace", "REPLACE", n, close_dialog),
    };
    // Resume's: Cancel, the default, then Replace, the dialog's own verb, rightmost.
    let buttons = row().w(D_W - 36.0).items_center().gap(8.0);
    let buttons = if st.resume {
        buttons.child(el().grow(1.0)).child(crate::destructive::default_button(s, "d-cancel", "CANCEL", close_dialog)).child(replace)
    } else {
        buttons
            .child(replace)
            .child(button(s, p, "d-use", "USE EXISTING", false, |_| {}))
            .child(el().grow(1.0))
            .child(button(s, p, "d-cancel", "CANCEL", false, close_dialog))
            .child(rename)
    };
    let content = col()
        .pin(Some(18.0), Some(if !pt() && jose_tape(n) { 14.0 } else { 18.0 }), None, None)
        .w(D_W - 36.0)
        .gap(0.0)
        .child(head)
        .child(path.h(26.0).mt(if !pt() && jose_tape(n) { 12.0 } else { 6.0 }))
        .child(buttons.mt(22.0));
    let card = dialog_card(s, n);
    let mut panel = el().size(D_W, d_h()).child(card).child(content);
    if !open {
        panel = panel.inert();
    }
    let panel = panel.offset(dx, dy).scale(k).rotate(turn).opacity(a).instant_changes();
    let scrim_el = dialog_scrim(s, n, scrim);
    el().w(W).h(H).child(scrim_el).child(panel.pin(Some(x0), Some(y0), None, None))
}

/// The dialog's text color, per option.
fn dialog_ink(n: u8) -> Color {
    match (pt(), n) {
        (true, 2) => black(),
        (true, _) => paper(),
        (false, 2) => navy(),
        (false, _) => jose_shop_pale(),
    }
}

fn dialog_muted(n: u8) -> Color {
    match (pt(), n) {
        (true, 2) => hex("#555555"),
        (true, _) => hex("#bdbdbd"),
        (false, 2) => navy().alpha(0.72),
        (false, _) => hex("#f3eeb6").alpha(0.8),
    }
}

/// The panel's pose over its life, and the scrim's strength.
fn dialog_motion(pt: bool, n: u8, lf: Result<f32, f32>) -> (f32, f32, f32, f32, f32, f32) {
    match (pt, n, lf) {
        // 1: slams in from the left with an overshoot (the rows' slam), slides back out.
        (true, 1, Ok(u)) => (ease_out(u / 0.08), -140.0 * (1.0 - snap(u, 0.38)), 0.0, 1.0, -0.012, ease_out(u / 0.2)),
        (true, 1, Err(v)) => {
            let x = ease_out(v / 0.22);
            (1.0 - x, -140.0 * x * x, 0.0, 1.0, -0.012, 1.0 - ease_out(v / 0.25))
        }
        // 2: stamped down: big and turned, landing with an overshoot.
        (true, 2, Ok(u)) => {
            let x = snap(u, 0.3);
            (ease_out(u / 0.08), 0.0, 0.0, 1.12 - 0.12 * x, -0.06 + 0.05 * x, ease_out(u / 0.2))
        }
        (true, 2, Err(v)) => {
            let x = ease_out(v / 0.16);
            (1.0 - x, 0.0, 0.0, 1.0 - 0.06 * x, -0.01, 1.0 - ease_out(v / 0.2))
        }
        // 3: drops from above with an overshoot; the copies slide out after it (in the card).
        // Round 2's 5–10 keep 3's drop.
        (true, 3 | 5..=11, Ok(u)) => (ease_out(u / 0.08), 0.0, -36.0 * (1.0 - snap(u, 0.34)), 1.0, 0.0, ease_out(u / 0.2)),
        (true, 3 | 5..=11, Err(v)) => {
            let x = ease_out(v / 0.18);
            (1.0 - x, 0.0, 18.0 * x, 1.0, 0.0, 1.0 - ease_out(v / 0.22))
        }
        // 4 and Jose's 1, 4: a short fade and settle, as Phantom's own.
        (true, _, Ok(u)) => (ease_out(u / 0.15), 0.0, 0.0, 0.97 + 0.03 * ease_out(u / 0.15), 0.0, ease_out(u / 0.15)),
        (true, _, Err(v)) => (1.0 - ease_out(v / 0.12), 0.0, 0.0, 1.0, 0.0, 1.0 - ease_out(v / 0.12)),
        // Jose 1: fades in with a short drift up, as rows are added.
        (false, 1, Ok(u)) => (ease_out(u / 0.25), 0.0, 28.0 * (1.0 - ease_out(u / 0.3)), 1.0, 0.0, ease_out(u / 0.25)),
        (false, 1, Err(v)) => (1.0 - ease_out(v / 0.2), 0.0, 12.0 * ease_out(v / 0.2), 1.0, 0.0, 1.0 - ease_out(v / 0.22)),
        // Jose 2: the cream flag unfurls from its left.
        (false, 2, Ok(u)) => (ease_out(u / 0.12), -D_W * 0.2 * (1.0 - ease_out(u / 0.32)), 0.0, 1.0, 0.0, ease_out(u / 0.25)),
        (false, 2, Err(v)) => (1.0 - ease_out(v / 0.18), 0.0, 0.0, 1.0, 0.0, 1.0 - ease_out(v / 0.2)),
        // Jose 7: the board drops in on its hook and swings to rest, swollen a touch.
        (false, 7, Ok(u)) => {
            let x = snap(u, 0.34);
            let swing = 0.05 * (-4.5 * u).exp() * (12.0 * u).cos();
            (ease_out(u / 0.12), 0.0, -26.0 * (1.0 - x), 1.04 - 0.04 * x, swing, ease_out(u / 0.25))
        }
        (false, 7, Err(v)) => {
            let x = ease_out(v / 0.18);
            (1.0 - x, 0.0, 10.0 * x, 1.0, -0.02 * x, 1.0 - ease_out(v / 0.2))
        }
        // Jose 8: the board springs up out of the heap, swollen, and settles.
        (false, 8, Ok(u)) => {
            let x = snap(u, 0.36);
            (ease_out(u / 0.1), 0.0, 34.0 * (1.0 - x), 1.06 - 0.06 * x, 0.0, ease_out(u / 0.25))
        }
        (false, 8, Err(v)) => {
            let x = ease_out(v / 0.18);
            (1.0 - x, 0.0, 12.0 * x, 1.0 - 0.04 * x, 0.0, 1.0 - ease_out(v / 0.2))
        }
        // Jose 3, 5, 6: the board lifts in, swollen, and settles (the button's hover pose).
        (false, 3 | 5 | 6, Ok(u)) => {
            let x = snap(u, 0.32);
            (ease_out(u / 0.12), 0.0, 10.0 * (1.0 - x), 1.06 - 0.06 * x, 0.0, ease_out(u / 0.25))
        }
        (false, 3 | 5 | 6, Err(v)) => {
            let x = ease_out(v / 0.18);
            (1.0 - x, 0.0, 4.0 * x, 1.0 - 0.06 * x, 0.0, 1.0 - ease_out(v / 0.2))
        }
        (false, _, Ok(u)) => (ease_out(u / 0.3), 0.0, 0.0, 0.96 + 0.04 * ease_out(u / 0.3), 0.0, ease_out(u / 0.3)),
        (false, _, Err(v)) => (1.0 - ease_out(v / 0.2), 0.0, 0.0, 1.0, 0.0, 1.0 - ease_out(v / 0.2)),
    }
}

fn dialog_scrim(s: &S, n: u8, k: f32) -> El {
    let k = k.clamp(0.0, 1.0);
    let (win_w, win_h) = crate::win();
    let mut sh = Shape::new();
    let full = vec![[0.0, 0.0], [win_w, 0.0], [win_w, win_h], [0.0, win_h]];
    if pt() {
        // Round 2: 5 is 2's red hatch drifting, 6 the same in black, 7 is 1's; the shapes 8–10
        // take the recommended one.
        let kind = match n {
            5 => 21,
            6 => 22,
            7 => 1,
            8..=24 => PT_SHAPE_SCRIM,
            k => k,
        };
        match kind {
            // Black, with the halftone dots growing in from the corners.
            1 => {
                sh = sh.fill(full, black().alpha(0.5 * k));
                sh = halftone(sh, win_w, win_h, 12.0, black().alpha(k), |x, y| {
                    // From the corners only.
                    let d = [(0.0, 0.0), (win_w, 0.0), (0.0, win_h), (win_w, win_h)]
                        .iter()
                        .map(|(cx, cy)| (x - cx).hypot(y - cy))
                        .fold(f32::MAX, f32::min);
                    (7.0 - d / 32.0).max(0.0) * k
                });
            }
            // Deep red with a black hatch, swept in from the left.
            2 => {
                let x = win_w * k;
                sh = sh.fill(vec![[0.0, 0.0], [x + 80.0, 0.0], [x, win_h], [0.0, win_h]], hex("#3a0006").alpha(0.62));
                sh = hatch(sh, x + 80.0, win_h, 14.0, 2.0, black().alpha(0.35 * k), 0.0);
            }
            // 2's sweep, its hatch drifting slowly to the right, 9 pt a second, and a faint light
            // band sliding across along the slant every 8 s. Deep red with black lines, or black
            // with charcoal lines (black lines would vanish on it).
            // The sweep's slanted edge runs from x + 80 at the top to x at the bottom. It starts
            // wholly off the left edge (x = -80) and ends past the right one, and nothing is
            // drawn while it's in, so a closed dialog leaves no sliver at the top left (round 3).
            21 | 22 => {
                if k <= 0.001 {
                    return layer(sh, win_w, win_h).inert();
                }
                let x = (win_w + 80.0) * k - 80.0;
                let (tint, lines, glow) = if kind == 21 {
                    (hex("#3a0006").alpha(0.62), black().alpha(0.35 * k), hex("#ff3344").alpha(0.07 * k))
                } else {
                    (black().alpha(0.62), hex("#3c3c3c").alpha(0.6 * k), paper().alpha(0.05 * k))
                };
                sh = sh.fill(vec![[-1.0, 0.0], [x + 80.0, 0.0], [x, win_h], [-1.0, win_h]], tint);
                sh = swept_hatch(sh, x, win_h, 14.0, 2.0, lines, s.t * 9.0);
                let span = win_w + win_h + 400.0;
                let b = (s.t * span / 8.0).rem_euclid(span) - win_h - 200.0;
                sh = sh.fill(vec![[b + win_h, 0.0], [b + win_h + 160.0, 0.0], [b + 160.0, win_h], [b, win_h]], glow);
            }
            // Black, with the red rays turning behind the dialog.
            3 => {
                sh = sh.fill(full, black().alpha(0.62 * k));
                let (cx, cy) = (win_w / 2.0, win_h / 2.0 + 10.0);
                for i in 0..14 {
                    let a0 = s.t * 0.12 + i as f32 * std::f32::consts::TAU / 14.0;
                    let a1 = a0 + std::f32::consts::TAU / 28.0;
                    let r = 900.0;
                    sh = sh.fill(
                        vec![[cx, cy], [cx + a0.cos() * r, cy + a0.sin() * r], [cx + a1.cos() * r, cy + a1.sin() * r]],
                        deep().alpha(0.35 * k),
                    );
                }
            }
            _ => sh = sh.fill(full, black().alpha(0.5 * k)),
        }
        return layer(sh, win_w, win_h).inert();
    }
    let a = match n {
        2 => 0.45,
        4 => 0.65,
        _ => 0.55,
    };
    sh = sh.fill(full, glass().alpha(a * k));
    let l = layer(sh, win_w, win_h).inert();
    if n == 4 { l } else { el().w(win_w).h(win_h).backdrop_blur(4.0 * k).child(l).inert() }
}

/// [`hatch`] over the whole window, each line cut where it crosses the sweep's slanted edge
/// (from `x` + 80 at the top to `x` at the bottom), so no line pokes past the tint.
fn swept_hatch(mut sh: Shape, x: f32, h: f32, pitch: f32, width: f32, c: Color, phase: f32) -> Shape {
    let (win_w, _) = crate::win();
    let mut x0 = -h - pitch + phase.rem_euclid(pitch);
    while x0 < win_w {
        // The line runs through (x0 + u, h - u); it's left of the edge while
        // u < (x - x0) / (1 - 80 / h), and on screen while 0 <= x0 + u <= win_w.
        let (u0, u1) = ((-x0).max(0.0), h.min(win_w - x0).min((x - x0) / (1.0 - 80.0 / h)));
        if u1 > u0 {
            sh = sh.line([x0 + u0, h - u0], [x0 + u1, h - u1], width, LineCap::Butt, c);
        }
        x0 += pitch;
    }
    sh
}

/// The panel's own drawing, under its content.
fn dialog_card(s: &S, n: u8) -> El {
    let (w, h) = (D_W, d_h());
    if pt() {
        return match n {
            1 => {
                let sheet = jagged(0.0, 0.0, w, h, 1.6, 40.0, 131);
                let sh =
                    Shape::new().fill(moved(&sheet, 10.0, 9.0), black()).fill(inflate(&sheet, 3.5), paper()).fill(sheet.clone(), black());
                let sh = halftone(sh, w, h, 6.0, hex("#1e1e1e"), |x, y| ((x / w) * (y / h) * 3.4 - 0.6).max(0.0));
                layer(sh, w, h)
            }
            2 => {
                let card = cut_corners(w, h, 16.0);
                let strip = cut(w - 10.0, 64.0, 12.0, 3);
                let sh = Shape::new()
                    .fill(moved(&card, 8.0, 7.0), black())
                    .fill(inflate(&card, 3.0), black())
                    .fill(card, paper())
                    .fill(moved(&strip, 0.0, 8.0), black());
                // The title sits on the black strip, in paper; the rest is black on the paper.
                layer(sh, w, h)
            }
            3 => {
                let card = cut_corners(w, h, 18.0);
                // The copies slide out from behind the card as it lands.
                let st = s.stage.as_ref().unwrap();
                let e = match life(st, s.t) {
                    Ok(u) => ease_out((u - 0.12) / 0.25),
                    Err(v) => 1.0 - ease_out(v / 0.12),
                };
                let d = |b: f32| b * e;
                let zig = zigzag(18.0, w - 60.0, 74.0, 9.0, 3.5);
                let sh = Shape::new()
                    .fill(moved(&card, -d(8.0), -d(6.0)), cyan())
                    .fill(moved(&card, d(10.0), d(8.0)), red())
                    .fill(inflate(&card, 2.0), paper())
                    .fill(card, black())
                    .stroke(zig, 2.4, red());
                layer(sh, w, h)
            }
            5..=11 => pt_card_r2(s, n, w, h),
            _ => {
                let card = vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
                let bar = vec![[0.0, 0.0], [10.0, 0.0], [4.0, h], [0.0, h]];
                let sh = Shape::new().fill(inflate(&card, 1.5), paper().alpha(0.85)).fill(card, black()).fill(bar, red());
                layer(sh, w, h)
            }
        };
    }
    match n {
        1 => {
            let card = rounded(w, h, 10.0);
            let ring = card.iter().copied().chain(std::iter::once(card[0])).collect::<Vec<_>>();
            el().size(w, h)
                .child(layer(Shape::new().stroke(ring.clone(), 5.0, jose_shop_yellow_glow().alpha(0.55)), w, h).blur(6.0))
                .child(layer(Shape::new().fill(card, glass().alpha(0.9)), w, h))
                .child(layer(Shape::new().stroke(ring, 1.4, jose_shop_pale()), w, h))
        }
        2 => {
            // The footer's cream flag, dialog-sized, swaying gently at its edges.
            let sway = |x: f32, k: f32| (s.t * 1.3 + x * 0.008 + k).sin() * 1.5;
            let m = 16;
            let mut pts = vec![];
            for i in 0..=m {
                let x = w * i as f32 / m as f32;
                pts.push([x, sway(x, 0.0)]);
            }
            for i in (0..=m).rev() {
                let x = w * i as f32 / m as f32;
                pts.push([x, h + sway(x, 1.3)]);
            }
            el().size(w, h).child(layer(Shape::new().fill(moved(&pts, 3.0, 5.0), black().alpha(0.35)), w, h + 8.0).blur(5.0)).child(layer(
                Shape::new().fill(pts, cream().alpha(0.93)),
                w,
                h + 4.0,
            ))
        }
        3 => {
            let card = rounded(w, h, 9.0);
            let strip = moved(&tape_strip(w - 16.0, 40.0, 7), 2.0, 8.0);
            let mut sh = Shape::new().fill(card.clone(), glass().alpha(0.84));
            for q in rim_pieces(&card, 3.2) {
                sh = sh.fill(q, cream());
            }
            let glow = layer(Shape::new().fill(inflate(&strip, 3.0), jose_shop_yellow_glow().alpha(0.35)), w, h).blur(5.0);
            el().size(w, h).child(layer(sh, w, h)).child(glow).child(layer(Shape::new().fill(strip, jose_shop_yellow().alpha(0.95)), w, h))
        }
        5..=8 => jose_card_r2(s, n, w, h),
        _ => {
            let card = rounded(w, h, 12.0);
            let mut sh = Shape::new().fill(card.clone(), hex("#041038"));
            for k in 0..40u32 {
                let (x, y) = (noise(k * 3 + 1) * w, noise(k * 3 + 2) * h);
                let tw = 0.35 + 0.65 * (0.5 + 0.5 * (s.t * (1.0 + noise(k) * 2.0) + k as f32).sin());
                sh = sh.fill(circle(x, y, 0.6 + noise(k * 3 + 3) * 0.9), jose_shop_pale().alpha(0.55 * tw));
            }
            // A lemon moon hanging on the card's bottom-left corner.
            for q in moon_pieces(6.0, h - 8.0, 15.0, 0.4) {
                sh = sh.fill(q, jose_shop_yellow().alpha(0.9));
            }
            let ring = card.iter().copied().chain(std::iter::once(card[0])).collect::<Vec<_>>();
            sh = sh.stroke(ring, 1.0, jose_shop_pale().alpha(0.8));
            layer(sh, w, h)
        }
    }
}

// ------------------------------------------------------------------ the dialog, round 2

/// The scrim Phantom Thieves' shape options (8–11) use: 21 the red hatch drifting, 22 the black.
const PT_SHAPE_SCRIM: u8 = 22;

/// Jose's options with the title on lemon (black title and ×).
fn jose_tape(n: u8) -> bool {
    matches!(n, 3 | 5..=8)
}

/// How far an opened or closed panel's extras have come out, from `delay` s after it opened:
/// overshooting a touch as they land, going with the panel's own fade as it closes.
fn come_out(s: &S, delay: f32, dur: f32) -> f32 {
    let st = s.stage.as_ref().unwrap();
    match life(st, s.t) {
        Ok(u) => snap((u - delay).max(0.0), dur),
        Err(v) => 1.0 - ease_out(v / 0.14),
    }
}

/// Phantom Thieves round 2: option 3's card without the zigzag (5–7), and shapes after the
/// game's modals: the tutorial card's stacked slabs in charcoal (8) and in red (10), and the
/// info card (9). The content always sits on the cut black card, a straight rectangle; every
/// slanted shape is behind it, decoration only, and every shape is convex.
fn pt_card_r2(s: &S, n: u8, w: f32, h: f32) -> El {
    let card = cut_corners(w, h, 18.0);
    let st = s.stage.as_ref().unwrap();
    // 3's copies: sliding out from behind as the card lands.
    let e = match life(st, s.t) {
        Ok(u) => ease_out((u - 0.12) / 0.25),
        Err(v) => 1.0 - ease_out(v / 0.12),
    };
    let d = |b: f32| b * e;
    // The shapes swing out a beat later, overshooting a touch.
    let g = come_out(s, 0.14, 0.36);
    let toward = |from: &[[f32; 2]], to: &[[f32; 2]]| -> Vec<[f32; 2]> {
        from.iter().zip(to).map(|(a, b)| [a[0] + (b[0] - a[0]) * g, a[1] + (b[1] - a[1]) * g]).collect()
    };
    let rect = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
    let mut sh = Shape::new();
    match n {
        // The tutorial card's stacked slabs, in charcoal rather than its grey: one tilted out to
        // the top left, one to the bottom right, both behind 3's copies.
        8 => {
            let back = toward(&rect, &[[-44.0, -30.0], [w - 36.0, -56.0], [w + 2.0, h - 28.0], [-24.0, h - 8.0]]);
            let low = toward(&rect, &[[44.0, 26.0], [w + 38.0, 8.0], [w + 50.0, h + 18.0], [62.0, h + 38.0]]);
            sh = sh.fill(back, hex("#2e2e2e")).fill(low, hex("#222222"));
            sh = sh.fill(moved(&card, -d(8.0), -d(6.0)), cyan()).fill(moved(&card, d(10.0), d(8.0)), red());
            sh = sh.fill(inflate(&card, 2.0), paper()).fill(card, black());
        }
        // A second slab, red, skewed out behind the card, larger at the right and the bottom
        // (the tutorial card's stacked slabs in red); the cyan copy at the top left.
        10 => {
            let slab = toward(&rect, &[[60.0, -8.0], [w + 46.0, -36.0], [w + 30.0, h + 18.0], [40.0, h + 30.0]]);
            sh = sh.fill(inflate(&slab, 2.0), paper()).fill(slab, red()).fill(moved(&card, -d(8.0), -d(6.0)), cyan());
            sh = sh.fill(inflate(&card, 2.0), paper()).fill(card, black());
        }
        // A see-through cyan slab tilted out to the top left, a red tab out at the bottom
        // right, and the card's rim in cyan (the info card).
        9 => {
            let slab = toward(&rect, &[[-34.0, -20.0], [w - 60.0, -10.0], [w - 48.0, h + 4.0], [-26.0, h + 16.0]]);
            let ring = slab.iter().copied().chain(std::iter::once(slab[0])).collect::<Vec<_>>();
            let tab = moved(
                &[[w - 130.0, h - 8.0], [w + 20.0, h - 18.0], [w + 8.0, h + 16.0], [w - 138.0, h + 22.0]],
                -70.0 * (1.0 - g),
                -14.0 * (1.0 - g),
            );
            sh = sh.fill(slab.clone(), cyan().alpha(0.3)).stroke(ring, 2.0, cyan()).fill(inflate(&tab, 2.0), paper()).fill(tab, red());
            sh = sh.fill(inflate(&card, 3.0), cyan()).fill(card, black());
        }
        // Round 3: no card at all. 8's two dark grey slabs are the whole background, reshaped so
        // the panel's box (the content and its 18 pt inset) sits inside both: the back one
        // sticks out at the top and the left, the front one, which the content is on, at the
        // right and the bottom. They start as the box itself and swing out, as in 8.
        11 => {
            let back = toward(&rect, &[[-60.0, -34.0], [w + 6.0, -56.0], [w + 14.0, h - 8.0], [-44.0, h + 2.0]]);
            let front = toward(&rect, &[[-22.0, -12.0], [w + 18.0, -24.0], [w + 26.0, h + 6.0], [-14.0, h + 14.0]]);
            sh = sh.fill(back, hex("#222222")).fill(front, hex("#2e2e2e"));
        }
        // 5–7: 3's card, without the zigzag.
        _ => {
            sh = sh.fill(moved(&card, -d(8.0), -d(6.0)), cyan()).fill(moved(&card, d(10.0), d(8.0)), red());
            sh = sh.fill(inflate(&card, 2.0), paper()).fill(card, black());
        }
    }
    layer(sh, w, h)
}

// ------------------------------------------------------------------ the dialog, round 4

/// Round 4 (Phantom Thieves 12–20): two slabs of equal weight tilted against each other, and the
/// content straight across both. Neither slab holds the content alone; together they always cover
/// it. What the walks need beyond the option comes from the environment, so one build renders
/// every combination:
/// - `P5_KIND`: `clash` (default), `remove` (short) or `move` (tall, with a list);
/// - `P5_POP`: how it opens and closes, 1–3 ([`slabs_pose`]);
/// - `P5_WIN`: the window, `640x320` (with `--size` to match);
/// - `P5_SHAPE` (`moderate`, `bold`, `uneven`, or 16 corner offsets) and `P5_COL` (back, front,
///   overlap, back's rim, front's rim; `-` for none) try a shape or colours over the option's own.
fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// A slab's corners as offsets out of the content's box, clockwise from the top left: up or down
/// (`v`), and sideways (`h`). Positive is out of the box, negative into it. Each corner of the
/// box has one slab with both its offsets positive there, so that slab covers it.
#[derive(Clone, Copy)]
struct Slab {
    v: [f32; 4],
    h: [f32; 4],
}

/// The back slab (rising to the right) and the front one (falling to the right), for a box
/// 520 × 196.
fn slab_shape(name: &str) -> [Slab; 2] {
    match name {
        "moderate" => [
            Slab { v: [-26.0, 34.0, -24.0, 32.0], h: [36.0, 6.0, 34.0, 8.0] },
            Slab { v: [30.0, -26.0, 34.0, -26.0], h: [8.0, 36.0, 6.0, 32.0] },
        ],
        "bold" => [
            Slab { v: [-48.0, 54.0, -46.0, 50.0], h: [50.0, 4.0, 46.0, 8.0] },
            Slab { v: [48.0, -46.0, 54.0, -48.0], h: [6.0, 48.0, 4.0, 50.0] },
        ],
        // As drawn by the user: one steeply tilted, the other less, wider at one end.
        "uneven" => [
            Slab { v: [-60.0, 58.0, -34.0, 44.0], h: [50.0, 4.0, 26.0, 2.0] },
            Slab { v: [38.0, -22.0, 56.0, -30.0], h: [14.0, 50.0, 22.0, 40.0] },
        ],
        list => {
            let n: Vec<f32> = list.split(',').map(|x| x.trim().parse().expect("16 offsets")).collect();
            let q = |i: usize| [n[i], n[i + 1], n[i + 2], n[i + 3]];
            [Slab { v: q(0), h: q(4) }, Slab { v: q(8), h: q(12) }]
        }
    }
}

/// An option's colours: the two slabs, the part they share when it has its own, and their rims.
struct SlabLook {
    shape: &'static str,
    /// back, front, overlap, back's rim, front's rim; `-` for none.
    col: [&'static str; 5],
    rim: f32,
    muted: &'static str,
    /// The front is off-white: black text on it, off-white text past its edge.
    two_tone: bool,
}

fn slab_look(n: u8) -> SlabLook {
    let l = |shape, col, muted| SlabLook { shape, col, rim: 2.0, muted, two_tone: false };
    match n {
        12 => l("moderate", ["#141414", "#333333", "-", "-", "-"], "#c4c4c4"),
        13 => l("bold", ["#262626", "#4a4a4a", "-", "-", "-"], "#d4d4d4"),
        14 => l("bold", ["#a8000c", "#0b0b0b", "-", "#f4f2ec", "#f4f2ec"], "#dedede"),
        15 => l("uneven", ["#2e2e2e", "#8c000a", "-", "-", "-"], "#dedede"),
        // Neither in front: the part they share is black, each one's own corners keep its colour.
        16 => l("bold", ["#a8000c", "#4a4a4a", "#0b0b0b", "-", "-"], "#dedede"),
        // Both black, both outlines whole, as in the drawing.
        17 => l("bold", ["#0b0b0b", "#0b0b0b", "-", "#f4f2ec", "#f4f2ec"], "#c4c4c4"),
        18 => SlabLook { two_tone: true, ..l("bold", ["#0b0b0b", "#f4f2ec", "-", "-", "-"], "#c4c4c4") },
        19 => l("uneven", ["#0b0b0b", "#333333", "-", "#e60012", "-"], "#c4c4c4"),
        _ => l("bold", ["#0b0b0b", "#333333", "-", "#f4f2ec", "#f4f2ec"], "#c4c4c4"),
    }
}

/// How the slabs stand at a moment: their opacity, scale about the middle, how far they've swung
/// from parallel (0) to their tilts (1), and how far each is from its place sideways.
struct SlabsPose {
    alpha: f32,
    scale: f32,
    swing: f32,
    apart: f32,
    content: f32,
    scrim: f32,
}

/// The three ways in and out. The content never moves: it's at its place from the first frame,
/// and fades in only once the slabs cover it.
fn slabs_pose(pop: u8, lf: Result<f32, f32>) -> SlabsPose {
    let fade = |x: f32| x.clamp(0.0, 1.0);
    match lf {
        Ok(u) => {
            let scrim = ease_out(u / 0.2);
            match pop {
                // 1: both scale up from the middle, a touch too far, and settle.
                1 => SlabsPose {
                    alpha: fade(u / 0.035),
                    scale: 0.5 + 0.5 * snap(u, 0.27),
                    swing: 1.0,
                    apart: 0.0,
                    content: fade((u - 0.09) / 0.05),
                    scrim,
                },
                // 2: they pop in parallel, as one block, and swing out to their opposite tilts.
                2 => {
                    let x = ((u - 0.03) / 0.26).clamp(0.0, 1.0) - 1.0;
                    let swing = if u <= 0.03 { 0.0 } else { 1.0 + 3.8 * x.powi(3) + 2.8 * x.powi(2) };
                    SlabsPose {
                        alpha: fade(u / 0.035),
                        scale: 0.7 + 0.3 * snap(u, 0.2),
                        swing,
                        apart: 0.0,
                        content: fade((u - 0.07) / 0.05),
                        scrim,
                    }
                }
                // 3: they shoot in from opposite sides, meet, and the hit swells them once.
                _ => {
                    let hit = ((u - 0.13) / 0.14).clamp(0.0, 1.0);
                    let scale = 1.0 + 0.05 * (hit * std::f32::consts::PI).sin();
                    SlabsPose {
                        alpha: fade(u / 0.035),
                        scale,
                        swing: 1.0,
                        apart: 1.0 - ease_out(u / 0.14),
                        content: fade((u - 0.115) / 0.045),
                        scrim,
                    }
                }
            }
        }
        Err(v) => {
            let scrim = 1.0 - ease_out(v / 0.2);
            let content = 1.0 - fade(v / 0.035);
            // The slabs go once the content has.
            let x = fade((v - 0.025) / 0.115);
            let alpha = 1.0 - fade((v - 0.065) / 0.075);
            match pop {
                1 => SlabsPose { alpha, scale: 1.0 - 0.45 * x * x, swing: 1.0, apart: 0.0, content, scrim },
                2 => SlabsPose { alpha, scale: 1.0 - 0.25 * x * x, swing: 1.0 - ease_out(x), apart: 0.0, content, scrim },
                _ => SlabsPose { alpha, scale: 1.0, swing: 1.0, apart: x * x, content, scrim },
            }
        }
    }
}

/// The two slabs' corners in the box's points. The offsets come from the box and the room round
/// it: up and down they follow its width (so a tilt keeps its angle), sideways its height, and
/// both shrink together until the furthest corner is `EDGE` clear of the window's edge.
fn slab_quads(shape: &str, w: f32, h: f32, (win_w, win_h): (f32, f32), swing: f32) -> [Vec<[f32; 2]>; 2] {
    const EDGE: f32 = 7.0;
    let slabs = slab_shape(shape);
    let most = |f: fn(&Slab) -> [f32; 4]| slabs.iter().flat_map(f).fold(0.0, f32::max);
    let kv = (w / 520.0).min(((win_h - h) / 2.0 - EDGE).max(0.0) / most(|s| s.v));
    let kh = (h / 196.0).sqrt().clamp(0.8, 1.3).min(((win_w - w) / 2.0 - EDGE).max(0.0) / most(|s| s.h));
    slabs.map(|s| {
        let v = |i: usize| s.v[i] * kv * swing;
        let o = |i: usize| s.h[i] * kh * swing;
        vec![[-o(0), -v(0)], [w + o(1), -v(1)], [w + o(2), h + v(2)], [-o(3), h + v(3)]]
    })
}

/// `make`'s `w` × `h` drawing, kept only between two slanted lines, `top` and `bottom` (each its
/// height at the left and right edge). In 4-point columns: Rune's slanted mask doesn't compile on
/// Linux at this rev, and its clips are upright.
fn between(make: impl Fn() -> El, top: [f32; 2], bottom: [f32; 2], w: f32, h: f32) -> El {
    const STEP: f32 = 4.0;
    let mut e = el().size(w, h);
    let mut x = 0.0;
    while x < w {
        let k = (x + STEP / 2.0) / w;
        let y0 = (top[0] + (top[1] - top[0]) * k).clamp(0.0, h);
        let y1 = (bottom[0] + (bottom[1] - bottom[0]) * k).clamp(y0, h);
        let column = el().size(STEP, y1 - y0).clip_rounded(0.0).child(el().size(w, h).child(make()).pin(Some(-x), Some(-y0), None, None));
        e = e.child(column.pin(Some(x), Some(y0), None, None));
        x += STEP;
    }
    e
}

/// The list's folders in the Move dialog: a name, and how many items it holds.
const FOLDERS: [(&str, &str); 8] = [
    ("Making of", "12 items"),
    ("Subtitles", "3 items"),
    ("Posters", "8 items"),
    ("Soundtrack", "14 items"),
    ("Trailers", "2 items"),
    ("Storyboards", "31 items"),
    ("Interviews", "5 items"),
    ("Extras", "1 item"),
];
const FOLDER_H: f32 = 28.0;

fn dialog_r4(s: &S, p: &Parts, st: &Stage) -> El {
    let (win_w, win_h) = crate::win();
    let look = slab_look(st.opt);
    let r5 = st.opt >= 21;
    let muted = if r5 { stack(st.opt).muted } else { look.muted };
    let lf = life(st, s.t);
    let kind = env("P5_KIND").unwrap_or_else(|| "clash".into());
    let pose = slabs_pose(env("P5_POP").map_or(2, |v| v.parse().expect("1-3")), lf);
    let shape = env("P5_SHAPE").unwrap_or_else(|| look.shape.into());
    let cols: Vec<String> = match env("P5_COL") {
        Some(v) => v.split(',').map(str::to_owned).collect(),
        None => look.col.iter().map(|c| (*c).to_owned()).collect(),
    };
    let col_at = |i: usize| cols.get(i).filter(|c| *c != "-").map(|c| hex(c));

    const M: f32 = 18.0;
    let w = D_W.min(win_w - 60.0);
    // The list takes what the window leaves.
    let rows = (((win_h - 60.0 - 140.0) / FOLDER_H).floor() as usize).clamp(3, FOLDERS.len());
    // Round 5 leaves a little more room where the seam passes: `lead` under the title, `tail`
    // over the buttons.
    let (lead, tail) = match (r5, kind.as_str()) {
        (false, _) => (0.0, 0.0),
        (_, "remove") => (14.0, 6.0),
        _ => (8.0, 6.0),
    };
    // Where the text under the title starts and ends, for the seam.
    let (body, body_end) = match kind.as_str() {
        "remove" => (48.0 + lead, 74.0 + lead),
        "move" => (56.0 + lead, 56.0 + lead + rows as f32 * FOLDER_H),
        _ => (62.0 + lead, 88.0 + lead),
    };
    let foot_y = lead
        + tail
        + match kind.as_str() {
            "remove" => 88.0,
            "move" => 56.0 + rows as f32 * FOLDER_H + 16.0,
            _ => 114.0,
        };
    let h = foot_y + 54.0;
    // The middle of the gap under the title's letters, or of the one over the buttons.
    let seam = if stack(st.opt).lower_front { (40.0 + body + 5.0) / 2.0 - 4.0 } else { (body_end - 6.0 + foot_y - 4.0) / 2.0 };
    let (x0, y0) = (((win_w - w) / 2.0).round(), ((win_h - h) / 2.0).round());

    // The slabs, over the whole window so nothing clips them.
    let [back, front] = slab_quads(&shape, w, h, (win_w, win_h), pose.swing).map(|q| {
        // Kept in the window, whose edge an overshoot would pass at the smallest size.
        let place = |[x, y]: [f32; 2]| {
            let (x, y) = (x0 + w / 2.0 + (x - w / 2.0) * pose.scale, y0 + h / 2.0 + (y - h / 2.0) * pose.scale);
            [x.clamp(2.0, win_w - 2.0), y.clamp(2.0, win_h - 2.0)]
        };
        q.into_iter().map(place).collect::<Vec<_>>()
    });
    let far = win_w * 0.42 * pose.apart;
    let (back, front) = (moved(&back, -far, 0.0), moved(&front, far, 0.0));
    let mut sh = Shape::new();
    let slabs = [(&back, 0, 3), (&front, 1, 4)];
    // The rims go under both fills, so they follow the pair's outer outline and no line runs
    // through the content.
    for (q, _, rim) in slabs {
        if let Some(c) = col_at(rim) {
            sh = sh.fill(inflate(q, look.rim), c);
        }
    }
    for (q, fill, _) in slabs {
        sh = sh.fill(q.clone(), col_at(fill).expect("a slab's colour"));
    }
    if let Some(c) = col_at(2) {
        let both = clip_convex(&back, &front);
        if both.len() >= 3 {
            sh = sh.fill(both, c);
        }
    }
    // 17: both outlines whole, as in the drawing.
    if st.opt == 17 {
        for (q, _, rim) in slabs {
            let ring = q.iter().copied().chain(std::iter::once(q[0])).collect::<Vec<_>>();
            sh = sh.stroke(ring, look.rim, col_at(rim).unwrap_or(paper()));
        }
    }
    let slabs = layer(sh, win_w, win_h).opacity(pose.alpha).instant_changes();
    let (slabs, content_a, scrim_k) = if r5 {
        let pose = stack_pose(lf);
        (stack_layer(st.opt, &pose, (w, h), (x0, y0), seam), pose.content, pose.scrim)
    } else {
        (slabs, pose.content, pose.scrim)
    };

    // The words, apart from what's pressed, so option 18 can draw them once per colour.
    let at = |e: El, x: f32, y: f32| e.pin(Some(x), Some(y), None, None);
    let words = |fg: Color, muted: Color| {
        let title = |t: &str| at(text(t.to_owned()).font(ui(15.5, 800.0)).color(fg).wrap().w(w - 2.0 * M - 40.0), M, M);
        let line = |t: &str, c: Color, x: f32, y: f32, room: f32| {
            at(
                row()
                    .w(room)
                    .h(26.0)
                    .items_center()
                    .child(text(t.to_owned()).font(ui(13.0, 600.0)).color(c).truncate_middle().shrink().min_w(0.0)),
                x,
                y,
            )
        };
        let cross = at(el().size(24.0, 24.0).center().child(text("✕").font(TextStyle::new(14.0, 700.0)).color(fg)), w - M - 24.0, M);
        let mut e = el().size(w, h).child(cross);
        match kind.as_str() {
            "remove" => {
                e = e.child(title("Remove 3 torrents?")).child(line(
                    "Their files stay in the Downloads folder.",
                    muted,
                    M,
                    body,
                    w - 2.0 * M,
                ));
            }
            "move" => {
                e = e.child(title("Move poster.jpg to"));
                for (i, (name, items)) in FOLDERS.iter().take(rows).enumerate() {
                    let y = body + i as f32 * FOLDER_H + 1.0;
                    let on = i == 1;
                    e = e.child(line(name, fg, M + 14.0, y, 260.0));
                    let count = row()
                        .w(120.0)
                        .h(26.0)
                        .items_center()
                        .justify_end()
                        .child(text((*items).to_owned()).font(ui(13.0, 600.0)).color(if on { fg } else { muted }));
                    e = e.child(at(count, w - M - 14.0 - 120.0, y));
                }
            }
            _ => {
                e = e.child(title(D_TITLE)).child(line(D_PATH, muted, M, body, w - 2.0 * M - 34.0));
                e = e.child(at(folder_glyph(muted), w - M - 20.0, body + 5.0));
            }
        }
        e.pin(Some(0.0), Some(0.0), None, None).inert()
    };

    // What's pressed.
    let (ch, cp) = hp(s, "d-close");
    let close = el().size(24.0, 24.0).child(layer(Shape::new().fill(cut(24.0, 24.0, 6.0, 9), red().alpha(ch.clamp(0.0, 1.0))), 24.0, 24.0));
    let close = interactive(close.scale(1.0 - 0.1 * cp).instant_changes(), "d-close".into(), close_dialog);
    let focused = |key: &'static str, label: &'static str| {
        if st.destructive.is_some() {
            return crate::destructive::default_button(s, key, label, close_dialog);
        }
        el().size(button_box(label), BAR_H)
            .child(focus_ring(label, key, 1.0).pin(Some(0.0), Some(0.0), None, None))
            .child(button(s, p, key, label, true, close_dialog).pin(Some(0.0), Some(0.0), None, None))
    };
    let gap = || el().grow(1.0);
    let cancel = button(s, p, "d-cancel", "CANCEL", false, close_dialog);
    let foot = row().w(w - 2.0 * M).items_center().gap(8.0);
    let foot = match kind.as_str() {
        "remove" => foot.child(gap()).child(cancel).child(focused("d-rename", "REMOVE")),
        "move" => {
            foot.child(button(s, p, "d-use", "NEW FOLDER…", false, |_| {})).child(gap()).child(cancel).child(focused("d-rename", "MOVE"))
        }
        _ => foot
            .child(match st.destructive {
                None => button(s, p, "d-replace", "REPLACE", false, |_| {}),
                Some(n) => crate::destructive::live(s, "d-replace", "REPLACE", n, close_dialog),
            })
            .child(button(s, p, "d-use", "USE EXISTING", false, |_| {}))
            .child(gap())
            .child(cancel)
            .child(focused("d-rename", "RENAME…")),
    };
    let mut content = el().size(w, h).child(at(close, w - M - 24.0, M));
    if kind == "clash" {
        content = content.child(at(interactive(el().size(22.0, 22.0), "d-reveal".into(), |_| {}), w - M - 23.0, body + 2.0));
    }
    if kind == "move" {
        // The selected folder, on the list's red band with its cyan sliver.
        let (bw, y) = (w - 2.0 * M, body + FOLDER_H);
        let band = vec![[-10.0, 3.0], [bw + 6.0, 0.0], [bw - 4.0, FOLDER_H - 1.0], [0.0, FOLDER_H]];
        let sliver = vec![[bw * 0.45, FOLDER_H - 1.0], [bw - 4.0, FOLDER_H - 1.0], [bw - 6.0, FOLDER_H + 1.5], [bw * 0.47, FOLDER_H + 1.0]];
        content = content.child(at(
            el().size(bw, FOLDER_H).child(layer(Shape::new().fill(sliver, cyan()).fill(band, red()), bw, FOLDER_H)),
            M,
            y,
        ));
    }
    content = content.child(at(foot, M, foot_y)).child(words(paper(), hex(muted)));
    if look.two_tone {
        let q = slab_quads(&shape, w, h, (win_w, win_h), pose.swing)[1].clone();
        // The front's top and bottom edges, where they pass the box's left and right.
        let edge = |a: [f32; 2], b: [f32; 2]| [0.0, w].map(|x| a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0]));
        let dark = between(|| words(black(), hex("#4a4a4a")), edge(q[0], q[1]), edge(q[3], q[2]), w, h);
        content = content.child(dark.pin(Some(0.0), Some(0.0), None, None).inert());
    }
    let mut content = content.opacity(content_a).instant_changes();
    if lf.is_err() {
        content = content.inert();
    }
    let root = el().w(win_w).h(win_h).child(dialog_scrim(s, st.opt, scrim_k)).child(slabs).child(at(content, x0, y0));
    if r5 && env("P5_OUTLINE").is_some() { root.child(stack_outline(st.opt, (w, h), (x0, y0), seam, M)) } else { root }
}

// ------------------------------------------------------------------ the dialog, round 5

/// Round 5 (Phantom Thieves 21–24): 11's offset stack, with the content shared by the two slabs, as
/// on the game's tutorial card. The upper slab holds the title and the ×, the lower one the buttons;
/// each sticks out past the other at opposite corners, so the pair makes one stepped outline. The
/// front slab's edge passes through the gap between two lines of content, never through letters.
/// It shares round 4's content and `P5_KIND`, `P5_WIN` and `P5_COL` (upper, lower);
/// `P5_OUTLINE=1` draws each slab's outline and the content's box on top.
struct Stack {
    /// The lower slab is in front, its top edge the seam under the title; else the upper one is,
    /// its bottom edge the seam above the buttons.
    lower_front: bool,
    /// The upper slab's colour, and the lower one's.
    col: [&'static str; 2],
    muted: &'static str,
}

fn stack(n: u8) -> Stack {
    match n {
        21 => Stack { lower_front: true, col: ["#424242", "#424242"], muted: "#dedede" },
        22 => Stack { lower_front: true, col: ["#565656", "#2c2c2c"], muted: "#c8c8c8" },
        23 => Stack { lower_front: false, col: ["#424242", "#424242"], muted: "#dedede" },
        _ => Stack { lower_front: true, col: ["#5a0009", "#303030"], muted: "#c8c8c8" },
    }
}

/// The upper and the lower slab at rest, in the content box's points. `seam` is the height of the
/// front one's edge at the box's middle. The tilts keep their angle at every size; what sticks out
/// of the box shrinks until it's `EDGE` clear of the window's edge.
fn stack_quads(lower_front: bool, w: f32, h: f32, seam: f32, (win_w, win_h): (f32, f32)) -> [Vec<[f32; 2]>; 2] {
    const EDGE: f32 = 8.0;
    let kv = (((win_h - h) / 2.0 - EDGE).max(0.0) / 56.0).min(1.0);
    let kh = (((win_w - w) / 2.0 - EDGE).max(0.0) / 58.0).min(1.0);
    // The sides lean by an angle, less on a tall dialog, whose corners would run off.
    let lean = (h / 170.0).sqrt().clamp(0.9, 1.4);
    let (x, y) = (|v: f32| v * kh, |v: f32| v * kv);
    if lower_front {
        let upper =
            vec![[x(-54.0), y(-6.0)], [w + x(16.0), y(-56.0)], [w + x(16.0) + 9.0 * lean, h * 0.62], [x(-54.0) + 17.0 * lean, h * 0.78]];
        let lower =
            vec![[x(-20.0), seam + 9.5], [w + x(44.0), seam - 10.5], [w + x(58.0), h + y(14.0)], [x(-20.0) + 9.0 * lean, h + y(36.0)]];
        [upper, lower]
    } else {
        let upper = vec![[x(-16.0), y(-18.0)], [w + x(46.0), y(-40.0)], [w + x(58.0), seam - 10.5], [x(-16.0) + 7.0 * lean, seam + 9.5]];
        let lower = vec![[x(-56.0), h * 0.36], [w + x(8.0), h * 0.14], [w + x(22.0), h + y(8.0)], [x(-56.0) + 18.0 * lean, h + y(54.0)]];
        [upper, lower]
    }
}

/// How the slabs of round 5 stand at a moment. Both appear on the same frame, small and turned
/// too far, and snap to their own tilts, a touch past and back; the content follows.
struct StackPose {
    alpha: f32,
    /// Each slab's scale and turn (radians) about its own middle: upper, lower.
    slabs: [(f32, f32); 2],
    content: f32,
    scrim: f32,
}

fn stack_pose(lf: Result<f32, f32>) -> StackPose {
    let fade = |x: f32| x.clamp(0.0, 1.0);
    let turn = [-0.2, 0.15];
    match lf {
        Ok(u) => {
            let k = snap(u, 0.2);
            StackPose {
                alpha: fade(u / 0.03),
                slabs: turn.map(|t| (0.55 + 0.45 * k, t * (1.0 - k))),
                content: fade((u - 0.085) / 0.045),
                scrim: ease_out(u / 0.2),
            }
        }
        Err(v) => {
            let x = fade((v - 0.02) / 0.11);
            StackPose {
                alpha: 1.0 - fade((v - 0.06) / 0.07),
                slabs: turn.map(|t| (1.0 - 0.4 * x * x, t * x * x)),
                content: 1.0 - fade(v / 0.03),
                scrim: 1.0 - ease_out(v / 0.2),
            }
        }
    }
}

/// Round 5's slabs over the whole window, for a content box `w` × `h` at (`x0`, `y0`).
fn stack_layer(n: u8, pose: &StackPose, (w, h): (f32, f32), (x0, y0): (f32, f32), seam: f32) -> El {
    let (win_w, win_h) = crate::win();
    let st = stack(n);
    let cols: Vec<String> = match env("P5_COL") {
        Some(v) => v.split(',').map(str::to_owned).collect(),
        None => st.col.iter().map(|c| (*c).to_owned()).collect(),
    };
    let quads = stack_quads(st.lower_front, w, h, seam, (win_w, win_h));
    let placed: Vec<Vec<[f32; 2]>> = quads
        .iter()
        .zip(pose.slabs)
        .map(|(q, (k, turn))| {
            let mid = |i: usize| q.iter().map(|p| p[i]).sum::<f32>() / 4.0;
            let (cx, cy) = (mid(0), mid(1));
            turned(q, turn, cx, cy)
                .into_iter()
                // Kept in the window, whose edge the overshoot would pass at the smallest size.
                .map(|p| {
                    let (x, y) = (x0 + cx + (p[0] - cx) * k, y0 + cy + (p[1] - cy) * k);
                    [x.clamp(2.0, win_w - 2.0), y.clamp(2.0, win_h - 2.0)]
                })
                .collect()
        })
        .collect();
    let mut sh = Shape::new();
    for i in if st.lower_front { [0, 1] } else { [1, 0] } {
        sh = sh.fill(placed[i].clone(), hex(&cols[i]));
    }
    layer(sh, win_w, win_h).opacity(pose.alpha).instant_changes()
}

/// The proof picture's lines: the upper slab cyan, the lower one yellow, the content's box white.
fn stack_outline(n: u8, (w, h): (f32, f32), (x0, y0): (f32, f32), seam: f32, m: f32) -> El {
    let (win_w, win_h) = crate::win();
    let ring = |q: &[[f32; 2]]| moved(q, x0, y0).into_iter().chain(std::iter::once([q[0][0] + x0, q[0][1] + y0])).collect::<Vec<_>>();
    let [upper, lower] = stack_quads(stack(n).lower_front, w, h, seam, (win_w, win_h));
    let content = [[m, m], [w - m, m], [w - m, h - m], [m, h - m]];
    let sh = Shape::new().stroke(ring(&upper), 1.5, hex("#3fe0f0")).stroke(ring(&lower), 1.5, hex("#ffd400")).stroke(
        ring(&content),
        1.5,
        hex("#ffffff"),
    );
    layer(sh, win_w, win_h)
}
/// Jose's 5 and 6: the title's pose, its strip carried with it (`dx`, `dy`, scale, turn).
fn jose_head_pose(n: u8, lf: Result<f32, f32>) -> (f32, f32, f32, f32) {
    match (n, lf) {
        // 5: the tape is slapped on: big and turned, flattening down.
        (5, Ok(u)) => {
            let x = snap((u - 0.08).max(0.0), 0.3);
            (0.0, -4.0 * (1.0 - x), 1.16 - 0.16 * x, -0.06 * (1.0 - x))
        }
        // 6: the flag runs in from the left, as a row's selection does.
        (6, Ok(u)) => (-40.0 * (1.0 - ease_out((u - 0.04) / 0.34)), 0.0, 1.0, 0.0),
        _ => (0.0, 0.0, 1.0, 0.0),
    }
}

/// The title's lemon strip, in the head's points (the head sits at 18, 14 on the card): 5 the
/// torn tape, 6 the selection's swallowtail flag, run out past the board's left edge, with its
/// pale sliver under the right part.
fn jose_title_strip(n: u8) -> El {
    let (w, h) = (D_W - 36.0, 44.0);
    let yellow = jose_shop_yellow();
    if n == 5 {
        let strip = moved(&tape_strip(D_W - 16.0, 40.0, 7), -16.0, -6.0);
        let glow = layer(Shape::new().fill(inflate(&strip, 3.0), jose_shop_yellow_glow().alpha(0.35)), w, h).blur(5.0);
        return el().size(w, h).pin(Some(0.0), Some(0.0), None, None).child(glow).child(layer(
            Shape::new().fill(strip, yellow.alpha(0.95)),
            w,
            h,
        ));
    }
    let (xl, xr, y0, y1, notch) = (-46.0, w + 10.0, -9.0, 37.0, 18.0);
    let ym = (y0 + y1) / 2.0;
    // Two convex halves meeting at the notch's point, overlapping a hair so no seam shows.
    let upper = vec![[xl, y0], [xr, y0], [xr - 4.0, ym + 0.5], [xl + notch, ym + 0.5]];
    let lower = vec![[xl + notch, ym - 0.5], [xr - 4.0, ym - 0.5], [xr - 8.0, y1], [xl, y1]];
    let sliver = vec![[w - 180.0, y0 + 6.0], [xr + 6.0, y0 + 6.0], [xr - 2.0, y1 + 5.0], [w - 188.0, y1 + 5.0]];
    let glow = layer(
        Shape::new()
            .fill(inflate(&upper, 3.0), jose_shop_yellow_glow().alpha(0.35))
            .fill(inflate(&lower, 3.0), jose_shop_yellow_glow().alpha(0.35)),
        w,
        h,
    )
    .blur(5.0);
    let sh = Shape::new().fill(sliver, jose_shop_pale()).fill(upper, yellow).fill(lower, yellow);
    el().size(w, h).pin(Some(0.0), Some(0.0), None, None).child(glow).child(layer(sh, w, h))
}

/// Jose's round 2 boards, all on 3's glass and cream rim: 5 with a moon and stars popping out
/// at its corners, 6 plain (its flag is with the title), 7 a night window on a hook, 8 risen
/// out of a heap of moons and stars.
fn jose_card_r2(s: &S, n: u8, w: f32, h: f32) -> El {
    let card = rounded(w, h, 9.0);
    let yellow = jose_shop_yellow();
    let mut back = Shape::new();
    let mut sh = Shape::new().fill(card.clone(), glass().alpha(0.84));
    // Lemon pieces drawn in front of the board, and their glow.
    let mut lemon = Shape::new();
    let mut glow = Shape::new();
    let star = |lemon: Shape, glow: Shape, x: f32, y: f32, r: f32, turn: f32, k: f32| {
        if k <= 0.01 {
            return (lemon, glow);
        }
        let p = grown(&star_soft(x, y, r, turn), x, y, k);
        (lemon.fill(p.clone(), yellow), glow.fill(grown(&p, x, y, 1.2), jose_shop_yellow_glow().alpha(0.5)))
    };
    let moon = |mut lemon: Shape, mut glow: Shape, x: f32, y: f32, r: f32, turn: f32, k: f32| {
        if k <= 0.01 {
            return (lemon, glow);
        }
        for q in moon_pieces(x, y, r, turn) {
            let q = grown(&q, x, y, k);
            glow = glow.fill(inflate(&q, 2.0), jose_shop_yellow_glow().alpha(0.4));
            lemon = lemon.fill(q, yellow);
        }
        (lemon, glow)
    };
    match n {
        5 => {
            // A moon hooked under the bottom-left corner, three stars at the top right, each
            // popping out, spinning, one after another.
            let k = come_out(s, 0.12, 0.32);
            (lemon, glow) = moon(lemon, glow, -16.0, h + 6.0, 34.0, 0.4 - 0.8 * (1.0 - k), k);
            for (i, (x, y, r, t0)) in
                [(w + 6.0, -8.0, 21.0, 0.2), (w - 40.0, -22.0, 12.0, -0.3), (w + 30.0, 34.0, 10.0, 0.5)].into_iter().enumerate()
            {
                let k = come_out(s, 0.18 + 0.07 * i as f32, 0.32);
                (lemon, glow) = star(lemon, glow, x, y, r, t0 + 1.4 * (1.0 - k), k);
            }
        }
        7 => {
            // The glass is a night window: faint stars twinkling, a comet crossing it, and a
            // moon hooked on its top-left corner, under the tape.
            for k in 0..90u32 {
                let (x, y) = (12.0 + noise(k * 3 + 101) * (w - 24.0), 52.0 + noise(k * 3 + 102) * (h - 58.0));
                // None under the path or the buttons' labels.
                if (y > 66.0 && y < 100.0 && x < 420.0) || (y > 116.0 && y < 156.0) {
                    continue;
                }
                let tw = 0.35 + 0.65 * (0.5 + 0.5 * (s.t * (1.0 + noise(k) * 2.0) + k as f32).sin());
                sh = sh.fill(circle(x, y, 0.7 + noise(k * 3 + 103) * 1.0), jose_shop_pale().alpha(0.6 * tw));
            }
            // Two comets behind the board, sweeping up past its right side and over the top.
            back = back.fill(comet(w - 260.0, h + 160.0, 446.0, -0.55, -1.0, 12.0), jose_shop_pale().alpha(0.85));
            back = back.fill(comet(w - 260.0, h + 160.0, 416.0, -0.62, -1.06, 8.0), hex("#7fe3ff").alpha(0.75));
            (back, glow) = moon(back, glow, 4.0, -8.0, 30.0, 0.8, 1.0);
        }
        8 => {
            // A heap of moons and stars piled under the board's bottom edge, bouncing in from
            // the corners in.
            // Mounds at the two corners, outside the content; star or moon, where, how big.
            let heap: [(bool, f32, f32, f32); 16] = [
                (false, -30.0, 10.0, 22.0),
                (true, -6.0, 18.0, 15.0),
                (false, 16.0, 22.0, 12.0),
                (true, -46.0, -12.0, 13.0),
                (false, -22.0, -24.0, 17.0),
                (false, -54.0, 22.0, 12.0),
                (true, 36.0, 20.0, 8.0),
                (false, -38.0, -42.0, 10.0),
                (false, w + 28.0, 12.0, 21.0),
                (true, w + 2.0, 20.0, 14.0),
                (false, w - 20.0, 22.0, 11.0),
                (true, w + 48.0, -16.0, 15.0),
                (false, w + 22.0, -26.0, 15.0),
                (true, w + 58.0, 20.0, 10.0),
                (false, w - 38.0, 18.0, 8.0),
                (true, w + 36.0, -46.0, 9.0),
            ];
            for (i, (is_star, x, dy, r)) in heap.into_iter().enumerate() {
                let i = i as u32;
                let k = come_out(s, 0.1 + 0.035 * (i % 8) as f32, 0.3);
                let (y, k) = (h + dy + 18.0 * (1.0 - k), 0.5 + 0.5 * k);
                let turn = (noise(i * 7 + 4) - 0.5) * 2.0;
                if is_star {
                    (lemon, glow) = star(lemon, glow, x, y, r * 0.9, turn, k);
                } else {
                    (lemon, glow) = moon(lemon, glow, x, y, r, turn + 0.8, k);
                }
            }
        }
        _ => {}
    }
    for q in rim_pieces(&card, 3.2) {
        sh = sh.fill(q, cream());
    }
    let mut out = el().size(w, h).child(layer(glow.clone(), w, h).blur(5.0)).child(layer(back, w, h)).child(layer(sh, w, h));
    if matches!(n, 7 | 8) {
        let strip = moved(&tape_strip(w - 16.0, 40.0, 7), 2.0, 8.0);
        let tglow = layer(Shape::new().fill(inflate(&strip, 3.0), jose_shop_yellow_glow().alpha(0.35)), w, h).blur(5.0);
        out = out.child(tglow).child(layer(Shape::new().fill(strip, yellow.alpha(0.95)), w, h));
    }
    out.child(layer(lemon, w, h))
}

// ------------------------------------------------------------------ the menu panel

/// One menu row: today's row menu and file menu items.
#[derive(Clone, Copy)]
enum Item {
    /// key, icon, label, key hint, greyed, checked, opens a submenu
    Row(&'static str, &'static str, &'static str, &'static str, bool, bool, bool),
    Sep,
}

const ROW_MENU: [Item; 12] = [
    Item::Row("m-pause", "❙❙", "Pause", "", false, false, false),
    Item::Row("m-check", "✓", "Check", "", true, false, false),
    Item::Sep,
    Item::Row("m-open", "↗", "Open", "Ctrl+O", false, false, false),
    Item::Row("m-show", "▤", "Show in Files", "Ctrl+Shift+O", false, false, false),
    Item::Row("m-move", "➜", "Move to", "", false, false, true),
    Item::Row("m-rename", "✎", "Rename…", "", false, false, false),
    Item::Sep,
    Item::Row("m-copy", "❐", "Copy", "", false, false, true),
    Item::Sep,
    Item::Row("m-remove", "≡", "Remove (keep files)", "Delete", false, false, false),
    Item::Row("m-delete", "✕", "Delete (files to the Trash)", "Ctrl+Delete", false, false, false),
];

/// Move to ▸: no icon and nothing to check, so no gutter.
const MOVE_TO: [Item; 6] = [
    Item::Row("m-sub-downloads", "", "Downloads", "Default", false, false, false),
    Item::Row("m-sub-films", "", "Films", "", false, false, false),
    Item::Row("m-sub-isos", "", "Isos", "", false, false, false),
    Item::Row("m-sub-clash", "", "Clash", "", false, false, false),
    Item::Sep,
    Item::Row("m-sub-other", "", "Other…", "", false, false, false),
];

/// The file menu, the walk's second opening: Priority ▸ has the ✓ gutter.
const FILE_MENU: [Item; 6] = [
    Item::Row("m-fopen", "↗", "Open", "Ctrl+O", false, false, false),
    Item::Row("m-fshow", "▤", "Show in Files", "Ctrl+Shift+O", false, false, false),
    Item::Row("m-priority", "⇅", "Priority", "", false, false, true),
    Item::Row("m-frename", "✎", "Rename…", "", false, false, false),
    Item::Sep,
    Item::Row("m-fcopy", "❐", "Copy", "", false, false, true),
];

const PRIORITY: [Item; 4] = [
    Item::Row("m-sub-high", "", "High", "", false, false, false),
    Item::Row("m-sub-normal", "", "Normal", "", false, true, false),
    Item::Row("m-sub-low", "", "Low", "", false, false, false),
    Item::Row("m-sub-off", "", "Off", "", false, false, false),
];

const M_ROW: f32 = 28.0;
const M_SEP: f32 = 9.0;
const M_PAD: f32 = 6.0;
/// Wider than Phantom's 280 minimum: the stand-in faces are wider, and a menu grows to fit.
const M_W: f32 = 344.0;
const M_SUB_W: f32 = 190.0;
/// Where a right-click opened the menu.
const M_AT: (f32, f32) = (250.0, 128.0);

fn menu_h(items: &[Item]) -> f32 {
    M_PAD * 2.0 + items.iter().map(|i| if matches!(i, Item::Sep) { M_SEP } else { M_ROW }).sum::<f32>()
}

fn pick(s: &mut S) {
    if s.pop.open {
        text_r4::popups::chose(s);
    }
    close_dialog(s);
}

fn grey_press(key: &'static str) -> impl Fn(&mut S) + 'static {
    move |s: &mut S| {
        let t = s.t;
        if let Some(st) = s.stage.as_mut() {
            st.tip = Some((key.to_owned(), t));
        }
    }
}

fn menu(s: &S, st: &Stage) -> El {
    // The settled look, option 0, is option 4 in both themes: Phantom Thieves' option 1 with the
    // list's selected-row band, and Jose's option 1 with the list's flag on its plain glass.
    let n = if st.opt == 0 { 4 } else { st.opt };
    let lf = life(st, s.t);
    let second = st.closes % 2 == 1;
    let (items, sub, sub_key): (&[Item], &[Item], &str) =
        if second { (&FILE_MENU, &PRIORITY, "m-priority") } else { (&ROW_MENU, &MOVE_TO, "m-move") };
    let mh = menu_h(items);
    let (a, k) = match lf {
        Ok(u) => (ease_out(u / 0.1), if pt() { 0.86 + 0.14 * snap(u, 0.22) } else { 0.96 + 0.04 * ease_out(u / 0.2) }),
        Err(v) => (1.0 - ease_out(v / 0.1), 1.0),
    };
    let dy = if !pt() { if let Ok(u) = lf { 6.0 * (1.0 - ease_out(u / 0.2)) } else { 0.0 } } else { 0.0 };
    let main = menu_panel(s, n, items, M_W, mh, sub_key, st);
    let mut main = main.origin(0.0, 0.0).scale(k).offset(0.0, dy).opacity(a).instant_changes();
    if lf.is_err() {
        main = main.inert();
    }
    // The submenu: beside its item, sliding out from behind it.
    let sub_y = {
        let mut y = M_PAD;
        for i in items {
            match i {
                Item::Row(key, ..) if *key == sub_key => break,
                Item::Sep => y += M_SEP,
                _ => y += M_ROW,
            }
        }
        y
    };
    let (open_sub, since) = st.sub;
    let sk = if open_sub && lf.is_ok() {
        ease_out((s.t - since - 0.05) / 0.14)
    } else if lf.is_ok() {
        1.0 - ease_out((s.t - since) / 0.1)
    } else {
        0.0
    };
    let sh = menu_h(sub);
    let mut subp = menu_panel(s, n, sub, M_SUB_W, sh, "", st).offset(-14.0 * (1.0 - sk), 0.0).opacity(sk * a).instant_changes();
    if sk < 0.5 {
        subp = subp.inert();
    }
    // A greyed item's reason, under it, on a press.
    let tip = st.tip.as_ref().map(|(key, at)| {
        let mut y = M_PAD;
        for i in items {
            match i {
                Item::Row(k2, ..) if k2 == key => break,
                Item::Sep => y += M_SEP,
                _ => y += M_ROW,
            }
        }
        (y + M_ROW + 2.0, *at)
    });
    let tip_el = match tip {
        Some((y, at)) => {
            tip_box(s, 1, "Drive MyDisk isn't connected", false, s.t - at, 0.0).pin(Some(M_AT.0 + 34.0), Some(M_AT.1 + y), None, None)
        }
        None => el(),
    };
    el().w(W)
        .h(H)
        .child(main.pin(Some(M_AT.0), Some(M_AT.1), None, None))
        .child(subp.pin(Some(M_AT.0 + M_W - 6.0), Some(M_AT.1 + sub_y - M_PAD), None, None))
        .child(tip_el)
}

/// A menu panel `w` × `h` of `items`, in option `n`'s look. `gutter` is whether its items show
/// icons or checks; each panel decides for itself.
#[allow(clippy::too_many_arguments)]
fn menu_panel(s: &S, n: u8, items: &[Item], w: f32, h: f32, sub_key: &str, st: &Stage) -> El {
    let gutter = items.iter().any(|i| matches!(i, Item::Row(_, icon, _, _, _, check, _) if !icon.is_empty() || *check))
        || items.iter().any(|i| matches!(i, Item::Row(_, _, _, _, _, true, _)));
    let back = menu_back(s, n, w, h);
    let mut list = col().pin(Some(0.0), Some(M_PAD), None, None).w(w);
    for it in items {
        match *it {
            Item::Sep => list = list.child(menu_sep(n, w)),
            Item::Row(key, icon, label, hint, greyed, checked, opens) => {
                let open_sub = opens && st.sub.0 && key == sub_key;
                list = list.child(menu_row(s, n, w, key, icon, label, hint, greyed, checked, opens, open_sub, gutter));
            }
        }
    }
    el().size(w, h).child(back).child(list)
}

fn menu_ink(n: u8) -> (Color, Color, Color) {
    // (text, hint, greyed): greyed keeps today's contrast, about half the text's.
    match (pt(), n) {
        (true, 2) => (black(), hex("#6a6a6a"), hex("#9b9b9b")),
        (true, _) => (paper(), hex("#a9a9a9"), hex("#6e6e6e")),
        (false, 2) => (navy(), navy().alpha(0.6), navy().alpha(0.4)),
        (false, _) => (jose_shop_pale(), hex("#f3eeb6").alpha(0.6), hex("#f3eeb6").alpha(0.4)),
    }
}

fn menu_back(s: &S, n: u8, w: f32, h: f32) -> El {
    let _ = s;
    if pt() {
        let sh = match n {
            2 => {
                let card = cut_corners(w, h, 10.0);
                Shape::new().fill(moved(&card, 7.0, 6.0), black()).fill(inflate(&card, 2.5), black()).fill(card, paper())
            }
            _ => {
                let card = cut_corners(w, h, 10.0);
                Shape::new().fill(moved(&card, 7.0, 6.0), black().alpha(0.7)).fill(inflate(&card, 2.5), paper()).fill(card, black())
            }
        };
        return layer(sh, w, h);
    }
    let card = rounded(w, h, 9.0);
    let ring = card.iter().copied().chain(std::iter::once(card[0])).collect::<Vec<_>>();
    // Option 1's lemon glow and rim, over each ground.
    let glow = || layer(Shape::new().stroke(ring.clone(), 4.0, jose_shop_yellow_glow().alpha(0.5)), w, h).blur(5.0);
    let rim = || layer(Shape::new().stroke(ring.clone(), 1.3, jose_shop_pale()), w, h);
    // The buttons' ground: the dark navy glass at 58%, frosting what's behind it.
    let frosted = |a: f32| {
        el().size(w, h).clip_rounded(9.0).backdrop_blur(10.0).child(layer(Shape::new().fill(card.clone(), glass().alpha(a)), w, h)).pin(
            Some(0.0),
            Some(0.0),
            None,
            None,
        )
    };
    match n {
        5 => el().size(w, h).child(glow()).child(frosted(0.58)).child(rim()),
        6 => {
            // The night sky inside the card: its deep bands, its nebula texture, a few stars.
            let bands = ["#00031a", "#010a2a", "#02123a", "#031a4a", "#05225a", "#082a66", "#0c3474"];
            let mut sky = Shape::new();
            for (k, c) in bands.iter().enumerate() {
                let (y0, y1) = (h * k as f32 / bands.len() as f32, h * (k + 1) as f32 / bands.len() as f32 + 1.0);
                sky = sky.fill(vec![[0.0, y0 + 10.0], [w, y0 - 10.0], [w, y1 - 10.0], [0.0, y1 + 10.0]], hex(c));
            }
            let inside = el()
                .size(w, h)
                .clip_rounded(9.0)
                .child(layer(Shape::new().fill(card.clone(), hex("#00031a")), w, h))
                .child(layer(sky, w, h))
                .child(crate::nebula::nebula_texture(s, w, h).pin(Some(0.0), Some(0.0), None, None))
                .child(menu_stars(s, w, h, 0.55).pin(Some(0.0), Some(0.0), None, None));
            el().size(w, h).child(glow()).child(inside.pin(Some(0.0), Some(0.0), None, None)).child(rim())
        }
        // A darker frost, so less of the list shows through, dusted with the sky's stars.
        7 => el()
            .size(w, h)
            .child(glow())
            .child(frosted(0.78))
            .child(el().size(w, h).clip_rounded(9.0).child(menu_stars(s, w, h, 1.0)).pin(Some(0.0), Some(0.0), None, None))
            .child(rim()),
        2 => el()
            .size(w, h)
            .child(layer(Shape::new().fill(moved(&card, 3.0, 5.0), black().alpha(0.35)), w, h + 8.0).blur(5.0))
            .child(layer(Shape::new().fill(card, cream().alpha(0.98)), w, h)),
        _ => el()
            .size(w, h)
            .child(layer(Shape::new().stroke(ring.clone(), 4.0, jose_shop_yellow_glow().alpha(0.5)), w, h).blur(5.0))
            .child(layer(Shape::new().fill(card, glass().alpha(0.97)), w, h))
            .child(layer(Shape::new().stroke(ring, 1.3, jose_shop_pale()), w, h)),
    }
}

/// A sparse dust of the sky's stars over a `w` × `h` card, twinkling slowly and only partway:
/// white and pale cyan, one in four lemon, at most `a` strong.
fn menu_stars(s: &S, w: f32, h: f32, a: f32) -> El {
    let (mut halo, mut core) = (Shape::new(), Shape::new());
    let count = (w * h / 900.0) as u32;
    for i in 0..count {
        let (x, y) = (noise(i * 5 + 701) * w, noise(i * 5 + 702) * h);
        let tw = 0.6 + 0.4 * (s.t * (0.4 + 0.8 * noise(i * 5 + 703)) + i as f32 * 1.7).sin();
        let b = (0.3 + 0.7 * noise(i * 5 + 704).powi(2)) * tw * a;
        let c = if noise(i * 5 + 705) < 0.25 {
            jose_shop_yellow()
        } else if i % 2 == 0 {
            hex("#ffffff")
        } else {
            hex("#bff6ff")
        };
        let r = 0.9 + 1.3 * noise(i * 5 + 706).powi(3);
        halo = halo.fill(circle(x, y, r * 3.5), c.alpha(0.5 * b));
        core = core.fill(circle(x, y, r), c.alpha(b));
    }
    el().size(w, h).child(layer(halo, w, h).blur(2.5)).child(layer(core, w, h))
}

fn menu_sep(n: u8, w: f32) -> El {
    let c = match (pt(), n) {
        (true, 2) => black().alpha(0.35),
        (true, _) => paper().alpha(0.3),
        (false, 2) => navy().alpha(0.25),
        (false, _) => jose_shop_pale().alpha(0.25),
    };
    let sh = if pt() {
        Shape::new().line([10.0, M_SEP / 2.0 + 1.0], [w - 10.0, M_SEP / 2.0 - 1.0], 1.2, LineCap::Butt, c)
    } else {
        Shape::new().line([12.0, M_SEP / 2.0], [w - 12.0, M_SEP / 2.0], 1.0, LineCap::Round, c)
    };
    el().w(w).h(M_SEP).child(layer(sh, w, M_SEP))
}

#[allow(clippy::too_many_arguments)]
fn menu_row(
    s: &S,
    n: u8,
    w: f32,
    key: &'static str,
    icon: &str,
    label: &str,
    hint: &str,
    greyed: bool,
    checked: bool,
    opens: bool,
    sub_open: bool,
    gutter: bool,
) -> El {
    let (ink, hint_c, grey) = menu_ink(n);
    // Hovered, or the item whose submenu is open; a greyed item takes no highlight.
    let lit = !greyed && (s.hovered.as_deref() == Some(key) || s.pressed.as_deref() == Some(key) || sub_open);
    // Option 4 (both themes) takes the list's own springs for its selection: in with an
    // overshoot, out quick and settled (`row_amounts`).
    let springs = if n == 4 || (!pt() && (5..=7).contains(&n)) { ((20.0, 0.55), (30.0, 1.0)) } else { ((20.0, 0.62), (24.0, 1.0)) };
    let ha = eased(s, &format!("{key}#h"), if lit { 1.0 } else { 0.0 }, springs.0, springs.1).max(0.0);
    let pa = eased(s, &format!("{key}#p"), if s.pressed.as_deref() == Some(key) { 1.0 } else { 0.0 }, (26.0, 1.0), (26.0, 1.0));
    let seed = active_seed(s, key);
    let h = M_ROW;
    // Where the highlight has wiped to, and in what ink the label reads over it.
    let (mut bg, mut over_ink) = (Shape::new(), ink);
    let mut nudge = 0.0;
    let mut wipe = 0.0;
    // The list row's tilt, and Jose's flag glow (a layer only Jose's options 4–7 have).
    let mut turn = 0.0;
    let mut glow_sh: Option<Shape> = None;
    if pt() {
        match n {
            4 => {
                // The list's selected row (`torrent_row`), at the menu row's height: its band and
                // wedge out past the left edge, the cyan sliver under it, stretched in from the
                // wedge's point with the overshoot, and the slight tilt. Pressed dims it, as in 1.
                let f = ha;
                let lean = 4.0 + 6.0 * noise(seed);
                let band = vec![
                    [-26.0, h / 2.0 + 2.0],
                    [-10.0 + lean, 2.0],
                    [w + 10.0 + lean, 0.0],
                    [w + 4.0 - lean, h - 3.0],
                    [-12.0 - lean, h - 1.0],
                ];
                let band: Vec<[f32; 2]> = band.into_iter().map(|p| [-26.0 + (p[0] + 26.0) * f, p[1]]).collect();
                let sliver: Vec<[f32; 2]> = living(w * 0.4, h - 10.0, 4.0, s.t, seed)
                    .into_iter()
                    .map(|p| [-26.0 + (w * 0.6 + p[0] + 26.0) * f, p[1] + 5.0])
                    .collect();
                if f > 0.001 {
                    bg = bg.fill(sliver, cyan()).fill(band, red().alpha(1.0 - 0.25 * pa));
                }
                over_ink = paper();
                turn = tilt(seed, 0.004, 0.012) * ha.min(1.0);
            }
            1 => {
                // A red band with a wedge past the panel's left edge, stretching in with an
                // overshoot, as the list's selection.
                let lean = 3.0 + 4.0 * noise(seed);
                let band = vec![
                    [-16.0, h / 2.0 + 1.0],
                    [-6.0 + lean, 1.0],
                    [w + 4.0 + lean, 0.0],
                    [w - 2.0 - lean, h - 1.0],
                    [-8.0 - lean, h - 1.0],
                ];
                let band: Vec<[f32; 2]> = band.into_iter().map(|p| [-16.0 + (p[0] + 16.0) * ha, p[1]]).collect();
                bg = bg.fill(band, red().alpha(ha.min(1.0) * (1.0 - 0.25 * pa)));
                over_ink = paper();
                wipe = 0.0;
            }
            2 => {
                // A black slab wiping in from the left; the label swaps at the wipe.
                let x = (w + 10.0) * ha.min(1.0);
                let slab = vec![[-4.0, 1.0], [x, 0.0], [x - 6.0, h - 1.0], [-4.0, h]];
                if x > 1.0 {
                    bg = bg.fill(slab, if pa > 0.5 { red() } else { black() });
                }
                over_ink = paper();
                wipe = x - 3.0;
            }
            _ => {
                // The list's hover: a red shard points at the row, a zigzag runs under it, and
                // the row steps in.
                let shard = blade(10.0, h - 12.0, 3.0, seed);
                bg = bg.fill(moved(&shard, -8.0, 6.0), red().alpha(ha.min(1.0)));
                bg = bg.stroke(zigzag(30.0, w - 20.0, h - 5.0, 7.0, 2.6), 2.0, red().alpha(ha.min(1.0)));
                nudge = 8.0 * ha;
            }
        }
    } else {
        match n {
            4..=7 => {
                // The list's selected-row flag (`torrent_row`): a swallowtail at the left, a
                // point at the right, the top and bottom edges swaying and bowed, a lemon glow
                // and a pale sliver under it. The list fades its flag in; here it stretches in
                // from the swallowtail with the list's overshoot, and the label swaps to black
                // at its edge, so the cream label never sits on a half-faded flag.
                let f = ha;
                let sway = |x: f32, k: f32| (s.t * 2.2 + x * 0.012 + k).sin() * 3.0;
                let segs = 12;
                let mut pts = vec![[-4.0, sway(-4.0, 0.0)]];
                for k in 1..=segs {
                    let x = -4.0 + (w + 12.0) * k as f32 / segs as f32;
                    pts.push([x, 1.0 + sway(x, 0.0)]);
                }
                pts.push([w + 2.0, h * 0.5]);
                for k in (0..=segs).rev() {
                    let x = -4.0 + (w + 12.0) * k as f32 / segs as f32;
                    pts.push([x - 8.0, h - 1.0 + sway(x, 1.3)]);
                }
                pts.push([12.0, h * 0.5]);
                let bow = |p: [f32; 2]| {
                    let u = ((p[0] + 4.0) / (w + 12.0)).clamp(0.0, 1.0);
                    [p[0], p[1] - 4.0 * (1.0 - (2.0 * u - 1.0).powi(2)) + 2.0]
                };
                let stretch = |p: [f32; 2]| [-4.0 + (p[0] + 4.0) * f, p[1]];
                let band: Vec<[f32; 2]> = pts.into_iter().map(bow).map(stretch).collect();
                let sliver: Vec<[f32; 2]> =
                    living(w * 0.4, h - 10.0, 4.0, s.t, seed).into_iter().map(|p| stretch([w * 0.6 + p[0], p[1] + 5.0])).collect();
                if f > 0.001 {
                    let k = f.min(1.0);
                    glow_sh = Some(Shape::new().fill(inflate(&band, 2.0), jose_shop_yellow_glow().alpha(0.32 * k)));
                    let c = jose_shop_yellow().alpha(0.94);
                    let c = if pa > 0.01 { c.mix(jose_shop_yellow_glow(), 0.35 * pa) } else { c };
                    bg = bg.fill(sliver, jose_shop_pale().alpha(0.5 * k)).fill(band, c);
                } else {
                    glow_sh = Some(Shape::new());
                }
                over_ink = black();
                // Where the flag covers the label's whole height: its bottom edge's end.
                wipe = -4.0 + (w + 4.0) * f - 6.0;
                nudge = 8.0 * ha;
            }
            1 | 2 => {
                // 1: the selection's lemon flag; 2: a navy band on the cream. Both wipe in from
                // the left, the label swapping at the wipe.
                let x = (w + 8.0) * ha.min(1.0);
                let c = if n == 1 { jose_shop_yellow() } else { navy() };
                if x > 1.0 {
                    let flag = if n == 1 {
                        let sway = |q: f32, k: f32| (s.t * 2.2 + q * 0.012 + k).sin() * 1.2;
                        vec![
                            [2.0, 1.0 + sway(0.0, 0.0)],
                            [x - 6.0, 1.0 + sway(x, 0.0)],
                            [x, h / 2.0],
                            [x - 6.0, h - 1.0 + sway(x, 1.3)],
                            [2.0, h - 1.0 + sway(0.0, 1.3)],
                            [10.0, h / 2.0],
                        ]
                    } else {
                        round_poly(&[[4.0, 2.0], [x.max(10.0) - 4.0, 2.0], [x.max(10.0) - 4.0, h - 2.0], [4.0, h - 2.0]], 5.0)
                    };
                    // Pressed deepens it.
                    let c = if pa > 0.01 { c.mix(if n == 1 { jose_shop_yellow_glow() } else { black() }, 0.35 * pa) } else { c };
                    bg = bg.fill(flag, c);
                }
                over_ink = if n == 1 { black() } else { cream() };
                wipe = x - 4.0;
                nudge = if n == 1 { 4.0 * ha } else { 0.0 };
            }
            _ => {
                // The list's hover flag at a quarter strength, and a star twinkling in at the left.
                let flag = vec![[2.0, 1.0], [w - 8.0, 1.0], [w - 2.0, h / 2.0], [w - 8.0, h - 1.0], [2.0, h - 1.0], [10.0, h / 2.0]];
                bg = bg.fill(flag, jose_shop_yellow().alpha(0.25 * ha.min(1.0) + 0.15 * pa));
                let r = 4.5 * ha.clamp(0.0, 1.2);
                if r > 0.3 {
                    bg = bg.fill(star_soft(5.0, h / 2.0, r * 0.8, s.t * 1.5), jose_shop_yellow().alpha(ha.min(1.0)));
                }
                nudge = 6.0 * ha;
            }
        }
    }
    let text_c = if greyed { grey } else { ink };
    let gut = if gutter { 26.0 } else { 0.0 };
    // The ✓ and ▸ in the theme's accent, or in the label's ink over a highlight.
    let accent = match (pt(), n) {
        (true, 2) => red(),
        (true, _) => red(),
        (false, 2) => navy(),
        (false, _) => jose_shop_yellow(),
    };
    let line = |c: Color, hint_ink: Color, acc: Color| {
        let mut r = row().w(w).h(h).items_center().pl(12.0 + nudge).pr(14.0);
        if gutter {
            let (mark, mc) = if checked { ("✓", acc) } else { (icon, c) };
            r = r.child(el().w(gut).child(text(mark.to_owned()).font(TextStyle::new(13.0, 700.0)).color(mc)));
        }
        r = r.child(text(label.to_owned()).font(ui(13.5, if pt() { 800.0 } else { 600.0 })).color(c)).child(el().grow(1.0));
        if !hint.is_empty() {
            r = r.child(text(hint.to_owned()).font(figures(12.0)).color(hint_ink));
        }
        if opens {
            r = r.child(text("▸").font(TextStyle::new(12.0, 700.0)).color(acc).ml(8.0));
        }
        r
    };
    let over_hint = over_ink.alpha(0.75);
    let label_el = if greyed {
        line(grey, grey, grey)
    } else if wipe > 0.0 {
        wiped(line(over_ink, over_hint, over_ink), line(text_c, hint_c, accent), wipe, w, h)
    } else if pt() && (n == 1 || n == 4) {
        // Paper over the red band and the black panel alike; the accent turns paper on the band.
        let lit = ha > 0.5;
        // A setting's list has the lists' white on the band: off-white is 4.24:1 on it.
        let on_band = if text_r4::popups::on() { text_r4::popups::on_band() } else { paper() };
        line(if lit { on_band } else { paper() }, if lit { paper().alpha(0.8) } else { hint_c }, if lit { on_band } else { accent })
    } else {
        line(text_c, hint_c, accent)
    };
    let mut r = el().w(w).h(h);
    if let Some(g) = glow_sh {
        r = r.child(layer(g, w, h).blur(6.0));
    }
    let mut r = r.child(layer(bg, w, h)).child(label_el.pin(Some(0.0), Some(0.0), None, None)).instant_changes();
    if n == 4 && pt() {
        r = r.rotate(turn).rotate_motion(kick());
    }
    if greyed {
        // Takes a press, as a greyed button does: its reason shows under it.
        interactive(r, key.to_owned(), grey_press(key))
    } else {
        interactive(r, key.to_owned(), if opens { Box::new(|_: &mut S| {}) as Box<dyn Fn(&mut S)> } else { Box::new(pick) })
    }
}

// ------------------------------------------------------------------ tooltips

/// Phantom's shared small error icon, the one its notices and refused fields draw
/// (`Icon::Error`): the drawing copied verbatim from `gui/src/style/phantom/icons.rs` (Lucide's
/// octagon-x, ISC), drawn by Rune's `icon` as the app draws it, 14 points (`popover.rs`'s `ICON`).
static ERROR_ICON: rune::Icon = rune::Icon {
    name: "phantom-error",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" d="M2.586 16.726A2 2 0 0 1 2 15.312V8.688a2 2 0 0 1 .586-1.414l4.688-4.688A2 2 0 0 1 8.688 2h6.624a2 2 0 0 1 1.414.586l4.688 4.688A2 2 0 0 1 22 8.688v6.624a2 2 0 0 1-.586 1.414l-4.688 4.688a2 2 0 0 1-1.414.586H8.688a2 2 0 0 1-1.414-.586z"/><path fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" d="m15 9-6 6M9 9l6 6"/>"#,
};

/// How far in from its layer's edge the paper slip is drawn, for its rim, shadow or ground.
const TIP_PAD: f32 = 12.0;

/// A tooltip's width, without the room its look leaves for a shadow.
fn tip_w(msg: &str, refusal: bool) -> f32 {
    let icon = if refusal { 22.0 } else { 0.0 };
    (msg.chars().count() as f32 * if pt() { 7.7 } else { 6.9 }).min(340.0) + icon + 24.0
}

/// How far in from its layer's edge option `n`'s slip is drawn: room for a rim, a shadow, a
/// ground or a beak. 0 for the looks without a slip.
fn tip_pad(n: u8) -> f32 {
    match (pt(), n) {
        (true, 7 | 8 | 9) => 28.0,
        (true, 0 | 2 | 4 | 5 | 6) => TIP_PAD,
        _ => 0.0,
    }
}

/// How far option `n`'s beak reaches above the slip's top edge (0: no beak). The slip sits that
/// much lower, less the gap it had, so the tip ends near the anchor's bottom edge.
fn beak_len(n: u8) -> f32 {
    match n {
        7 => 14.0,
        8 => 22.0,
        9 => 16.5,
        _ => 0.0,
    }
}

/// Round 3's beaks on the slip's top edge (at `top`), the tip at `ax`, pointing up. Each is
/// convex pieces that overlap each other and sink 3 points into the slip, so they fill as one
/// outline with no seam (Rune fills concave polygons wrongly); each edge has a kink, torn as
/// the slip's edges are. 7 a short torn wedge, 8 a long one slanting back to the right, 9 a
/// jagged notch: the point with a smaller tooth beside it.
fn beak(n: u8, ax: f32, top: f32) -> Vec<Vec<[f32; 2]>> {
    // Drawn at 1.4×: at 1× the beaks barely read at the window's size.
    let k = 1.4;
    let p = |pts: &[[f32; 2]]| pts.iter().map(|q| [ax + q[0] * k, top + 3.0 + (q[1] - 3.0) * k]).collect::<Vec<_>>();
    match n {
        7 => vec![p(&[[-9.0, 3.0], [-6.6, -3.0], [-0.6, -9.0], [0.6, -8.7], [4.6, -4.4], [8.5, 3.0]])],
        8 => vec![p(&[[5.0, 3.0], [1.6, -7.5], [-0.6, -15.0], [0.8, -15.2], [12.0, -6.8], [22.0, 3.0]])],
        9 => vec![
            p(&[[-8.0, 3.0], [-6.2, -4.0], [-0.5, -11.0], [0.7, -10.7], [4.0, -3.5], [5.5, 3.0]]),
            p(&[[2.5, 3.0], [5.2, -1.8], [8.8, -5.6], [9.8, -5.2], [12.2, -1.4], [14.0, 3.0]]),
        ],
        _ => Vec::new(),
    }
}

/// A tooltip's box, `age` seconds after it was asked for (negative: not yet), in option `n`'s
/// look. Neutral: never the error color; a refusal has the error icon before its text.
///
/// Phantom Thieves: 0 is the chosen look, the torn paper slip (2). 4–6 make the slip stand out
/// from the window (round 2): 4 a black rim, 5 a deeper shadow, 6 a torn black ground under it.
/// 7–9 give the slip a beak pointing up at `anchor_x` (round 3), see [`beak`].
fn tip_box(s: &S, n: u8, msg: &str, refusal: bool, age: f32, anchor_x: f32) -> El {
    let _ = s;
    let font = ui(12.5, if pt() { 700.0 } else { 600.0 });
    let (w, h) = (tip_w(msg, refusal), 28.0);
    let pad = tip_pad(n);
    let (ink, sh, a, dx, dy, k, turn) = if pt() {
        match n {
            0 | 2 | 4 | 5 | 6 | 7 | 8 | 9 => {
                // Drawn `pad` in from the layer's edge, so a rim, a ground or a beak isn't cut off.
                let slip = jagged(pad, pad, w, h, 1.4, 9.0, 61);
                let sh = match n {
                    // The beak's pieces cast the slip's shadow too, all under the paper.
                    7 | 8 | 9 => {
                        let pieces = beak(n, anchor_x + pad, pad);
                        let mut sh = Shape::new().fill(moved(&slip, 3.0, 3.0), black());
                        for q in &pieces {
                            sh = sh.fill(moved(q, 3.0, 3.0), black());
                        }
                        sh = sh.fill(slip, paper());
                        for q in pieces {
                            sh = sh.fill(q, paper());
                        }
                        sh
                    }
                    _ => match n {
                        // A black rim, 2.5 points, all round, with the shadow beyond it.
                        4 => Shape::new().fill(moved(&inflate(&slip, 2.5), 3.0, 3.0), black()).fill(inflate(&slip, 2.5), black()),
                        // The shadow twice as far, and a point wider.
                        5 => Shape::new().fill(moved(&inflate(&slip, 1.0), 6.0, 6.0), black()),
                        // A torn black ground, 6 points bigger all round and torn on its own line.
                        6 => Shape::new().fill(jagged(TIP_PAD - 6.0, TIP_PAD - 5.0, w + 12.0, h + 11.0, 2.4, 7.0, 66), black()),
                        _ => Shape::new().fill(moved(&slip, 3.0, 3.0), black()),
                    }
                    .fill(slip, paper()),
                };
                let x = snap(age, 0.26);
                (black(), sh, ease_out(age / 0.06), 0.0, -6.0 * (1.0 - x), 1.0, -0.03 - 0.06 * (1.0 - x))
            }
            3 => {
                let slab = cut(w, h, 7.0, 62);
                let e = ease_out((age - 0.06) / 0.16);
                let sliver = moved(&living(w * 0.4 * e.max(0.01), 8.0, 2.0, s.t, 63), w * 0.62, h - 4.0);
                let sh = Shape::new().fill(sliver, cyan().alpha(e)).fill(inflate(&slab, 1.5), paper()).fill(slab, black());
                (paper(), sh, ease_out(age / 0.08), 0.0, 0.0, 1.0, 0.0)
            }
            _ => {
                let slab = cut(w, h, 7.0, 64);
                let sh = Shape::new().fill(inflate(&slab, 1.5), paper()).fill(slab, black());
                (paper(), sh, ease_out(age / 0.06), 0.0, 0.0, 0.9 + 0.1 * snap(age, 0.16), 0.0)
            }
        }
    } else {
        match n {
            2 => {
                let strip = tape_strip(w, h, 65);
                let sh = Shape::new().fill(moved(&strip, 2.0, 3.0), black().alpha(0.4)).fill(strip, cream().alpha(0.95));
                (navy(), sh, ease_out(age / 0.15), 0.0, -6.0 * (1.0 - ease_out(age / 0.2)), 1.0, -0.012)
            }
            3 => {
                let flag = vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h], [8.0, h / 2.0]];
                let sh = Shape::new()
                    .fill(round_poly(&[[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]], 6.0), glass().alpha(0.92))
                    .fill(vec![flag[0], [6.0, 0.0], [12.0, h / 2.0], [6.0, h], flag[3], flag[4]], jose_shop_yellow());
                (jose_shop_pale(), sh, ease_out(age / 0.15), 0.0, 0.0, 1.0, 0.0)
            }
            _ => {
                let card = rounded(w, h, 7.0);
                let ring = card.iter().copied().chain(std::iter::once(card[0])).collect::<Vec<_>>();
                let sh = Shape::new().fill(card, glass().alpha(0.94)).stroke(ring, 1.2, jose_shop_pale());
                (jose_shop_pale(), sh, ease_out(age / 0.12), 0.0, 0.0, 1.0, 0.0)
            }
        }
    };
    let mut line = row().pin(Some(if !pt() && n == 3 { 18.0 } else { 12.0 }), Some(0.0), None, None).h(h).items_center().gap(6.0);
    if refusal {
        // The one error-colored thing: the icon, Phantom's own.
        line = line.child(rune::icon(&ERROR_ICON, 14.0).color(error_c()));
    }
    line = line.child(text(msg.to_owned()).font(font).color(ink));
    let shown = age >= 0.0;
    // A beaked slip tilts about its beak, so the tip stays at the anchor.
    let origin = if pt() && beak_len(n) > 0.0 { (anchor_x / (w + 6.0)).clamp(0.0, 1.0) } else { 0.1 };
    el().size(w + 6.0, h + 6.0)
        .child(layer(sh, w + 6.0 + 2.0 * pad, h + 6.0 + 2.0 * pad).pin(Some(-pad), Some(-pad), None, None))
        .child(line)
        .origin(origin, 0.0)
        .offset(dx, dy)
        .scale(k)
        .rotate(turn)
        .opacity(if shown { a } else { 0.0 })
        .instant_changes()
        .inert()
}

/// The tooltip stage: a refusal under the link field ("hello", then Add), then Pause, greyed
/// for a paused torrent, saying why on a press.
fn tooltips(s: &S, st: &Stage) -> El {
    let n = st.opt;
    let pause_x = pause_x();
    // The refusal is Add's note, as Phantom's (`ui.note`): centred under Add, 4 points below it,
    // kept inside the window.
    let w = tip_w("Not a magnet link, a .torrent URL or an info hash", true);
    let add_mid = button_x("ADD") + (button_w("ADD") + 6.0) / 2.0;
    let refusal_x = (add_mid - 3.0 - w / 2.0).clamp(PADL, W - PADL - w - 6.0);
    let pause_mid = pause_x + (button_w("PAUSE") + 6.0) / 2.0;
    // A beaked slip sits lower by its beak, less the gap it had, so the tip reaches the anchor.
    let drop = if pt() { (beak_len(n) - BEAK_GAP).max(0.0) } else { 0.0 };
    // The refusal: from 0.6 s to 3.0 s, under the field, at its left.
    let (r_at, r_end) = (0.6, 3.0);
    let msg = "Not a magnet link, a .torrent URL or an info hash";
    let refusal = if s.t >= r_end {
        let v = s.t - r_end;
        tip_box(s, n, msg, true, 1.0, add_mid - refusal_x).opacity(1.0 - ease_out(v / 0.12))
    } else {
        tip_box(s, n, msg, true, s.t - r_at, add_mid - refusal_x)
    };
    let pause_tip = match &st.tip {
        Some((_, at)) => tip_box(s, n, "Already paused", false, s.t - at, pause_mid - (pause_x - 20.0)),
        None => {
            tip_box(s, n, "Already paused", false, 1.0, pause_mid - (pause_x - 20.0)).opacity(1.0 - ease_out((s.t - st.tip_gone) / 0.12))
        }
    };
    // The greyed Pause takes a press: a zone over it, as the app's.
    let zone = interactive(el().size(button_w("PAUSE") + 6.0, BAR_H), "pause-zone".into(), grey_press("pause-zone"));
    el().w(W)
        .h(H)
        .child(refusal.pin(Some(refusal_x), Some(crate::TOP + BAR_H + 4.0 + drop), None, None))
        .child(zone.pin(Some(pause_x), Some(crate::TOP), None, None))
        .child(pause_tip.pin(Some(pause_x - 20.0), Some(crate::TOP + BAR_H + 2.0 + drop), None, None))
}

const PADL: f32 = crate::PAD;

/// The gap a slip without a beak leaves under its anchor's bottom edge, which a beak bridges.
const BEAK_GAP: f32 = 4.0;

/// Where the toolbar's Pause is, as `window` lays the toolbar out.
fn pause_x() -> f32 {
    button_x("PAUSE")
}

/// Where the toolbar's button `label` is, as `window` lays the toolbar out.
fn button_x(label: &str) -> f32 {
    let inner = W - crate::PAD * 2.0;
    let labels = ["ADD", "OPEN…", "RESUME", "PAUSE", "REMOVE…"];
    let used: f32 = labels.iter().map(|l| button_w(l) + 6.0 + 8.0).sum::<f32>() + 6.0 + 8.0;
    let field = inner - used;
    // field, gap, Add, gap, Open…, gap, spacer 6, gap, Resume, gap, Pause
    let mut x = crate::PAD + field + 8.0;
    for (i, l) in labels.iter().enumerate() {
        if i == 2 {
            x += 6.0 + 8.0;
        }
        if *l == label {
            return x;
        }
        x += button_w(l) + 6.0 + 8.0;
    }
    x
}

// ------------------------------------------------------------------ the popover with its tail

const P_W: f32 = 456.0;
const P_H: f32 = 140.0;
/// The notice line in the status bar, and the popover's tail's tip under it.
const NOTICE_X: f32 = 190.0;

fn open_popover(s: &mut S) {
    let t = s.t;
    if let Some(st) = s.stage.as_mut() {
        if st.closed_at.is_none() && t >= st.opened_at {
            st.closed_at = Some(t);
        } else {
            st.opened_at = t;
            st.closed_at = None;
        }
    }
}

fn popover(s: &S, p: &Parts, st: &Stage) -> El {
    let n = st.opt;
    let lf = life(st, s.t);
    let open = lf.is_ok();
    let bar_y = H - crate::PAD - crate::STATUS_H;
    // The notice line: an error mark, the newest notice, ›.
    let (nh, _) = hp(s, "p-notice");
    let line_ink = if pt() { paper() } else { navy() };
    let mark = if pt() {
        let star = burst(8.0, 8.0, 4.5, 8.0, 7, 0.3, 5);
        el().size(16.0, 16.0)
            .center()
            .child(layer(Shape::new().fill(star, red()), 16.0, 16.0))
            .child(text("!").font(TextStyle::new(11.0, 900.0)).color(paper()))
    } else {
        el().size(16.0, 16.0)
            .center()
            .child(layer(Shape::new().fill(circle(8.0, 8.0, 7.5), error_c()), 16.0, 16.0))
            .child(text("!").font(TextStyle::new(11.0, 900.0)).color(glass()))
    };
    let notice = row()
        .h(crate::STATUS_H)
        .items_center()
        .gap(6.0)
        .px(6.0)
        .child(mark)
        .child(text("Couldn't read the torrent list").font(ui(13.0, 800.0)).color(line_ink))
        .child(text("›").font(TextStyle::new(14.0, 700.0)).color(line_ink))
        .offset(0.0, -1.5 * nh)
        .instant_changes();
    let notice = interactive(notice, "p-notice".into(), open_popover);
    // Where the popover is posed, by option.
    let (a, dx, dy, kx, ky) = popover_motion(n, lf);
    let fg = if (pt() && n == 2) || (!pt() && n == 2) {
        if pt() { black() } else { navy() }
    } else if pt() {
        paper()
    } else {
        jose_shop_pale()
    };
    let muted = if pt() && n == 2 {
        hex("#555555")
    } else if !pt() && n == 2 {
        navy().alpha(0.72)
    } else if pt() {
        hex("#c2c2c2")
    } else {
        hex("#f3eeb6").alpha(0.8)
    };
    let (ch, _) = hp(s, "p-close");
    let x_mark = interactive(
        el().size(22.0, 22.0)
            .center()
            .child(layer(
                if pt() {
                    Shape::new().fill(cut(22.0, 22.0, 5.0, 4), red().alpha(ch))
                } else {
                    Shape::new().fill(circle(11.0, 11.0, 11.0), jose_shop_yellow().alpha(ch))
                },
                22.0,
                22.0,
            ))
            .child(text("✕").font(TextStyle::new(13.0, 700.0)).color(if pt() { fg } else { fg.mix(black(), ch) }))
            .instant_changes(),
        "p-close".into(),
        open_popover,
    );
    let warn = if pt() {
        let star = burst(10.0, 10.0, 5.5, 10.0, 7, 0.3 + s.t * 0.8, 9);
        // Black on option 3's red title strip, where a red burst would vanish.
        let c = if n == 3 { black() } else { red() };
        el().size(20.0, 20.0)
            .center()
            .child(layer(Shape::new().fill(star, c), 20.0, 20.0))
            .child(text("!").font(TextStyle::new(12.0, 900.0)).color(paper()))
    } else {
        el().size(20.0, 20.0)
            .center()
            .child(layer(Shape::new().fill(circle(10.0, 10.0, 9.0), error_c()), 20.0, 20.0))
            .child(text("!").font(TextStyle::new(12.0, 900.0)).color(glass()))
    };
    let title_c = if pt() && n == 3 { paper() } else { fg };
    let content = col()
        .pin(Some(16.0), Some(12.0), None, None)
        .w(P_W - 32.0)
        .child(
            row()
                .w(P_W - 32.0)
                .items_center()
                .gap(10.0)
                .child(warn)
                .child(text("Couldn't read the torrent list").font(ui(14.5, 800.0)).color(title_c))
                .child(el().grow(1.0))
                .child(x_mark),
        )
        .child(
            col()
                .pl(30.0)
                .gap(2.0)
                .mt(4.0)
                .child(text("Phantom started with an empty list").font(ui(12.5, 600.0)).color(muted))
                .child(text("The damaged file was saved as:").font(ui(12.5, 600.0)).color(muted))
                .child(
                    text("~/Library/Application Support/Phantom/records.invalid.db")
                        .font(ui(12.5, 600.0))
                        .color(muted)
                        .truncate_middle()
                        .w(P_W - 62.0),
                ),
        )
        .child(row().w(P_W - 32.0).mt(6.0).child(el().grow(1.0)).child(button(s, p, "p-show", "SHOW IN FILES", false, |_| {})));
    let (card, tail_h) = popover_card(s, n);
    let mut pop = el().size(P_W, P_H + tail_h).child(card).child(content);
    if !open {
        pop = pop.inert();
    }
    // It opens from its tail's tip.
    let tip_x = (NOTICE_X + 30.0 - 40.0) / P_W;
    let pop = pop.origin(tip_x.max(0.05), 1.0).scale(kx).offset(dx, dy).opacity(a).instant_changes();
    let pop_top = bar_y - 4.0 - P_H - tail_h;
    let _ = ky;
    el().w(W)
        .h(H)
        .child(notice.pin(Some(NOTICE_X), Some(bar_y), None, None))
        .child(pop.pin(Some(40.0), Some(pop_top), None, None))
        .child(outside_catcher(open))
}

/// A press outside an open popover closes it; the walk presses here.
fn outside_catcher(open: bool) -> El {
    let c = interactive(el().size(60.0, 40.0), "p-outside".into(), |s: &mut S| {
        let t = s.t;
        if let Some(st) = s.stage.as_mut()
            && st.closed_at.is_none()
        {
            st.closed_at = Some(t);
        }
    });
    let c = if open { c } else { c.inert() };
    c.pin(Some(W - 200.0), Some(300.0), None, None)
}

/// (opacity, dx, dy, scale, _)
fn popover_motion(n: u8, lf: Result<f32, f32>) -> (f32, f32, f32, f32, f32) {
    match (pt(), n, lf) {
        // Pops out of its tail with an overshoot.
        (true, 1, Ok(u)) => (ease_out(u / 0.06), 0.0, 0.0, 0.6 + 0.4 * snap(u, 0.28), 1.0),
        (true, 2, Ok(u)) => (ease_out(u / 0.08), 0.0, 16.0 * (1.0 - snap(u, 0.3)), 1.0, 1.0),
        (true, _, Ok(u)) => (ease_out(u / 0.06), -30.0 * (1.0 - snap(u, 0.3)), 0.0, 1.0, 1.0),
        (true, _, Err(v)) => (1.0 - ease_out(v / 0.12), 0.0, 0.0, 1.0 - 0.06 * ease_out(v / 0.12), 1.0),
        (false, 2, Ok(u)) => (ease_out(u / 0.12), 0.0, 0.0, 0.85 + 0.15 * ease_out(u / 0.3), 1.0),
        (false, _, Ok(u)) => (ease_out(u / 0.2), 0.0, 10.0 * (1.0 - ease_out(u / 0.25)), 1.0, 1.0),
        (false, _, Err(v)) => (1.0 - ease_out(v / 0.16), 0.0, 6.0 * ease_out(v / 0.16), 1.0, 1.0),
    }
}

/// The popover's panel and its tail, pointing down at the notice line; and how tall the tail is.
fn popover_card(s: &S, n: u8) -> (El, f32) {
    let (w, h) = (P_W, P_H);
    // The tail's tip, over the notice line's mark.
    let tx = NOTICE_X + 14.0 - 40.0;
    if pt() {
        return match n {
            1 => {
                let card = jagged(0.0, 0.0, w, h, 1.4, 36.0, 141);
                let tail = vec![[tx - 18.0, h - 4.0], [tx + 14.0, h - 4.0], [tx - 2.0, h + 18.0]];
                let sh = Shape::new()
                    .fill(moved(&card, 8.0, 7.0), black())
                    .fill(inflate(&tail, 3.0), paper())
                    .fill(inflate(&card, 3.0), paper())
                    .fill(card, black())
                    .fill(tail, black());
                (layer(sh, w + 10.0, h + 24.0), 20.0)
            }
            2 => {
                let card = cut_corners(w, h, 12.0);
                let tail = vec![[tx - 10.0, h - 3.0], [tx + 16.0, h - 3.0], [tx - 4.0, h + 16.0]];
                let sh = Shape::new()
                    .fill(moved(&card, 7.0, 6.0), black())
                    .fill(inflate(&card, 2.5), black())
                    .fill(inflate(&tail, 2.5), black())
                    .fill(card, paper())
                    .fill(tail, paper());
                (layer(sh, w + 10.0, h + 22.0), 18.0)
            }
            _ => {
                let card = cut_corners(w, h, 14.0);
                let tail = vec![[tx - 14.0, h - 3.0], [tx + 12.0, h - 3.0], [tx, h + 16.0]];
                let strip = cut(w - 40.0, 34.0, 10.0, 8);
                let sh = Shape::new()
                    .fill(moved(&card, 9.0, 7.0), red())
                    .fill(moved(&tail, 4.0, 2.0), cyan())
                    .fill(inflate(&card, 2.0), paper())
                    .fill(card, black())
                    .fill(tail, black())
                    .fill(moved(&strip, 6.0, 6.0), red());
                let _ = s;
                (layer(sh, w + 10.0, h + 22.0), 18.0)
            }
        };
    }
    match n {
        2 => {
            // A cream flag with a swallowtail ribbon hanging to the line.
            let card = rounded(w, h, 6.0);
            let tail = vec![[tx - 8.0, h - 2.0], [tx + 8.0, h - 2.0], [tx + 8.0, h + 16.0], [tx, h + 10.0], [tx - 8.0, h + 16.0]];
            let sh = Shape::new().fill(card, cream().alpha(0.94)).fill(tail, cream().alpha(0.94));
            let shadow = layer(Shape::new().fill(moved(&rounded(w, h, 6.0), 3.0, 5.0), black().alpha(0.35)), w + 8.0, h + 10.0).blur(5.0);
            (el().size(w, h + 18.0).child(shadow).child(layer(sh, w + 4.0, h + 18.0)), 16.0)
        }
        3 => {
            let card = rounded(w, h, 10.0);
            let tail = vec![[tx - 9.0, h - 1.0], [tx + 9.0, h - 1.0], [tx, h + 12.0]];
            let mut sh = Shape::new().fill(card.clone(), hex("#041038")).fill(tail.clone(), hex("#041038"));
            for k in 0..30u32 {
                let (x, y) = (noise(k * 3 + 11) * w, noise(k * 3 + 12) * h);
                let tw = 0.35 + 0.65 * (0.5 + 0.5 * (s.t * (1.0 + noise(k) * 2.0) + k as f32).sin());
                sh = sh.fill(circle(x, y, 0.6 + noise(k * 3 + 13) * 0.8), jose_shop_pale().alpha(0.5 * tw));
            }
            let ring = card.iter().copied().chain(std::iter::once(card[0])).collect::<Vec<_>>();
            sh = sh.stroke(ring, 1.0, jose_shop_pale().alpha(0.8)).fill(star_soft(tx, h + 13.0, 4.0, s.t), jose_shop_yellow());
            (layer(sh, w + 4.0, h + 18.0), 14.0)
        }
        _ => {
            let card = rounded(w, h, 10.0);
            let tail = vec![[tx - 9.0, h - 1.0], [tx + 9.0, h - 1.0], [tx, h + 11.0]];
            let ring = card.iter().copied().chain(std::iter::once(card[0])).collect::<Vec<_>>();
            let tail_ring = vec![[tx - 9.0, h], [tx, h + 11.0], [tx + 9.0, h]];
            let sh = Shape::new().fill(card, glass().alpha(0.92)).fill(tail, glass().alpha(0.92));
            let rim = Shape::new().stroke(ring.clone(), 1.3, jose_shop_pale()).stroke(tail_ring.clone(), 1.3, jose_shop_pale());
            let glow = Shape::new().stroke(ring, 4.0, jose_shop_yellow_glow().alpha(0.45)).stroke(
                tail_ring,
                4.0,
                jose_shop_yellow_glow().alpha(0.45),
            );
            (
                el().size(w, h + 12.0).child(layer(glow, w + 4.0, h + 14.0).blur(5.0)).child(layer(sh, w + 4.0, h + 14.0)).child(layer(
                    rim,
                    w + 4.0,
                    h + 14.0,
                )),
                11.0,
            )
        }
    }
}

// ------------------------------------------------------------------ tabs

const TABS: [&str; 2] = ["Files", "Info"];

fn pick_tab(i: usize) -> impl Fn(&mut S) + 'static {
    move |s: &mut S| {
        let t = s.t;
        if let Some(st) = s.stage.as_mut()
            && st.tab != i
        {
            st.tab_was = st.tab;
            st.tab = i;
            st.tab_at = t;
        }
    }
}

/// The details pane's head, as today's: the name, its path, the size at the right, then the
/// tab bar (Files, Info) and the start of the Files list. On the theme's sheet.
fn tabs(s: &S, st: &Stage) -> El {
    let n = st.opt;
    let (x0, y0, w, h) = (crate::PAD + 6.0, 346.0, W - 2.0 * crate::PAD - 12.0, 214.0);
    let back = if pt() {
        let sheet = jagged(0.0, 0.0, w, h, 1.2, 40.0, 177);
        layer(Shape::new().fill(moved(&sheet, 9.0, 8.0), black()).fill(inflate(&sheet, 3.5), paper()).fill(sheet, black()), w, h)
    } else {
        let card = rounded(w, h, 10.0);
        let ring = card.iter().copied().chain(std::iter::once(card[0])).collect::<Vec<_>>();
        el().size(w, h).child(layer(Shape::new().fill(card, glass().alpha(0.9)).stroke(ring, 1.3, jose_shop_pale()), w, h))
    };
    let ink = if pt() { paper() } else { jose_shop_pale() };
    let muted = if pt() { hex("#bdbdbd") } else { hex("#f3eeb6").alpha(0.75) };
    // Today's details pane for Big Buck Bunny (2008), as the `details` and `info-tab` scenes show it.
    let head = col()
        .gap(2.0)
        .child(
            row()
                .w(w - 40.0)
                .child(text("Big Buck Bunny (2008)").font(ui(14.5, 800.0)).color(ink))
                .child(el().grow(1.0))
                .child(text("1.7 GiB · 4.1 GiB Off").font(figures(13.0)).color(muted)),
        )
        .child(text("~/Downloads/Big Buck Bunny (2008)").font(ui(12.5, 600.0)).color(muted));
    let bar = tab_bar(s, st, n, w - 40.0);
    let files_head = row()
        .w(w - 40.0)
        .child(text("File").font(ui(12.0, 700.0)).color(muted).w(w - 40.0 - 330.0))
        .child(text("Progress").font(ui(12.0, 700.0)).color(muted).w(160.0))
        .child(text("Size").font(ui(12.0, 700.0)).color(muted).w(80.0))
        .child(text("Priority").font(ui(12.0, 700.0)).color(muted));
    let file = |name: &str, pct: &str, size: &str, prio: &str| {
        row()
            .w(w - 40.0)
            .child(text(name.to_owned()).font(ui(13.0, 700.0)).color(ink).w(w - 40.0 - 330.0))
            .child(text(pct.to_owned()).font(figures(13.0)).color(muted).w(160.0))
            .child(text(size.to_owned()).font(figures(13.0)).color(muted).w(80.0))
            .child(text(prio.to_owned()).font(ui(13.0, 700.0)).color(ink))
    };
    let body = if st.tab == 0 {
        col().gap(6.0).child(files_head).child(file("Big Buck Bunny (2008) 1080p.mkv", "62%", "1.4 GiB", "Normal")).child(file(
            "Big Buck Bunny (2008) 2160p.mkv",
            "0%",
            "4.1 GiB",
            "Off",
        ))
    } else {
        // The Info tab's lines (`info_lines`): what each is, then its text; the magnet link cut, with Copy.
        let line = |label: &str, value: &str, copy: bool| {
            let mut r = row().w(w - 40.0).items_center().child(text(label.to_owned()).font(ui(12.5, 600.0)).color(muted).w(120.0)).child(
                text(value.to_owned()).font(ui(12.5, 600.0)).color(ink).truncate().w(w - 40.0 - 120.0 - if copy { 70.0 } else { 0.0 }),
            );
            if copy {
                r = r.child(el().grow(1.0)).child(text("Copy").font(ui(12.5, 700.0)).color(ink));
            }
            r
        };
        col()
            .gap(3.0)
            .child(line("Uploaded", "960.0 MiB", false))
            .child(line("Ratio", "0.54", false))
            .child(line("Info hash", "0000000000000000000000000000000000000004", false))
            .child(line(
                "Magnet link",
                "magnet:?xt=urn:btih:0000000000000000000000000000000000000004&dn=Big%20Buck%20Bunny%20%282008%29",
                true,
            ))
    };
    // The body swaps at once, as today's: without `instant_changes` the Info values glide in from
    // the Files columns' places.
    let content =
        col().pin(Some(20.0), Some(14.0), None, None).w(w - 40.0).gap(10.0).child(head).child(bar).child(body.mt(4.0).instant_changes());
    let pane = el().size(w, h).child(back).child(content).rotate(if pt() { -0.004 } else { 0.0 });
    el().w(W).h(H).child(pane.pin(Some(x0), Some(y0), None, None))
}

const TAB_H: f32 = 30.0;

/// The tab bar: the tabs at the left, a hairline under them.
fn tab_bar(s: &S, st: &Stage, n: u8, w: f32) -> El {
    let widths: Vec<f32> = TABS.iter().map(|l| if pt() { l.len() as f32 * 13.0 + 26.0 } else { l.len() as f32 * 9.0 + 28.0 }).collect();
    let gap = 6.0;
    let xs: Vec<f32> = widths
        .iter()
        .scan(0.0, |x, w| {
            let at = *x;
            *x += w + gap;
            Some(at)
        })
        .collect();
    // The selection's shape slides from the old tab to the new, with an overshoot.
    let u = s.t - st.tab_at;
    let m = if pt() { snap(u, 0.32) } else { ease_out(u / 0.28) };
    let (fx, fw) = (xs[st.tab_was], widths[st.tab_was]);
    let (tx, tw) = (xs[st.tab], widths[st.tab]);
    let sx = fx + (tx - fx) * m;
    let sw = fw + (tw - fw) * m.clamp(0.0, 1.0);
    let pressed = TABS.iter().enumerate().any(|(i, _)| s.pressed.as_deref() == Some(&*format!("tab-{i}")));
    let pk = eased(s, "tab#p", if pressed { 1.0 } else { 0.0 }, (24.0, 1.0), (24.0, 1.0));
    // Keyboard focus on the selected tab, as Tab would land on it: from 5.6 s.
    let focus = ease_out((s.t - 5.6) / 0.12);
    let mut sh = Shape::new();
    let rule = if pt() { paper().alpha(0.25) } else { jose_shop_pale().alpha(0.25) };
    sh = sh.line([0.0, TAB_H - 0.5], [w, TAB_H - 0.5], 1.0, LineCap::Butt, rule);
    let ink = if pt() { paper() } else { cream() };
    let dim = if pt() { hex("#9a9a9a") } else { hex("#f3eeb6").alpha(0.6) };
    // What the selection's shape is, by option.
    let (sel_ink, wipe_kind) = match (pt(), n) {
        (true, 1) => (paper(), false),
        (true, 2) => (black(), true),
        (true, _) => (paper(), false),
        (false, 1) => (black(), true),
        (false, 2) => (jose_shop_yellow(), false),
        (false, _) => (navy(), true),
    };
    let shrink = 1.0 - 0.08 * pk;
    let (cx, cw) = (sx + sw * (1.0 - shrink) / 2.0, sw * shrink);
    let slab: Vec<[f32; 2]> = match (pt(), n) {
        (true, 1) => vec![[cx + 6.0, 2.0], [cx + cw + 4.0, 0.0], [cx + cw - 4.0, TAB_H - 3.0], [cx - 4.0, TAB_H - 1.0]],
        (true, 2) => vec![[cx + 2.0, 0.0], [cx + cw - 2.0, 2.0], [cx + cw + 3.0, TAB_H], [cx - 3.0, TAB_H]],
        (true, _) => vec![],
        (false, 1) => {
            let sway = |x: f32, k: f32| (s.t * 2.2 + x * 0.02 + k).sin() * 1.2;
            vec![
                [cx - 4.0, 3.0 + sway(cx, 0.0)],
                [cx + cw + 2.0, 3.0 + sway(cx + cw, 0.0)],
                [cx + cw + 8.0, TAB_H / 2.0],
                [cx + cw + 2.0, TAB_H - 3.0 + sway(cx + cw, 1.3)],
                [cx - 4.0, TAB_H - 3.0 + sway(cx, 1.3)],
                [cx + 4.0, TAB_H / 2.0],
            ]
        }
        (false, 2) => vec![],
        (false, _) => moved(&tape_strip(cw + 8.0, TAB_H - 6.0, 17), cx - 4.0, 2.0),
    };
    match (pt(), n) {
        (true, 1) => sh = sh.fill(slab.clone(), red()),
        (true, 2) => sh = sh.fill(moved(&slab, 3.0, 3.0), red()).fill(slab.clone(), paper()),
        (true, _) => {
            // A red zigzag under the selected label, with the cyan sliver at its end.
            sh = sh.stroke(zigzag(cx, cx + cw, TAB_H - 6.0, 6.0, 3.0), 2.4, red());
            sh = sh.fill(moved(&living(cw * 0.35, 5.0, 1.5, s.t, 5), cx + cw * 0.7, TAB_H - 5.0), cyan());
        }
        (false, 1) => {
            sh = sh.fill(inflate(&slab, 2.0), jose_shop_yellow_glow().alpha(0.3)).fill(slab.clone(), jose_shop_yellow());
        }
        (false, 2) => {
            sh = sh.line([cx + 4.0, TAB_H - 2.5], [cx + cw - 4.0, TAB_H - 2.5], 3.0, LineCap::Round, jose_shop_yellow());
            sh = sh.fill(star_soft(cx + cw - 2.0, TAB_H - 2.5, 4.0, s.t), jose_shop_yellow());
        }
        (false, _) => sh = sh.fill(slab.clone(), cream().alpha(0.95)),
    }
    let mut glow = Shape::new();
    if !pt() && n == 2 {
        glow = glow.line([cx + 4.0, TAB_H - 2.5], [cx + cw - 4.0, TAB_H - 2.5], 7.0, LineCap::Round, jose_shop_yellow_glow().alpha(0.6));
    }
    // Focus: the theme's ring round the selected tab.
    if focus > 0.0 {
        let ring = vec![[cx - 6.0, -3.0], [cx + cw + 6.0, -3.0], [cx + cw + 6.0, TAB_H + 2.0], [cx - 6.0, TAB_H + 2.0], [cx - 6.0, -3.0]];
        sh = sh.stroke(ring, 2.0, if pt() { cyan().alpha(focus) } else { jose_shop_yellow().alpha(focus) });
    }
    let mut r = el().w(w).h(TAB_H + 4.0).child(layer(glow, w, TAB_H + 4.0).blur(3.0)).child(layer(sh, w, TAB_H + 4.0));
    for (i, l) in TABS.iter().enumerate() {
        let key = format!("tab-{i}");
        let (ha, _) = hp(s, &key);
        let selected = st.tab == i;
        // Labels: ransom letters for Phantom Thieves, the rounded face for Jose's.
        let label = |c: Color, bgc: Color| -> El {
            if pt() {
                let lw = lettered(&l.to_uppercase(), c, bgc, key_seed(l)).scale(0.82);
                el().size(widths[i], TAB_H).center().child(lw)
            } else {
                el().size(widths[i], TAB_H)
                    .center()
                    .child(text(l.to_string()).font(TextStyle::new(14.0, 700.0).family(Family::Named(JOSE_SHOP_FAMILY))).color(c))
            }
        };
        let rest_c = if selected { ink } else { dim.mix(ink, 0.6 * ha) };
        let lab = if wipe_kind {
            // The label's ink on the selection's shape, the rest ink off it: as two copies cut at
            // the shape's edges, so the swap is a wipe.
            let a0 = (cx - xs[i]).clamp(0.0, widths[i]);
            let a1 = (cx + cw - xs[i]).clamp(0.0, widths[i]);
            let base = label(dim.mix(ink, 0.6 * ha), black());
            let on = label(sel_ink, if pt() { paper() } else { jose_shop_yellow() });
            let mid = el().pin(Some(a0), Some(0.0), None, None).size((a1 - a0).max(0.0), TAB_H).clip_rounded(0.0).child(on.pin(
                Some(-a0),
                Some(0.0),
                None,
                None,
            ));
            el().size(widths[i], TAB_H).child(base.pin(Some(0.0), Some(0.0), None, None)).child(mid).instant_changes()
        } else {
            label(if selected && !pt() && n == 2 { jose_shop_yellow() } else { rest_c }, if pt() { red() } else { glass() })
        };
        // Hover on an unselected tab: a short zigzag (PT) or a faint lemon underline (Jose).
        let mut hov = Shape::new();
        if !selected && ha > 0.01 {
            if pt() {
                hov = hov.stroke(zigzag(6.0, widths[i] - 6.0, TAB_H - 5.0, 6.0, 2.5), 2.0, red().alpha(ha.min(1.0)));
            } else {
                hov = hov.line(
                    [8.0, TAB_H - 2.5],
                    [widths[i] - 8.0, TAB_H - 2.5],
                    2.0,
                    LineCap::Round,
                    jose_shop_yellow().alpha(0.5 * ha.min(1.0)),
                );
            }
        }
        let tab = el()
            .size(widths[i], TAB_H)
            .child(layer(hov, widths[i], TAB_H))
            .child(lab.pin(Some(0.0), Some(0.0), None, None))
            .instant_changes();
        r = r.child(interactive(tab, key, pick_tab(i)).pin(Some(xs[i]), Some(0.0), None, None));
    }
    r
}
