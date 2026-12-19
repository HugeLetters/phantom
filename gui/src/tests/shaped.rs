//! Rune hit-tests a turned, leaned or scaled element by its drawn shape, not by its upright box
//! (ADR 0016): a style's button may tilt, and its corners then take no clicks that miss it. What
//! a child drawn past its button does: hover reaches the button, a press doesn't, which is why
//! the wiring's `reach` puts the press on such a child itself.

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

/// A W×H button at [`AT`] that takes the press, drawing nothing of its own, with `child` in it.
fn holding(child: fn() -> El) -> Runtime<Presses> {
    fn view(s: &Presses, _: &mut rune::Cx<Presses>) -> El {
        let b = el().key("b").size(W, H).on_press(|s: &mut Presses| s.0 += 1);
        el().w_full().h_full().child((s.1)(b).absolute(AT.0, AT.1))
    }
    fn with(b: El) -> El {
        b.child(CHILD.with(|c| (c.get().expect("a child"))()))
    }
    thread_local! {
        static CHILD: std::cell::Cell<Option<fn() -> El>> = const { std::cell::Cell::new(None) };
    }
    CHILD.with(|c| c.set(Some(child)));
    let mut rt = Runtime::new(Presses(0, with), view, (400.0, 300.0), Env { system_dark: true, scale: 1.0 });
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    rt
}

#[test]
fn a_child_drawn_past_its_button_takes_no_press_for_it_and_the_buttons_own_box_does() {
    // Rune's hit area for a press is the pressed element's own shape: a child swollen past it,
    // filled or not, doesn't widen it; a child leaned or shrunk inside it doesn't narrow it.
    let past = (AT.0 + W + 8.0, centre().1);
    for child in [|| el().size(W, H).fill(Color::WHITE).scale(1.3), || el().size(W, H).scale(1.3)] {
        let mut rt = holding(child);
        assert!(!click(&mut rt, past.0, past.1), "past the box, on the swollen child, misses");
    }
    let (x, y) = corner(2.0);
    for child in [|| el().size(W, H).fill(Color::WHITE).slant(0.5), || el().size(W, H).fill(Color::WHITE).scale(0.8).inert()] {
        let mut rt = holding(child);
        assert!(click(&mut rt, x, y), "the box's corner, which the child leaves, still presses it");
    }
}

/// How a child that takes the pointer reaches its button: hover does, a press doesn't.
mod reaching {
    use rune::{Color, El, Env, Runtime, el};

    #[derive(Default)]
    struct St {
        presses: u32,
        hovered: bool,
        child: u8,
    }

    fn view(s: &St, _: &mut rune::Cx<St>) -> El {
        let child = el().size(100.0, 40.0).fill(Color::WHITE).scale(1.3);
        let child = match s.child {
            0 => child.on_hover_change(|_: &mut St, _: bool, _: &mut rune::Tx| {}),
            1 => child.hit(),
            _ => child,
        };
        let b = el()
            .key("b")
            .size(100.0, 40.0)
            .on_press(|s: &mut St| s.presses += 1)
            .on_hover_change(|s: &mut St, h: bool, _: &mut rune::Tx| s.hovered = h)
            .child(child);
        el().key("app").w_full().h_full().child(b.absolute(100.0, 100.0))
    }

    /// Hovered, and pressed, with the pointer at `x`, `y`.
    fn at(child: u8, x: f32, y: f32) -> (bool, u32) {
        let mut rt = Runtime::new(St { child, ..Default::default() }, view, (400.0, 300.0), Env { system_dark: true, scale: 1.0 });
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        let hovered = rt.state.hovered;
        rt.pointer_down(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(x, y);
        for _ in 0..5 {
            rt.frame(1.0 / 60.0);
        }
        (hovered, rt.state.presses)
    }

    #[test]
    fn a_child_past_its_button_that_takes_the_pointer_hovers_the_button_but_takes_no_press_for_it() {
        // 1.3 × 100 reaches 15 points past either side: x 215 at most.
        let past = (208.0, 120.0);
        assert_eq!(at(0, past.0, past.1), (true, 0), "a child with a hover handler: the button is hovered, not pressed");
        assert_eq!(at(1, past.0, past.1), (true, 0), "a hit child: the same");
        assert_eq!(at(2, past.0, past.1), (false, 0), "a child that takes nothing: neither");
    }
}
