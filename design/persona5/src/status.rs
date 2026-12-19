//! Today's Phantom statuses the P5 design predates (#1012, step 5): Done; Unchecked, Missing files
//! and Files don't match; Destination unavailable (a drive missing) and Waiting for drive; Moving
//! and Waiting to move; a bar changing status; the row's ⚠ when its disk is short of space.
//!
//! Each is shown on a **status board**: the list with the six bars the design has, then the new
//! statuses, each on the plain sheet and on the selection, so they can be told apart at a glance.
//! Scenes are `<theme>-status-<group>-<option>`; the option picks the drawing of every status in
//! the group. What each status means and shows is today's Phantom's: a halted one (ADR 0015) says
//! "—", full where it needs the person and empty where it doesn't; Moving shows what's copied.

use std::rc::Rc;

use rune::{Color, El, Family, LineCap, Shape, TextStyle, col, el, row, text};

use crate::common::*;
use crate::noise::*;
use crate::paint::*;
use crate::phantom_thieves::ransom;
use crate::shapes::*;
use crate::themes;
use crate::{PAD, Parts, ROW_H};

/// A board's columns: Status as wide as "DESTINATION UNAVAILABLE".
pub const COLS: [(&str, f32); 7] =
    [("Progress", 150.0), ("Status", 206.0), ("Size", 70.0), ("Down", 78.0), ("Up", 78.0), ("Peers", 48.0), ("ETA", 44.0)];

/// A board's width.
pub const BW: f32 = 1080.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    Done,
    Halted,
    Drive,
    Move,
    Change,
    Space,
}

impl Group {
    pub const ALL: [Group; 6] = [Group::Done, Group::Halted, Group::Drive, Group::Move, Group::Change, Group::Space];
    pub fn name(self) -> &'static str {
        match self {
            Group::Done => "done",
            Group::Halted => "halted",
            Group::Drive => "drive",
            Group::Move => "move",
            Group::Change => "change",
            Group::Space => "space",
        }
    }
    /// How many options each theme gets.
    pub fn options(self) -> u8 {
        if self == Group::Change { 4 } else { 3 }
    }
}

/// A row of a board: its torrent, what its Status cell explains on hover, whether its disk is
/// short of space, and the status it changes to (and back) at set times.
pub struct Row {
    pub t: Torrent,
    pub reason: Option<&'static str>,
    pub warn: bool,
    pub change: Option<(f32, f32, Torrent)>,
}

pub struct Board {
    pub group: Group,
    pub opt: u8,
    pub rows: Vec<Row>,
    pub sel: Vec<usize>,
    /// Every bar sweeps 0 → 100 → 0 after the app's values.
    pub sweep: bool,
}

/// Until then the board shows the app's values; then every bar sweeps up, holds at 100, sweeps
/// down and holds at 0.
pub const APP: f32 = 3.0;

pub fn sweep(t: f32) -> Option<f32> {
    let u = t - APP;
    if u < 0.0 {
        None
    } else if u < 5.0 {
        Some(u / 5.0)
    } else if u < 6.0 {
        Some(1.0)
    } else if u < 11.0 {
        Some(1.0 - (u - 6.0) / 5.0)
    } else {
        Some(0.0)
    }
}

impl Board {
    pub fn torrent(&self, now: f32, i: usize) -> Torrent {
        let r = &self.rows[i];
        let mut t = r.t;
        if let Some((at, back, to)) = r.change
            && now >= at
            && now < back
        {
            t = to;
        }
        if self.sweep
            && let Some(v) = sweep(now)
        {
            t.progress = v;
        }
        t
    }
    /// The row named `name`.
    fn index(&self, name: &str) -> Option<usize> {
        self.rows.iter().position(|r| r.t.name == name)
    }
    /// The board's height at `--size`: its caption and its list.
    pub fn height(&self) -> f32 {
        // Jose's heap of moons drifts along the window's bottom: room for it under the list, so
        // the bars compared aren't over it.
        list_y() + list_h(self.rows.len()) + 14.0 + if jose_shop() { 120.0 } else { 0.0 }
    }
}

fn list_y() -> f32 {
    PAD + 26.0 + 10.0
}
fn list_h(n: usize) -> f32 {
    30.0 + 6.0 + ROW_H * n as f32 + 18.0
}

#[allow(clippy::too_many_arguments)]
const fn tor(name: &'static str, kind: Kind, status: &'static str, progress: f32, size: &'static str, down: &'static str) -> Torrent {
    Torrent { name, progress, kind, status, size, down, up: "–", peers: "0", eta: "–" }
}

fn plain(t: Torrent) -> Row {
    Row { t, reason: None, warn: false, change: None }
}

/// The six bars the design has, as today's Phantom shows them: Checking says "Checking", and an
/// error is halted, "—" and full.
fn six() -> Vec<Row> {
    TORRENTS
        .iter()
        .map(|&t| match t.kind {
            Kind::Checking => Torrent { status: "Checking", ..t },
            Kind::Error => Torrent { progress: 1.0, ..t },
            _ => t,
        })
        .map(plain)
        .collect()
}

const RATIO: &str = "Stopped seeding at ratio 2.0";
const DRIVE: &str = "Drive MyDisk isn't connected";
const WAITING: &str = "Its drive hasn't answered yet";
const SHORT: &str = "MyDisk is short on space: 3.0 GiB free; this and 2 other torrents still need 12.0 GiB.";

pub fn board(group: Group, opt: u8) -> Board {
    let mut rows = six();
    let sel: Vec<usize>;
    let with = |t: Torrent, reason: &'static str| Row { t, reason: Some(reason), warn: false, change: None };
    match group {
        Group::Done => {
            rows.push(with(tor("Cosmos Laundromat (2015)", Kind::Done, "Done", 1.0, "1.9 GiB", "–"), RATIO));
            rows.push(plain(tor("Agent 327 (2017)", Kind::Done, "Done", 1.0, "2.5 GiB", "–")));
            sel = vec![7];
        }
        Group::Halted => {
            rows.push(plain(tor("fedora-workstation-43.iso", Kind::Unchecked, "Unchecked", 0.0, "2.4 GiB", "–")));
            rows.push(plain(tor("Elephants Dream (2006)", Kind::MissingFiles, "Missing files", 1.0, "820 MiB", "–")));
            rows.push(plain(tor("Cosmos Laundromat (2015)", Kind::FilesDontMatch, "Files don't match", 1.0, "1.9 GiB", "–")));
            rows.push(plain(tor("freebsd-15.0-amd64-dvd1.iso", Kind::Unchecked, "Unchecked", 0.0, "4.6 GiB", "–")));
            rows.push(plain(tor("Spring (2019)", Kind::MissingFiles, "Missing files", 1.0, "1.1 GiB", "–")));
            rows.push(plain(tor("Agent 327 (2017)", Kind::FilesDontMatch, "Files don't match", 1.0, "2.5 GiB", "–")));
            rows.push(plain(tor("Charge (2022)", Kind::Error, "Error", 1.0, "1.4 GiB", "–")));
            sel = vec![9, 10, 11, 12];
        }
        Group::Drive => {
            rows.push(with(tor("Spring (2019)", Kind::DestUnavailable, "Destination unavailable", 1.0, "1.1 GiB", "–"), DRIVE));
            rows.push(with(tor("Elephants Dream (2006)", Kind::WaitingForDrive, "Waiting for drive", 0.0, "820 MiB", "–"), WAITING));
            rows.push(with(tor("Agent 327 (2017)", Kind::DestUnavailable, "Destination unavailable", 1.0, "2.5 GiB", "–"), DRIVE));
            rows.push(with(tor("Charge (2022)", Kind::WaitingForDrive, "Waiting for drive", 0.0, "1.4 GiB", "–"), WAITING));
            rows.push(plain(tor("Cosmos Laundromat (2015)", Kind::Error, "Error", 1.0, "1.9 GiB", "–")));
            sel = vec![8, 9, 10];
        }
        Group::Move => {
            rows.push(with(tor("fedora-workstation-43.iso", Kind::Moving, "Moving", 0.4, "3.0 GiB", "–"), "1.2 GiB of 3.0 GiB"));
            rows.push(plain(tor("linuxmint-22.2-cinnamon.iso", Kind::WaitingToMove, "Waiting to move", 0.62, "2.9 GiB", "–")));
            rows.push(with(tor("Spring (2019)", Kind::Moving, "Moving", 0.4, "1.1 GiB", "–"), "450 MiB of 1.1 GiB"));
            rows.push(plain(tor("Charge (2022)", Kind::WaitingToMove, "Waiting to move", 1.0, "1.4 GiB", "–")));
            sel = vec![8, 9];
        }
        Group::Change => {
            let d = |name, p, size, down| tor(name, Kind::Downloading, "Downloading", p, size, down);
            let ch = |i: usize, from: Torrent, to: Torrent| Row {
                t: from,
                reason: None,
                warn: false,
                change: Some((1.0 + 0.5 * i as f32, 6.0 + 0.5 * i as f32, to)),
            };
            rows = vec![
                ch(0, d("debian-13.7.0-amd64-netinst.iso", 1.0, "756 MiB", "68 MiB/s"), tor("debian-13.7.0-amd64-netinst.iso", Kind::Seeding, "Seeding", 1.0, "756 MiB", "–")),
                ch(1, tor("ubuntu-24.04.3-desktop-amd64.iso", Kind::Seeding, "Seeding", 1.0, "6.0 GiB", "–"), tor("ubuntu-24.04.3-desktop-amd64.iso", Kind::Done, "Done", 1.0, "6.0 GiB", "–")),
                ch(2, d("archlinux-2026.11.01-x86_64.iso", 0.25, "1.2 GiB", "9 MiB/s"), tor("archlinux-2026.11.01-x86_64.iso", Kind::Paused, "Paused", 0.25, "1.2 GiB", "–")),
                ch(3, d("Tears of Steel (2012)", 0.6, "3.3 GiB", "12 MiB/s"), tor("Tears of Steel (2012)", Kind::Error, "Error", 1.0, "3.3 GiB", "–")),
                ch(4, tor("Big Buck Bunny (2008)", Kind::Checking, "Checking", 0.61, "5.9 GiB", "–"), d("Big Buck Bunny (2008)", 0.61, "5.9 GiB", "20 MiB/s")),
                ch(5, tor("Elephants Dream (2006)", Kind::MissingFiles, "Missing files", 1.0, "820 MiB", "–"), tor("Elephants Dream (2006)", Kind::Checking, "Checking", 0.4, "820 MiB", "–")),
                ch(6, tor("Spring (2019)", Kind::DestUnavailable, "Destination unavailable", 1.0, "1.1 GiB", "–"), d("Spring (2019)", 0.7, "1.1 GiB", "4 MiB/s")),
                ch(7, tor("Sintel (4K)", Kind::Fetching, "Fetching info", 0.0, "–", "–"), d("Sintel (4K)", 0.05, "3.3 GiB", "2 MiB/s")),
            ];
            sel = vec![3];
        }
        Group::Space => {
            rows[0].warn = true;
            rows[0].reason = Some(SHORT);
            rows.push(Row { t: tor("Tears of Steel (2012) 4K", Kind::Downloading, "Downloading", 0.0, "6.0 GiB", "31 MiB/s"), reason: Some(SHORT), warn: true, change: None });
            rows.push(Row { t: tor("Spring (2019)", Kind::Downloading, "Downloading", 0.3, "1.1 GiB", "4 MiB/s"), reason: Some(SHORT), warn: true, change: None });
            sel = vec![7];
        }
    }
    let sweep = !matches!(group, Group::Change | Group::Space);
    Board { group, opt, rows, sel, sweep }
}

/// Sets up a board scene.
pub fn scene(s: &mut S, theme: Theme, group: Group, opt: u8) {
    set_theme(theme);
    s.selected = None;
    s.board = Some(Rc::new(board(group, opt)));
}

/// The option the board's bars are drawn in. The transition boards' option is the transition's:
/// their halted bars keep option 2's look, so only the change differs between them.
fn opt(s: &S) -> u8 {
    match &s.board {
        Some(b) if b.group == Group::Change => 2,
        Some(b) => b.opt,
        None => 1,
    }
}

fn navy() -> Color {
    hex("#0b1f5c")
}
fn jose_red() -> Color {
    hex("#ff5a6a")
}
fn grey() -> Color {
    hex("#9a9a9a")
}

// ------------------------------------------------------------------ the board

pub fn view(s: &S, p: &Parts) -> El {
    let b = s.board.as_ref().expect("a board");
    let h = b.height();
    let inner = BW - PAD * 2.0;
    let list_w = inner - 16.0;
    let mut list = col().w(list_w).child((p.header)(s, list_w));
    for i in 0..b.rows.len() {
        // A row is hovered while its Status cell is: the cell carries the hover, as the table's
        // help does.
        let look = if s.hovered.as_deref() == Some(&format!("status-{i}")) { Look::Hover } else { Look::Idle };
        list = list.child((p.row)(s, i, look, row_selected(s, i), list_w));
    }
    let theme = if jose_shop() { "Jose's shop" } else { "Phantom Thieves" };
    let what = match b.group {
        Group::Done => "Done",
        Group::Halted => "Unchecked · Missing files · Files don't match",
        Group::Drive => "Destination unavailable (drive missing) · Waiting for drive",
        Group::Move => "Moving · Waiting to move",
        Group::Change => "a bar changing status (each row at its time, and back)",
        Group::Space => "⚠ short of space, and its hover",
    };
    let phase = if !b.sweep {
        String::new()
    } else if s.t < APP {
        "   ·   as the app shows them".into()
    } else {
        format!("   ·   sweep 0 → 100 → 0: {:.0}%", sweep(s.t).unwrap_or(0.0) * 100.0)
    };
    let caption = row()
        .h(26.0)
        .px(10.0)
        .items_center()
        .fill(Color::BLACK.alpha(0.72))
        .child(text(format!("{theme} · {what} · option {}{phase}", b.opt)).font(TextStyle::new(13.0, 600.0)).color(Color::WHITE));
    let page = col().w(BW).padding(PAD).gap(10.0).child(caption).child((p.panel)(s, inner, list_h(b.rows.len()), list));
    let mut root = el().w(BW).h(h).child((p.background)(s, BW, h)).child(page.pin(Some(0.0), Some(0.0), None, None));
    // The Status cell's hover, over everything, as the table's help is.
    root = root.child(tooltip(s, b, list_w));
    root
}

/// The hovered Status cell's explanation: a stand-in box in each theme's colours until the
/// tooltip's own design (e91c773f) is picked. It comes in 0.4 s after the pointer rests.
fn tooltip(s: &S, b: &Board, list_w: f32) -> El {
    let hovered = s.hovered.as_deref().and_then(|k| k.strip_prefix("status-")).and_then(|i| i.parse::<usize>().ok());
    let Some(i) = hovered else { return el().w(0.0).h(0.0) };
    let Some(why) = b.rows[i].reason else { return el().w(0.0).h(0.0) };
    let a = ((s.t - s.hovered_at - 0.4) / 0.15).clamp(0.0, 1.0);
    let fixed: f32 = COLS.iter().map(|c| c.1).sum();
    let cells_w = list_w - 10.0 - themes::STEP * 7.0;
    let name_w = cells_w - fixed - 16.0;
    let x = PAD + 10.0 + 8.0 + name_w + COLS[0].1 + 6.0 + themes::step_offset(i);
    let y = list_y() + 6.0 + 30.0 + ROW_H * (i as f32 + 1.0) - 2.0;
    let font = TextStyle::new(12.5, 600.0);
    // A long explanation breaks after its "; ", as a tooltip wraps.
    let lines: Vec<String> = match why.split_once("; ") {
        Some((a, b)) => vec![format!("{a};"), b.to_owned()],
        None => vec![why.to_owned()],
    };
    let w = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f32 * 7.6 + 24.0;
    let th = 10.0 + 17.0 * lines.len() as f32;
    let x = x.min(BW - w - 14.0);
    // Past the board's bottom it opens above the row instead, as a tooltip does at a screen edge.
    let y = if y + th + 8.0 > b.height() { y - ROW_H - th - 2.0 } else { y };
    let (sh, ink) = if jose_shop() {
        let r = rounded(w, th, 7.0);
        let ring: Vec<[f32; 2]> = r.iter().copied().chain(std::iter::once(r[0])).collect();
        (Shape::new().fill(r, hex("#020a2c").alpha(0.92)).stroke(ring, 1.2, jose_shop_pale()), paper())
    } else {
        let c = cut(w, th, 6.0, 7);
        (Shape::new().fill(moved(&c, 4.0, 4.0), black()).fill(inflate(&c, 2.0), black()).fill(c, paper()), black())
    };
    let mut body = col().pin(Some(12.0), Some(5.0), None, None);
    for l in lines {
        body = body.child(row().h(17.0).items_center().child(text(l).font(font).color(ink)));
    }
    el().size(w + 6.0, th + 6.0)
        .child(layer(sh, w + 6.0, th + 6.0))
        .child(body)
        .pin(Some(x), Some(y), None, None)
        .opacity(a)
        .instant_changes()
}

// ------------------------------------------------------------------ cells

/// The Status cell on a board (its word, the ⚠ where its disk is short, and its hover), and the
/// Progress cell of a row changing status.
pub fn cell(s: &S, t: &Torrent, col: &str, w: f32) -> Option<El> {
    let b = s.board.as_ref()?;
    let i = b.index(t.name)?;
    match col {
        "Status" => Some(status_cell(s, b, i, t, w)),
        "Progress" if b.rows[i].change.is_some() => Some(changing(s, b, i, t, w)),
        _ => None,
    }
}

fn status_cell(s: &S, b: &Board, i: usize, t: &Torrent, w: f32) -> El {
    let sel = row_selected(s, i);
    let warn = b.rows[i].warn;
    let o = opt(s);
    let mut c = if sel {
        on_select()
    } else if t.kind.error_tone() {
        error_c()
    } else {
        hex("#e2e2e2")
    };
    if jose_shop() && !sel {
        c = if t.kind.error_tone() { jose_red() } else { paper() };
    }
    // Phantom words a warned status in its warning colour; only the options that carry that
    // over do here.
    if warn && o == 2 {
        c = if jose_shop() {
            if sel { hex("#8a3c00") } else { hex("#ffb347") }
        } else if sel {
            paper()
        } else {
            hex("#ffd21f")
        };
    }
    let word = text(t.status.to_uppercase()).font(themes::list_font(12.5, 800.0)).color(c);
    let mut r = row().w(w).h(ROW_H).items_center().gap(6.0);
    if warn && !jose_shop() && o == 3 {
        r = r.child(caution_tag(s, word, t.status, sel));
    } else {
        r = r.child(word);
        if warn {
            r = r.child(warn_mark(s, sel));
        }
    }
    interactive(r, format!("status-{i}"), |_: &mut S| {})
}

/// The ⚠ after a warned status.
fn warn_mark(s: &S, sel: bool) -> El {
    let o = opt(s);
    if jose_shop() {
        let (w, h) = (18.0, 16.0);
        let mut e = el().size(w, h);
        match o {
            // A lemon triangle, its corners rounded, with a navy "!", in a soft glow.
            1 => {
                let tri = round_poly(&[[w / 2.0, 1.0], [w - 1.0, h - 1.0], [1.0, h - 1.0]], 2.0);
                let c = if sel { navy() } else { jose_shop_yellow() };
                let ink = if sel { jose_shop_yellow() } else { navy() };
                e = e
                    .child(layer(Shape::new().fill(inflate(&tri, 2.0), jose_shop_yellow_glow().alpha(0.5)), w, h).blur(3.0))
                    .child(layer(Shape::new().fill(tri, c), w, h))
                    .child(row().pin(Some(0.0), Some(3.0), Some(0.0), None).center().child(text("!").font(themes::list_font(10.5, 900.0)).color(ink)));
            }
            // A waning moon, in the warning's orange: what's free running out.
            2 => {
                let c = if sel { hex("#8a3c00") } else { hex("#ffb347") };
                let lit = 0.35;
                let mut m = Shape::new().fill(circle(9.0, 8.0, 7.0), c.alpha(0.25));
                for q in moon_phase(9.0, 8.0, 7.0, lit) {
                    m = m.fill(q, c);
                }
                e = e.child(layer(m, w, h));
            }
            // A ring that pulses slowly round a lemon "!".
            _ => {
                let k = 0.5 + 0.5 * (s.t * std::f32::consts::TAU / 2.0).sin();
                let c = if sel { navy() } else { jose_shop_yellow() };
                let ring: Vec<[f32; 2]> = circle(9.0, 8.0, 6.5 + 1.2 * k);
                let ring: Vec<[f32; 2]> = ring.iter().copied().chain(std::iter::once(ring[0])).collect();
                e = e
                    .child(layer(Shape::new().stroke(ring, 1.4, c.alpha(0.5 + 0.5 * k)), w, h))
                    .child(row().pin(Some(0.0), Some(1.5), Some(0.0), None).center().child(text("!").font(themes::list_font(11.0, 900.0)).color(c)));
            }
        }
        return e;
    }
    let (w, h) = (20.0, 20.0);
    match o {
        // The errors panel's burst, in paper, a black "!" on it, turning slowly.
        1 => {
            let star = burst(10.0, 10.0, 6.0, 10.0, 7, 0.3 + s.t * 0.6, 5);
            let (c, ink) = if sel { (black(), paper()) } else { (paper(), black()) };
            el().size(w, h)
                .center()
                .child(layer(Shape::new().fill(moved(&star, 1.5, 1.5), black().alpha(if sel { 0.0 } else { 0.8 })).fill(star, c), w + 2.0, h + 2.0))
                .child(text("!").font(caps(13.0, 900.0)).color(ink))
        }
        // Phantom's amber carried over: a yellow cut triangle, a black "!".
        _ => {
            let tri = vec![[w / 2.0, 1.0], [w - 1.0, h - 2.0], [1.0, h - 2.0]];
            let c = if sel { paper() } else { hex("#ffd21f") };
            el().size(w, h)
                .child(layer(Shape::new().fill(inflate(&tri, 1.5), black()).fill(tri, c), w, h))
                .child(row().pin(Some(0.0), Some(5.0), Some(0.0), None).center().child(text("!").font(caps(11.5, 900.0)).color(black())))
        }
    }
}

/// Phantom Thieves 3: the warned status on a paper tag with black-and-yellow hazard ends.
fn caution_tag(_s: &S, _word: El, status: &str, sel: bool) -> El {
    let label = status.to_uppercase();
    let w = label.chars().count() as f32 * 8.2 + 34.0;
    let h = 20.0;
    let tag = cut(w, h, 6.0, 31);
    let mut sh = Shape::new().fill(moved(&tag, 2.5, 2.5), black()).fill(inflate(&tag, 1.5), black()).fill(tag.clone(), paper());
    for (x0, x1) in [(0.0, 12.0), (w - 12.0, w)] {
        let mut x = x0 - 12.0;
        while x < x1 {
            let band = vec![[x + 6.0, 0.0], [x + 10.0, 0.0], [x + 4.0, h], [x, h]];
            let r = clip_convex(&band, &clip_convex(&vec![[x0, 0.0], [x1, 0.0], [x1, h], [x0, h]], &tag));
            if r.len() >= 3 {
                sh = sh.fill(r, hex("#ffd21f"));
            }
            x += 8.0;
        }
    }
    let ink = if sel { red() } else { black() };
    el().size(w + 4.0, h + 4.0)
        .child(layer(sh, w + 4.0, h + 4.0))
        .child(row().pin(Some(15.0), Some(0.0), None, None).h(h).items_center().child(text(label).font(themes::list_font(12.0, 800.0)).color(ink)))
}

// ------------------------------------------------------------------ bars

/// A new status's bar and pill, in either theme.
pub fn progress(s: &S, t: &Torrent, w: f32) -> El {
    let bw = w - 52.0;
    let h = 12.0;
    let (pw, ph) = (46.0, 17.0);
    let pct = if t.kind.halted() { "—".to_owned() } else { format!("{:.0}%", (t.progress * 100.0).floor()) };
    let sel = themes::is_selected(s, t);
    if jose_shop() {
        let ink = if t.kind.error_tone() {
            jose_red()
        } else if sel {
            on_select()
        } else if matches!(t.kind, Kind::Unchecked | Kind::WaitingForDrive) {
            hex("#f3eeb6")
        } else {
            paper()
        };
        let pill = el().size(pw, ph).center().child(text(pct).font(themes::list_font(13.5, 800.0)).color(ink));
        return row().w(w).items_center().gap(6.0).child(jose_bar(s, t, bw, h, sel)).child(pill);
    }
    let level = vec![[0.5, 0.0], [bw + 5.0, 0.0], [bw + 0.5, h], [-9.0, h]];
    let sh = if t.kind.error_tone() && sel {
        pt_rimmed(&level)
    } else {
        let shadow = if t.kind.error_tone() { error_c() } else { paper() };
        Shape::new().fill(moved(&level, 2.5, 2.5), shadow).fill(level.clone(), black())
    };
    let (sh, mut ink, over) = pt_fill(s, t, sh, &level, bw, h);
    let mut pill = Shape::new();
    if sel {
        pill = pill.fill(vec![[5.0, 0.0], [pw, 0.0], [pw - 5.0, ph], [0.0, ph]], deep());
        let pulse = 3.0 + 3.0 * (0.5 + 0.5 * (s.t * 5.0).sin());
        pill = pill.fill(vec![[pw - 3.0, -1.0], [pw + pulse, ph * 0.3], [pw - 3.0 + pulse * 0.4, ph + 1.0], [pw - 8.0, ph]], cyan());
        ink = paper();
    } else {
        pill = pill.fill(vec![[5.0, 0.0], [pw, 0.0], [pw - 5.0, ph], [0.0, ph]], paper());
    }
    let mut bar = el().size(bw, h).child(layer(sh, bw, h));
    bar = bar.child(over.unwrap_or_else(|| el().w(0.0).h(0.0)).pin(Some(0.0), Some(0.0), None, None));
    let tag = el().size(pw, ph).center().child(layer(pill, pw, ph)).child(text(pct).font(caps(14.0, 900.0)).color(ink));
    row().w(w).items_center().gap(6.0).child(bar).child(tag)
}

/// A Phantom Thieves track on the selection's red band, for a bar that's red end to end: a black
/// rim round it and the paper shadow, so it doesn't melt into the band.
pub fn pt_rimmed(level: &[[f32; 2]]) -> Shape {
    Shape::new().fill(moved(level, 2.5, 2.5), paper()).fill(inflate(level, 1.6), black()).fill(level.to_vec(), black())
}

/// A small paper scrap with `mark` on it, as the ransom letters are cut: the Phantom Thieves'
/// sign for which problem a full red bar is.
fn scrap(mark: &str, seed: u32) -> El {
    let (w, h) = (13.0, 16.0);
    let sc = jagged(0.0, 0.0, w, h, 1.2, 6.0, seed);
    el().size(w + 2.0, h + 2.0)
        .center()
        .child(layer(Shape::new().fill(moved(&sc, 1.5, 1.5), black()).fill(sc, paper()), w + 2.0, h + 2.0))
        .child(text(mark.to_owned()).font(TextStyle::new(13.0, 900.0).family(Family::Named("Futura"))).color(black()))
        .rotate((noise(seed) - 0.5) * 0.3)
}

/// Ransom letters on the bar, centred over `fw`.
fn ransom_on_bar(word: &str, bw: f32, h: f32, seed: u32, ink: Color) -> El {
    let r = ransom(word, 8.5, seed, &[(paper(), black()), (black(), paper()), (paper(), ink)]);
    row().w(bw).h(h).center().items_center().child(r)
}

/// The Phantom Thieves' fill for a new status, drawn as the six's are (straight patterns cut by
/// the leaning track). Returns the shape, the pill's ink, and anything drawn over the bar.
fn pt_fill(s: &S, t: &Torrent, mut sh: Shape, quad: &[[f32; 2]], bw: f32, h: f32) -> (Shape, Color, Option<El>) {
    let o = opt(s);
    let left = |y: f32| quad[0][0] + (quad[3][0] - quad[0][0]) * (y / h);
    let right = |y: f32| quad[1][0] + (quad[2][0] - quad[1][0]) * (y / h);
    let place = |p: [f32; 2]| -> [f32; 2] {
        let (l, r) = (left(p[1]), right(p[1]));
        [l + p[0] / bw * (r - l), p[1]]
    };
    let region = |pts: Vec<[f32; 2]>| -> Vec<[f32; 2]> { pts.into_iter().map(place).collect() };
    let in_track = |pts: Vec<[f32; 2]>| -> Vec<[f32; 2]> { clip_convex(&region(pts), quad) };
    let p = t.progress.clamp(0.0, 1.0);
    // Valued statuses show their smallest stub at 0, as the six do.
    let stub = !t.kind.halted();
    let fw = (bw * p).max(if p > 0.0 || stub { 6.0 } else { 0.0 });
    let reach = fw + 5.0 * p;
    // A fill with its front edge leaning, landing flush at 100.
    let front = |x: f32| in_track(vec![[0.0, 0.0], [x, 0.0], [(x - 5.0).max(0.0), h], [0.0, h]]);
    let put = |sh: Shape, pts: Vec<[f32; 2]>, c: Color| if pts.len() >= 3 { sh.fill(pts, c) } else { sh };
    let mut ink = black();
    let mut over: Option<El> = None;
    let t_ = s.t;
    // On the selection's red band a red fill would melt into it: deep red there, as the pill
    // goes deep red.
    let ec = if themes::is_selected(s, t) { deep() } else { error_c() };
    match t.kind {
        Kind::Done => {
            sh = put(sh, front(reach), paper());
            match o {
                // A red burst stamped at the front, still: the game's "clear".
                1 => {
                    let cx = place([(fw - 9.0).max(8.0), h / 2.0])[0];
                    let star = burst(cx, h / 2.0, 4.5, 8.5, 8, 0.2, 9);
                    sh = sh.fill(star, red()).fill(circle(cx, h / 2.0, 2.0), paper());
                }
                // A chequered finish: paper and black checks, still.
                2 => {
                    let area = region(vec![[0.0, 0.0], [fw, 0.0], [fw, h], [0.0, h]]);
                    let q = 6.0;
                    let mut x = -12.0;
                    let mut k = 0;
                    while x < fw + 6.0 {
                        for (j, y) in [0.0, h / 2.0].into_iter().enumerate() {
                            if (k + j) % 2 == 0 {
                                let r = clip_convex(&vec![[x, y], [x + q, y], [x + q, y + h / 2.0], [x, y + h / 2.0]], &area);
                                sh = put(sh, r, black());
                            }
                        }
                        x += q;
                        k += 1;
                    }
                }
                // Plain paper: nothing moves, nothing on it.
                _ => {}
            }
        }
        Kind::Unchecked | Kind::WaitingForDrive => {
            ink = grey();
            // As a general bar, a faint fill; in the app it's empty.
            if p > 0.0 {
                sh = put(sh, front(reach), paper().alpha(0.3));
            }
            let waiting = t.kind == Kind::WaitingForDrive;
            match (o, waiting) {
                // Unchecked 1: a dashed paper line along the empty track, "not known".
                (1, false) => {
                    let mut x = 4.0;
                    while x < bw - 4.0 {
                        let (a, b) = (place([x, h / 2.0]), place([(x + 6.0).min(bw - 2.0), h / 2.0]));
                        sh = sh.line(a, b, 1.6, LineCap::Butt, paper().alpha(0.75));
                        x += 11.0;
                    }
                }
                // Unchecked 2: Checking's dots, stopped and faded, even along the track.
                (2, false) => {
                    let pitch = 4.0;
                    for j in 0..=((h / (pitch * 0.5)) as i32) {
                        let y = j as f32 * pitch * 0.5;
                        let mut x = if j % 2 == 0 { 0.0 } else { pitch * 0.5 };
                        while x < bw {
                            let q = place([x, y]);
                            if inside(quad, q) {
                                sh = sh.fill(circle(q[0], q[1], 0.8), paper().alpha(0.45));
                            }
                            x += pitch;
                        }
                    }
                }
                // Unchecked 3: hollow, a paper rim inside the track.
                (_, false) => {
                    let rim = inflate(quad, -2.0);
                    let ring: Vec<[f32; 2]> = rim.iter().copied().chain(std::iter::once(rim[0])).collect();
                    sh = sh.stroke(ring, 1.0, paper().alpha(0.7));
                }
                // Waiting for drive 1: three paper dots blinking in turn at the start.
                (1, true) => {
                    for k in 0..3 {
                        let lit = ((t_ * 2.5 - k as f32).rem_euclid(3.0) < 1.0) as i32 as f32;
                        let q = place([8.0 + 8.0 * k as f32, h / 2.0]);
                        sh = sh.fill(circle(q[0], q[1], 2.0), paper().alpha(0.3 + 0.7 * lit));
                    }
                }
                // Waiting for drive 2: the hollow rim, breathing.
                (2, true) => {
                    let k = 0.5 + 0.5 * (t_ * std::f32::consts::TAU / 1.4).sin();
                    let rim = inflate(quad, -2.0);
                    let ring: Vec<[f32; 2]> = rim.iter().copied().chain(std::iter::once(rim[0])).collect();
                    sh = sh.stroke(ring, 1.0, paper().alpha(0.25 + 0.6 * k));
                }
                // Waiting for drive 3: the drive's name in grey ransom letters (needs the reason).
                (_, true) => {
                    over = Some(ransom_on_bar("MYDISK…", bw, h, 23, grey()).opacity(0.8));
                }
            }
        }
        Kind::MissingFiles | Kind::FilesDontMatch | Kind::DestUnavailable => {
            ink = error_c();
            let missing = t.kind == Kind::MissingFiles;
            let drive = t.kind == Kind::DestUnavailable;
            match (o, t.kind) {
                // Missing 1: red, with pieces cut out of it.
                (1, Kind::MissingFiles) => {
                    sh = put(sh, front(reach), ec);
                    for (k, u) in [0.22, 0.5, 0.78].into_iter().enumerate() {
                        let x = bw * u;
                        if x + 6.0 < fw {
                            let hole = jagged(x, 2.0, 7.0, h - 4.0, 1.0, 3.0, 61 + k as u32);
                            sh = put(sh, clip_convex(&region(hole), quad), black());
                        }
                    }
                }
                // Don't match 1: two halves that don't match, red over red-hatched paper.
                (1, Kind::FilesDontMatch) => {
                    let top = in_track(vec![[0.0, 0.0], [reach, 0.0], [reach - 2.5, h / 2.0], [0.0, h / 2.0]]);
                    let bottom = in_track(vec![[0.0, h / 2.0], [reach - 2.5, h / 2.0], [(reach - 5.0).max(0.0), h], [0.0, h]]);
                    sh = put(sh, top, ec);
                    sh = put(sh, bottom.clone(), paper());
                    let mut x = -8.0;
                    while x < fw + 6.0 && bottom.len() >= 3 {
                        let band = vec![[x + 3.0, h / 2.0], [x + 5.5, h / 2.0], [x + 2.5, h], [x, h]];
                        sh = put(sh, clip_convex(&region(band), &bottom), ec);
                        x += 5.0;
                    }
                }
                // Drive missing 1: the line cut, a gap with ragged ends and a stub past it.
                (1, Kind::DestUnavailable) => {
                    let cut_at = (fw - 18.0).max(fw * 0.5);
                    let a = jagged_end(0.0, cut_at, h, 71);
                    sh = put(sh, clip_convex(&region(a), quad), ec);
                    if fw > cut_at + 9.0 {
                        let b = vec![[cut_at + 7.0, 0.0], [reach, 0.0], [(reach - 5.0).max(cut_at + 7.0), h], [cut_at + 5.0, h]];
                        sh = put(sh, in_track(b), ec);
                    }
                }
                // 2: the error's red, and a paper scrap at the front saying which problem.
                (2, _) => {
                    sh = put(sh, front(reach), ec);
                    let mark = if missing {
                        "?"
                    } else if drive {
                        "⏏"
                    } else {
                        "≠"
                    };
                    let x = (place([fw, h / 2.0])[0] - 16.0).max(0.0);
                    over = Some(row().w(bw).h(h).child(scrap(mark, 41 + t.kind as u32).ml(x).mt(-2.0)));
                    if drive {
                        // ⏏ isn't in the stand-in faces: a drawn plug instead.
                        over = Some(row().w(bw).h(h).child(plug_scrap(43).ml(x).mt(-2.0)));
                    }
                }
                // 3: the error's red, the problem in ransom letters on it.
                (_, _) => {
                    sh = put(sh, front(reach), ec);
                    let word = if missing {
                        "MISSING"
                    } else if drive {
                        "MYDISK?"
                    } else {
                        "NO MATCH"
                    };
                    over = Some(ransom_on_bar(word, bw, h, 17 + t.kind as u32, red()));
                }
            }
        }
        Kind::Moving | Kind::WaitingToMove => {
            let moving = t.kind == Kind::Moving;
            match o {
                // Cyan, the speeds' colour, with black » racing through; waiting, the cyan
                // outline of how far it got, the arrows standing.
                1 => {
                    let body = in_track(vec![[0.0, 0.0], [reach, 0.0], [(reach - 5.0).max(0.0), h], [0.0, h]]);
                    if moving {
                        sh = put(sh, body.clone(), cyan());
                    } else if body.len() >= 3 {
                        let ring: Vec<[f32; 2]> = inflate(&body, -0.8).into_iter().chain(std::iter::once(body[0])).collect();
                        sh = sh.stroke(ring, 1.5, cyan());
                    }
                    let c = if moving { black() } else { cyan() };
                    let pitch = 12.0;
                    let mut x = -12.0 + if moving { (t_ * 30.0).rem_euclid(pitch) } else { 0.0 };
                    while x < fw && body.len() >= 3 {
                        for dx in [0.0, 4.0] {
                            let arm = vec![[x + dx, 2.5], [x + dx + 2.0, 2.5], [x + dx + 5.0, h / 2.0], [x + dx + 3.0, h / 2.0]];
                            let arm2 = vec![[x + dx + 3.0, h / 2.0], [x + dx + 5.0, h / 2.0], [x + dx + 2.0, h - 2.5], [x + dx, h - 2.5]];
                            for a in [arm, arm2] {
                                sh = put(sh, clip_convex(&region(a), &body), c);
                            }
                        }
                        x += pitch;
                    }
                }
                // Paper crates in a convoy, rolling right; waiting, standing in line.
                2 => {
                    let area = region(vec![[0.0, 0.0], [fw, 0.0], [fw, h], [0.0, h]]);
                    let pitch = 11.0;
                    let mut x = -pitch + if moving { (t_ * 20.0).rem_euclid(pitch) } else { 0.0 };
                    while x < fw {
                        let crate_ = vec![[x + 1.0, 1.5], [x + 8.0, 1.5], [x + 8.0, h - 1.5], [x + 1.0, h - 1.5]];
                        let r = clip_convex(&crate_, &area);
                        if r.len() >= 3 {
                            sh = sh.fill(r.clone(), if moving { paper() } else { hex("#c9c7c0") });
                            let inner = clip_convex(&inflate(&crate_, -1.6), &area);
                            if inner.len() >= 3 && moving {
                                sh = sh.line([x + 2.5, h / 2.0], [x + 6.5, h / 2.0], 1.0, LineCap::Butt, black().alpha(0.6));
                            }
                        }
                        x += pitch;
                    }
                }
                // Paper with a cyan copy behind it, as a hovered button's: sliding while it
                // moves, stacked still while it waits.
                _ => {
                    let d = if moving { 2.0 + 2.0 * (0.5 + 0.5 * (t_ * 5.0).sin()) } else { 2.0 };
                    let copy = clip_convex(&moved(&front(reach), d, -1.5), quad);
                    sh = put(sh, copy, cyan());
                    sh = put(sh, front((reach - d).max(0.0)), paper());
                }
            }
        }
        _ => {}
    }
    (sh, ink, over)
}

/// A red fill from `x0` to `x1` whose front is torn: the cut end of a line.
fn jagged_end(x0: f32, x1: f32, h: f32, seed: u32) -> Vec<[f32; 2]> {
    let mut v = vec![[x0, 0.0]];
    for k in 0..4 {
        v.push([x1 + (noise(seed + k) - 0.5) * 6.0, h * k as f32 / 3.0]);
    }
    v.push([x0, h]);
    // Convex enough for the clip: keep the torn points but never behind the start.
    v
}

/// A paper scrap with a drawn plug on it, for a drive that isn't connected.
fn plug_scrap(seed: u32) -> El {
    let (w, h) = (15.0, 16.0);
    let sc = jagged(0.0, 0.0, w, h, 1.2, 6.0, seed);
    let mut sh = Shape::new().fill(moved(&sc, 1.5, 1.5), black()).fill(sc, paper());
    // The plug's body and two prongs, and its cord cut short.
    sh = sh.fill(vec![[4.0, 6.0], [10.0, 6.0], [10.0, 11.0], [4.0, 11.0]], black());
    sh = sh.fill(vec![[5.0, 2.5], [6.3, 2.5], [6.3, 6.0], [5.0, 6.0]], black()).fill(vec![[7.7, 2.5], [9.0, 2.5], [9.0, 6.0], [7.7, 6.0]], black());
    sh = sh.line([7.0, 11.0], [7.0, 14.5], 1.6, LineCap::Butt, black());
    el().size(w + 2.0, h + 2.0).child(layer(sh, w + 2.0, h + 2.0)).rotate((noise(seed) - 0.5) * 0.3)
}

/// Jose's bar for a new status: the six's rounded, glowing track, and the status's own fill.
fn jose_bar(s: &S, t: &Torrent, bw: f32, h: f32, sel: bool) -> El {
    let o = opt(s);
    let p = t.progress.clamp(0.0, 1.0);
    let stub = !t.kind.halted();
    let fw = (bw * p).max(if p > 0.0 || stub { 8.0 } else { 0.0 });
    let (th, ty) = (10.0, (h - 10.0) / 2.0);
    let cy = h / 2.0;
    let quad = move |x0: f32, x1: f32| -> Vec<[f32; 2]> {
        rounded((x1 - x0).max(th), th, th / 2.0).into_iter().map(|q| [q[0] + x0, q[1] + ty]).collect()
    };
    let track = quad(0.0, bw);
    let track_c = if sel { hex("#fffbe6").alpha(0.75) } else { navy().alpha(0.85) };
    let mut sh = Shape::new().fill(track.clone(), track_c);
    let mut rim_dashed = false;
    let mut rim_c = if sel { navy().alpha(0.8) } else { jose_shop_pale().alpha(0.7) };
    let mut glow: Option<Color> = None;
    let mut over: Option<El> = None;
    // A pale fill reads on the navy track; on the selection's cream track it turns navy, as
    // Downloading's lemon does.
    let pale = if sel { navy() } else { jose_shop_pale() };
    let motif = if sel { jose_shop_yellow() } else { hex("#ffffff") };
    let t_ = s.t;
    let small = |txt: &str, c: Color| text(txt.to_owned()).font(themes::list_font(8.5, 900.0)).color(c);
    match t.kind {
        Kind::Done => {
            sh = sh.fill(quad(0.0, fw), pale);
            glow = Some(jose_shop_pale());
            match o {
                // A full moon at the front, glowing, still.
                1 => {
                    let x = (fw - 6.0).max(6.0);
                    let c = if sel { jose_shop_yellow() } else { jose_shop_yellow() };
                    sh = sh.fill(circle(x, cy, 6.0), navy().alpha(if sel { 0.0 } else { 0.6 })).fill(circle(x, cy, 5.0), c);
                }
                // Still, but now and then a four-point glint flashes at the front.
                2 => {
                    let u = (t_ / 3.0).fract();
                    let k = if u < 0.18 { (u / 0.18 * std::f32::consts::PI).sin() } else { 0.0 };
                    if k > 0.01 {
                        let x = (fw - 6.0).max(6.0);
                        let l = 7.0 * k;
                        sh = sh
                            .fill(vec![[x - l, cy], [x, cy - 1.0], [x + l, cy], [x, cy + 1.0]], motif)
                            .fill(vec![[x, cy - l], [x + 1.0, cy], [x, cy + l], [x - 1.0, cy]], motif);
                    }
                }
                // Plain: the fill alone.
                _ => {}
            }
        }
        Kind::Unchecked | Kind::WaitingForDrive => {
            if p > 0.0 {
                sh = sh.fill(quad(0.0, fw), pale.alpha(0.3));
            }
            let dim = if sel { navy() } else { jose_shop_pale() };
            match (o, t.kind == Kind::WaitingForDrive) {
                (1, false) => rim_dashed = true,
                (2, false) => {
                    let mut x = 6.0;
                    while x < bw - 4.0 {
                        sh = sh.fill(star_soft(x, cy, 1.3, 0.0), dim.alpha(0.5));
                        x += 8.0;
                    }
                }
                (_, false) => over = Some(row().w(bw).h(h).pl(5.0).items_center().child(small("?", dim))),
                // Waiting for drive 1: a small moon waxing at the start, as the footer's does
                // while it connects.
                (1, true) => {
                    let lit = (t_ / 2.5).fract();
                    sh = sh.fill(circle(8.0, cy, 4.2), dim.alpha(0.25));
                    if lit > 0.02 {
                        for q in moon_phase(8.0, cy, 4.2, lit) {
                            sh = sh.fill(q, jose_shop_yellow());
                        }
                    }
                }
                // 2: three small stars at the start lighting one after another.
                (2, true) => {
                    for k in 0..3 {
                        let lit = ((t_ * 2.5 - k as f32).rem_euclid(3.0) < 1.0) as i32 as f32;
                        sh = sh.fill(star_soft(8.0 + 8.0 * k as f32, cy, 2.4, 0.0), jose_shop_yellow().alpha(0.25 + 0.75 * lit));
                    }
                }
                (_, true) => over = Some(row().w(bw).h(h).pl(6.0).items_center().child(small("MyDisk…", dim))),
            }
        }
        Kind::MissingFiles | Kind::FilesDontMatch | Kind::DestUnavailable => {
            glow = Some(jose_red());
            let ty0 = ty;
            match (o, t.kind) {
                // Missing 1: red, crescent bites taken out of it.
                (1, Kind::MissingFiles) => {
                    sh = sh.fill(quad(0.0, fw), jose_red());
                    for u in [0.22, 0.5, 0.78] {
                        let x = bw * u;
                        if x + 5.0 < fw {
                            for q in moon_pieces(x, cy, 3.6, 0.3) {
                                sh = sh.fill(q, track_c);
                            }
                        }
                    }
                }
                // Don't match 1: red on top, navy with red stripes below: halves that differ.
                (1, Kind::FilesDontMatch) => {
                    let f = fw.max(10.0);
                    sh = sh.fill(quad(0.0, f), jose_red());
                    let mut x = -6.0;
                    while x < f - 2.0 {
                        let (x0, x1) = (x.max(2.0), (x + 3.0).min(f - 3.0));
                        if x1 > x0 + 0.5 {
                            sh = sh.fill(vec![[x0 + 2.0, ty0 + 5.0], [x1 + 2.0, ty0 + 5.0], [x1, ty0 + 9.0], [x0, ty0 + 9.0]], navy());
                        }
                        x += 6.0;
                    }
                    sh = sh.line([2.0, cy], [(f - 2.0).max(2.0), cy], 1.0, LineCap::Butt, navy());
                }
                // Drive missing 1: the line broken, a gap with a tiny navy star in it.
                (1, Kind::DestUnavailable) => {
                    let gap = (fw - 18.0).max(fw * 0.5);
                    sh = sh.fill(quad(0.0, gap), jose_red());
                    if fw > gap + 10.0 {
                        sh = sh.fill(quad(gap + 8.0, fw), jose_red());
                    }
                    sh = sh.fill(star_soft(gap + 4.0, cy, 2.6, 0.0), jose_red().alpha(0.9));
                }
                // 2: the error's red, a round navy badge at the front saying which problem.
                (2, _) => {
                    let f = fw.max(10.0);
                    sh = sh.fill(quad(0.0, f), jose_red());
                    let x = (f - 7.0).max(7.0);
                    sh = sh.fill(circle(x, cy, 6.5), navy());
                    let mark = match t.kind {
                        Kind::MissingFiles => "?",
                        Kind::FilesDontMatch => "≠",
                        _ => "×",
                    };
                    over = Some(
                        row()
                            .w(bw)
                            .h(h)
                            .child(el().w(13.0).h(h).ml(x - 6.5).center().child(text(mark.to_owned()).font(themes::list_font(10.0, 900.0)).color(jose_red()))),
                    );
                }
                // 3: the error's red, the problem written on it in navy.
                (_, _) => {
                    sh = sh.fill(quad(0.0, fw.max(10.0)), jose_red());
                    let word = match t.kind {
                        Kind::MissingFiles => "missing",
                        Kind::FilesDontMatch => "no match",
                        _ => "MyDisk?",
                    };
                    over = Some(row().w(bw).h(h).pl(8.0).items_center().child(small(word, navy())));
                }
            }
            if t.kind == Kind::DestUnavailable && o == 2 {
                // Drive missing 2: hollow instead, a red rim and red dashes: the place is there,
                // nothing behind it.
                sh = Shape::new().fill(track.clone(), track_c);
                rim_c = jose_red();
                let mut x = 4.0;
                while x < fw - 4.0 {
                    sh = sh.line([x, cy], [(x + 5.0).min(fw - 3.0), cy], 2.0, LineCap::Round, jose_red());
                    x += 9.0;
                }
                over = None;
            }
        }
        Kind::Moving | Kind::WaitingToMove => {
            let moving = t.kind == Kind::Moving;
            match o {
                // Comets streaking right through a pale fill; waiting, its outline, the comets
                // resting dim.
                1 => {
                    if moving {
                        sh = sh.fill(quad(0.0, fw), pale);
                        glow = Some(jose_shop_pale());
                    } else {
                        let ring = quad(0.0, fw);
                        let ring: Vec<[f32; 2]> = ring.iter().copied().chain(std::iter::once(ring[0])).collect();
                        sh = sh.stroke(ring, 1.3, if sel { navy() } else { jose_shop_yellow() });
                    }
                    let pitch = 22.0;
                    let mut x = -pitch + if moving { (t_ * 40.0).rem_euclid(pitch) } else { 0.0 };
                    let c = match (moving, sel) {
                        (true, true) => jose_shop_yellow(),
                        (true, false) => navy(),
                        (false, true) => navy().alpha(0.5),
                        (false, false) => jose_shop_yellow().alpha(0.5),
                    };
                    while x < fw - 3.0 {
                        if x > 3.0 {
                            sh = sh.fill(vec![[x - 9.0, cy - 0.6], [x, cy - 1.6], [x + 1.6, cy], [x, cy + 1.6], [x - 9.0, cy + 0.6]], c);
                        }
                        x += pitch;
                    }
                }
                // Lemon moons riding right in a pale fill; waiting, standing in line, dim.
                2 => {
                    sh = sh.fill(quad(0.0, fw), pale.alpha(if moving { 0.9 } else { 0.45 }));
                    let pitch = 11.0;
                    let mut x = -pitch + if moving { (t_ * 18.0).rem_euclid(pitch) } else { 0.0 };
                    while x < fw - 3.0 {
                        if x > 3.0 {
                            let c = if sel { jose_shop_yellow() } else { hex("#e0b400") };
                            for q in moon_pieces(x, cy, 3.4, 0.3) {
                                sh = sh.fill(q, c.alpha(if moving { 1.0 } else { 0.55 }));
                            }
                        }
                        x += pitch;
                    }
                }
                // A pale fill with a bright comet head riding its front, glowing; waiting, the
                // head dim.
                _ => {
                    sh = sh.fill(quad(0.0, fw), pale.alpha(if moving { 1.0 } else { 0.6 }));
                    let x = (fw - 4.0).max(4.0);
                    let tw = if moving { 0.75 + 0.25 * (t_ * 9.0).sin() } else { 0.35 };
                    sh = sh.fill(star_soft(x, cy, 4.2 * tw + 1.0, t_ * if moving { 2.0 } else { 0.0 }), hex("#ffffff").alpha(tw));
                    glow = Some(if moving { jose_shop_yellow() } else { jose_shop_pale() });
                }
            }
        }
        _ => {}
    }
    let ring: Vec<[f32; 2]> = track.iter().copied().chain(std::iter::once(track[0])).collect();
    if rim_dashed {
        for (k, w) in ring.windows(2).enumerate() {
            if k % 2 == 0 {
                sh = sh.line(w[0], w[1], 1.0, LineCap::Butt, rim_c);
            }
        }
    } else {
        sh = sh.stroke(ring, 1.0, rim_c);
    }
    let mut e = el().size(bw, h);
    let gc = glow.unwrap_or(Color::TRANSPARENT);
    let ga = if glow.is_some() && fw > 0.0 { 0.6 } else { 0.0 };
    e = e.child(layer(Shape::new().fill(quad(0.0, fw.max(10.0)), gc.alpha(ga)), bw, h).blur(4.0));
    e = e.child(layer(sh, bw, h));
    e.child(over.unwrap_or_else(|| el().w(0.0).h(0.0)).pin(Some(0.0), Some(0.0), None, None))
}

// ------------------------------------------------------------------ a bar changing status

/// How long a change takes.
const CHANGE: f32 = 0.32;

/// The Progress cell of a row changing status: the old bar and the new, composed by the option.
/// Always the same two layers, so nothing cross-fades; at rest the old one is clipped away.
fn changing(s: &S, b: &Board, i: usize, t: &Torrent, w: f32) -> El {
    let (at, back, to) = b.rows[i].change.expect("a change");
    let from = b.rows[i].t;
    // The latest switch, and which way.
    let (u, old, new) = if s.t >= back {
        (s.t - back, to, from)
    } else if s.t >= at {
        (s.t - at, from, to)
    } else {
        (10.0, to, from)
    };
    let _ = t;
    let h = ROW_H;
    let draw = |x: &Torrent| el().w(w).h(h).items_center().child(row().w(w).h(h).items_center().child(themes::progress(s, x, w)));
    let k = (u / CHANGE).clamp(0.0, 1.0);
    let ease = 1.0 - (1.0 - k).powi(3);
    let jose = jose_shop();
    // Where each bar shows, (from, to) across the cell, and how far it's moved; `shutter` squeezes
    // both towards the middle; `flash` covers the swap.
    let (mut old_r, mut new_r, mut old_dx, mut new_dx, mut shutter, mut flash) = ((0.0, 0.0), (0.0, w), 0.0, 0.0, 1.0, 0.0);
    if k < 1.0 {
        match b.opt {
            // A wipe from the left: each bar in its own colours on its side of the seam.
            1 => (new_r, old_r) = ((0.0, w * ease), (w * ease, w)),
            // Phantom Thieves: the new bar slams in from the right with an overshoot, pushing the
            // old one out to the left.
            2 if !jose => {
                let at = (1.0 - crate::motion::snap(u, 0.38)) * w;
                new_dx = at;
                old_dx = at - w;
                (old_r, new_r) = ((0.0, at.max(0.0)), (at.clamp(0.0, w), w));
            }
            // Jose: the wipe, led by a glint riding the seam.
            2 => {
                (new_r, old_r) = ((0.0, w * ease), (w * ease, w));
                flash = 1.0;
            }
            // A shutter: the old bar closes to a line, the new opens from it.
            3 => {
                if k < 0.5 {
                    shutter = 1.0 - k * 2.0;
                    (old_r, new_r) = ((0.0, w), (0.0, 0.0));
                } else {
                    shutter = (k - 0.5) * 2.0;
                }
            }
            // A flash covers the swap: a paper burst (Phantom Thieves) or a four-point sparkle
            // (Jose), the bars swapping underneath at its height.
            _ => {
                if k < 0.4 {
                    (old_r, new_r) = ((0.0, w), (0.0, 0.0));
                }
                flash = (k * std::f32::consts::PI).sin();
            }
        }
    }
    // The slam keeps the cell's slant even at the start: the new bar is clipped but never moved
    // further out than the cell.
    let bh = (h * shutter).max(0.0);
    // The cell's ends get a margin, so a bar's leaning ends and its shadow aren't cut: the wipe
    // runs from M left of the cell to M right of it.
    const M: f32 = 14.0;
    let span = |x: f32| -M + (x / w) * (w + 2.0 * M);
    let part = |x: &Torrent, r: (f32, f32), dx: f32| {
        let (x0, mut x1) = (span(r.0.clamp(0.0, w)), span(r.1.clamp(0.0, w)));
        // A bar slid right would show its own middle in the margin, over the Status word: it stops
        // at the cell's edge while it moves.
        if dx > 0.5 {
            x1 = x1.min(w);
        }
        el().pin(Some(x0), Some((h - bh) / 2.0), None, None)
            .size((x1 - x0).max(0.0), bh)
            .clip_rounded(0.0)
            .child(draw(x).pin(Some(dx - x0), Some(-(h - bh) / 2.0), None, None))
    };
    let old_el = part(&old, old_r, old_dx);
    let new_el = part(&new, new_r, new_dx);
    let split = new_r.1;
    // The flash: drawn always, empty at rest.
    let mut fl = Shape::new();
    if flash > 0.01 {
        if jose {
            let x = if b.opt == 2 { split.min(w - 52.0) } else { (w - 52.0) * 0.5 };
            let l = 16.0 * flash;
            fl = fl
                .fill(vec![[x - l, h / 2.0], [x, h / 2.0 - 2.0], [x + l, h / 2.0], [x, h / 2.0 + 2.0]], hex("#ffffff").alpha(flash))
                .fill(vec![[x, h / 2.0 - l * 0.7], [x + 2.0, h / 2.0], [x, h / 2.0 + l * 0.7], [x - 2.0, h / 2.0]], hex("#ffffff").alpha(flash));
            fl = fl.fill(circle(x, h / 2.0, 6.0 * flash), jose_shop_pale().alpha(0.6 * flash));
        } else {
            let cx = (w - 52.0) * 0.5;
            fl = fl.fill(burst(cx, h / 2.0, 10.0 * flash, (w - 52.0) * 0.55 * flash + 6.0, 11, 0.4, 3), paper());
            fl = fl.fill(burst(cx, h / 2.0, 6.0 * flash, (w - 52.0) * 0.35 * flash + 3.0, 9, 1.1, 4), red());
        }
    }
    el().w(w)
        .h(h)
        .child(old_el)
        .child(new_el)
        .child(layer(fl, w, h).pin(Some(0.0), Some(0.0), None, None))
        .instant_changes()
}
