//! Rune hit-tests a turned, leaned or scaled element by its drawn shape, not by its upright box
//! (ADR 0016): a style's button may tilt, and its corners then take no clicks that miss it.

use rune::{Color, El, Env, Runtime, Shape, canvas, el};

/// The presses counted, and how the button is drawn.
struct Presses(u32, fn(El) -> El);

const W: f32 = 120.0;
const H: f32 = 40.0;
/// Where the button's upright box sits in the window.
const AT: (f32, f32) = (140.0, 130.0);

/// The window with `shape` applied to a W×H button at [`AT`], and a press on it counted.
fn runtime(shape: fn(El) -> El) -> Runtime<Presses> {
    fn view(s: &Presses, _: &mut rune::Cx<Presses>) -> El {
        let b = el().key("b").size(W, H).fill(Color::WHITE).on_press(|s: &mut Presses| s.0 += 1);
        el().w_full().h_full().child((s.1)(b).absolute(AT.0, AT.1))
    }
    let mut rt = Runtime::new(Presses(0, shape), view, (400.0, 300.0), Env { system_dark: true, scale: 1.0 });
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    rt
}

fn click(rt: &mut Runtime<Presses>, x: f32, y: f32) -> bool {
    let before = rt.state.0;
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x, y);
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
    rt.state.0 > before
}

/// The box's corner, `inset` points in from it, and its centre.
fn corner(inset: f32) -> (f32, f32) {
    (AT.0 + inset, AT.1 + inset)
}
fn centre() -> (f32, f32) {
    (AT.0 + W / 2.0, AT.1 + H / 2.0)
}

#[test]
fn a_turned_button_takes_presses_only_inside_its_turned_shape() {
    // Turned 0.5 rad (about 29°) clockwise about its centre: its bottom-left box corner is
    // 24 points outside it.
    let mut rt = runtime(|b| b.rotate(0.5));
    let (x, y) = (AT.0 + 2.0, AT.1 + H - 2.0);
    assert!(!click(&mut rt, x, y), "a click on the upright box's corner, outside the turned shape, misses");
    let (x, y) = centre();
    assert!(click(&mut rt, x, y), "a click on its centre presses it");
    // Below the upright box, but inside the turned shape: a point along its long axis, turned.
    let (s, c) = 0.5f32.sin_cos();
    let (x, y) = (centre().0 + 50.0 * c, centre().1 + 50.0 * s);
    assert!(y > AT.1 + H, "the point is outside the upright box");
    assert!(click(&mut rt, x, y), "a click inside the turned shape, outside the upright box, presses it");
}

#[test]
fn a_leaned_button_takes_presses_only_inside_its_parallelogram() {
    // Leaned 0.5 rad: its top edge moves right by tan(0.5)·H ≈ 22 points, its bottom left.
    let mut rt = runtime(|b| b.slant(0.5));
    let (x, y) = corner(2.0);
    assert!(!click(&mut rt, x, y), "the top-left corner the lean cuts off misses");
    let (x, y) = centre();
    assert!(click(&mut rt, x, y));
}

#[test]
fn a_swollen_and_turned_button_takes_presses_by_its_drawn_shape() {
    let mut rt = runtime(|b| b.scale(1.08).rotate(0.1));
    // 108% of W reaches 4.8 points past each side of the upright box.
    let (x, y) = (AT.0 + W + 3.0, centre().1);
    assert!(click(&mut rt, x, y), "the swell past the box takes the press");
}

#[test]
fn a_canvas_shape_takes_presses_by_its_box() {
    // A triangle drawn in the box: Rune doesn't hit-test a drawn shape, only the element.
    let mut rt = runtime(|_| {
        let tri = vec![[0.0, H], [W / 2.0, 0.0], [W, H]];
        canvas(Shape::new().fill(tri, Color::WHITE)).key("b").size(W, H).on_press(|s: &mut Presses| s.0 += 1)
    });
    let (x, y) = corner(2.0);
    assert!(click(&mut rt, x, y), "the box's corner, outside the triangle, still takes the press");
}

mod probe {
    use rune::{Color, Drag, El, Env, Phase, Runtime, el};

    #[derive(Default)]
    struct St {
        presses: u32,
        downs: u32,
        ups: u32,
        with_drag: bool,
    }

    fn view(s: &St, _: &mut rune::Cx<St>) -> El {
        let mut b = el().key("b").size(100.0, 40.0).fill(Color::WHITE).focusable(true).on_press(|s: &mut St| s.presses += 1);
        if s.with_drag {
            b = b.on_drag(|s: &mut St, d: &mut Drag, _| match d.phase {
                Phase::Down => s.downs += 1,
                Phase::Up => s.ups += 1,
                _ => {}
            });
        }
        el().key("app").w_full().h_full().fill(Color::WHITE).child(b.absolute(50.0, 50.0))
    }

    #[test]
    fn probe_rune() {
        for with_drag in [false, true] {
            let mut rt = Runtime::new(St { with_drag, ..Default::default() }, view, (300.0, 200.0), Env { system_dark: true, scale: 1.0 });
            rt.frame(0.0);
            rt.frame(0.1);
            rt.pointer_move(60.0, 60.0);
            rt.frame(0.1);
            rt.pointer_down(60.0, 60.0);
            rt.frame(0.02);
            rt.pointer_move(120.0, 75.0);
            rt.frame(0.02);
            rt.pointer_up(120.0, 75.0);
            rt.frame(0.1);
            eprintln!("PROBE drag={with_drag} moved-inside presses={} downs={} ups={}", rt.state.presses, rt.state.downs, rt.state.ups);
            rt.pointer_down(60.0, 60.0);
            rt.frame(0.02);
            rt.pointer_move(250.0, 150.0);
            rt.frame(0.02);
            rt.pointer_move(70.0, 65.0);
            rt.frame(0.02);
            rt.pointer_up(70.0, 65.0);
            rt.frame(0.1);
            eprintln!("PROBE drag={with_drag} out-and-back presses={} downs={} ups={}", rt.state.presses, rt.state.downs, rt.state.ups);
        }
    }
}
