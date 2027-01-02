//! The stars on the poster's black shard ([SPEC: Ground and window](../../design/persona5/SPEC.md#ground-and-window)),
//! after the game's menu. `stars.wgsl` draws them on the graphics chip from one number, how far through its
//! cycle each star's outlines have travelled, out from its middle or in to it. That number is the window's
//! ([`Ui::turning`]): the shader is bound to it, so a picture of
//! theirs builds nothing once the panes stand where they are, and none is drawn while Phantom isn't the app in front. They're drawn only
//! in the [`strips`] the panes leave, and Rune keeps each as a picture until that number changes.
//!
//! Where nothing can run a shader (a machine without a graphics chip), the shard is plain black.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::LazyLock;

use rune::{El, ElementShader, Live, ShaderSpec, ShaderUniforms, el};

use super::backdrop::behind;
use super::palette::Palette;
use kit::Ui;

/// Seconds for a star's outlines to travel as far as from one to the next: twice the game's 178 frames (the
/// user, 2026-12-25: half its speed).
const CYCLE: f64 = 2.0 * 178.0 / 60.0;
/// Seconds from one picture to the next (the user, 2026-12-25).
const PICTURE: f64 = 1.0 / 15.0;

/// Each cell's brightness times two, plus one where the outlines travel in, repeated every twelve cells: spread
/// so that next to no neighbours share a brightness, and the two ways don't clump.
const SPREAD: [&[u8; 12]; 12] = [
    b"121530704725",
    b"646074372512",
    b"531430605126",
    b"063075372413",
    b"525652604726",
    b"712061471412",
    b"025753614275",
    b"502061431407",
    b"437535616372",
    b"742063434041",
    b"421751616373",
    b"752063430506",
];

static SHADER: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::new(include_str!("stars.wgsl")));

/// How long what covers the stars must have stood where it is before they aren't drawn under it, in seconds. It fades
/// in, and Rune says where it is only once it's drawn: clipped to that, a drag or a resize would show black where the
/// stars belong.
const SETTLES: f64 = 0.5;

/// Something opaque over the poster, as last laid out: a pane, or the status bar.
#[derive(Default)]
struct Cover {
    /// Its box, `[x, y, w, h]` in the window, and since when.
    rect: Option<([f32; 4], f64)>,
    /// How much of its box, from the top and the foot, may let the stars show: the paper's torn edges.
    torn: [f32; 2],
}

impl Cover {
    /// It's on its way since `now`.
    fn moved(&mut self, now: f64) {
        if let Some((_, since)) = &mut self.rect {
            *since = now;
        }
    }

    /// Whether it has stood where it is for long enough.
    fn stood(&self, now: f64) -> bool {
        self.rect.is_some_and(|(_, since)| now - since >= SETTLES)
    }

    /// What it hides all of, `[left, top, right, foot]`, once it has settled.
    fn hides(&self, now: f64) -> Option<[f32; 4]> {
        let ([x, y, w, h], _) = self.rect?;
        let [top, foot] = [y + self.torn[0], y + h - self.torn[1]];
        (self.stood(now) && foot > top).then_some([x, top, x + w, foot])
    }
}

/// What covers the window's stars: what the view being built has so far, which the poster takes: a window's background
/// is drawn after all that's in it ([`kit::backdrop::DrawBackdrop`]).
#[derive(Default)]
struct Covers(Vec<Rc<RefCell<Cover>>>);

const COVERS: &str = "\u{0}over the stars";
const STARS: &str = "\u{0}stars";

/// An element to put in what covers the stars, keyed `key`, as large as it: but for `torn` at its top and foot
/// it's opaque from side to side.
pub(super) fn covers(ui: &Ui, key: &str, torn: [f32; 2]) -> El {
    let cover = ui.local::<Cover>(&format!("{key}{COVERS}"));
    cover.borrow_mut().torn = torn;
    ui.local::<Covers>(COVERS).borrow_mut().0.push(cover.clone());
    let again = ui.turning_again(STARS);
    behind(el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).on_layout_any_exact(move |rect, tx| {
        let now = tx.clock();
        let stood = cover.borrow().stood(now);
        cover.borrow_mut().rect = Some((rect, now));
        // Until it has stood for as long again, the strips are worked out for each picture; if it hadn't, they already are.
        if stood { tx.retained_only(again.clone()) } else { tx.live_only() }
    }))
}

/// The parts of a `w` × `h` window whose stars show, `[left, top, right, foot]`: between what `hidden` says is
/// covered and beside it, from the shard's `edge` on. None overlap.
fn strips([w, h]: [f32; 2], edge: [f32; 2], mut hidden: Vec<[f32; 4]>) -> Vec<[f32; 4]> {
    hidden.sort_by(|a, b| a[1].total_cmp(&b[1]));
    let mut strips = Vec::new();
    let mut strip = |left: f32, top: f32, foot: f32| {
        // The shard reaches furthest to the left at the strip's foot or its top.
        let shard = [top, foot].map(|y| (edge[0] + (edge[1] - edge[0]) * y / h) * w);
        let left = left.max(shard[0].min(shard[1]).floor());
        if foot > top && w > left {
            strips.push([left, top, w, foot]);
        }
    };
    let mut from = 0.0;
    for [_, top, right, foot] in hidden {
        // On whole points, which a strip's edges stay on.
        let (top, right, foot) = (top.ceil().max(from), right.floor(), foot.floor().min(h));
        if foot <= top {
            continue;
        }
        strip(0.0, from, top);
        strip(right, top, foot);
        from = foot;
    }
    strip(0.0, from, h);
    strips
}

/// The window's stars, on black: `edge` is where the off-white shard ends at the window's top
/// and at its foot, in its widths from the left. They're drawn only where nothing opaque is over them, and kept as a
/// picture until the next, so a frame drawn for something else draws none.
pub(super) fn stars(pal: Palette, ui: &Ui, edge: [f32; 2]) -> El {
    let still = ui.reduced_motion();
    let Some((w, h)) = ui.window_size() else { return el() };
    let covers = std::mem::take(&mut ui.local::<Covers>(COVERS).borrow_mut().0);
    // In a window resized or zoomed, or one a pane opens or closes in, everything is about to move.
    let now = (w, h, covers.len());
    let changed = Cell::new(ui.local::<(f32, f32, usize)>(STARS).replace(now) != now);
    let host = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    behind(ui.turning(STARS, host, [CYCLE, PICTURE], move |at, now| {
        if changed.take() {
            covers.iter().for_each(|c| c.borrow_mut().moved(now));
        }
        let at = at.map(move |at, _| if still { -1.0 } else { at });
        // What covers them is on its way, and will have settled by one of the next pictures: the strips are others then.
        if !covers.iter().all(|c| c.borrow().stood(now)) {
            at.get();
        }
        let at = at.live(|at| at);
        let hidden = covers.iter().filter_map(|c| c.borrow().hides(now)).collect();
        let strip = |strip| field(pal, strip, [w, h], edge, &at);
        el().w_full().h_full().children(strips([w, h], edge, hidden).into_iter().map(strip))
    }))
}

/// The stars in `[left, top, right, foot]` of a `w` × `h` window, `at` in their cycle; below 0, the still picture.
fn field(pal: Palette, [left, top, right, foot]: [f32; 4], [w, h]: [f32; 2], edge: [f32; 2], at: &Live<f32>) -> El {
    let mut all = ShaderUniforms::new().live_f32(at).vec2(edge.map(|x| (1.0 - x) * w));
    for c in pal.star_lines.into_iter().flatten() {
        all = all.f32(f32::from(c) / 255.0);
    }
    let cells: Vec<u32> = SPREAD.iter().flat_map(|row| row.iter().map(|c| u32::from(c - b'0'))).collect();
    for eight in cells.chunks(8) {
        all = all.f32(eight.iter().rev().fold(0, |v, c| v << 3 | c) as f32);
    }
    let all = all.vec2([left - w, top]).f32(h);
    let drawn = el().w_full().h_full().fill(pal.bare_shard).shader(ElementShader::new(&*SHADER).uniforms(all));
    el().absolute(left, top).size(right - left, foot - top).instant_changes().cache().child(drawn)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHARD: [f32; 2] = [0.655, 0.335];

    /// A shader that never ends hangs the machine's graphics, so each loop counts from 0 to a number.
    #[test]
    fn every_loop_in_the_shader_ends() {
        let shader = include_str!("stars.wgsl");
        let code: Vec<&str> = shader.lines().map(|l| l.split("//").next().unwrap_or_default().trim()).collect();
        assert!(!code.iter().any(|l| l.contains("while") || l.starts_with("loop")));
        let loops: Vec<&str> = code.into_iter().filter(|l| l.contains("for (")).collect();
        assert_eq!(loops.len(), 5);
        for l in loops {
            let [from, to, step]: [&str; 3] = l.split(';').collect::<Vec<_>>().try_into().expect("three parts");
            let name = from.strip_prefix("for (var ").and_then(|f| f.strip_suffix(" = 0")).expect("from 0");
            let end = to.trim().strip_prefix(&format!("{name} < ")).expect("up to an end");
            let count = end.parse().ok().or_else(|| {
                let line = shader.lines().find(|l| l.starts_with(&format!("const {end}: i32 = ")))?;
                line.trim_end_matches(';').rsplit(' ').next()?.parse::<u32>().ok()
            });
            assert!(count.is_some_and(|n| n <= 6), "{l}");
            assert_eq!(step.trim(), format!("{name}++) {{"));
        }
    }

    /// Every point of the black shard is in one strip, unless it's covered: then in none.
    #[test]
    fn the_strips_are_the_shard_but_for_what_covers_it() {
        let covers = [
            vec![],
            vec![[18.0, 70.0, 942.0, 300.0]],
            // In any order; the last reaches the window's foot.
            vec![[18.0, 324.0, 942.0, 550.0], [18.0, 70.5, 942.0, 300.5], [0.0, 569.0, 960.0, 600.0]],
            // Two that overlap.
            vec![[18.0, 70.0, 942.0, 300.0], [18.0, 290.0, 942.0, 400.0]],
        ];
        for hidden in covers {
            let strips = strips([960.0, 600.0], SHARD, hidden.clone());
            for (x, y) in (0..960).step_by(3).flat_map(|x| (0..600).map(move |y| (x as f32 + 0.5, y as f32 + 0.5))) {
                let within = |[left, top, right, foot]: &[f32; 4]| (*left..*right).contains(&x) && (*top..*foot).contains(&y);
                let times = strips.iter().filter(|s| within(s)).count();
                assert!(times <= 1, "{hidden:?}: {x}, {y} is drawn {times} times");
                let shard = x > (SHARD[0] + (SHARD[1] - SHARD[0]) * y / 600.0) * 960.0;
                // A covered row's edge falls within a point.
                let covered = hidden.iter().any(|[left, top, right, foot]| x >= *left && x < *right && y > top - 1.0 && y < foot + 1.0);
                assert!(times == 1 || !shard || covered, "{hidden:?}: {x}, {y} shows no stars");
            }
        }
    }

    /// What's still fading in, or just moved, hides nothing yet.
    #[test]
    fn a_pane_hides_the_stars_once_it_stands() {
        let cover = |rect| Cover { rect, torn: [8.0, 4.0] };
        let at = Some(([18.0, 60.0, 924.0, 200.0], 10.0));
        assert_eq!(cover(None).hides(99.0), None, "not laid out");
        assert_eq!(cover(at).hides(10.0 + SETTLES / 2.0), None);
        assert_eq!(cover(at).hides(10.0 + SETTLES), Some([18.0, 68.0, 942.0, 256.0]));
    }
}
