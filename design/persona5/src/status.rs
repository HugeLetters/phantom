//! The status boards (#1012): the list with a row per status of today's Phantom, so every bar can
//! be seen at once, at rest and changing status, and the row's ⚠ when its disk is short of space.
//!
//! No status has a bar of its own: each takes one of the design's six, running or standing still
//! (`themes::barred`), and writes "??" where there's no number. Scenes are
//! `<theme>-status-final`, `<theme>-status-change` and `<theme>-status-space-<option>`.

use std::rc::Rc;

use rune::{Color, El, Shape, TextStyle, col, el, row, text};

use crate::common::*;
use crate::jose_shop::jose_shop_bars;
use crate::paint::*;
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
    Final,
    Change,
    Space,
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
    /// The ⚠'s option.
    pub opt: u8,
    pub rows: Vec<Row>,
    pub sel: Vec<usize>,
}

impl Board {
    pub fn torrent(&self, now: f32, i: usize) -> Torrent {
        let r = &self.rows[i];
        match r.change {
            Some((at, back, to)) if switched(now, at) && !switched(now, back) => to,
            _ => r.t,
        }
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

/// The six bars the design has, with today's words.
fn six() -> Vec<Row> {
    TORRENTS
        .iter()
        .map(|&t| match t.kind {
            Kind::Checking => Torrent { status: "Checking", ..t },
            _ => t,
        })
        .map(plain)
        .collect()
}

const SHORT: &str = "MyDisk is short on space: 3.0 GiB free; this and 2 other torrents still need 12.0 GiB.";

pub fn board(group: Group, opt: u8) -> Board {
    let d = |name, p, size, down| tor(name, Kind::Downloading, "Downloading", p, size, down);
    let (rows, sel): (Vec<Row>, Vec<usize>) = match group {
        // Every status, grouped by the bar it takes.
        Group::Final => (
            [
                d("debian-13.7.0-amd64-netinst.iso", 0.545, "756 MiB", "68 MiB/s"),
                tor("fedora-workstation-43.iso", Kind::Moving, "Moving", 0.4, "3.0 GiB", "–"),
                tor("Cosmos Laundromat (2015)", Kind::Done, "Done", 1.0, "1.9 GiB", "–"),
                tor("linuxmint-22.2-cinnamon.iso", Kind::WaitingToMove, "Waiting to move", 0.62, "2.9 GiB", "–"),
                tor("ubuntu-24.04.3-desktop-amd64.iso", Kind::Seeding, "Seeding", 1.0, "6.0 GiB", "–"),
                tor("Big Buck Bunny (2008)", Kind::Checking, "Checking", 0.61, "5.9 GiB", "–"),
                tor("archlinux-2026.11.01-x86_64.iso", Kind::Paused, "Paused", 0.25, "1.2 GiB", "–"),
                tor("Sintel (4K)", Kind::Fetching, "Fetching info", 0.0, "–", "–"),
                tor("Elephants Dream (2006)", Kind::WaitingForDrive, "Waiting for drive", 0.0, "820 MiB", "–"),
                tor("freebsd-15.0-amd64-dvd1.iso", Kind::Unchecked, "Unchecked", 0.0, "4.6 GiB", "–"),
                tor("Tears of Steel (2012)", Kind::Error, "Error", 0.0, "3.3 GiB", "–"),
                tor("Spring (2019)", Kind::MissingFiles, "Missing files", 0.0, "1.1 GiB", "–"),
                tor("Agent 327 (2017)", Kind::FilesDontMatch, "Files don't match", 0.0, "2.5 GiB", "–"),
                tor("Charge (2022)", Kind::DestUnavailable, "Destination unavailable", 0.0, "1.4 GiB", "–"),
            ]
            .map(plain)
            .into(),
            vec![4, 6, 9, 11],
        ),
        Group::Change => {
            let ch = |i: usize, from: Torrent, to: Torrent| Row {
                t: from,
                reason: None,
                warn: false,
                change: Some((1.0 + 0.5 * i as f32, 6.0 + 0.5 * i as f32, to)),
            };
            let rows = vec![
                ch(
                    0,
                    d("debian-13.7.0-amd64-netinst.iso", 1.0, "756 MiB", "68 MiB/s"),
                    tor("debian-13.7.0-amd64-netinst.iso", Kind::Seeding, "Seeding", 1.0, "756 MiB", "–"),
                ),
                ch(
                    1,
                    tor("ubuntu-24.04.3-desktop-amd64.iso", Kind::Seeding, "Seeding", 1.0, "6.0 GiB", "–"),
                    tor("ubuntu-24.04.3-desktop-amd64.iso", Kind::Done, "Done", 1.0, "6.0 GiB", "–"),
                ),
                ch(
                    2,
                    d("archlinux-2026.11.01-x86_64.iso", 0.25, "1.2 GiB", "9 MiB/s"),
                    tor("archlinux-2026.11.01-x86_64.iso", Kind::Paused, "Paused", 0.25, "1.2 GiB", "–"),
                ),
                ch(
                    3,
                    d("Tears of Steel (2012)", 0.6, "3.3 GiB", "12 MiB/s"),
                    tor("Tears of Steel (2012)", Kind::Error, "Error", 0.0, "3.3 GiB", "–"),
                ),
                ch(
                    4,
                    tor("Big Buck Bunny (2008)", Kind::Checking, "Checking", 0.61, "5.9 GiB", "–"),
                    d("Big Buck Bunny (2008)", 0.61, "5.9 GiB", "20 MiB/s"),
                ),
                ch(
                    5,
                    tor("Elephants Dream (2006)", Kind::MissingFiles, "Missing files", 0.0, "820 MiB", "–"),
                    tor("Elephants Dream (2006)", Kind::Checking, "Checking", 0.4, "820 MiB", "–"),
                ),
                ch(
                    6,
                    tor("Spring (2019)", Kind::DestUnavailable, "Destination unavailable", 0.0, "1.1 GiB", "–"),
                    d("Spring (2019)", 0.7, "1.1 GiB", "4 MiB/s"),
                ),
                ch(7, tor("Sintel (4K)", Kind::Fetching, "Fetching info", 0.0, "–", "–"), d("Sintel (4K)", 0.05, "3.3 GiB", "2 MiB/s")),
            ];
            (rows, vec![3])
        }
        Group::Space => {
            let mut rows = six();
            rows[0].warn = true;
            rows[0].reason = Some(SHORT);
            rows.push(Row {
                t: tor("Tears of Steel (2012) 4K", Kind::Downloading, "Downloading", 0.0, "6.0 GiB", "31 MiB/s"),
                reason: Some(SHORT),
                warn: true,
                change: None,
            });
            rows.push(Row {
                t: tor("Spring (2019)", Kind::Downloading, "Downloading", 0.3, "1.1 GiB", "4 MiB/s"),
                reason: Some(SHORT),
                warn: true,
                change: None,
            });
            (rows, vec![7])
        }
    };
    Board { group, opt, rows, sel }
}

/// Sets up a board scene.
pub fn scene(s: &mut S, theme: Theme, group: Group, opt: u8) {
    set_theme(theme);
    s.selected = None;
    s.board = Some(Rc::new(board(group, opt)));
}

/// The option the board's ⚠ is drawn in.
fn opt(s: &S) -> u8 {
    s.board.as_ref().map_or(1, |b| b.opt)
}

fn navy() -> Color {
    hex("#0b1f5c")
}
fn jose_red() -> Color {
    hex("#ff5a6a")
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
        Group::Final => "a row for every status".to_owned(),
        Group::Change => "a bar changing status (each row at its time, and back)".to_owned(),
        Group::Space => format!("⚠ short of space, and its hover · option {}", b.opt),
    };
    let caption = row()
        .h(26.0)
        .px(10.0)
        .items_center()
        .fill(Color::BLACK.alpha(0.72))
        .child(text(format!("{theme} · {what}")).font(TextStyle::new(13.0, 600.0)).color(Color::WHITE));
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
    let cols = cols(s);
    let fixed: f32 = cols.iter().map(|c| c.1).sum();
    let cells_w = list_w - 10.0 - themes::STEP * 7.0;
    let name_w = cells_w - fixed - 16.0;
    let x = PAD + 10.0 + 8.0 + name_w + cols[0].1 + 6.0 + themes::step_offset(i);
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
        // 6 narrower, as the cells draw every other row's.
        "Progress" if b.rows[i].change.is_some() => Some(changing(s, b, i, w - 6.0)),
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
    // The word and its color switch in one frame: Rune would tween them otherwise.
    interactive(r.instant_changes(), format!("status-{i}"), |_: &mut S| {})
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
                    .child(
                        row()
                            .pin(Some(0.0), Some(3.0), Some(0.0), None)
                            .center()
                            .child(text("!").font(themes::list_font(10.5, 900.0)).color(ink)),
                    );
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
                e = e.child(layer(Shape::new().stroke(ring, 1.4, c.alpha(0.5 + 0.5 * k)), w, h)).child(
                    row()
                        .pin(Some(0.0), Some(1.5), Some(0.0), None)
                        .center()
                        .child(text("!").font(themes::list_font(11.0, 900.0)).color(c)),
                );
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
                .child(layer(
                    Shape::new().fill(moved(&star, 1.5, 1.5), black().alpha(if sel { 0.0 } else { 0.8 })).fill(star, c),
                    w + 2.0,
                    h + 2.0,
                ))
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
    el().size(w + 4.0, h + 4.0).child(layer(sh, w + 4.0, h + 4.0)).child(
        row().pin(Some(15.0), Some(0.0), None, None).h(h).items_center().child(text(label).font(themes::list_font(12.0, 800.0)).color(ink)),
    )
}

// ------------------------------------------------------------------ a bar changing status

/// How long a change takes.
const CHANGE: f32 = 0.32;

/// Whether a row whose status changed at `at` shows the new one at `now`. Jose's shop shows it at
/// once, as its cross-fade starts. The Phantom Thieves show it when the shutter has closed, so the
/// number, the status word and the bar switch in one frame.
fn switched(now: f32, at: f32) -> bool {
    if jose_shop() { now >= at } else { (now - at) / CHANGE >= 0.5 }
}

/// The Progress cell of a row changing status: on the Phantom Thieves a shutter, the old bar
/// closing to a line and the new one opening from it; on Jose's shop a cross-fade of the fills on
/// the one track.
fn changing(s: &S, b: &Board, i: usize, w: f32) -> El {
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
    let k = (u / CHANGE).clamp(0.0, 1.0);
    let bw = w - 6.0 - themes::block().0;
    let h = themes::BAR;
    let bar = if jose_shop() {
        // Each curve leads its opposite, so the two fills together never thin out half way and
        // show the track through them.
        let (out, into) = if k < 1.0 { (1.0 - k * k, 1.0 - (1.0 - k) * (1.0 - k)) } else { (0.0, 1.0) };
        let (os, ot) = themes::barred(s, &old);
        let (ns, nt) = themes::barred(s, &new);
        jose_shop_bars(&[(&os, &ot, out), (&ns, &nt, into)], bw, h)
    } else {
        // Always the same two layers, so Rune cross-fades nothing of its own; one is closed.
        let shutter = if k < 0.5 { 1.0 - k * 2.0 } else { (k - 0.5) * 2.0 };
        // The open shutter is just the bar and its shadow (2.5 each way), not the row, so it cuts
        // into the bar from the first frame.
        let open_h = h + 5.0;
        // The clip has a margin at the ends, so the leaning ends and the shadow aren't cut.
        const M: f32 = 14.0;
        let part = |x: &Torrent, open: bool| {
            let bh = if open { open_h * shutter } else { 0.0 };
            let top = (ROW_H - bh) / 2.0;
            el().pin(Some(-M), Some(top), None, None).size(bw + 2.0 * M, bh).clip_rounded(0.0).child(themes::bar(s, x, bw).pin(
                Some(M),
                Some((ROW_H - h) / 2.0 - top),
                None,
                None,
            ))
        };
        el().w(bw).h(ROW_H).child(part(&old, k < 0.5)).child(part(&new, k >= 0.5))
    };
    let shown = b.torrent(s.t, i);
    row().w(w).h(ROW_H).items_center().gap(6.0).child(bar).child(themes::pill(s, &shown)).instant_changes()
}
