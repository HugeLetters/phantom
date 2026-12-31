//! Jose's shop on today's window (#1324, round 1): the main window laid out as the app is now
//! (toolbar, list, details pane with its Files table, status bar), and three directions for the
//! toolbar's buttons, then a menu and a dialog in the same language.
//!
//! One scene, `jose-today`; the environment says what it draws:
//! - `P5_VIEW`: `window` (the default), `list` (no details pane, a row for every status),
//!   `states` (one direction's buttons in every state), `bars` (one direction's toolbar in every
//!   state, at its real size), `few` (no details pane, five rows), `menu`, `dialog`, `both`;
//!   `title` (`under_menu`'s rows), and round 2's sheets: `focus`, `danger` (one destructive idea in every state) and
//!   `danger-all` (the four of them; with `P5_LIVE=1` to point at and press);
//! - `P5_GROUND`: the menu's ground, 1 its own night sky, 2 glass, or the dialog's frame, 1 the shop's sign, 2 the
//!   moonrise, and round 2's: 3 hung from the moon, 4 over the heap, 5 the counter;
//! - `P5_DANGER`: destructive's idea, 1 to 4, or 0 for round 1's red board;
//! - `P5_STILL=1`: the focus comet stands still, as with Reduce Motion; `P5_RING=1`: round 1's focus;
//! - `P5_MENU` and `P5_DIALOG`: when each is open in `both`, as `0.6-3.2`;
//! - `P5_GLASS`: the menu's and the dialog's glass, as `darkness,blur,#tint,smoke`; `P5_TITLE`: the details title's colors;
//! - `P5_NOTEXT=1`: no words on the menu, the dialog and the buttons, to measure what's behind them;
//! - `P5_SKY`: seconds the sky is ahead in `states`, so its comets miss the words;
//! - `P5_DIR`: the buttons' direction, 1 board, 2 moon, 3 neon;
//! - `P5_FORCE`: states held for a still, as `add:hover,add-file:focus`;
//! - `P5_FOCUS`: a button that has the keyboard for a while, as `add-file:5.0-7.4`.

use rune::{Color, El, Family, FillRule, LineCap, Path, Shape, TextStyle, el, row, text};

use crate::common::*;
use crate::jose_shop::{foot_flag, jose_shop_sky};
use crate::motion::*;
use crate::noise::*;
use crate::paint::*;
use crate::shapes::*;
use crate::themes::{heading, list_font, progress, step_offset};

pub(crate) const W: f32 = 960.0;
pub(crate) const H: f32 = 600.0;
/// Today's row height.
pub(crate) const ROW: f32 = 28.0;
/// A button's face.
pub(crate) const FACE: f32 = 30.0;

pub(crate) type Pts = Vec<[f32; 2]>;

pub(crate) fn env(k: &str) -> String {
    std::env::var(k).unwrap_or_default()
}
pub(crate) fn dir() -> u8 {
    env("P5_DIR").parse().unwrap_or(1)
}
pub(crate) fn navy() -> Color {
    hex("#0b1f5c")
}
pub(crate) fn glass() -> Color {
    hex("#020a2c")
}
pub(crate) fn alarm() -> Color {
    hex("#ff5a6a")
}
pub(crate) fn comet_c() -> Color {
    hex("#8ff4ff")
}
pub(crate) fn at(e: El, x: f32, y: f32) -> El {
    e.pin(Some(x), Some(y), None, None)
}
pub(crate) fn width(t: &str, f: TextStyle) -> f32 {
    rune::text::measure(t, &[], f, None).0
}
pub(crate) fn face(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).family(Family::Named(jose_family()))
}
/// A pill with truly round ends.
pub(crate) fn pill(w: f32, h: f32) -> Pts {
    let r = h / 2.0;
    let end = |cx: f32, from: f32| {
        (0..=22).map(move |k| from + std::f32::consts::PI * k as f32 / 22.0).map(move |a| [cx + a.cos() * r, r + a.sin() * r])
    };
    let q = std::f32::consts::FRAC_PI_2;
    end(w - r, -q).chain(end(r, q)).collect()
}
pub(crate) fn closed(p: &Pts) -> Pts {
    p.iter().copied().chain(std::iter::once(p[0])).collect()
}

pub fn view(s: &S) -> El {
    match env("P5_VIEW").as_str() {
        "states" => states(s),
        "focus" => crate::jose_round2::focus_sheet(s),
        "danger" => crate::jose_round2::danger_sheet(s),
        "danger-all" => crate::jose_round2::danger_all(s),
        "bars" => bars(s),
        "list" => window(s, &every(), false),
        "few" => window(s, &five(), false),
        "menu" => window(s, &under_menu(), true).child(at(menu(s), 0.0, 0.0)),
        "title" => window(s, &under_menu(), true),
        "dialog" => window(s, &five(), true).child(at(dialog(s), 0.0, 0.0)),
        // A clip's window: the menu, then the dialog, each in its time.
        "both" => window(s, &five(), true).child(at(menu(s), 0.0, 0.0)).child(at(dialog(s), 0.0, 0.0)),
        _ => window(s, &five(), true),
    }
}

// ------------------------------------------------------------------ the window

pub(crate) fn t(name: &'static str, kind: Kind, status: &'static str, progress: f32, rest: [&'static str; 5]) -> Torrent {
    let [size, down, up, peers, eta] = rest;
    Torrent { name, progress, kind, status, size, down, up, peers, eta }
}

/// A torrent of the list, and whether its disk is short of space.
pub(crate) type Line = (Torrent, bool);

/// The app's demo torrents, sorted by name.
pub(crate) fn five() -> Vec<Line> {
    vec![
        (t("archlinux-2026.11.01-x86_64.iso", Kind::Paused, "Paused", 0.25, ["1.2 GiB", "–", "–", "0", "–"]), false),
        (t("Big Buck Bunny (2008)", Kind::Downloading, "Downloading", 0.5, ["1.7 GiB", "20.0 MiB/s", "–", "12", "43s"]), false),
        (t("debian-13.7.0-amd64-netinst.iso", Kind::Downloading, "Downloading", 0.72, ["756.0 MiB", "68.0 MiB/s", "–", "32", "3s"]), false),
        (t("Sintel (4K)", Kind::Fetching, "Fetching info", 0.0, ["–", "–", "–", "–", "–"]), false),
        (t("ubuntu-24.04.3-desktop-amd64.iso", Kind::Seeding, "Seeding", 1.0, ["6.0 GiB", "–", "1.5 MiB/s", "7", "–"]), false),
    ]
}

/// The same from Z to A, so that the menu lies over the selected row, a full bar, the Files strip and the moons at once.
pub(crate) fn under_menu() -> Vec<Line> {
    five().into_iter().rev().collect()
}

/// A row for every status, and one short of space.
pub(crate) fn every() -> Vec<Line> {
    let q = |size| [size, "–", "–", "0", "–"];
    vec![
        (t("debian-13.7.0-amd64-netinst.iso", Kind::Downloading, "Downloading", 0.72, ["756.0 MiB", "68.0 MiB/s", "–", "32", "3s"]), false),
        (t("Elephants Dream (2006)", Kind::Downloading, "Downloading", 0.31, ["820.0 MiB", "4.0 MiB/s", "–", "9", "2m"]), true),
        (t("Big Buck Bunny (2008)", Kind::Downloading, "Downloading", 0.5, ["1.7 GiB", "20.0 MiB/s", "–", "12", "43s"]), false),
        (t("ubuntu-24.04.3-desktop-amd64.iso", Kind::Seeding, "Seeding", 1.0, ["6.0 GiB", "–", "1.5 MiB/s", "7", "–"]), false),
        (t("Cosmos Laundromat (2015)", Kind::Done, "Done", 1.0, q("1.9 GiB")), false),
        (t("kali-linux-2026.3-installer.iso", Kind::Checking, "Checking", 0.61, q("4.1 GiB")), false),
        (t("fedora-workstation-43.iso", Kind::Moving, "Moving", 0.4, q("3.0 GiB")), false),
        (t("linuxmint-22.2-cinnamon.iso", Kind::WaitingToMove, "Waiting to move", 1.0, q("2.9 GiB")), false),
        (t("archlinux-2026.11.01-x86_64.iso", Kind::Paused, "Paused", 0.25, q("1.2 GiB")), false),
        (t("Sintel (4K)", Kind::Fetching, "Fetching info", 0.0, ["–", "–", "–", "–", "–"]), false),
        (t("tails-amd64-7.2.img", Kind::WaitingForDrive, "Waiting for drive", 0.0, q("1.5 GiB")), false),
        (t("freebsd-15.0-amd64-dvd1.iso", Kind::Unchecked, "Unchecked", 0.0, q("4.6 GiB")), false),
        (t("Tears of Steel (2012)", Kind::Error, "Error", 0.0, q("3.3 GiB")), false),
        (t("Spring (2019)", Kind::MissingFiles, "Missing files", 0.0, q("1.1 GiB")), false),
        (t("Charge (2022)", Kind::DestUnavailable, "Destination unavailable", 0.0, q("1.4 GiB")), false),
    ]
}

pub(crate) fn window(s: &S, lines: &[Line], details: bool) -> El {
    let sel = s.selected.unwrap_or(usize::MAX);
    let list_h = if details { 190.0 } else { 506.0 };
    let mut root = el().w(W).h(H).child(jose_shop_sky(s, W, H));
    // Only behind the rows: under the last one the heap of moons shines.
    let end = (34.0 + ROW * lines.len() as f32 + 4.0) / list_h;
    root = root.child(at(card(W - 20.0, list_h, if details { 0.8 } else { 0.5 }, end, list(s, lines, sel)), 10.0, 49.0));
    if details {
        root = root.child(at(card(W - 20.0, 304.0, 0.12, 1.1, pane(s)), 10.0, 251.0));
    }
    root = root.child(at(footer(s, W - 20.0), 10.0, 566.0));
    // Last, so that a pointed-at button's sheet passes over the list's edge.
    root.child(at(toolbar(s, "magnet:?xt=urn:btih:dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c", ""), 0.0, 5.0))
}

/// The toolbar: the link field, Add and Add file…, in the window's middle. `tag` keeps the
/// states of several toolbars in one picture apart.
pub(crate) fn toolbar(s: &S, link: &str, tag: &str) -> El {
    let empty = link.is_empty();
    let add = button(s, &format!("add{tag}"), "Add", Role::Primary, empty);
    let file = button(s, &format!("add-file{tag}"), "Add file…", Role::Secondary, false);
    let (aw, fw) = (button_w("Add"), button_w("Add file…"));
    let field_w = 460.0;
    let gap = 14.0;
    let x = ((W - field_w - aw - fw - 2.0 * gap) / 2.0).round();
    el().size(W, 42.0).child(at(link_field(field_w, link), x, 6.0)).child(at(add, x + field_w + gap, 5.0)).child(at(
        file,
        x + field_w + gap * 2.0 + aw,
        5.0,
    ))
}

/// The link field: the approved strip of torn cream tape, in today's height.
pub(crate) fn link_field(w: f32, link: &str) -> El {
    let h = 28.0;
    let tape = moved(&tape_strip(w - 8.0, h, 41), 2.0, 0.0);
    let sh = Shape::new().fill(moved(&tape, 2.0, 4.0), Color::BLACK.alpha(0.45)).fill(tape, hex("#fff6c8").alpha(0.95));
    let (words, ink) =
        if link.is_empty() { ("Paste a magnet link, .torrent URL or info hash", hex("#2b3f8c").alpha(0.85)) } else { (link, glass()) };
    el().size(w, h).child(layer(sh, w, h + 6.0)).rotate(-0.006).child(
        row()
            .pin(Some(16.0), Some(0.0), Some(18.0), Some(0.0))
            .items_center()
            .child(text(words.to_owned()).font(face(13.0, 600.0)).color(ink).truncate()),
    )
}

/// The approved see-through card with its lemon rim. Its smoke thickens from `from` to `end` (0 to
/// 1 down the card), where the heap of moons is behind text, and lets the sky through elsewhere.
pub(crate) fn card(w: f32, h: f32, from: f32, end: f32, content: El) -> El {
    let sheet = jagged(0.0, 0.0, w, h, 1.2, 40.0, 77);
    let ring = closed(&sheet);
    let glow = Shape::new().stroke(ring.clone(), 4.0, jose_shop_yellow_glow().alpha(0.7));
    let rim = Shape::new().stroke(ring, 1.4, jose_shop_pale());
    let mut g = Shape::new();
    let n = 24;
    for k in 0..n {
        let u = (k as f32 + 0.5) / n as f32;
        let top = 0.36 * (1.0 - u / 0.6).max(0.0);
        let low = if end <= from { 0.0 } else { 0.66 * ((u - from) / 0.3).clamp(0.0, 1.0) * (1.0 - (u - end) / 0.06).clamp(0.0, 1.0) };
        let (y0, y1) = (h * k as f32 / n as f32, h * (k + 1) as f32 / n as f32 + 0.5);
        let y0 = if k == 0 { -40.0 } else { y0 };
        let y1 = if k + 1 == n { h + 40.0 } else { y1 };
        g = g.fill(vec![[-40.0, y0], [w + 40.0, y0], [w + 40.0, y1], [-40.0, y1]], glass().alpha(top.max(low)));
    }
    let smoke = el().size(w, h).fill(glass().alpha(0.16)).clip_rounded(0.0).child(layer(g, w + 80.0, h).blur(10.0).pin(
        Some(-40.0),
        Some(0.0),
        None,
        None,
    ));
    let clip = el().pin(Some(-6.0), Some(0.0), Some(-6.0), Some(1.0)).clip_rounded(0.0).child(at(content, 6.0, 0.0));
    el().size(w, h).child(layer(glow, w, h).blur(5.0)).child(at(smoke, 0.0, 0.0)).child(clip).child(layer(rim, w, h)).rotate(-0.006)
}

/// A table's column titles on the approved lemon strip: (title, width, right-aligned).
pub(crate) fn titles(cols: &[(&str, f32, bool)], w: f32, left: f32) -> El {
    let strip = moved(&tape_strip(w - 12.0, 23.0, 5), 6.0, 0.0);
    let glow = layer(Shape::new().fill(inflate(&strip, 3.0), jose_shop_yellow_glow().alpha(0.3)), w, 23.0).blur(5.0);
    let mut r = row().size(w, 23.0).items_center().pl(left);
    for (k, &(name, cw, right)) in cols.iter().enumerate() {
        let mut c = row().w(cw);
        if right {
            c = c.justify_end();
        }
        r = r.child(c.child(heading(&name.to_uppercase(), 211 + k as u32 * 37)));
    }
    el().size(w, 23.0).child(glow).child(layer(Shape::new().fill(strip, jose_shop_yellow().alpha(0.94)), w, 23.0)).child(at(r, 0.0, 0.0))
}

/// Where a row's cells start, past the room a chosen row's swallowtail takes.
pub(crate) const LEFT: f32 = 16.0;
pub(crate) const TOGGLE: f32 = 28.0;

pub(crate) fn list(s: &S, lines: &[Line], sel: usize) -> El {
    let w = W - 20.0;
    let status = lines
        .iter()
        .map(|(t, warn)| width(&t.status.to_uppercase(), list_font(12.5, 800.0)) + if *warn { 24.0 } else { 0.0 })
        .fold(96.0, f32::max)
        .ceil()
        + 10.0;
    let prog = 86.0 + 18.0 + crate::themes::block().0;
    let fixed = prog + status + 76.0 + 90.0 + 86.0 + 52.0 + 46.0;
    // The steps and a row's move under the pointer happen in the room at the right.
    let name = w - LEFT - TOGGLE - fixed - 7.0 - 8.0 - 12.0;
    let cols = [
        ("Name", name, false),
        ("Progress", prog, false),
        ("Status", status, false),
        ("Size", 76.0, true),
        ("Down", 90.0, true),
        ("Up", 86.0, true),
        ("Peers", 52.0, true),
        ("ETA", 46.0, true),
    ];
    let mut out = el().size(w, 600.0).child(at(titles(&cols, w, LEFT + TOGGLE + 6.0), 0.0, 7.0));
    for (i, (t, warn)) in lines.iter().enumerate() {
        let r = torrent_row(s, i, t, *warn, i == sel, &cols, w);
        let r = interactive(r, format!("row-{i}"), move |s: &mut S| {
            s.selected = Some(i);
            s.selected_at = s.t;
        });
        out = out.child(at(r, 0.0, 34.0 + ROW * i as f32));
    }
    out
}

/// The approved selection flag, in today's row height: a swallowtail at the left, swaying edges.
pub(crate) fn flag(t: f32, w: f32, h: f32) -> Pts {
    let sway = |x: f32, k: f32| (t * 2.2 + x * 0.012 + k).sin() * 2.0;
    let bow = |x: f32| 1.2 - 2.6 * (1.0 - (2.0 * (x / w).clamp(0.0, 1.0) - 1.0).powi(2));
    let n = 14;
    let x = |k: usize| 4.0 + (w - 8.0) * k as f32 / n as f32;
    let mut pts: Pts = (0..=n).map(|k| [x(k), sway(x(k), 0.0) + bow(x(k))]).collect();
    pts.push([w + 1.0, h * 0.5]);
    pts.extend((0..=n).rev().map(|k| [x(k) - 4.0, h + sway(x(k), 1.3) + bow(x(k))]));
    pts.push([14.0, h * 0.5]);
    pts
}

pub(crate) fn torrent_row(s: &S, i: usize, t: &Torrent, warn: bool, selected: bool, cols: &[(&str, f32, bool)], w: f32) -> El {
    let key = format!("row-{i}");
    let (ha, sa, seed) = row_amounts(s, &key, matches!(look(s, &key, false), Look::Hover | Look::Press), selected, i as u32 + 5);
    let shown = sa > 0.5;
    let k = sa.min(1.0) + (1.0 - sa.min(1.0)) * 0.25 * ha.min(1.0);
    let (mut bg, mut glow) = (Shape::new(), Shape::new());
    if k > 0.003 {
        let f = flag(s.t, w, ROW);
        glow = glow.fill(inflate(&f, 2.0), jose_shop_yellow_glow().alpha(0.32 * k));
        let sliver: Pts = living(w * 0.36, ROW - 5.0, 3.0, s.t, seed).into_iter().map(|p| [w * 0.6 + p[0], p[1] + 2.5]).collect();
        bg = bg.fill(sliver, hex("#fffcc4").alpha(0.6 * sa.min(1.0))).fill(f, jose_shop_yellow().alpha(0.94 * k));
    }
    if sa < 0.999 {
        bg = bg.line([12.0, ROW - 0.5], [w - 12.0, ROW - 0.5], 1.0, LineCap::Butt, jose_shop_pale().alpha(0.16));
    }
    let (ink, quiet) = if shown { (black(), black()) } else { (paper(), hex("#f3eeb6")) };
    // The bar and its number read the selection from the sketch's state, by one of its own names.
    let mut own = s.clone();
    own.select_all = Some(shown);
    let bar_t = Torrent { name: TORRENTS[0].name, ..*t };
    let mut r = row().h(ROW).items_center().child(row().w(TOGGLE).child(toggle(t, ink)));
    for &(name, cw, right) in cols {
        let cell = match name {
            "Name" => text(t.name).font(list_font(14.0, 800.0)).color(ink).truncate().w(cw - 14.0),
            "Progress" => progress(&own, &bar_t, cw - 12.0),
            "Status" => {
                let c = match (warn, shown) {
                    (true, true) => navy(),
                    (true, false) => jose_shop_yellow(),
                    _ if t.kind.error_tone() => {
                        if shown {
                            hex("#a3001a")
                        } else {
                            alarm()
                        }
                    }
                    _ => ink,
                };
                let word = text(t.status.to_uppercase()).font(list_font(12.5, 800.0)).color(c);
                let r = row().items_center().gap(5.0).child(word);
                if warn { r.child(short_of_space(shown)) } else { r }
            }
            "Down" if t.down != "–" => plate(s, t.down, true),
            "Up" if t.up != "–" => plate(s, t.up, false),
            _ => {
                let v = match name {
                    "Size" => t.size,
                    "Down" => t.down,
                    "Up" => t.up,
                    "Peers" => t.peers,
                    _ => t.eta,
                };
                text(v).font(figures(13.0)).color(quiet)
            }
        };
        let mut c = row().w(cw).items_center();
        if right {
            c = c.justify_end();
        }
        r = r.child(c.child(cell));
    }
    let nudge = 8.0 * ha.min(1.0).max(sa.min(1.0));
    el().size(w, ROW)
        .child(layer(glow, w, ROW).blur(6.0))
        .child(layer(bg, w, ROW))
        .child(at(r, LEFT + step_offset(i), 0.0).offset(nudge, 0.0).offset_motion(kick()))
}

/// ▶ for what's paused, ❚❚ for the rest: stand-ins until the icons' own round.
pub(crate) fn toggle(t: &Torrent, ink: Color) -> El {
    let sh = if t.kind == Kind::Paused {
        Shape::new().fill(round_poly(&[[2.0, 0.5], [12.5, 6.5], [2.0, 12.5]], 2.2), ink)
    } else {
        let bar = |x: f32| moved(&rounded(3.6, 12.0, 1.6), x, 0.5);
        Shape::new().fill(bar(1.5), ink).fill(bar(7.6), ink)
    };
    el().size(13.0, 13.0).child(layer(sh, 13.0, 13.0))
}

/// The approved sign of a disk short of space: a rounded lemon triangle, navy on the flag.
pub(crate) fn short_of_space(sel: bool) -> El {
    let (w, h) = (17.0, 15.0);
    let tri = round_poly(&[[w / 2.0, 0.5], [w - 0.5, h - 0.5], [0.5, h - 0.5]], 2.2);
    let (c, ink) = if sel { (navy(), jose_shop_yellow()) } else { (jose_shop_yellow(), navy()) };
    let mark = Shape::new().line([w / 2.0, 5.0], [w / 2.0, 9.2], 1.9, LineCap::Round, ink).fill(circle(w / 2.0, 11.9, 1.15), ink);
    el().size(w, h).child(layer(Shape::new().fill(tri, c), w, h)).child(layer(mark, w, h))
}

/// A speed on the shop's counter plate, as wide as its figure.
pub(crate) fn plate(s: &S, v: &str, down: bool) -> El {
    let c = if down { hex("#7fe7ff") } else { hex("#fff3c4") };
    let f = figures(13.5).italic();
    let (pw, ph) = (width(v, f).ceil() + 15.0, 21.0);
    let corners = moved(&living(pw - 6.0, ph - 4.0, 1.3, s.t, key_seed(v)), 3.0, 2.0);
    let sh = Shape::new().fill(corners, hex("#05081a").alpha(0.86)).line([7.0, ph - 4.4], [pw - 7.0, ph - 4.4], 1.2, LineCap::Butt, c);
    el().size(pw, ph).center().mr(-5.0).child(layer(sh, pw, ph)).child(text(v.to_owned()).font(f).color(c).mb(2.0))
}

/// The status bar: the approved cream flag and its moon, with today's words.
pub(crate) fn footer(s: &S, w: f32) -> El {
    let (h, f) = (26.0, face(13.5, 700.0));
    let mut m = Shape::new().fill(circle(9.0, 9.0, 7.4), navy());
    m = m.fill_path(&moon_phase(9.0, 9.0, 5.9, 1.0), jose_shop_yellow());
    let band: Pts = foot_flag(s, w - 6.0, h).into_iter().map(|p| [p[0] + 3.0, p[1] + 1.0]).collect();
    let glow = Shape::new().fill(inflate(&band, 2.0), hex("#fff6c8").alpha(0.25));
    let words = |t: &str| text(t.to_owned()).font(f).color(navy());
    el().size(w, h)
        .backdrop_blur(6.0)
        .child(layer(glow, w, h + 6.0).blur(5.0))
        .child(layer(Shape::new().fill(band, hex("#fff6c8").alpha(0.86)), w, h + 6.0))
        .child(
            row()
                .pin(Some(24.0), Some(0.0), Some(22.0), Some(2.0))
                .items_center()
                .gap(7.0)
                .child(el().size(18.0, 18.0).child(layer(m, 18.0, 18.0)))
                .child(words("Connected"))
                .child(el().grow(1.0))
                .child(words("↓ 88.0 MiB/s · ↑ 1.5 MiB/s")),
        )
}

// ------------------------------------------------------------------ the details pane

/// A file: its name, progress, size and priority.
pub(crate) const FILES: [(&str, f32, &str, &str); 8] = [
    ("Big Buck Bunny (2008) 1080p.mkv", 0.63, "1.4 GiB", "Normal"),
    ("Big Buck Bunny (2008) 2160p.mkv", 0.0, "4.1 GiB", "Off"),
    ("Making of/Interview with the director.mp4", 0.0, "312.0 MiB", "Normal"),
    ("Making of/Storyboards.pdf", 0.0, "38.0 MiB", "High"),
    ("Subtitles/Deutsch.srt", 1.0, "51.0 KiB", "Normal"),
    ("Subtitles/English.srt", 1.0, "48.0 KiB", "Normal"),
    ("Subtitles/Français.srt", 1.0, "50.0 KiB", "Normal"),
    ("Subtitles/Italiano.srt", 1.0, "49.0 KiB", "Normal"),
];

/// The details title's paper and the sheet under it; `P5_TITLE` tries others, as `#ffec1f,#ffc21a`.
pub(crate) fn title_colors() -> [Color; 2] {
    let v = env("P5_TITLE");
    v.split_once(',').map_or([hex("#ffdf1d"), hex("#fffbe0")], |(a, b)| [hex(a), hex(b)])
}

pub(crate) fn pane(s: &S) -> El {
    let w = W - 20.0;
    let name = "Big Buck Bunny (2008)";
    let f = face(17.5, 700.0);
    let tw = width(name, f).ceil() + 34.0;
    // The title bar: the shop's pale paper, its orange sheet showing under it.
    let paper_sheet = vec![[2.0, 3.0], [tw + 4.0, 0.0], [tw - 1.0, 29.0], [5.0, 31.0]];
    let under = vec![[-1.0, 8.0], [tw + 10.0, 5.0], [tw + 5.0, 33.0], [9.0, 34.5]];
    let sh = Shape::new()
        .fill(moved(&paper_sheet, 3.0, 5.0), Color::BLACK.alpha(0.35))
        .fill(under, title_colors()[1])
        .fill(paper_sheet, title_colors()[0]);
    let title = el()
        .size(tw + 12.0, 36.0)
        .child(layer(sh, tw + 12.0, 40.0))
        .child(at(row().h(31.0).items_center().child(text(name).font(f).color(black())), 17.0, 0.0))
        .rotate(-0.008);
    let sizes = text("1.7 GiB · 4.1 GiB Off").font(figures(14.0)).color(paper());
    let info = env("P5_TAB") == "info" || s.scrolling;
    let mut out = el()
        .size(w, 400.0)
        .child(at(title, 12.0, 9.0))
        .child(row().h(31.0).items_center().pin(None, Some(9.0), Some(22.0), None).child(sizes))
        .child(at(text("/Users/me/Downloads/Big Buck Bunny (2008)").font(face(12.5, 500.0)).color(hex("#f3eeb6")), 22.0, 50.0))
        .child(at(tabs(s, info, w - 40.0), 20.0, 72.0));
    if info {
        for (i, (k, v)) in [("Uploaded", "960.0 MiB"), ("Ratio", "0.54"), ("Added", "Today, 14:02")].iter().enumerate() {
            let y = 116.0 + 24.0 * i as f32;
            out = out.child(at(text(*k).font(face(13.0, 500.0)).color(hex("#f3eeb6")), 22.0, y)).child(at(
                text(*v).font(face(13.0, 600.0)).color(paper()),
                118.0,
                y,
            ));
        }
        return out;
    }
    let prog = 86.0 + 18.0 + crate::themes::block().0;
    let cols =
        [("File", w - LEFT - prog - 80.0 - 92.0 - 26.0, false), ("Progress", prog, false), ("Size", 80.0, true), ("Priority", 92.0, true)];
    out = out.child(at(titles(&cols, w, LEFT + 6.0), 0.0, 106.0));
    let mut own = s.clone();
    own.select_all = Some(false);
    for (i, &(name, p, size, prio)) in FILES.iter().enumerate() {
        let y = 133.0 + ROW * i as f32;
        // The approved fade over a scrolling list's last 30 points.
        let a = ((304.0 - 4.0 - y - ROW * 0.5) / 30.0).clamp(0.0, 1.0);
        if a <= 0.0 {
            continue;
        }
        let off = prio == "Off";
        let ink = if off { hex("#a2a6b4") } else { paper() };
        let kind = if p >= 1.0 { Kind::Done } else { Kind::Downloading };
        let bar = Torrent { name: TORRENTS[0].name, progress: p, kind, ..TORRENTS[0] };
        let cell = |t: &str, f: TextStyle| text(t.to_owned()).font(f).color(ink);
        let r = row()
            .h(ROW)
            .items_center()
            .child(row().w(cols[0].1).child(cell(name, face(13.5, 600.0))))
            .child(row().w(prog).child(progress(&own, &bar, prog - 12.0).opacity(if off { 0.45 } else { 1.0 })))
            .child(row().w(80.0).justify_end().child(cell(size, figures(13.0))))
            .child(row().w(92.0).justify_end().child(cell(prio, face(13.0, 600.0))));
        let line = Shape::new().line([12.0, ROW - 0.5], [w - 12.0, ROW - 0.5], 1.0, LineCap::Butt, jose_shop_pale().alpha(0.13));
        let e = el().size(w, ROW).child(layer(line, w, ROW)).child(at(r, LEFT + step_offset(i + 3), 0.0));
        out = out.child(at(e.opacity(a), 0.0, y));
    }
    out
}

/// The tabs, the second of the two he likes: a glowing lemon line with a star at its end, sliding
/// to the chosen tab, the star turning as it goes.
pub(crate) fn tabs(s: &S, info: bool, w: f32) -> El {
    let f = face(14.0, 700.0);
    let (a, b) = (width("Files", f), width("Info", f));
    let (x0, x1) = (4.0, 4.0 + a + 26.0);
    let k = amount(s, "tab", info as u8 as f32, 15.0, 0.72);
    let (lx, lw) = (x0 + (x1 - x0) * k, a + (b - a) * k);
    // Mid-slide the line stretches, as a comet does.
    let pull = (k * (1.0 - k)).max(0.0) * 26.0;
    let (l, r) = (lx - 3.0 - pull * 0.4, lx + lw + 5.0 + pull * 0.4);
    let y = 23.0;
    let glow = Shape::new().line([l, y], [r, y], 7.0, LineCap::Round, jose_shop_yellow_glow().alpha(0.65));
    let sh = Shape::new()
        .line([0.0, y + 2.0], [w, y + 2.0], 1.0, LineCap::Butt, jose_shop_pale().alpha(0.22))
        .line([l, y], [r, y], 3.0, LineCap::Round, jose_shop_yellow())
        .fill(star_soft(r, y, 6.0, k * std::f32::consts::TAU), hex("#fffcc4"));
    let tab = |key: &str, word: &str, x: f32, on: f32| {
        let e = el().size(width(word, f) + 8.0, 20.0).child(at(
            text(word.to_owned()).font(f).color(paper().mix(jose_shop_yellow(), on)),
            0.0,
            1.0,
        ));
        let to = key == "tab-info";
        at(interactive(e, key.to_owned(), move |s: &mut S| s.scrolling = to), x, 0.0)
    };
    el().size(w, 28.0)
        .child(layer(glow, w, 30.0).blur(3.5))
        .child(layer(sh, w, 30.0))
        .child(tab("tab-files", "Files", x0, 1.0 - k.clamp(0.0, 1.0)))
        .child(tab("tab-info", "Info", x1, k.clamp(0.0, 1.0)))
}

// ------------------------------------------------------------------ the buttons

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    Primary,
    Secondary,
    Destructive,
}

/// One number easing toward `goal` on a spring, by key.
pub(crate) fn amount(s: &S, key: &str, goal: f32, w: f32, z: f32) -> f32 {
    thread_local! {
        static STATE: std::cell::RefCell<std::collections::HashMap<String, [f32; 3]>> = Default::default();
    }
    STATE.with(|st| {
        let mut st = st.borrow_mut();
        let x = st.entry(key.to_owned()).or_insert([goal, 0.0, s.t]);
        let mut left = (s.t - x[2]).clamp(0.0, 1.0);
        x[2] = s.t;
        while left > 0.0 {
            let dt = left.min(1.0 / 240.0);
            left -= dt;
            x[1] += (w * w * (goal - x[0]) - 2.0 * z * w * x[1]) * dt;
            x[0] += x[1] * dt;
        }
        x[0]
    })
}

/// The state `P5_FORCE` holds `key` in, if any.
pub(crate) fn forced(key: &str) -> Option<String> {
    env("P5_FORCE").split(',').find_map(|p| p.split_once(':').filter(|(k, _)| *k == key).map(|(_, v)| v.to_owned()))
}

pub(crate) fn look(s: &S, key: &str, off: bool) -> Look {
    match forced(key).as_deref() {
        Some(f) if f.contains("hover") => Look::Hover,
        Some(f) if f.contains("press") => Look::Press,
        Some("off") => Look::Disabled,
        Some(_) => Look::Idle,
        None => s.look(key, off),
    }
}

pub(crate) fn focused(s: &S, key: &str) -> bool {
    if forced(key).is_some_and(|f| f.contains("focus")) {
        return true;
    }
    env("P5_FOCUS").split(',').any(|e| {
        let Some((k, span)) = e.split_once(':') else { return false };
        let Some((a, b)) = span.split_once('-') else { return false };
        k == key && s.t >= a.parse().unwrap_or(0.0) && s.t < b.parse().unwrap_or(0.0)
    })
}

thread_local! {
    /// The buttons that ask "Sure?" now: pressed once, not twice.
    static ASKING: std::cell::RefCell<std::collections::HashSet<String>> = Default::default();
}
pub(crate) fn asking(key: &str) -> bool {
    forced(key).is_some_and(|f| f.contains("ask")) || ASKING.with(|a| a.borrow().contains(key))
}

pub(crate) fn label_font() -> TextStyle {
    face(15.0, 600.0)
}
pub(crate) fn neon_font() -> TextStyle {
    face(15.5, 600.0).tracking(0.6)
}
pub(crate) fn button_w(label: &str) -> f32 {
    let f = if dir() == 3 { neon_font() } else { label_font() };
    (width(label, f) + 34.0).ceil()
}

/// What a direction draws a button from: its size, its role, its seed and its amounts.
pub(crate) struct B<'a> {
    pub label: &'a str,
    /// On a dialog, whose ground is as dark as a secondary board's glass: that glass is lighter there.
    pub dialog: bool,
    pub role: Role,
    pub w: f32,
    pub seed: u32,
    pub hov: f32,
    pub prs: f32,
    pub dis: f32,
    pub foc: f32,
    /// Destructive's idea, 1 to 4 (`jose_round2`); 0 is round 1's red board.
    pub idea: u8,
    /// It asks "Sure?", 0 to 1.
    pub ask: f32,
    /// The comet stands still: Reduce Motion.
    pub still: bool,
    /// Round 1's focus, a ring round the button.
    pub ring: bool,
}

/// The idea destructive buttons are drawn in: `P5_DANGER`, or the recommended one.
pub(crate) fn idea() -> u8 {
    env("P5_DANGER").parse().unwrap_or(3)
}

pub(crate) fn button(s: &S, key: &str, label: &str, role: Role, off: bool) -> El {
    button_in(s, key, label, role, off, idea())
}

/// How wide a button is; a destructive one has the room its idea and its "Sure?" need.
pub(crate) fn wide(label: &str, role: Role, idea: u8) -> f32 {
    button_w(label) + if role == Role::Destructive { crate::jose_round2::room(idea) } else { 0.0 }
}

pub(crate) fn button_in(s: &S, key: &str, label: &str, role: Role, off: bool, idea: u8) -> El {
    let off = off || forced(key).as_deref() == Some("off");
    let [hov, prs, dis] = button_amounts(s, key, look(s, key, off));
    let foc = amount(s, &format!("focus-{key}"), focused(s, key) as u8 as f32, 18.0, 0.8).max(0.0);
    let ask = asking(key);
    let name = key.trim_end_matches(|c: char| c.is_ascii_digit() || c == '#');
    let b = B {
        label: if ask { "Sure?" } else { label },
        dialog: key.starts_with("d-"),
        role,
        w: wide(label, role, idea),
        seed: key_seed(name),
        hov: hov.clamp(0.0, 1.1),
        prs: prs.clamp(0.0, 1.0),
        dis: dis.clamp(0.0, 1.0),
        foc,
        idea,
        ask: amount(s, &format!("ask-{key}"), ask as u8 as f32, 20.0, 0.6).clamp(0.0, 1.15),
        still: env("P5_STILL") == "1",
        ring: env("P5_RING") == "1",
    };
    let e = match dir() {
        2 => moon(s, &b),
        3 => neon(s, &b),
        _ => board(s, &b),
    };
    if off {
        return e.key(key.to_owned());
    }
    // One that's first in its row (`x…`) asks on the first press, and is back at rest on the second.
    let (asks, name) = (key.starts_with("x"), key.to_owned());
    interactive(e, key.to_owned(), move |_| {
        if asks {
            ASKING.with(|a| {
                let mut a = a.borrow_mut();
                if !a.remove(&name) {
                    a.insert(name.clone());
                }
            });
        }
    })
}

/// `p`'s outline as points `step` apart, from its first point round.
pub(crate) fn walk(p: &Pts, step: f32) -> Pts {
    let ring = closed(p);
    let len: f32 = ring.windows(2).map(|q| (q[1][0] - q[0][0]).hypot(q[1][1] - q[0][1])).sum();
    let n = (len / step).round().max(4.0) as usize;
    let mut out = Vec::with_capacity(n);
    let (mut i, mut gone) = (0, 0.0);
    for k in 0..n {
        let d = len * k as f32 / n as f32;
        loop {
            let l = (ring[i + 1][0] - ring[i][0]).hypot(ring[i + 1][1] - ring[i][1]);
            if gone + l >= d || i + 2 >= ring.len() {
                let u = if l > 0.0 { ((d - gone) / l).clamp(0.0, 1.0) } else { 0.0 };
                out.push([ring[i][0] + (ring[i + 1][0] - ring[i][0]) * u, ring[i][1] + (ring[i + 1][1] - ring[i][1]) * u]);
                break;
            }
            gone += l;
            i += 1;
        }
    }
    out
}

/// [`rounded`], as the buttons' frames are.
pub(crate) fn dense(w: f32, h: f32, r: f32) -> Pts {
    rounded(w, h, r)
}

/// A rim `width` thick along `p`, in convex pieces that meet along the corners.
pub(crate) fn rim(p: &Pts, width: f32) -> Vec<Pts> {
    let (out, inn) = (inflate(p, width / 2.0), inflate(p, -width / 2.0));
    let n = p.len();
    let past = |a: [f32; 2], b: [f32; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dy).max(1e-3);
        [b[0] + dx / l * 0.25, b[1] + dy / l * 0.25]
    };
    (0..n).map(|i| (i, (i + 1) % n)).map(|(i, j)| vec![out[i], past(out[i], out[j]), past(inn[i], inn[j]), inn[i]]).collect()
}

pub(crate) fn sparkle(sh: Shape, x: f32, y: f32, l: f32, c: Color) -> Shape {
    let t = l * 0.2;
    sh.fill(vec![[x - l, y], [x, y - t], [x + l, y], [x, y + t]], c).fill(vec![[x, y - l], [x + t, y], [x, y + l], [x - t, y]], c)
}

/// 1, the shop's board, as approved: a cream rim round navy glass (a secondary one its glass
/// alone), a lemon sheet with wandering corners coming in under the pointer, the rim black where
/// the sheet is behind it. New: the keyboard's comet, and a destructive one.
pub(crate) fn board(s: &S, b: &B) -> El {
    if b.role == Role::Destructive && b.idea > 0 {
        return crate::jose_round2::danger(s, b);
    }
    let (w, h) = (b.w, FACE);
    let e = b.hov;
    let k = e.min(1.0);
    let danger = b.role == Role::Destructive;
    let cream = paper();
    let (sheet_c, rim_c) = if danger { (alarm(), alarm()) } else { (jose_shop_yellow(), cream) };
    let frame = moved(&rounded(w - 4.0, h - 4.0, 2.5), 2.0, 2.0);
    let mut sh = Shape::new();
    sh = sh.fill(
        frame.clone(),
        if danger {
            hex("#5c0a22").alpha(0.8 * (1.0 - k))
        } else if b.dialog {
            hex("#1d3f96").alpha(0.8 * (1.0 - k))
        } else {
            glass().alpha(0.58 * (1.0 - k))
        },
    );
    let time = s.t * 1.95 + noise(b.seed) * 5.0;
    // The approved lean, less on a wide button so its sheet stays inside today's lower toolbar.
    let lean = (17.0 / w).min(0.2) * if noise(b.seed ^ 0x51) < 0.5 { 1.0 } else { -1.0 };
    let wander = |k: u32| {
        let (sp, ph) = (1.1 + 1.4 * noise(b.seed + k), noise(b.seed + k + 9) * 6.0);
        [(time * sp + ph).sin() * 3.3, (time * sp * 0.8 + ph * 1.7).cos() * 2.3]
    };
    let drift = [
        (time * 0.9).sin() * 1.6 + (time * 2.3 + 1.0).sin() * 1.2 + (time * 3.7 + 2.0).sin() * 0.6,
        (time * 1.3).cos() + (time * 2.9 + 0.5).sin() * 0.8 + (time * 4.1 + 1.5).sin() * 0.4,
    ];
    let bw = w * 0.92;
    let x0 = (w - bw) / 2.0;
    let base = turned(&[[x0, 0.0], [x0 + bw, 0.0], [x0 + bw, h], [x0, h]], lean, w / 2.0, h / 2.0);
    let sheet: Pts = base
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let o = wander(i as u32);
            [p[0] + drift[0] + o[0] * e, p[1] + drift[1] + o[1] * e]
        })
        .collect();
    let sheet = round_poly(&sheet, 2.5);
    if k > 0.003 {
        sh = sh.fill(sheet.clone(), sheet_c.alpha(k));
        if danger {
            // Warning tape where the sheet sticks out; plain red behind the word.
            let mut x = -h;
            while x < w + h {
                let r = clip_convex(&vec![[x + 6.0, -14.0], [x + 11.0, -14.0], [x - 8.0, h + 14.0], [x - 13.0, h + 14.0]], &sheet);
                if r.len() >= 3 {
                    sh = sh.fill(r, glass().alpha(0.85 * k));
                }
                x += 10.0;
            }
            let plain = clip_convex(&frame, &sheet);
            if plain.len() >= 3 {
                sh = sh.fill(plain, sheet_c.alpha(k));
            }
        }
    }
    // The keyboard's comet takes the rim's place, so the cream of it goes.
    let gone = if b.ring { 0.0 } else { b.foc.min(1.0) };
    let rim_a = if b.role == Role::Secondary { k } else { 1.0 } * (1.0 - gone);
    for q in rim(&frame, 3.0) {
        sh = sh.fill(q.clone(), rim_c.mix(cream, if danger { k } else { 0.0 }).alpha(rim_a));
        // A little over the cream, so none of it shows between the pieces.
        let inside = clip_convex(&inflate(&q, 0.3), &sheet);
        if inside.len() >= 3 && k > 0.003 {
            sh = sh.fill(inside, black().alpha(k));
        }
    }
    // The keyboard: a comet of the shop's sky flies round the board, its tail nearly closing the ring.
    let (mut tail, mut soft) = (Shape::new(), Shape::new());
    if b.foc > 0.01 && !b.ring {
        // On the rim's own line; a secondary at rest has none, so along its plate's edge, inside it.
        let edge = if b.role == Role::Secondary { 1.5 * (1.0 - k) } else { 0.0 };
        let track = inflate(&dense(w - 4.0, h - 4.0, 2.5), -edge);
        (soft, tail) = crate::jose_round2::comet_ring(&moved(&track, 2.0, 2.0), s.t, b.foc, k, b.still);
    } else if b.foc > 0.01 {
        let out = 5.0;
        let track = walk(&moved(&round_poly(&rounded(w + 2.0 * out, h + 2.0 * out, 8.0), 1.0), -out, -out), 3.0);
        let n = track.len();
        let head = ((s.t * 0.55 + 0.12).fract() * n as f32) as usize;
        let long = (n as f32 * 0.9 * b.foc.min(1.0)) as usize;
        for j in 0..long {
            let u = 1.0 - j as f32 / long as f32;
            let (p, q) = (track[(head + 2 * n - j) % n], track[(head + 2 * n - j - 1) % n]);
            let c = comet_c().alpha((0.45 + 0.55 * u) * b.foc.min(1.0));
            tail = tail.line(p, q, 1.3 + 2.1 * u * u, LineCap::Butt, c);
            soft = soft.line(p, q, 3.0 + 4.0 * u * u, LineCap::Round, comet_c().alpha(0.7 * u));
        }
        let [x, y] = track[head % n];
        soft = soft.fill(circle(x, y, 7.0), hex("#ffffff").alpha(0.8 * b.foc.min(1.0)));
        tail = sparkle(tail, x, y, 8.0 * b.foc, hex("#ffffff"));
    }
    let ink = cream.mix(black(), k);
    let word = text(b.label.replace('…', "...")).font(label_font()).color(self::ink(ink));
    let sway = (s.t * 1.3 + noise(b.seed) * 6.0).sin() * 0.008;
    let (hs, hl) = (1.0 + 0.06 * e, -1.0 * e);
    let (scale, lift) = (hs + (0.94 - hs) * b.prs, hl + (1.5 - hl) * b.prs);
    let side = if noise(b.seed) < 0.5 { 1.0 } else { -1.0 };
    let turn = side * (1.6 / w).min(0.025) + sway;
    el().size(w, h)
        .center()
        .child(layer(soft, w, h).blur(4.0))
        .child(layer(sh, w, h))
        .child(word)
        .child(layer(tail, w, h))
        .offset(0.0, lift)
        .scale(scale)
        .rotate(turn)
        .opacity(1.0 - 0.55 * b.dis)
        .instant_changes()
}

/// `label` once per ink, each cut to its span of the button, so a change of color sweeps across
/// it instead of fading.
pub(crate) fn swept(b: &B, f: TextStyle, spans: &[(f32, f32, Color)]) -> El {
    let mut e = el().size(b.w, FACE);
    for &(x0, x1, c) in spans {
        let (x0, x1) = (x0.clamp(0.0, b.w), x1.clamp(0.0, b.w));
        let word = el().size(b.w, FACE).center().child(text(b.label.replace('…', "...")).font(f).color(c));
        e = e.child(at(el().size((x1 - x0).max(0.0), FACE).clip_rounded(0.0).child(at(word, -x0, 0.0)), x0, 0.0));
    }
    e
}

/// 2, the moon: a button is a moon at some phase. A secondary one shows a thin crescent and waxes
/// to full under the pointer, a primary one is full already and shines, a press is an eclipse, and
/// one that's off is new. Destructive is a blood moon.
pub(crate) fn moon(s: &S, b: &B) -> El {
    let (w, h) = (b.w, FACE);
    let r = h / 2.0;
    let danger = b.role == Role::Destructive;
    let (lit, deep, halo) =
        if danger { (alarm(), hex("#c22443"), alarm()) } else { (jose_shop_yellow(), hex("#ffc93a"), jose_shop_yellow_glow()) };
    let full = if b.role == Role::Primary { 1.0 - b.dis } else { b.hov.min(1.0) };
    let sliver = (if danger { 13.0 } else { 9.0 }) * (1.0 - b.dis);
    // The lit part in slices: at each height, from the limb to the terminator.
    let bulge = |y: f32| (1.0 - ((y - r) / r).powi(2)).max(0.0).sqrt();
    let limb = |y: f32| r - r * bulge(y);
    let edge = |y: f32| {
        let (x0, x1) = (limb(y), w - limb(y));
        x0 + sliver * bulge(y) + (x1 - x0 - sliver * bulge(y)) * full
    };
    let n = 30;
    let slices = |x0: &dyn Fn(f32) -> f32, x1: &dyn Fn(f32) -> f32| -> Vec<Pts> {
        (0..n)
            .filter_map(|k| {
                let (y0, y1) = (h * k as f32 / n as f32, (h * (k + 1) as f32 / n as f32 + 0.7).min(h));
                let q = vec![[x0(y0), y0], [x1(y0), y0], [x1(y1), y1], [x0(y1), y1]];
                (q[1][0] - q[0][0] > 0.02 || q[2][0] - q[3][0] > 0.02).then_some(q)
            })
            .collect()
    };
    let disc = pill(w, h);
    let mut sh = Shape::new().fill(disc.clone(), glass().alpha(0.72 - 0.3 * b.dis));
    for q in slices(&limb, &edge) {
        sh = sh.fill(q, lit);
    }
    // Craters, a shade deeper, away from the word.
    let crater = full * (1.0 - b.prs);
    for (x, y, cr) in [(9.0, 19.5, 3.6), (14.5, 7.5, 2.1), (w - 8.5, 10.0, 3.0), (w - 13.5, 22.5, 2.0)] {
        if crater > 0.6 {
            sh = sh.fill(circle(x, y, cr), deep.alpha((crater - 0.6) / 0.4 * 0.75));
        }
    }
    // The eclipse: a dark disc crossing, its edge burning.
    let shade = |y: f32| limb(y) + (w - 2.0 * limb(y)) * b.prs;
    if b.prs > 0.003 {
        for q in slices(&limb, &shade) {
            sh = sh.fill(q, glass());
        }
    }
    let rim_w = 1.5 + 1.6 * b.prs;
    sh = sh.stroke(closed(&disc), rim_w, lit.mix(hex("#fffef0"), 0.6 * b.prs).alpha(1.0 - 0.5 * b.dis));
    let mut glow = Shape::new();
    let shine = (0.2 + 0.5 * b.hov.min(1.0) + if b.role == Role::Primary { 0.25 } else { 0.0 } + 0.3 * b.prs) * (1.0 - b.dis);
    glow = glow.fill(moved(&pill(w + 6.0, h + 6.0), -3.0, -3.0), halo.alpha(shine.min(1.0)));
    // Stars thrown out as it lights.
    let mut stars = Shape::new();
    let out = b.hov * (1.0 - b.prs);
    if out > 0.02 {
        for (k, (x, y, sr)) in
            [(4.0, -3.0, 4.2), (w * 0.3, -5.5, 2.6), (w - 7.0, h + 2.5, 4.6), (w - 1.0, 1.0, 2.8), (w * 0.62, h + 5.0, 2.4)]
                .iter()
                .enumerate()
        {
            let (cx, cy) = (w / 2.0, h / 2.0);
            let p = [cx + (x - cx) * (0.7 + 0.3 * out), cy + (y - cy) * (0.4 + 0.6 * out)];
            let star = star_soft(p[0], p[1], sr * out, s.t * (0.7 - 0.3 * k as f32));
            stars = stars.fill(inflate(&star, 1.3), glass()).fill(star, lit.mix(hex("#fffef0"), 0.45));
        }
    }
    // The keyboard: the ring a moon has on a cold night, a star riding it.
    let (mut ring, mut ring_glow) = (Shape::new(), Shape::new());
    if b.foc > 0.01 {
        let (a, gap) = (b.foc.min(1.0), 5.0 * b.foc);
        let track = moved(&pill(w + 2.0 * gap, h + 2.0 * gap), -gap, -gap);
        ring = ring.stroke(closed(&track), 1.8, hex("#ffffff").alpha(a));
        ring_glow = ring_glow.stroke(closed(&track), 5.0, comet_c().alpha(0.9 * a));
        let pts = walk(&track, 1.0);
        let [x, y] = pts[((s.t * 0.3 + 0.86).fract() * pts.len() as f32) as usize % pts.len()];
        let star = star_soft(x, y, 6.5 * a, s.t * 1.2);
        ring = ring.fill(inflate(&star, 1.6), glass()).fill(star, hex("#ffffff"));
    }
    let dark = if danger { hex("#22000a") } else { black() };
    let pale = if danger { hex("#ffc2c8") } else { paper() }.alpha(1.0 - 0.5 * b.dis);
    let (cut, terminator) = (w * b.prs, edge(r));
    let word = swept(
        b,
        label_font(),
        &[(0.0, cut, lit.mix(hex("#ffffff"), 0.3)), (cut, terminator.max(cut), dark), (terminator.max(cut), w, pale)],
    );
    let hs = 1.0 + 0.05 * b.hov;
    el().size(w, h)
        .child(layer(glow, w, h).blur(6.0))
        .child(layer(ring_glow, w, h).blur(3.5))
        .child(layer(sh, w, h))
        .child(at(word, 0.0, 0.0))
        .child(layer(stars, w, h))
        .child(layer(ring, w, h))
        .scale(hs + (0.95 - hs) * b.prs)
        .instant_changes()
}

/// 3, the neon sign: the shop's glowing titles on its near-black counter plates. A secondary one
/// is its word over a lit line, a primary one has the tube all round. The pointer sends the light
/// round the plate and the letters up; a press floods the plate; one that's off isn't lit.
pub(crate) fn neon(s: &S, b: &B) -> El {
    let (w, h) = (b.w, FACE);
    let e = b.hov.min(1.0);
    let on = 1.0 - b.dis;
    let (tint, core) = match b.role {
        Role::Primary => (hex("#ffe81f"), hex("#fffbd0")),
        Role::Secondary => (hex("#3fdc7f"), hex("#e6f8d4")),
        Role::Destructive => (hex("#ff2f4c"), hex("#ffe1e3")),
    };
    let lean = if noise(b.seed) < 0.5 { 1.0 } else { -1.0 };
    let plate_at = |d: f32| -> Pts {
        inflate(&vec![[3.0, 1.0 + lean], [w - 1.0, 1.0 - lean], [w - 3.0, h - 1.0 - lean * 0.5], [1.0, h - 1.0 + lean * 0.5]], d)
    };
    let plate = plate_at(0.0);
    let mut sh = Shape::new().fill(plate.clone(), hex("#05081a").alpha(0.88));
    sh = sh.fill(plate.clone(), tint.alpha(0.3 * e * on));
    // The tube, from the middle of the bottom edge both ways round.
    let round = walk(&round_poly(&plate_at(-3.4), 5.0), 1.0);
    let n = round.len();
    let mid = (0..n).max_by(|&i, &j| {
        let f = |p: [f32; 2]| p[1] * 4.0 - (p[0] - w / 2.0).abs();
        f(round[i]).total_cmp(&f(round[j]))
    });
    let mid = mid.unwrap_or(0);
    let line = (w - 24.0) / n as f32;
    let far = match b.role {
        Role::Primary => 1.0,
        _ => line + (1.0 - line) * e,
    };
    let half = (n as f32 * far / 2.0) as i64;
    let tube: Pts = (-half..=half).map(|k| round[(mid as i64 + k).rem_euclid(n as i64) as usize]).collect();
    // An old sign's light is never quite even.
    let hum = 0.94 + 0.06 * (s.t * 7.0 + noise(b.seed) * 9.0).sin() * (s.t * 3.1).sin();
    let lit = on * (0.62 + 0.38 * e) * hum;
    let dead = hex("#66749e");
    let mut far_glow = Shape::new();
    let mut near = Shape::new();
    far_glow = far_glow.stroke(tube.clone(), 6.0, tint.alpha(0.85 * lit));
    near = near.stroke(tube.clone(), 3.6 + 2.0 * e, tint.alpha(lit));
    sh = sh.stroke(tube, 1.7 + 0.8 * e, dead.mix(core, on));
    let f = neon_font();
    let word = b.label.replace('…', "...");
    // Letters each a little off the line, as the logo's, rising in a wave as the light passes.
    let letters = |c: Color, blur: f32, a: f32| {
        let mut r = row();
        for (i, ch) in word.chars().enumerate() {
            let q = 7000 + i as u32 * 11 + b.seed % 97;
            let hop = e * (1.4 * (s.t * 5.0 - i as f32 * 0.8).sin() - 0.4);
            r = r
                .child(text(ch.to_string()).font(f).color(c).offset(0.0, (noise(q) - 0.5) * 2.4 + hop).rotate((noise(q + 1) - 0.5) * 0.12));
        }
        let e = el().size(w, h).center().child(r).opacity(a);
        let e = if blur > 0.0 { e.blur(blur) } else { e };
        at(e, 0.0, 0.0)
    };
    // The press: the plate floods from its middle, the word dark in it.
    let (fx, fw) = (w / 2.0 * (1.0 - b.prs), w * b.prs);
    let mut flood = el().size(fw, h).clip_rounded(0.0);
    if b.prs > 0.003 {
        flood = flood.child(at(
            el().size(w, h).child(layer(Shape::new().fill(plate_at(0.6), tint.mix(core, 0.35)), w, h)).child(letters(black(), 0.0, 1.0)),
            -fx,
            0.0,
        ));
    }
    // The keyboard: a marquee of little stars chasing round the plate.
    let (mut bulbs, mut bulb_glow) = (Shape::new(), Shape::new());
    if b.foc > 0.01 {
        let a = b.foc.min(1.0);
        let around = walk(&round_poly(&plate_at(5.5 * b.foc), 5.0), 9.0);
        for (k, p) in around.iter().enumerate() {
            let beat = (k as f32 / 4.0 - s.t * 1.6).rem_euclid(1.0);
            let glow = (1.0 - beat * 1.5).max(0.0);
            bulb_glow = bulb_glow.fill(circle(p[0], p[1], 4.5), jose_shop_yellow().alpha(glow * a));
            bulbs = bulbs.fill(
                star_soft(p[0], p[1], (2.7 + 0.9 * glow) * a, 0.3 * k as f32),
                jose_shop_yellow().mix(hex("#ffffff"), glow).alpha(0.55 + 0.45 * glow),
            );
        }
    }
    let hs = 1.0 + 0.05 * b.hov;
    el().size(w, h)
        .child(layer(bulb_glow, w, h).blur(3.0))
        .child(layer(far_glow, w, h).blur(8.0))
        .child(layer(sh, w, h))
        .child(layer(near, w, h).blur(2.2))
        .child(letters(tint, 6.0, 0.8 * lit))
        .child(letters(tint, 1.8, 0.9 * lit))
        .child(letters(dead.mix(core, on), 0.0, 1.0))
        .child(at(flood, fx, 0.0))
        .child(layer(bulbs, w, h))
        .scale(hs + (0.95 - hs) * b.prs)
        .rotate(-lean * 0.012)
        .instant_changes()
}

// ------------------------------------------------------------------ the sheets

pub(crate) const STATES: [(&str, &str); 5] =
    [("rest", "At rest"), ("hover", "Pointed at"), ("press", "Pressed"), ("focus", "Keyboard focus"), ("off", "Off")];

pub(crate) fn caption(t: &str, size: f32) -> El {
    text(t.to_owned()).font(face(size, 600.0)).color(hex("#ffffff"))
}

/// One direction: its three roles in its five states, on the shop's sky.
pub(crate) fn states(s: &S) -> El {
    let name = match dir() {
        2 => "2 · The moon",
        3 => "3 · The neon sign",
        _ => "1 · The shop's board",
    };
    // Rendered at 720 by 520 and a larger scale, so nothing is stretched.
    let (w, h) = (720.0, 520.0);
    // The sky of another moment, whose comets pass clear of the words.
    let sky = S { t: s.t + env("P5_SKY").parse().unwrap_or(0.0), ..s.clone() };
    let mut root = el().w(w).h(h).child(jose_shop_sky(&sky, w, h));
    root = root.child(at(caption(name, 17.0), 20.0, 18.0));
    let (x0, pitch) = (158.0, 122.0);
    for (k, (_, word)) in STATES.iter().enumerate() {
        let f = face(13.0, 600.0);
        root = root.child(at(caption(word, 13.0), x0 + pitch * k as f32 - width(word, f) / 2.0, 56.0));
    }
    for (j, (label, role, what)) in
        [("Add", Role::Primary, "Primary"), ("Add file…", Role::Secondary, "Secondary"), ("Delete", Role::Destructive, "Destructive")]
            .iter()
            .enumerate()
    {
        let y = 106.0 + 62.0 * j as f32;
        root = root.child(at(caption(what, 13.0), 20.0, y - 8.0));
        for (k, (state, _)) in STATES.iter().enumerate() {
            let hold = match *state {
                "hover" => Look::Hover,
                "press" => Look::Press,
                "off" => Look::Disabled,
                _ => Look::Idle,
            };
            let key = format!("sheet-{j}-{state}");
            let [hov, prs, dis] = button_amounts(s, &key, hold);
            let foc = if *state == "focus" { 1.0 } else { 0.0 };
            let w = button_w(label);
            let b = B {
                label,
                dialog: false,
                role: *role,
                w,
                seed: key_seed(&format!("{label}{j}")),
                hov,
                prs,
                dis,
                foc,
                idea: 0,
                ask: 0.0,
                still: false,
                ring: true,
            };
            let e = match dir() {
                2 => moon(s, &b),
                3 => neon(s, &b),
                _ => board(s, &b),
            };
            root = root.child(at(e, x0 + pitch * k as f32 - w / 2.0, y - FACE / 2.0));
        }
    }
    root
}

/// One direction's toolbar in every state, at its real size.
pub(crate) fn bars(s: &S) -> El {
    const LINK: &str = "magnet:?xt=urn:btih:dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c";
    let mut root = el().w(W).h(H).child(jose_shop_sky(s, W, H));
    let rows = [
        ("At rest", LINK),
        ("Add pointed at", LINK),
        ("Add pressed", LINK),
        ("Add file… pointed at", LINK),
        ("Add file… focused", LINK),
        ("Nothing pasted: Add is off", ""),
    ];
    for (i, (what, link)) in rows.iter().enumerate() {
        let y = 14.0 + 66.0 * i as f32;
        root = root.child(at(caption(what, 12.0), 14.0, y)).child(at(toolbar(s, link, &format!("#{i}")), 0.0, y + 12.0));
    }
    root
}

// ------------------------------------------------------------------ the menu

pub(crate) static CHECK_I: rune::Icon = rune::Icon {
    name: "jose-check",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" d="M20 6 9 17l-5-5"/>"#,
};
pub(crate) static PAUSE_I: rune::Icon = rune::Icon {
    name: "jose-pause",
    view: 24.0,
    body: r#"<rect x="5.5" y="4" width="4.6" height="16" rx="1.8" fill="currentColor"/><rect x="13.9" y="4" width="4.6" height="16" rx="1.8" fill="currentColor"/>"#,
};
pub(crate) static OPEN_I: rune::Icon = rune::Icon {
    name: "jose-open",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" d="M14 4h6v6M20 4l-9 9M18 14v4a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4"/>"#,
};
pub(crate) static REVEAL_I: rune::Icon = rune::Icon {
    name: "jose-reveal",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" d="M3 18V6a2 2 0 0 1 2-2h4l2 3h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z"/>"#,
};
pub(crate) static MOVE_I: rune::Icon = rune::Icon {
    name: "jose-move",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" d="M4 12h15M13 6l6 6-6 6"/>"#,
};
pub(crate) static RENAME_I: rune::Icon = rune::Icon {
    name: "jose-rename",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" d="M4 20l1-5L16 4l4 4L9 19z"/>"#,
};
pub(crate) static COPY_I: rune::Icon = rune::Icon {
    name: "jose-copy",
    view: 24.0,
    body: r#"<rect fill="none" stroke="currentColor" stroke-width="2.4" stroke-linejoin="round" width="12" height="12" x="8.5" y="8.5" rx="2.5"/><path fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" d="M4 15.500a2 2 0 0 1-.5-1.500V6a2.500 2.500 0 0 1 2.500-2.500h8a2 2 0 0 1 1.500.5"/>"#,
};
pub(crate) static REMOVE_I: rune::Icon = rune::Icon {
    name: "jose-remove",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" d="M4 6h16M4 12h9M4 18h9M17 15h4"/>"#,
};
pub(crate) static TRASH_I: rune::Icon = rune::Icon {
    name: "jose-trash",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13"/>"#,
};
pub(crate) static CLOSE_I: rune::Icon = rune::Icon {
    name: "jose-close",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="3.4" stroke-linecap="round" d="M18.5 5.5 5.5 18.500M5.500 5.500l13 13"/>"#,
};

/// A menu's item: its key, icon, words, keys, whether it opens a submenu. `None` is a line.
pub(crate) type Item = Option<(&'static str, Option<&'static rune::Icon>, &'static str, &'static [&'static str], bool)>;

/// The row menu as the app has it.
pub(crate) const ROW_MENU: [Item; 12] = [
    Some(("m-pause", Some(&PAUSE_I), "Pause", &["Space"], false)),
    Some(("m-check", Some(&CHECK_I), "Check", &[], false)),
    None,
    Some(("m-open", Some(&OPEN_I), "Open", &["⌘", "O"], false)),
    Some(("m-reveal", Some(&REVEAL_I), "Reveal in Finder", &["⇧", "⌘", "O"], false)),
    Some(("m-move", Some(&MOVE_I), "Move to", &[], true)),
    Some(("m-rename", Some(&RENAME_I), "Rename…", &[], false)),
    None,
    Some(("m-copy", Some(&COPY_I), "Copy", &[], true)),
    None,
    Some(("m-remove", Some(&REMOVE_I), "Remove (keep files)", &["⌫"], false)),
    Some(("m-delete", Some(&TRASH_I), "Delete (files to the Trash)", &["⌘", "⌫"], false)),
];
pub(crate) const MOVE_TO: [Item; 5] = [
    Some(("s-downloads", None, "Downloads", &[], false)),
    Some(("s-films", None, "Films", &[], false)),
    Some(("s-isos", None, "Isos", &[], false)),
    None,
    Some(("s-other", None, "Other…", &[], false)),
];
pub(crate) const M_ROW: f32 = 28.0;
pub(crate) const M_LINE: f32 = 11.0;
pub(crate) const M_PAD: f32 = 8.0;

pub(crate) fn menu_height(items: &[Item]) -> f32 {
    2.0 * M_PAD + items.iter().map(|i| if i.is_some() { M_ROW } else { M_LINE }).sum::<f32>()
}

/// How far something opened at `P5_OPEN` seconds and closed at `P5_CLOSE` is: since when it's
/// open, and how much of it is left as it goes.
pub(crate) fn opened(s: &S, what: &str) -> Option<(f32, f32)> {
    let at = env(&format!("P5_{what}"));
    let (from, to) = at.split_once('-').map_or((0.0, 99.0), |(a, b)| (a.parse().unwrap_or(0.0), b.parse().unwrap_or(99.0)));
    let left = 1.0 - ((s.t - to) / 0.12).clamp(0.0, 1.0);
    (s.t >= from && left > 0.0).then_some((s.t - from, left))
}

/// The glass of the menu and the dialog: how dark its tint is, how far it blurs what's behind (points), the tint, and
/// how much thicker the smoke right behind the words is. `P5_GLASS` is all four, as `0.45,4,#1b2f8f,0.6`.
#[derive(Clone)]
pub(crate) struct Glass {
    pub dark: f32,
    pub blur: f32,
    pub tint: Color,
    pub smoke: f32,
}

pub(crate) fn glass_now() -> Glass {
    let v = env("P5_GLASS");
    let p: Vec<&str> = v.split(',').collect();
    let n = |k: usize, d: f32| p.get(k).and_then(|x| x.parse().ok()).unwrap_or(d);
    Glass { dark: n(0, 0.45), blur: n(1, 4.0), tint: hex(p.get(2).filter(|t| t.len() == 7).unwrap_or(&"#1b2f8f")), smoke: n(3, 0.6) }
}

/// Ink for words, or none with `P5_NOTEXT=1`: the same picture without them, to measure what's behind.
pub(crate) fn ink(c: Color) -> Color {
    static BARE: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| env("P5_NOTEXT") == "1");
    if *BARE { c.alpha(0.0) } else { c }
}

/// `card`'s shadow, fallen `dx`, `dy` away, with none of it under the card itself: it would darken the glass.
pub(crate) fn outside(card: &Pts, dx: f32, dy: f32, a: f32) -> Shape {
    let p = Path::new().polygon(moved(&inflate(card, 1.0), dx, dy)).polygon(inflate(card, 1.5));
    Shape::new().fill_path_with(&p, FillRule::EvenOdd, Color::BLACK.alpha(a))
}

/// The thicker smoke behind one line of words, `x0` to `x1` in a row `h` high: full under them, thinning out over the
/// next 60 points, so that no edge of it shows on a yellow row.
pub(crate) fn smoke_band(x0: f32, x1: f32, h: f32, a: f32) -> El {
    let mut sh = Shape::new();
    let n = 9;
    // Each of the bands takes the same share of what the ones under it let through.
    let share = 1.0 - (1.0 - a).powf(1.0 / n as f32);
    for k in 0..n {
        let u = k as f32 / (n - 1) as f32;
        let (more, up) = (4.0 + 56.0 * u, 3.0 * (1.0 - u));
        sh = sh.fill(vec![[x0, up], [x1 + more, up], [x1 + more - 8.0, h - up], [x0, h - up]], glass().alpha(share));
    }
    layer(sh, x1 + 70.0, h).blur(4.0)
}

/// The menu's ground, `n`: 1 a window into the night, its own sky, stars and comet, a moon hooked
/// on its corner; 2 the buttons' glass, the window glowing through it.
pub(crate) fn menu_ground(s: &S, n: u8, w: f32, h: f32, hook: bool, seed: u32) -> El {
    let card = rounded(w, h, 9.0);
    let ring = closed(&card);
    // Round 1's shadow lay under the glass too and darkened it by 55% more; the glass has it only round itself.
    let shadow = if n == 2 { outside(&card, 3.0, 6.0, 0.6) } else { Shape::new().fill(moved(&card, 3.0, 6.0), Color::BLACK.alpha(0.55)) };
    let glow = Shape::new().stroke(ring.clone(), 5.0, jose_shop_yellow_glow().alpha(0.75));
    let mut e = el().size(w, h).child(layer(shadow, w, h).blur(9.0));
    if hook {
        // Behind the panel: a crescent holding its corner, a star or two with it.
        let mg = Shape::new().fill_path(&crescent(w - 4.0, h - 2.0, 25.0, 2.5, 2.0), jose_shop_yellow_glow().alpha(0.5));
        let mut m = Shape::new().fill_path(&moon_path(w - 4.0, h - 2.0, 25.0, 2.5), hex("#ffec1f"));
        for (x, y, r, a) in [(w + 14.0, h - 34.0, 8.0, 0.4), (w - 40.0, h + 10.0, 6.5, -0.3)] {
            m = m.fill(star_soft(x, y, r, a + s.t * 0.2), hex("#fff27a"));
        }
        e = e.child(layer(mg, w, h).blur(5.0)).child(layer(m, w, h));
    }
    e = e.child(layer(glow, w, h).blur(5.0));
    let dust = |count: u32, a: f32| {
        let (mut halo, mut core) = (Shape::new(), Shape::new());
        for i in 0..count {
            let q = seed + i * 5;
            let (x, y) = (noise(q + 1) * w, noise(q + 2) * h);
            let tw = 0.6 + 0.4 * (s.t * (0.4 + 0.8 * noise(q + 3)) + i as f32 * 1.7).sin();
            let b = (0.25 + 0.75 * noise(q + 4).powi(3)) * tw * a;
            let c = if noise(q + 5) < 0.2 { jose_shop_yellow() } else { hex("#dff6ff") };
            // Faint behind the words.
            let b = if x < w * 0.74 { b * 0.35 } else { b };
            let r = 0.45 + 0.9 * noise(q + 4).powi(3);
            halo = halo.fill(circle(x, y, r * 4.0), c.alpha(0.6 * b));
            core = core.fill(circle(x, y, r), c.alpha(b));
        }
        el().size(w, h).child(layer(halo, w, h).blur(3.0)).child(layer(core, w, h))
    };
    let body = if n == 2 {
        el().size(w, h)
            .clip_rounded(9.0)
            .backdrop_blur(glass_now().blur)
            .child(layer(Shape::new().fill(card.clone(), glass_now().tint.alpha(glass_now().dark)), w, h))
            .child(at(dust((w * h / 1500.0) as u32, 0.7), 0.0, 0.0))
    } else {
        let bands = ["#020a30", "#03123f", "#051c54", "#08286b", "#0d3583", "#124298"];
        let mut sky = Shape::new();
        for (k, c) in bands.iter().enumerate() {
            let (y0, y1) = ((h + 40.0) * k as f32 / 6.0 - 20.0, (h + 40.0) * (k + 1) as f32 / 6.0 - 19.0);
            sky = sky.fill(vec![[-30.0, y0 + 14.0], [w + 30.0, y0 - 14.0], [w + 30.0, y1 - 14.0], [-30.0, y1 + 14.0]], hex(c));
        }
        let cloud = Shape::new()
            .fill(turned(&moved(&pill(w * 1.1, h * 0.26), w * 0.1, h * 0.34), -0.5, w * 0.6, h * 0.5), hex("#4f86f0").alpha(0.42))
            .fill(turned(&moved(&pill(w * 0.8, h * 0.13), w * 0.25, h * 0.4), -0.5, w * 0.6, h * 0.5), hex("#9cc4ff").alpha(0.34));
        let arc = |r: f32, a: f32, c: &str, k: f32| {
            let head = -1.35 + ((s.t * 0.05 + a).fract()) * 0.9;
            (comet(w * 0.1, h * 1.25, r, head - 0.55, head, k), hex(c))
        };
        let (c1, k1) = arc(h * 0.95, 0.35, "#8ff4ff", 2.6);
        let (c2, k2) = arc(h * 1.12, 0.75, "#fbf7a6", 1.8);
        el().size(w, h)
            .clip_rounded(9.0)
            .child(layer(sky, w, h).blur(12.0))
            .child(layer(cloud, w, h).blur(24.0))
            .child(at(dust((w * h / 420.0) as u32, 1.0), 0.0, 0.0))
            .child(layer(Shape::new().fill(c1.clone(), k1.alpha(0.6)).fill(c2.clone(), k2.alpha(0.5)), w, h).blur(4.0))
            .child(layer(Shape::new().fill(c1, k1.alpha(0.4)).fill(c2, k2.alpha(0.35)), w, h))
    };
    e.child(at(body, 0.0, 0.0)).child(layer(Shape::new().stroke(ring, 1.5, jose_shop_yellow()), w, h))
}

/// A key on its own small counter plate.
pub(crate) fn key_plate(k: &str) -> El {
    let f = face(11.5, 600.0);
    let w = (width(k, f) + 9.0).max(19.0).ceil();
    let r = round_poly(&vec![[1.0, 0.5], [w, 1.0], [w - 1.0, 17.5], [0.0, 17.0]], 2.5);
    let sh = Shape::new().fill(r, hex("#05081a").alpha(0.86)).line(
        [4.0, 14.6],
        [w - 4.0, 14.6],
        1.0,
        LineCap::Round,
        jose_shop_yellow().alpha(0.85),
    );
    el().size(w, 18.0).center().child(layer(sh, w, 18.0)).child(text(k.to_owned()).font(f).color(ink(hex("#fffcd0"))).mb(2.0))
}

pub(crate) fn menu_panel(s: &S, n: u8, items: &[Item], w: f32, sub_open: bool, hook: bool, seed: u32) -> El {
    let h = menu_height(items);
    let mut e = el().size(w, h).child(menu_ground(s, n, w, h, hook, seed));
    let smoke = if n == 2 { glass_now().smoke } else { 0.0 };
    let mut y = M_PAD;
    for item in items {
        let Some((key, icon, words, keys, opens)) = *item else {
            let line = Shape::new().line([14.0, M_LINE / 2.0], [w - 14.0, M_LINE / 2.0], 1.0, LineCap::Round, jose_shop_pale().alpha(0.35));
            e = e.child(at(el().size(w, M_LINE).child(layer(line, w, M_LINE)), 0.0, y));
            y += M_LINE;
            continue;
        };
        let state = look(s, key, false);
        let lit = matches!(state, Look::Hover | Look::Press);
        // The item whose submenu is open keeps the flag at the list's quarter strength.
        let held = sub_open && key == "m-move" && !lit;
        let k = amount(s, key, lit as u8 as f32, 22.0, if lit { 0.62 } else { 1.0 }).max(0.0);
        let q = amount(s, &format!("{key}-held"), held as u8 as f32, 20.0, 1.0).clamp(0.0, 1.0);
        let press = amount(s, &format!("{key}-press"), (state == Look::Press) as u8 as f32, 26.0, 1.0).clamp(0.0, 1.0);
        let full = w + 14.0;
        let (mut glow, mut bg) = (Shape::new(), Shape::new());
        // The list's flag, unfurling from its swallowtail.
        let f: Pts = flag(s.t, full, M_ROW).into_iter().map(|p| [p[0] - 7.0, p[1]]).collect();
        if q > 0.003 {
            bg = bg.fill(f.clone(), jose_shop_yellow().alpha(0.26 * q));
        }
        if k > 0.003 {
            let f: Pts = f.into_iter().map(|p| [-3.0 + (p[0] + 3.0) * k, p[1]]).collect();
            glow = glow.fill(inflate(&f, 2.0), jose_shop_yellow_glow().alpha(0.45 * k.min(1.0)));
            bg = bg.fill(f, jose_shop_yellow().mix(hex("#ffd23a"), press));
        }
        let line = |ink: Color, accent: Color| {
            let mut r = row().w(w).h(M_ROW).items_center().pl(if icon.is_some() { 16.0 } else { 18.0 }).pr(12.0).gap(3.0);
            if let Some(i) = icon {
                r = r.child(row().w(23.0).child(rune::icon(i, 14.5).color(self::ink(ink))));
            }
            r = r.child(text(words).font(face(14.0, 600.0)).color(self::ink(ink))).child(el().grow(1.0));
            for c in keys {
                r = r.child(key_plate(c));
            }
            if opens {
                let tip = Shape::new().fill(round_poly(&[[0.5, 0.5], [8.0, 5.5], [0.5, 10.5]], 1.6), accent);
                r = r.child(el().size(9.0, 11.0).child(layer(tip, 9.0, 11.0)));
            }
            r.offset(7.0 * k.min(1.0), 0.0)
        };
        // The words change color where the flag's end passes.
        let cut = ((w + 7.0) * k - 6.0).clamp(0.0, w);
        let span = |x0: f32, x1: f32, l: El| at(el().size((x1 - x0).max(0.0), M_ROW).clip_rounded(0.0).child(at(l, -x0, 0.0)), x0, 0.0);
        let cut = if k > 0.98 { w } else { cut };
        let long = (if icon.is_some() { 45.0 } else { 18.0 }) + width(words, face(14.0, 600.0)) + 8.0;
        let mut smoky = el().size(w, M_ROW).child(smoke_band(8.0, long, M_ROW, smoke));
        if opens {
            smoky = smoky.child(layer(Shape::new().fill(circle(w - 16.5, M_ROW / 2.0, 11.0), glass().alpha(smoke)), w, M_ROW).blur(3.5));
        }
        let r = el()
            .size(w, M_ROW)
            .child(at(smoky, 0.0, 0.0))
            .child(layer(glow, w, M_ROW).blur(6.0))
            .child(layer(bg, w, M_ROW))
            .child(span(0.0, cut, line(black(), black())))
            .child(span(cut, w, line(paper(), jose_shop_yellow())))
            .instant_changes();
        e = e.child(at(interactive(r, key.to_owned(), |_| {}), 0.0, y));
        y += M_ROW;
    }
    e
}

/// The row menu, open by the selected row, with Move to's submenu when `P5_FORCE` holds one of its items.
pub(crate) fn menu(s: &S) -> El {
    let Some((age, left)) = opened(s, "MENU") else { return el().size(W, H).inert() };
    let n = env("P5_GROUND").parse().unwrap_or(2);
    // Its first item right over the selected row, its middle over the Files strip, its foot over bars and moons.
    let (mx, my, mw) = (604.0, 160.0, 292.0);
    let sub = forced("sub").is_some();
    let k = 0.9 + 0.1 * snap(age, 0.26);
    let a = (age / 0.09).clamp(0.0, 1.0) * left;
    let main = menu_panel(s, n, &ROW_MENU, mw, sub, true, 900).origin(0.0, 0.0).scale(k).opacity(a).instant_changes();
    let mut e = el().size(W, H).child(at(main, mx, my));
    if sub {
        let y = my + 5.0 * M_ROW + M_LINE - M_ROW;
        e = e.child(at(menu_panel(s, n, &MOVE_TO, 158.0, false, false, 1700).opacity(a), mx + mw - 5.0, y));
    }
    e
}

// ------------------------------------------------------------------ the dialog

/// Night falls over the window: the scrim, with the sky's stars coming out over it.
pub(crate) fn nightfall(s: &S, a: f32) -> El {
    night(s, a, 0.68)
}
/// [`nightfall`], `dark` deep. Under a dialog of glass it's lighter, or there's nothing left to see through the glass.
pub(crate) fn night(s: &S, a: f32, dark: f32) -> El {
    let (mut halo, mut core) = (Shape::new(), Shape::new());
    for i in 0..170u32 {
        let q = 3300 + i * 5;
        let (x, y) = (noise(q + 1) * W, noise(q + 2) * H);
        let tw = 0.65 + 0.35 * (s.t * (0.5 + noise(q + 3)) + i as f32).sin();
        let big = noise(q + 4).powi(4);
        halo = halo.fill(circle(x, y, 4.0 + 7.0 * big), hex("#bfe6ff").alpha(0.5 * tw * (0.3 + 0.7 * big)));
        core = core.fill(circle(x, y, 0.6 + 1.3 * big), hex("#ffffff").alpha(tw * (0.4 + 0.6 * big)));
    }
    el().size(W, H)
        .child(layer(Shape::new().fill(vec![[0.0, 0.0], [W, 0.0], [W, H], [0.0, H]], hex("#010624").alpha(dark)), W, H))
        .child(layer(halo, W, H).blur(3.0))
        .child(layer(core, W, H))
        .opacity(a)
        .instant_changes()
}

/// The clash question, as the app asks it, on option `n`: 1 the shop's sign, 2 the moonrise.
pub(crate) fn dialog(s: &S) -> El {
    let Some((age, left)) = opened(s, "DIALOG") else { return el().size(W, H).inert() };
    let n: u8 = env("P5_GROUND").parse().unwrap_or(1);
    if n > 2 {
        return crate::jose_round2::dialog(s, n, age, left);
    }
    let (w, h) = (590.0, 196.0);
    let (x, y) = ((W - w) / 2.0, 196.0);
    let ease = |t: f32| 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3);
    let up = snap(age, 0.34);
    let a = (age / 0.1).clamp(0.0, 1.0) * left;
    let title = "ubuntu-24.04.3-desktop-amd64.iso is already in Films";
    let f = face(18.0, 700.0);
    let title_ink = if n == 1 { black() } else { hex("#fffbe0") };
    let mut e = el().size(w, h).child(if n == 1 { sign(s, w, h, age) } else { moonrise(s, w, h, age) });
    let (ty, py, by) = (24.0, 88.0, 138.0);
    let words = text(title).font(f).color(title_ink).truncate_middle().w(w - 96.0);
    // On the sign the title comes with its sheet.
    let shown = if n == 1 { ease((age - 0.12) / 0.2) } else { 1.0 };
    e = e.child(at(row().h(24.0).items_center().child(words).opacity(shown), 30.0, ty).rotate(if n == 1 { -0.012 } else { 0.0 }));
    let ch = amount(s, "d-close", matches!(look(s, "d-close", false), Look::Hover | Look::Press) as u8 as f32, 20.0, 0.7);
    let ink = if n == 1 { black() } else { paper() };
    let star =
        Shape::new().fill(star_soft(13.0, 13.0, 15.0 * ch.max(0.0), ch * 0.6), if n == 1 { hex("#ffffff") } else { jose_shop_yellow() });
    let cross = el()
        .size(26.0, 26.0)
        .center()
        .child(layer(star, 26.0, 26.0))
        .child(rune::icon(&CLOSE_I, 14.0).color(ink.mix(black(), ch.clamp(0.0, 1.0))));
    e = e.child(at(interactive(cross.instant_changes(), "d-close".into(), |_| {}), w - 48.0, if n == 1 { 15.0 } else { 22.0 }));
    let path = text("/Users/me/Films/ubuntu-24.04.3-desktop-amd64.iso").font(face(14.0, 500.0)).color(paper());
    e = e.child(at(
        row().h(22.0).items_center().gap(10.0).child(path).child(rune::icon(&REVEAL_I, 15.0).color(jose_shop_yellow())),
        30.0,
        py,
    ));
    let b = |key: &str, label: &str, role: Role| (button(s, key, label, role, false), wide(label, role, idea()));
    let (mut lx, mut rx) = (28.0, w - 28.0);
    for (key, label, role) in [("d-replace", "Replace", Role::Destructive), ("d-use", "Use existing", Role::Secondary)] {
        let (el_, bw) = b(key, label, role);
        e = e.child(at(el_, lx, by));
        lx += bw + 14.0;
    }
    for (key, label, role) in [("d-rename", "Rename…", Role::Primary), ("d-cancel", "Cancel", Role::Secondary)] {
        let (el_, bw) = b(key, label, role);
        rx -= bw;
        e = e.child(at(el_, rx, by));
        rx -= 16.0;
    }
    // It swings in on its hook, as a hung sign does, and settles.
    let swing = if n == 1 { -0.10 * (-age * 7.0).exp() * (age * 15.0).cos() } else { 0.0 };
    let e =
        e.origin(0.5, 0.0).rotate(swing).scale(0.92 + 0.08 * up).offset(0.0, if n == 2 { 26.0 * (1.0 - ease(age / 0.32)) } else { 0.0 });
    el().size(W, H).child(at(nightfall(s, ease(age / 0.2) * left), 0.0, 0.0)).child(at(e.opacity(a).instant_changes(), x, y))
}

/// 1, the shop's sign at its largest: the board of the buttons, its cream rim and glass, with a
/// lemon sheet across its head that carries the title. The rim turns black where the sheet is
/// behind it, the sheet's corners wander, and its orange back sheet shows at the edges.
pub(crate) fn sign(s: &S, w: f32, h: f32, age: f32) -> El {
    let ease = |t: f32| 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3);
    let card = moved(&rounded(w - 6.0, h - 6.0, 8.0), 3.0, 3.0);
    let shadow = Shape::new().fill(moved(&card, 4.0, 9.0), Color::BLACK.alpha(0.6));
    // Behind the board: the moon it hangs from, and stars thrown over its far corner.
    let pop = |d: f32| snap((age - d).max(0.0), 0.36);
    let (mut back, mut back_glow) = (Shape::new(), Shape::new());
    let mk = pop(0.1);
    if mk > 0.01 {
        let turn = 0.75 + (s.t * 0.5).sin() * 0.04 - 0.8 * (1.0 - mk);
        back_glow = back_glow.fill_path(&crescent(10.0, h - 10.0, 62.0 * mk, turn, 3.0), jose_shop_yellow_glow().alpha(0.5));
        back = back.fill_path(&moon_path(10.0, h - 10.0, 62.0 * mk, turn), hex("#ffec1f"));
    }
    for (k, (x, y, r, turn)) in
        [(w + 8.0, h - 18.0, 25.0, 0.25), (w - 34.0, h + 9.0, 15.0, -0.3), (w + 26.0, h - 58.0, 11.0, 0.6), (74.0, h + 14.0, 10.0, 0.2)]
            .iter()
            .enumerate()
    {
        let sk = pop(0.16 + 0.05 * k as f32);
        if sk > 0.01 {
            let star = star_soft(*x, *y, r * sk, turn + (s.t * 0.6 + k as f32).sin() * 0.08 + 1.2 * (1.0 - sk));
            back_glow = back_glow.fill(inflate(&star, 3.0), jose_shop_yellow_glow().alpha(0.55));
            back = back.fill(star, [hex("#ffec1f"), hex("#fff27a"), hex("#ffd02e"), hex("#fff7a8")][k]);
        }
    }
    // The glass, a night window: the dimmed sky through it, with its own stars.
    let (mut dust, mut dust_glow) = (Shape::new(), Shape::new());
    for i in 0..90u32 {
        let q = 5100 + i * 5;
        let (x, y) = (12.0 + noise(q) * (w - 24.0), 60.0 + noise(q + 1) * (h - 72.0));
        // None behind the path or the buttons' words.
        if (84.0..114.0).contains(&y) && x < 420.0 || (134.0..172.0).contains(&y) {
            continue;
        }
        let b = noise(q + 2).powi(3);
        let tw = 0.6 + 0.4 * (s.t * (0.5 + noise(q + 3)) + i as f32).sin();
        dust = dust.fill(circle(x, y, 0.5 + 0.9 * b), hex("#e6f8ff").alpha(tw * (0.3 + 0.6 * b)));
        dust_glow = dust_glow.fill(circle(x, y, 2.0 + 5.0 * b), hex("#9fd8ff").alpha(0.4 * tw * b));
    }
    let glassy = el().size(w - 6.0, h - 6.0).clip_rounded(8.0).backdrop_blur(10.0).child(layer(
        Shape::new().fill(rounded(w - 6.0, h - 6.0, 8.0), hex("#04113f").alpha(0.82)),
        w,
        h,
    ));
    let t = s.t * 0.9;
    let wander = |k: u32| {
        let (sp, ph) = (0.7 + 0.8 * noise(77 + k), noise(177 + k) * 6.0);
        [(t * sp + ph).sin() * 4.0, (t * sp * 0.8 + ph * 1.7).cos() * 2.6]
    };
    let far = ease((age - 0.08) / 0.24);
    let quad = |c: [[f32; 2]; 4], d: u32| -> Pts {
        let p: Pts = c
            .iter()
            .enumerate()
            .map(|(k, p)| {
                let o = wander(k as u32 + d);
                [-26.0 + (p[0] + 26.0) * far + o[0] * far, p[1] + o[1]]
            })
            .collect();
        round_poly(&p, 3.0)
    };
    let sheet = quad([[-24.0, 2.0], [w + 20.0, -15.0], [w + 9.0, 52.0], [-13.0, 71.0]], 0);
    let under = quad([[-30.0, 13.0], [w + 31.0, -5.0], [w + 16.0, 61.0], [-6.0, 77.0]], 9);
    let mut sh = Shape::new();
    let mut sheet_glow = Shape::new();
    if far > 0.01 {
        sheet_glow = sheet_glow.fill(inflate(&under, 3.0), jose_shop_yellow_glow().alpha(0.5));
        sh = sh.fill(under, hex("#ffb62e")).fill(sheet.clone(), jose_shop_yellow());
    }
    for q in rim(&card, 5.0) {
        sh = sh.fill(q.clone(), paper());
        if far > 0.01 {
            // A little over the cream, so none of it shows between the pieces.
            let inside = clip_convex(&inflate(&q, 0.4), &sheet);
            if inside.len() >= 3 {
                sh = sh.fill(inside, black());
            }
        }
    }
    el().size(w, h)
        .child(layer(shadow, w, h).blur(12.0))
        .child(layer(back_glow, w, h).blur(8.0))
        .child(layer(back, w, h))
        .child(at(glassy, 3.0, 3.0))
        .child(layer(dust_glow, w, h).blur(3.0))
        .child(layer(dust, w, h))
        .child(layer(sheet_glow, w, h).blur(9.0))
        .child(layer(sh, w, h))
}

/// 2, the moonrise: a full moon comes up behind the question, which is a counter plate cut black
/// against it, its title over a lit line.
pub(crate) fn moonrise(s: &S, w: f32, h: f32, age: f32) -> El {
    let ease = |t: f32| 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3);
    let rise = ease((age - 0.02) / 0.5);
    let (cx, cy, r) = (w * 0.5, h * 0.5 + 6.0 + 90.0 * (1.0 - rise), 186.0);
    let disc = |r: f32| -> Pts {
        (0..96).map(|k| k as f32 / 96.0 * std::f32::consts::TAU).map(|a| [cx + a.cos() * r, cy + a.sin() * r]).collect()
    };
    let glow = Shape::new().fill(disc(r + 24.0), jose_shop_yellow_glow().alpha(0.55 * rise));
    let mut m = Shape::new().fill(disc(r), hex("#ffef45"));
    for (dx, dy, cr, c) in [
        (-86.0, -112.0, 26.0, "#ffd93a"),
        (-30.0, -146.0, 13.0, "#ffd93a"),
        (62.0, -128.0, 34.0, "#ffe03c"),
        (118.0, -104.0, 11.0, "#ffd531"),
        (-62.0, 138.0, 30.0, "#ffd93a"),
        (18.0, 152.0, 17.0, "#ffd531"),
        (92.0, 122.0, 22.0, "#ffe03c"),
    ] {
        let p: Pts = (0..40)
            .map(|k| k as f32 / 40.0 * std::f32::consts::TAU)
            .map(|a| [cx + dx + a.cos() * cr, cy + dy + a.sin() * cr * 0.9])
            .collect();
        m = m.fill(p, hex(c));
    }
    let c = living(w, h, 4.0, s.t * 0.4, 31);
    let plate = Shape::new().fill(moved(&c, 5.0, 8.0), hex("#4a3200").alpha(0.45)).fill(c, hex("#040718").alpha(0.95));
    let far = ease((age - 0.1) / 0.35);
    let line = Shape::new().line([30.0, 58.0], [30.0 + (w - 60.0) * far, 55.0], 2.4, LineCap::Round, jose_shop_yellow());
    let line_glow =
        Shape::new().line([30.0, 58.0], [30.0 + (w - 60.0) * far, 55.0], 7.0, LineCap::Round, jose_shop_yellow_glow().alpha(0.7));
    el().size(w, h)
        .child(layer(glow, w, h).blur(26.0))
        .child(layer(m, w, h))
        .child(layer(plate, w, h))
        .child(layer(line_glow, w, h).blur(4.0))
        .child(layer(line, w, h))
}
