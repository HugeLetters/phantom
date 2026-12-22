//! Round 6 of the Phantom Thieves dialog (options 25–27): round 5's A with its title on a white
//! slanted bar, on two slabs shaped by a seed ([`crate::slabs`]), a new one at each opening.
//! 25 is the bar alone; 26 adds tighter spacing and a heavier body; 27 adds the game's accents:
//! the bar runs out past the slab's edge, a few torn scraps, the file's name in red.
//!
//! Round 7 keeps 25's content on closer slabs, 28 (A) and 29 (B), and opens and closes as one
//! object: the slabs and the content on them scale together about the dialog's middle.
//!
//! The content never moves with the seed. From the environment, on top of round 4's `P5_KIND`
//! (plus `long`: a name cut in the middle) and `P5_WIN`:
//! - `P5_SEED`: the first opening's seed; each opening after it takes the next one;
//! - `P5_EXTREME`: `tilt`, `bottom`, `step`, `lean`, `all` or `flat`, a shape at the end of its bounds;
//! - `P5_FACE`: the title's face, `besley`, `jost` or `nunito`;
//! - `P5_CYCLE=1`: the dialog opens and closes by itself; `P5_GROW=1`: the list unfolds;
//! - `P5_MOTION=old`: 28 and 29 with round 6's opening, where only the slabs scaled;
//! - `P5_OUTLINE=1`: each slab's outline and the content's box on top.

use rune::{Span, rich};

use super::*;
use crate::slabs::{CLOSE, Content, Fit, LOOSE, Quad, ROOM, Recipe, TIGHT, left_edge, slabs};

/// The slabs' grey: round 5's A.
const GREY: &str = "#424242";
/// The file's name on the bar: the same red as the destructive button's look 4. 5.4:1 on the
/// off-white, where the theme's own red has 4.3:1.
const NAME_RED: &str = "#c8000f";
/// The bar's tilt: the text's too, as in the game (2 to 3 degrees there; less here, for names).
const BAR_TILT: f32 = 1.6;

fn face(name: &str, size: f32) -> TextStyle {
    let (family, weight) = match name {
        "besley" => ("Besley", 900.0),
        "jost" => ("Jost*", 800.0),
        _ => ("Nunito", 700.0),
    };
    TextStyle::new(size, weight).family(Family::Named(family))
}

/// `name` with its middle cut out, `keep` characters left.
fn middle_cut(name: &str, keep: usize) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= keep {
        return name.to_owned();
    }
    let head = keep.div_ceil(2);
    let tail = keep - head;
    format!("{}…{}", chars[..head].iter().collect::<String>(), chars[chars.len() - tail..].iter().collect::<String>())
}

/// A title: what's before the file's name, the name, and what's after it.
type Title = (&'static str, &'static str, &'static str);

/// The title in at most two lines of `w`, its name cut in the middle if it must be; and its height.
fn title(font: TextStyle, (before, name, after): Title, w: f32, ink: Color, name_ink: Color) -> (El, f32) {
    let most = font.line_height * 2.0 + 1.0;
    let mut keep = name.chars().count();
    loop {
        let cut = middle_cut(name, keep);
        let all = format!("{before}{cut}{after}");
        let (_, h) = rune::text::measure(&all, &[], font, Some(w));
        if h <= most || keep < 8 {
            let spans = vec![Span::new(before.len(), before.len() + cut.len()).color(name_ink)];
            return (rich(all, spans).font(font).color(ink).w(w), h);
        }
        keep -= 1;
    }
}

fn recipe(st: &Stage) -> Recipe {
    let seed: u32 = env("P5_SEED").map_or(1, |v| v.parse().expect("P5_SEED"));
    let r = Recipe::seeded(seed.wrapping_add(st.closes));
    let mid = Recipe {
        flip: false,
        steep_top: true,
        steep: 0.5,
        gentle: 0.5,
        inner: 0.5,
        spread: 0.5,
        lean: [0.4; 4],
        step: [0.4; 2],
        extra: [0.3; 4],
        lower_top: 0.5,
        upper_bottom: 0.5,
    };
    match env("P5_EXTREME").as_deref() {
        // The steepest edges.
        Some("tilt") => Recipe { steep: 1.0, gentle: 1.0, inner: 1.0, ..mid },
        Some("bottom") => Recipe { steep_top: false, steep: 1.0, gentle: 1.0, inner: 1.0, ..mid },
        // The widest steps.
        Some("step") => Recipe { step: [1.0; 2], extra: [1.0; 4], lower_top: 1.0, upper_bottom: 0.0, ..mid },
        // One side at its most slanted, the other at its least: the slabs widest apart in shape.
        Some("lean") => Recipe { lean: [1.0, 0.0, 1.0, 0.0], flip: true, ..mid },
        // Everything at its most, at once.
        Some("all") => Recipe { flip: true, steep: 1.0, gentle: 1.0, inner: 1.0, lean: [1.0; 4], step: [1.0; 2], extra: [1.0; 4], ..mid },
        // The calmest shape: the nearest to one rectangle.
        Some("flat") => Recipe { steep: 0.0, gentle: 0.0, inner: 0.0, lean: [0.0; 4], step: [0.0; 2], extra: [0.0; 4], ..mid },
        _ => r,
    }
}

/// What a step looks like in numbers.
struct Look {
    /// Between the title's bar and the body, and between the body and the buttons.
    gaps: (f32, f32),
    fit: Fit,
    body: TextStyle,
    row_h: f32,
    accents: bool,
}

fn look(opt: u8) -> Look {
    match opt {
        25 => Look { gaps: (22.0, 24.0), fit: LOOSE, body: face("nunito", 13.0), row_h: 28.0, accents: false },
        28 => Look { fit: CLOSE, ..look(25) },
        29 => Look { fit: TIGHT, gaps: (22.0, 17.0), ..look(25) },
        _ => Look { gaps: (10.0, 12.0), fit: Fit { margin: 16.0, ..LOOSE }, body: face("jost", 14.5), row_h: 27.0, accents: opt == 27 },
    }
}

pub fn view(s: &S, p: &Parts, st: &Stage) -> El {
    let win = crate::win();
    let (win_w, win_h) = win;
    let lf = life(st, s.t);
    let as_one = st.opt >= 28 && env("P5_MOTION").as_deref() != Some("old");
    let pose = if as_one { one_pose(lf) } else { stack_pose(lf) };
    let lk = look(st.opt);
    let kind = env("P5_KIND").unwrap_or_else(|| "clash".into());
    let at = |e: El, x: f32, y: f32| e.pin(Some(x), Some(y), None, None);

    // The bar and its title.
    let w = 484.0f32.min(win_w - 2.0 * ROOM[0]);
    let bar_w = w - 38.0;
    let font = {
        let name = env("P5_FACE").unwrap_or_else(|| "jost".into());
        let size = if name == "besley" { 20.5 } else { 23.0 };
        TextStyle { line_height: (size * 1.1f32).round(), ..face(&name, size) }
    };
    let words: Title = match kind.as_str() {
        "remove" => ("Remove 3 torrents?", "", ""),
        "move" => ("Move ", "poster.jpg", " to"),
        "long" => ("", "Sousou.no.Frieren.S01.Complete.2160p.BluRay.Remux.HEVC.DTS-HD.MA.5.1-Group.mkv", " is already in Clash"),
        _ => ("", "ubuntu-24.04.3-desktop-amd64.iso", " is already in Clash"),
    };
    let name_ink = if lk.accents { hex(NAME_RED) } else { black() };
    let (title_el, title_h) = title(font, words, bar_w - 28.0, black(), name_ink);
    let bar_h = title_h + 14.0;
    // What the tilt adds, half above and half below.
    let lift = bar_w * BAR_TILT.to_radians().sin();
    let head_h = bar_h + lift + 4.0;

    // The body.
    let body_y = head_h + lk.gaps.0;
    let foot_h = BAR_H;
    let most_rows = (((win_h - 2.0 * ROOM[1] - body_y - lk.gaps.1 - foot_h) / lk.row_h).floor() as usize).clamp(3, FOLDERS.len());
    let rows = match env("P5_GROW") {
        Some(_) => 3.0 + (most_rows as f32 - 3.0) * ease_out((s.t - 1.4) / 0.3),
        None => most_rows as f32,
    };
    let body_h = if kind == "move" { rows * lk.row_h } else { 24.0 };
    let foot_y = body_y + body_h + lk.gaps.1;
    let h = foot_y + foot_h;
    let (x0, y0) = ((win_w - w) / 2.0, (win_h - h) / 2.0);

    let bar_y = (head_h - bar_h) / 2.0 + 1.0;
    // Where the bar's top edge, turned with it, passes the box's sides. Round 6 took it as level.
    let top = if st.opt < 28 {
        [0.0; 2]
    } else {
        let ends = turned(&[[-3.0, 2.0], [bar_w + 5.0, -5.0]], -BAR_TILT.to_radians(), bar_w / 2.0, bar_h / 2.0);
        let slope = (ends[1][1] - ends[0][1]) / (ends[1][0] - ends[0][0]);
        [0.0, w].map(|x| bar_y + ends[0][1] + slope * (x - ends[0][0]))
    };
    let quads = slabs(&recipe(st), Content { w, h, top }, &lk.fit, win);

    // The bar, in points of its own box, which is turned as a whole.
    let bar = {
        let left = if lk.accents { (left_edge(&quads, head_h * 0.6) - 13.0).max(9.0 - x0) } else { 0.0 };
        let quad = vec![[left - 3.0, 2.0], [bar_w + 5.0, -5.0], [bar_w - 2.0, bar_h + 1.0], [left + 6.0, bar_h + 1.0]];
        let mut sh = Shape::new().fill(quad, paper());
        if lk.accents {
            sh = scraps(sh, left, bar_w, bar_h);
        }
        el().size(bar_w, bar_h).child(layer(sh, bar_w, bar_h)).child(at(title_el, 14.0, (bar_h - title_h) / 2.0))
    };
    let bar = at(bar.rotate(-BAR_TILT.to_radians()).instant_changes(), 0.0, bar_y).inert();

    // The ×, level with the bar's end.
    let (ch, cp) = hp(s, "d-close");
    let close_y = (head_h - 26.0) / 2.0 - lift / 2.0;
    let close = el()
        .size(26.0, 26.0)
        .center()
        .child(layer(Shape::new().fill(cut(26.0, 26.0, 6.0, 9), red().alpha(ch.clamp(0.0, 1.0))), 26.0, 26.0))
        .child(text("✕").font(TextStyle::new(17.0, 800.0)).color(paper()))
        .scale(1.0 - 0.1 * cp)
        .instant_changes();
    let close = at(interactive(close, "d-close".into(), close_dialog), w - 26.0, close_y);

    let line = |t: &str, c: Color, room: f32, h: f32| {
        row().w(room).h(h).items_center().child(text(t.to_owned()).font(lk.body).color(c).truncate_middle().shrink().min_w(0.0))
    };
    let muted = hex(if matches!(st.opt, 25 | 28 | 29) { "#dedede" } else { "#f4f2ec" });
    let body = match kind.as_str() {
        "remove" => line("Their files stay in the Downloads folder.", muted, w, body_h),
        "move" => {
            let mut list = el().size(w + 24.0, body_h).clip_rounded(0.0);
            for (i, (name, items)) in FOLDERS.iter().take(most_rows).enumerate() {
                let y = i as f32 * lk.row_h;
                let on = i == 1;
                if on {
                    let rh = lk.row_h;
                    let band = vec![[2.0, 3.0], [w + 18.0, 0.0], [w + 8.0, rh - 1.0], [12.0, rh]];
                    let sliver = vec![[w * 0.45, rh - 1.0], [w + 8.0, rh - 1.0], [w + 6.0, rh + 1.5], [w * 0.47, rh + 1.0]];
                    list =
                        list.child(at(el().size(w, rh).child(layer(Shape::new().fill(sliver, cyan()).fill(band, red()), w, rh)), 0.0, y));
                }
                // Pure white on the band: the off-white is 4.3:1 there.
                let c = |c: Color| if on { hex("#ffffff") } else { c };
                let count =
                    row().w(110.0).h(lk.row_h).items_center().justify_end().child(text((*items).to_owned()).font(lk.body).color(c(muted)));
                list = list.child(at(line(name, c(paper()), 260.0, lk.row_h), 26.0, y)).child(at(count, w - 112.0, y));
            }
            at(el().size(w, body_h).child(at(list, -12.0, 0.0)), 0.0, 0.0)
        }
        _ => {
            let path = if kind == "long" {
                "/Volumes/Archive/Clash/Sousou.no.Frieren.S01.Complete.2160p.BluRay.Remux.HEVC.DTS-HD.MA.5.1-Group.mkv"
            } else {
                D_PATH
            };
            let glyph = interactive(el().size(22.0, 22.0).center().child(folder_glyph(muted)), "d-reveal".into(), |_| {});
            row().w(w).h(body_h).items_center().child(line(path, muted, w - 34.0, body_h)).child(el().grow(1.0)).child(glyph)
        }
    };

    let default = |key: &'static str, label: &'static str| crate::destructive::default_button(s, key, label, close_dialog);
    let foot = row().w(w).items_center().gap(8.0);
    let cancel = button(s, p, "d-cancel", "CANCEL", false, close_dialog);
    let foot = match kind.as_str() {
        "remove" => foot.child(el().grow(1.0)).child(cancel).child(default("d-rename", "REMOVE")),
        "move" => foot
            .child(button(s, p, "d-use", "NEW FOLDER…", false, |_| {}))
            .child(el().grow(1.0))
            .child(cancel)
            .child(default("d-rename", "MOVE")),
        _ => foot
            .child(crate::destructive::live(s, "d-replace", "REPLACE", crate::destructive::option(), close_dialog))
            .child(button(s, p, "d-use", "USE EXISTING", false, |_| {}))
            .child(el().grow(1.0))
            .child(cancel)
            .child(default("d-rename", "RENAME…")),
    };

    let content = el().size(w, h).child(bar).child(at(body, 0.0, body_y)).child(at(foot, 0.0, foot_y)).child(close);
    let mut content = content.opacity(pose.content).instant_changes();
    if lf.is_err() {
        content = content.inert();
    }
    let root = el().w(win_w).h(win_h).child(dialog_scrim(s, 21, pose.scrim));
    let card = [posed_slabs(&quads, &pose, (x0, y0)), at(content, x0, y0)];
    let root = if as_one {
        // The dialog's middle is the window's, which is what the transform turns about.
        let k = within(one_scale(lf), &quads, (x0, y0));
        let whole = card.into_iter().fold(el().size(win_w, win_h), El::child);
        root.child(at(whole.transform_matrix([k, 0.0, 0.0, k, 0.0, 0.0]).pixel_snap(false).instant_changes(), 0.0, 0.0))
    } else {
        card.into_iter().fold(root, El::child)
    };
    if env("P5_OUTLINE").is_some() { root.child(outlines(&quads, (w, h), (x0, y0))) } else { root }
}

/// The game's torn scraps: a few off-white chips flung off the bar's ends, clear of the text.
fn scraps(mut sh: Shape, left: f32, w: f32, h: f32) -> Shape {
    let chips: [&[[f32; 2]]; 6] = [
        // Off the right end, above: one flung furthest, and its specks.
        &[[w - 23.0, -11.0], [w - 14.5, -21.0], [w - 7.0, -12.5], [w - 15.0, -8.5]],
        &[[w - 37.0, -9.0], [w - 31.0, -11.5], [w - 31.5, -7.0]],
        &[[w + 2.0, -20.0], [w + 6.5, -22.5], [w + 5.0, -16.0]],
        // Off the left end, below.
        &[[left + 22.0, h + 6.0], [left + 38.0, h + 4.5], [left + 28.0, h + 13.0]],
        &[[left + 11.0, h + 13.5], [left + 16.0, h + 10.0], [left + 17.0, h + 15.5]],
        &[[left + 44.0, h + 11.0], [left + 48.5, h + 8.5], [left + 47.0, h + 13.0]],
    ];
    for c in chips {
        sh = sh.fill(c.to_vec(), paper());
    }
    sh
}

/// Round 7: the scale of the whole dialog, slabs and content together, in round 5's snap.
fn one_scale(lf: Result<f32, f32>) -> f32 {
    match lf {
        Ok(u) => 0.55 + 0.45 * snap(u, 0.2),
        Err(v) => 1.0 - 0.4 * ((v - 0.02) / 0.11).clamp(0.0, 1.0).powi(2),
    }
}

/// `k`, its overshoot cut so that no slab's corner passes the window's edge: all of the dialog
/// gives way together, where round 5's pose stopped each corner on its own.
fn within(k: f32, quads: &[Quad; 2], (x0, y0): (f32, f32)) -> f32 {
    /// The snap's highest.
    const MOST: f32 = 0.0545;
    let (win_w, win_h) = crate::win();
    let half = |p: f32, win: f32| (p - win / 2.0).abs() / (win / 2.0 - 2.0);
    let reach = quads.iter().flatten().map(|p| half(x0 + p[0], win_w).max(half(y0 + p[1], win_h))).fold(0.0, f32::max);
    1.0 + (k - 1.0) * if k > 1.0 { ((1.0 / reach - 1.0) / MOST).clamp(0.0, 1.0) } else { 1.0 }
}

/// Round 7: what still moves inside the scaled dialog. The slabs fan out to their own tilts first,
/// and the content shows only once they lie still under it, well before the scale peaks; closing,
/// the content is gone before they fold.
fn one_pose(lf: Result<f32, f32>) -> StackPose {
    let fade = |x: f32| x.clamp(0.0, 1.0);
    let fan = |k: f32| [-0.2, 0.15].map(|t| (1.0, t * k));
    match lf {
        Ok(u) => StackPose {
            alpha: fade(u / 0.03),
            slabs: fan((1.0 - u / 0.055).max(0.0).powf(1.5)),
            content: fade((u - 0.055) / 0.025),
            scrim: ease_out(u / 0.2),
        },
        Err(v) => StackPose {
            alpha: 1.0 - fade((v - 0.06) / 0.07),
            slabs: fan(fade((v - 0.055) / 0.075).powi(2)),
            content: 1.0 - fade(v / 0.055),
            scrim: 1.0 - ease_out(v / 0.2),
        },
    }
}

/// The two slabs over the window, in round 5's pop-in.
fn posed_slabs(quads: &[Quad; 2], pose: &StackPose, (x0, y0): (f32, f32)) -> El {
    let (win_w, win_h) = crate::win();
    let mut sh = Shape::new();
    for (q, (k, turn)) in quads.iter().zip(pose.slabs) {
        let mid = |i: usize| q.iter().map(|p| p[i]).sum::<f32>() / 4.0;
        let (cx, cy) = (mid(0), mid(1));
        let place = |p: [f32; 2]| {
            let (x, y) = (x0 + cx + (p[0] - cx) * k, y0 + cy + (p[1] - cy) * k);
            [x.clamp(2.0, win_w - 2.0), y.clamp(2.0, win_h - 2.0)]
        };
        sh = sh.fill(turned(q, turn, cx, cy).into_iter().map(place).collect::<Vec<_>>(), hex(GREY));
    }
    layer(sh, win_w, win_h).opacity(pose.alpha).instant_changes()
}

fn outlines(quads: &[Quad; 2], (w, h): (f32, f32), (x0, y0): (f32, f32)) -> El {
    let (win_w, win_h) = crate::win();
    let ring = |q: &[[f32; 2]]| moved(q, x0, y0).into_iter().chain(std::iter::once([q[0][0] + x0, q[0][1] + y0])).collect::<Vec<_>>();
    let sh = Shape::new().stroke(ring(&quads[0]), 1.5, hex("#3fe0f0")).stroke(ring(&quads[1]), 1.5, hex("#ffd400")).stroke(
        ring(&[[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]]),
        1.0,
        hex("#ffffff"),
    );
    layer(sh, win_w, win_h)
}
