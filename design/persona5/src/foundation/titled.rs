//! Round 6 of the Phantom Thieves dialog (options 25–27): round 5's A with its title on a white
//! slanted bar, on two slabs shaped by a seed ([`crate::slabs`]), a new one at each opening.
//! 25 is the bar alone; 26 adds tighter spacing and a heavier body; 27 adds the game's accents:
//! the bar runs out past the slab's edge, a few torn scraps, the file's name in red.
//!
//! Round 7 keeps 25's content on closer slabs, 28 (A) and 29 (B), and opens and closes as one
//! object: the slabs and the content on them scale together about the dialog's middle.
//!
//! Round 8 edges 28's slabs, 30–33 ([`Edge`]). Round 9's 34 is 32 without its black band.
//!
//! The content never moves with the seed. From the environment, on top of round 4's `P5_KIND`
//! (plus `long`: a name cut in the middle) and `P5_WIN`:
//! - `P5_SEED`: the first opening's seed; each opening after it takes the next one;
//! - `P5_EXTREME`: `tilt`, `bottom`, `step`, `lean`, `all` or `flat`, a shape at the end of its bounds;
//! - `P5_FACE`: the title's face, `besley`, `jost` or `nunito`;
//! - `P5_CYCLE=1`: the dialog opens and closes by itself; `P5_GROW=1`: the list unfolds;
//! - `P5_MOTION=old`: 28 and 29 with round 6's opening, where only the slabs scaled;
//! - `P5_X`: round 10's places for the ×: `corner`, `rim`, `bar` or `slab`; none is round 9's;
//! - `P5_CLOSE=rune`: it closes by Rune's own exit, not the pose;
//! - `P5_OUTLINE=1`: each slab's outline and the content's box on top.

use rune::{Anim, Curve, Easing, Span, Transition, rich};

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

/// This opening's seed.
fn seed(st: &Stage) -> u32 {
    env("P5_SEED").map_or(1, |v| v.parse::<u32>().expect("P5_SEED")).wrapping_add(st.closes)
}

fn recipe(st: &Stage) -> Recipe {
    let r = Recipe::seeded(seed(st));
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
        28 | 30..=34 => Look { fit: CLOSE, ..look(25) },
        29 => Look { fit: TIGHT, gaps: (22.0, 17.0), ..look(25) },
        _ => Look { gaps: (10.0, 12.0), fit: Fit { margin: 16.0, ..LOOSE }, body: face("jost", 14.5), row_h: 27.0, accents: opt == 27 },
    }
}

/// Round 10: where the × sits (`P5_X`). Its middle and tilt in the content's points, and what it
/// lies on.
struct CloseMark {
    at: [f32; 2],
    tilt: f32,
    /// Its own piece under it, in points around its middle: the fill, from the bottom up.
    under: Vec<(Vec<[f32; 2]>, Color)>,
    /// What turns red under the pointer.
    lit: Vec<[f32; 2]>,
    ink: Color,
}

/// How far from the panel's corner the × sits, along both its edges.
const CORNER: f32 = 21.0;

impl CloseMark {
    /// `None`: round 9's place, right of the bar. `bar` is the end of the title's bar at half its
    /// height; `(x0, y0)` where the content lies in the window.
    fn of(quads: &[Quad; 2], bar: [f32; 2], (x0, y0): (f32, f32)) -> Option<CloseMark> {
        let place = env("P5_X")?;
        let [left, corner, foot, _] = quads[0];
        let unit = |a: [f32; 2], b: [f32; 2]| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l = dx.hypot(dy);
            [dx / l, dy / l]
        };
        let (u, v) = (unit(corner, left), unit(corner, foot));
        // `a` points in from the corner along the top edge, `b` down the side.
        let inward = |a: f32, b: f32| [corner[0] + u[0] * a + v[0] * b, corner[1] + u[1] * a + v[1] * b];
        let tilt = (-u[1]).atan2(-u[0]);
        let around = |at: [f32; 2], q: Vec<[f32; 2]>| moved(&q, -at[0], -at[1]);
        let small = moved(&cut(26.0, 26.0, 6.0, 9), -13.0, -13.0);
        Some(match place.as_str() {
            "corner" => CloseMark { at: inward(CORNER, CORNER), tilt, under: vec![], lit: small, ink: paper() },
            "rim" => {
                let at = inward(15.0, 15.0);
                let patch = around(at, vec![inward(37.0, -0.5), inward(-0.5, -0.5), inward(-0.5, 34.0), inward(29.0, 30.0)]);
                CloseMark { at, tilt, under: vec![(patch.clone(), paper())], lit: inflate(&patch, -3.0), ink: black() }
            }
            "bar" => CloseMark { at: bar, tilt: -BAR_TILT.to_radians(), under: vec![], lit: small, ink: black() },
            "slab" => {
                let (win_w, _) = crate::win();
                let at = inward(8.0, 8.0);
                let at = [at[0].min(win_w - 24.0 - x0), at[1].max(22.0 - y0)];
                let face = moved(&cut(32.0, 27.0, 8.0, 5), -16.0, -13.5);
                let rim = inflate(&face, 2.0);
                CloseMark { at, tilt: 0.0, under: vec![(moved(&rim, 3.0, 3.0), black()), (rim, paper()), (face.clone(), black())], lit: face, ink: paper() }
            }
            p => panic!("P5_X={p}"),
        })
    }

    fn draw(self, s: &S) -> El {
        /// The box that takes the pointer.
        const HIT: f32 = 32.0;
        let (hov, prs) = hp(s, "d-close");
        let hov = hov.clamp(0.0, 1.0);
        let m = HIT / 2.0;
        let mut sh = self.under.iter().fold(Shape::new(), |sh, (q, c)| sh.fill(moved(q, m, m), *c));
        if hov > 0.01 {
            sh = sh.fill(moved(&self.lit, m, m), red().alpha(hov));
        }
        let mix = |a: f32, b: f32| a + (b - a) * hov;
        let (a, b) = (self.ink, paper());
        let ink = Color { r: mix(a.r, b.r), g: mix(a.g, b.g), b: mix(a.b, b.b), a: 1.0 };
        for d in [[1.0, 1.0], [1.0, -1.0]] {
            let end = |k: f32| turned(&[[m + d[0] * k, m + d[1] * k]], self.tilt, m, m)[0];
            sh = sh.line(end(-5.0), end(5.0), 2.8, LineCap::Butt, ink);
        }
        let mark = el().size(HIT, HIT).child(layer(sh, HIT, HIT)).scale(1.0 - 0.1 * prs).instant_changes();
        interactive(mark, "d-close".into(), close_dialog).pin(Some(self.at[0] - m), Some(self.at[1] - m), None, None)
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
    let x_place = env("P5_X");
    let x_on_bar = x_place.as_deref() == Some("bar");
    // The × on the bar takes its right end; its title wraps before it.
    let bar_w = if x_on_bar { w - 4.0 } else { w - 38.0 };
    let title_w = bar_w - if x_on_bar { 28.0 + 30.0 } else { 28.0 };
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
    let (title_el, title_h) = title(font, words, title_w, black(), name_ink);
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
        let mut sh = Shape::new();
        if let Some(d) = bar_shadow(st.opt) {
            sh = sh.fill(moved(&quad, d, d), black());
        }
        sh = sh.fill(quad, paper());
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
    let close = match CloseMark::of(&quads, {
        let end = turned(&[[bar_w - 23.0, bar_h / 2.0 - 1.0]], -BAR_TILT.to_radians(), bar_w / 2.0, bar_h / 2.0)[0];
        [end[0], end[1] + bar_y]
    }, (x0, y0)) {
        Some(mark) => mark.draw(s),
        None => at(interactive(close, "d-close".into(), close_dialog), w - 26.0, close_y),
    };

    let line = |t: &str, c: Color, room: f32, h: f32| {
        row().w(room).h(h).items_center().child(text(t.to_owned()).font(lk.body).color(c).truncate_middle().shrink().min_w(0.0))
    };
    let muted = hex(if matches!(st.opt, 25 | 28..=34) { "#dedede" } else { "#f4f2ec" });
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
    let by_rune = env("P5_CLOSE").as_deref() == Some("rune");
    let root = el().w(win_w).h(win_h);
    if by_rune && lf.is_err() {
        // Gone from the tree: Rune draws it leaving.
        return root;
    }
    let leaves = |e: El, key: &str, t: Transition, exit: f32| {
        if by_rune { e.key(key.to_owned()).transition(t).transition_motion(Anim::INSTANT, Curve::tween(exit, Easing::EASE_IN)) } else { e }
    };
    let root = root.child(leaves(dialog_scrim(s, 21, pose.scrim), "d-scrim", Transition::opacity(), 0.2));
    let edge = Edge::of(st.opt, seed(st)).fitted(&quads, (x0, y0), win);
    let card = [posed_slabs(&quads, &pose, edge, (x0, y0)), at(content, x0, y0)];
    let root = if as_one {
        // The dialog's middle is the window's, which is what the transform turns about.
        let k = within(one_scale(lf), &quads, edge.reach(), (x0, y0));
        let whole = card.into_iter().fold(el().size(win_w, win_h), El::child);
        let whole = whole.transform_matrix([k, 0.0, 0.0, k, 0.0, 0.0]).pixel_snap(false).instant_changes();
        root.child(leaves(at(whole, 0.0, 0.0), "d-whole", Transition::scale(0.6), 0.13))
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
/// gives way together, where round 5's pose stopped each corner on its own. `edge` is how far the
/// slabs' edge goes past them: up and left, down and right.
fn within(k: f32, quads: &[Quad; 2], edge: [f32; 2], (x0, y0): (f32, f32)) -> f32 {
    /// The snap's highest.
    const MOST: f32 = 0.0545;
    let (win_w, win_h) = crate::win();
    let half = |p: f32, win: f32| (win / 2.0 - p + edge[0]).max(p - win / 2.0 + edge[1]) / (win / 2.0 - 2.0);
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

/// Round 8: what edges the two slabs, drawn from them as they lie in each frame, so it opens and
/// closes with them. Each is one edge round the pair, never one between the slabs.
#[derive(Clone, Copy, Debug)]
enum Kind {
    None,
    /// A hard black shadow.
    Shadow,
    /// The buttons' frame: an off-white line and a hard black shadow.
    Frame,
    /// The game's dialogs: an off-white rim of uneven width, with or without a black band round it.
    Rim {
        seed: u32,
        band: bool,
    },
    /// The default button's coloured copy, in red: a black band, and a copy of the pair behind it.
    Copy,
}

#[derive(Clone, Copy, Debug)]
struct Edge {
    kind: Kind,
    /// All its widths' scale: under 1 where the window has no room for it.
    k: f32,
}

impl Edge {
    fn of(opt: u8, seed: u32) -> Edge {
        let kind = match opt {
            30 => Kind::Shadow,
            31 => Kind::Frame,
            32 => Kind::Rim { seed, band: true },
            34 => Kind::Rim { seed, band: false },
            33 => Kind::Copy,
            _ => Kind::None,
        };
        Edge { kind, k: 1.0 }
    }

    /// How far it goes past the slabs: up and left, down and right.
    fn reach(self) -> [f32; 2] {
        let r: [f32; 2] = match self.kind {
            Kind::None => [0.0, 0.0],
            Kind::Shadow => [0.0, 11.0],
            Kind::Frame => [2.5, 11.0],
            Kind::Rim { .. } => [11.5, 11.5],
            Kind::Copy => [3.0, 11.0],
        };
        r.map(|v| v * self.k)
    }

    /// Its size where the slabs lie this near the window's edge: it stops 2 points short of it.
    fn fitted(self, quads: &[Quad; 2], (x0, y0): (f32, f32), (win_w, win_h): (f32, f32)) -> Edge {
        let room = quads.iter().flatten().fold([f32::MAX; 2], |r, p| {
            let (x, y) = (x0 + p[0], y0 + p[1]);
            [r[0].min(x).min(y), r[1].min(win_w - x).min(win_h - y)]
        });
        let k = room.iter().zip(self.reach()).map(|(room, want)| (room - 2.0) / want.max(1e-3)).fold(1.0, f32::min);
        Edge { k: k.max(0.0), ..self }
    }

    /// The slabs with it: each colour's two quads, from the bottom up.
    fn layers(self, slabs: &[Vec<[f32; 2]>; 2]) -> Vec<([Vec<[f32; 2]>; 2], Color)> {
        let k = self.k;
        let both = |f: &dyn Fn(usize, &[[f32; 2]]) -> Vec<[f32; 2]>| [f(0, &slabs[0]), f(1, &slabs[1])];
        let mut under = match self.kind {
            Kind::None => vec![],
            Kind::Shadow => vec![(both(&|_, q| moved(q, 11.0 * k, 11.0 * k)), black())],
            Kind::Frame => {
                vec![(both(&|_, q| moved(&inflate(q, 2.5 * k), 8.5 * k, 8.5 * k)), black()), (both(&|_, q| inflate(q, 2.5 * k)), paper())]
            }
            Kind::Rim { seed, band } => {
                let rim = |i: usize, q: &[[f32; 2]], more: f32| {
                    let r = |n: usize| noise(seed.wrapping_mul(7717).wrapping_add((n + 8 * i) as u32));
                    // Each side is thin at one end and thick at the other.
                    let ends = std::array::from_fn(|s| {
                        let (thin, thick) = (1.5 + r(s), 4.5 + 3.0 * r(s + 4));
                        let e = if (s + seed as usize).is_multiple_of(2) { [thin, thick] } else { [thick, thin] };
                        e.map(|v| (v + more) * k)
                    });
                    widened(q, ends)
                };
                let black_band = band.then(|| (both(&|i, q| rim(i, q, 4.0)), black()));
                black_band.into_iter().chain([(both(&|i, q| rim(i, q, 0.0)), paper())]).collect()
            }
            Kind::Copy => {
                let copy = |i: usize, q: &[[f32; 2]]| {
                    let mut c = moved(&inflate(q, 3.0 * k), 8.0 * k, 8.0 * k);
                    if i == 0 {
                        // The upper one's starts further in: where that slab sticks out at the left,
                        // its copy would show under the step as a stray red chip.
                        let part = 60.0 / (c[1][0] - c[0][0]);
                        let along = |a: [f32; 2], b: [f32; 2]| [a[0] + (b[0] - a[0]) * part, a[1] + (b[1] - a[1]) * part];
                        (c[0], c[3]) = (along(c[0], c[1]), along(c[3], c[2]));
                    }
                    c
                };
                vec![(both(&copy), red()), (both(&|_, q| inflate(q, 3.0 * k)), black())]
            }
        };
        under.push((slabs.clone(), hex(GREY)));
        under
    }
}

/// How far down and right the title bar's black shadow falls, if it has one.
fn bar_shadow(opt: u8) -> Option<f32> {
    (opt == 30).then_some(4.0)
}

/// A clockwise quad with each side moved out, by one distance at its start and another at its end.
fn widened(q: &[[f32; 2]], ends: [[f32; 2]; 4]) -> Vec<[f32; 2]> {
    let side = |i: usize| {
        let (a, b) = (q[i], q[(i + 1) % 4]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dy).max(1e-4);
        let out = |p: [f32; 2], d: f32| [p[0] + dy / l * d, p[1] - dx / l * d];
        (out(a, ends[i][0]), out(b, ends[i][1]))
    };
    (0..4)
        .map(|i| {
            let ((a, b), (c, d)) = (side((i + 3) % 4), side(i));
            let (r, s) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
            let t = ((c[0] - a[0]) * s[1] - (c[1] - a[1]) * s[0]) / (r[0] * s[1] - r[1] * s[0]);
            [a[0] + r[0] * t, a[1] + r[1] * t]
        })
        .collect()
}

/// The two slabs over the window, in round 5's pop-in.
fn posed_slabs(quads: &[Quad; 2], pose: &StackPose, edge: Edge, (x0, y0): (f32, f32)) -> El {
    let (win_w, win_h) = crate::win();
    let posed = std::array::from_fn(|i| {
        let (q, (k, turn)) = (&quads[i], pose.slabs[i]);
        let mid = |i: usize| q.iter().map(|p| p[i]).sum::<f32>() / 4.0;
        let (cx, cy) = (mid(0), mid(1));
        let place = |p: [f32; 2]| {
            let (x, y) = (x0 + cx + (p[0] - cx) * k, y0 + cy + (p[1] - cy) * k);
            [x.clamp(2.0, win_w - 2.0), y.clamp(2.0, win_h - 2.0)]
        };
        turned(q, turn, cx, cy).into_iter().map(place).collect::<Vec<_>>()
    });
    let sh = edge.layers(&posed).into_iter().fold(Shape::new(), |sh, ([upper, lower], c)| sh.fill(upper, c).fill(lower, c));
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

#[cfg(test)]
mod tests {
    use super::*;

    /// At rest, for any shape: the edge stays in the window, and the slabs lie on all of its rim.
    #[test]
    fn the_edges_fit() {
        for win in [(960.0, 600.0), (640.0, 320.0)] {
            for (w, h) in [(484.0, 160.0), (300.0, 96.0), (win.0 - 2.0 * ROOM[0], win.1 - 2.0 * ROOM[1])] {
                let at = ((win.0 - w) / 2.0, (win.1 - h) / 2.0);
                for seed in 0..3000 {
                    let quads = slabs(&Recipe::seeded(seed), Content { w, h, top: [16.0, 0.0] }, &CLOSE, win);
                    let placed = quads.map(|q| moved(&q, at.0, at.1));
                    for opt in 30..=34 {
                        let what = format!("option {opt}, seed {seed}, {w} × {h} in {win:?}");
                        let layers = Edge::of(opt, seed).fitted(&quads, at, win).layers(&placed);
                        for p in layers.iter().flat_map(|(two, _)| two.iter().flatten()) {
                            assert!(p[0] >= 0.0 && p[0] <= win.0 && p[1] >= 0.0 && p[1] <= win.1, "{p:?} is off the window: {what}");
                        }
                        if opt == 32 || opt == 34 {
                            let rim = &layers[usize::from(opt == 32)].0;
                            for (rim, slab) in rim.iter().zip(&placed) {
                                for (i, p) in (0..4).flat_map(|i| slab.iter().map(move |p| (i, p))) {
                                    let (a, b) = (rim[i], rim[(i + 1) % 4]);
                                    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                                    let depth = (dx * (p[1] - a[1]) - dy * (p[0] - a[0])) / dx.hypot(dy);
                                    assert!(depth > 0.5, "the rim is {depth} wide: {what}");
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
