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

/// A text field turned about its middle, as Phantom Thieves' palette has its search bar: Rune finds the letter under
/// the pointer, and puts the caret, by the field as it's drawn.
mod field {
    use rune::{Color, El, Env, Runtime, TextEdit, el};
    use rune_kit::{Kit, TextInput};

    const W: f32 = 240.0;
    const H: f32 = 36.0;
    const AT: (f32, f32) = (80.0, 130.0);

    struct St {
        edit: TextEdit,
        turn: f32,
    }

    fn view(s: &St, _: &mut rune::Cx<St>) -> El {
        let mut k = Kit::neutral(false);
        k.c.text_base = Color::BLACK;
        let field = TextInput::new(&s.edit).label("Field").width(None).height(H).plain().on_edit(|s: &mut St| &mut s.edit).build(&k);
        let field = el().size(W, H).child(field).rotate(s.turn).absolute(AT.0, AT.1);
        el().key("app").w_full().h_full().fill(Color::WHITE).child(field)
    }

    fn holding(text: &str, turn: f32) -> Runtime<St> {
        let mut rt = Runtime::new(St { edit: TextEdit::new(text), turn }, view, (400.0, 300.0), Env { system_dark: false, scale: 2.0 });
        // Steady, so Rune paints it in the window; it leaves only a blinking one to the system.
        rt.set_system_caret_blink(None);
        rt.window_focus(true);
        rt.frame(1.0 / 60.0);
        rt
    }

    /// Where the field's own point `x`, `y` is in the window.
    fn at(x: f32, y: f32, turn: f32) -> (f32, f32) {
        let (sin, cos) = turn.sin_cos();
        let (dx, dy) = (x - W / 2.0, y - H / 2.0);
        (AT.0 + W / 2.0 + dx * cos - dy * sin, AT.1 + H / 2.0 + dx * sin + dy * cos)
    }

    /// A drag from the field's `from` to its `to`, along its middle: what's selected.
    fn drag(rt: &mut Runtime<St>, from: f32, to: f32) -> (usize, usize) {
        let turn = rt.state.turn;
        // Long after the last press, so it's no double-click.
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
        let (x, y) = at(from, H / 2.0, turn);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(1.0 / 60.0);
        let (x, y) = at(to, H / 2.0, turn);
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        (rt.state.edit.anchor, rt.state.edit.focus)
    }

    #[test]
    fn a_press_in_a_turned_field_lands_on_the_letter_under_it() {
        const TEXT: &str = "Reveal in Finder, WiM il";
        let mut level = holding(TEXT, 0.0);
        let wanted: Vec<_> =
            (0..58).map(|i| 4.0 * i as f32 + 2.0).map(|x| (x, drag(&mut level, x, x), drag(&mut level, x, 120.0))).collect();
        let met: std::collections::BTreeSet<_> = wanted.iter().map(|w| w.1.1).collect();
        assert!(met.len() > 18, "the presses reach most letters: {met:?}");
        for turn in [-0.012, 0.3, -0.8] {
            let mut rt = holding(TEXT, turn);
            for (x, press, dragged) in &wanted {
                assert_eq!(drag(&mut rt, *x, *x), *press, "turned {turn}, pressed at {x}");
                assert_eq!(drag(&mut rt, *x, 120.0), *dragged, "turned {turn}, dragged from {x}");
            }
        }
    }

    /// Rune paints a turned field level in a layer of its own, the letters and the caret alike, and turns the layer.
    #[test]
    fn the_caret_in_a_turned_field_is_turned_with_it() {
        // Blanks, so the caret is all there is to see.
        const BLANK: &str = "\u{2003}\u{2003}\u{2003}\u{2003}\u{2003}\u{2003}\u{2003}\u{2003}";
        for x in [20.0, 60.0, 100.0] {
            // What's painted: the background, the layer of a turned one, the caret.
            let painted = |turn: f32| -> Vec<[f32; 4]> {
                let mut rt = holding(BLANK, turn);
                drag(&mut rt, x, x);
                rt.instances.iter().filter_map(|i| i.quad_bounds()).collect()
            };
            let [_, level] = painted(0.0)[..] else { panic!("{:?}", painted(0.0)) };
            assert!((level[0] / 2.0 - AT.0 - x).abs() < 12.0 && level[2] - level[0] < 12.0, "{level:?}");
            for turn in [-0.012, 0.3, -0.8] {
                let [_, layer, caret] = painted(turn)[..] else { panic!("turned {turn}: {:?}", painted(turn)) };
                assert_eq!(caret, level, "turned {turn}: where it is in the level field");
                for (x, y) in [(0.0, 0.0), (W, 0.0), (0.0, H), (W, H)].map(|(x, y)| at(x, y, turn)) {
                    let (x, y) = (x * 2.0, y * 2.0);
                    let around = layer[0] <= x + 0.1 && x <= layer[2] + 0.1 && layer[1] <= y + 0.1 && y <= layer[3] + 0.1;
                    assert!(around, "turned {turn}: {layer:?} holds the field's turned corner {x}, {y}");
                }
            }
        }
    }
}
