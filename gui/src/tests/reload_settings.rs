//! What Settings is built from in Full Moon and Dark Hour (#12): the small round buttons and swatches in every state, an
//! open dropdown, the picker's fields and a card's edge, in both Tones.

use std::rc::Rc;

use rune::{Color, El, Env, Runtime, el, oklch};

use super::{FRAME, wait};
use crate::style::reload::{BOTH, DARK, LIGHT, PRIMARY, TONE};
use crate::style::setting::{Rgb, Space, Value};
use crate::style::{Look, ThemeHalf};
use crate::ui::{HalfChip, Icon, Locals, Swatch, Ui};
use kit::{PickerData, PickerField};

type Draws = Rc<dyn Fn(&Ui) -> El>;

struct Window {
    ui: Ui,
    locals: Locals,
    draws: Draws,
}

/// Where the middle of what's tested is, on whole points.
const AT: f32 = 60.0;

fn view(s: &Window, cx: &mut rune::Cx<Window>) -> El {
    s.locals.begin();
    let ui = s.ui.in_window(&s.locals);
    ui.motion(cx);
    let part = rune::row().absolute(0.0, 0.0).size(2.0 * AT, 2.0 * AT).center().child((s.draws)(&ui));
    el().key("root").size(400.0, 2.0 * AT).fill(ui.tokens().c.bg_base).child(part)
}

fn window(ui: &Ui, draws: impl Fn(&Ui) -> El + 'static) -> Runtime<Window> {
    let state = Window { ui: ui.clone(), locals: Locals::default(), draws: Rc::new(draws) };
    let mut rt = Runtime::new(state, view, (400.0, 2.0 * AT), Env { system_dark: true, scale: 2.0 });
    rt.poll = Some(|s: &mut Window, now, tx| s.locals.poll(now, tx));
    rt.update(|_, tx| crate::style::add_fonts(tx));
    rt.window_focus(true);
    wait(&mut rt, 0.3);
    rt
}

/// Both styles in both Tones, as they are and with another primary color, each with its name.
fn looks() -> Vec<(String, Ui)> {
    let mut looks = Vec::new();
    for style in BOTH {
        for tone in [DARK, LIGHT] {
            for main in [None, Some("#9a4dff")] {
                let mut half = ThemeHalf::defaults(style);
                assert!(half.settings.set(TONE, Value::Choice(tone)));
                assert!(half.settings.set(PRIMARY, Value::Color(main.and_then(|main| Rgb::parse(main, Space::Srgb)))));
                looks.push((format!("{style}, {tone}, {main:?}"), Look::build(&half).ui));
            }
        }
    }
    looks
}
/// The pixels of the window, each by where it is from [`AT`].
struct Pixels {
    data: Vec<u8>,
    wide: usize,
}

impl Pixels {
    fn of(rt: &mut Runtime<Window>) -> Pixels {
        let pixels = rt.capture_subtree_pixels("root").expect("it draws on the CPU");
        Pixels { data: pixels.rgba().to_vec(), wide: pixels.size().0 as usize }
    }

    fn at(&self, [x, y]: [f32; 2]) -> [u8; 3] {
        let [x, y] = [x, y].map(|v| ((AT + v) * 2.0) as usize);
        let i = (y * self.wide + x) * 4;
        [self.data[i], self.data[i + 1], self.data[i + 2]]
    }

    fn is(&self, at: [f32; 2], color: Color) -> bool {
        self.at(at).iter().zip(Rgb::of(color).srgb()).all(|(a, b)| a.abs_diff(b) <= 6)
    }

    /// Whether every pixel nearer than `r` to the middle is as in `other`.
    fn same_within(&self, other: &Pixels, r: f32) -> bool {
        let steps = || (-26..26).map(|i| i as f32 / 2.0);
        steps()
            .flat_map(|y| steps().map(move |x| [x, y]))
            .filter(|[x, y]| (x + 0.25).hypot(y + 0.25) < r)
            .all(|at| self.at(at) == other.at(at))
    }
}

/// In the middle of a frame's or the tight ring's line, at the left; and of the copy that comes out at the upper right.
const FRAME_AT: [f32; 2] = [-9.9, 0.0];
const RING_AT: [f32; 2] = [-12.8, 0.0];
const COPY_AT: [f32; 2] = [8.7, -9.5];

fn point_at(rt: &mut Runtime<Window>, on: bool) {
    if on {
        rt.pointer_move(AT, AT)
    } else {
        rt.pointer_move(390.0, 5.0)
    }
    wait(rt, 0.4);
}

fn focus(rt: &mut Runtime<Window>, key: &'static str, on: bool) {
    rt.update(move |_, tx| if on { tx.focus(key, true) } else { tx.blur() });
    wait(rt, 0.4);
}

/// The colors a saved theme's page and sign have.
fn theirs() -> [Color; 2] {
    [oklch(0.95, 0.05, 80.0), oklch(0.3, 0.1, 30.0)]
}

fn theme_chip(ui: &Ui, in_use: bool) -> El {
    let [page, text] = theirs();
    let chip = HalfChip { glyph: Icon::Light, pages: vec![page], texts: vec![text], accent: Color::BLACK, in_use, help: "Use it".into() };
    ui.half_chip("it".into(), chip, false, Box::new(|_: &mut Window| ()))
}

fn icon_chip(ui: &Ui, in_use: bool) -> El {
    ui.icon_chip("it".into(), Some(false), [(Color::BLACK, Color::BLACK); 2], in_use, "Use it".into(), |_: &mut Window| ())
}

fn swatch(ui: &Ui, by_hand: bool, open: bool) -> El {
    let color = Swatch { color: theirs()[0], by_hand, dark: false };
    ui.color_swatch("it".into(), color, open, "Color", "A color".into(), |_: &mut Window| ())
}

/// In use, under the pointer and with the keyboard are three marks in three places, and each shows whatever the others do.
#[test]
fn a_round_button_shows_in_use_the_pointer_and_the_keyboard_apart() {
    type Part = fn(&Ui, bool) -> El;
    let parts: [(&str, Part); 3] =
        [("a theme's", theme_chip), ("an icon's", icon_chip), ("a swatch", |ui, white| swatch(ui, white, false))];
    for (look, ui) in looks() {
        // White, or dark by day: what's chosen is drawn in it everywhere, and so is the ring.
        let white = ui.tokens().c.border_focus;
        for (what, part) in parts {
            for in_use in [false, true] {
                let mut rt = window(&ui, move |ui| part(ui, in_use));
                let rest = Pixels::of(&mut rt);
                assert_eq!(rest.is(FRAME_AT, white), in_use, "{look}: {what}, in use: {in_use}: {:?}", rest.at(FRAME_AT));
                focus(&mut rt, "it", true);
                let focused = Pixels::of(&mut rt);
                assert!(!rest.is(RING_AT, white) && focused.is(RING_AT, white), "{look}: {what} has a ring: {:?}", focused.at(RING_AT));
                assert!(focused.same_within(&rest, 10.5), "{look}: {what} is under its ring as it was");
                focus(&mut rt, "it", false);
                point_at(&mut rt, true);
                let hovered = Pixels::of(&mut rt);
                // A press on a button in use does nothing, so the pointer brings nothing; a color set by hand is still picked.
                let brings = !in_use || what == "a swatch";
                assert_eq!(hovered.at(COPY_AT) != rest.at(COPY_AT), brings, "{look}: {what}, in use: {in_use}");
                assert!(hovered.same_within(&rest, 10.0), "{look}: {what} doesn't change itself");
            }
        }
    }
}

#[test]
fn whats_in_the_middle_keeps_its_own_color() {
    for (look, ui) in looks() {
        for white in [false, true] {
            // Between the sun's rays, and anywhere on a swatch.
            let mut rt = window(&ui, move |ui| theme_chip(ui, white));
            assert!(Pixels::of(&mut rt).is([-3.1, -7.1], theirs()[0]), "{look}: a theme's page");
            let mut rt = window(&ui, move |ui| swatch(ui, white, false));
            assert!(Pixels::of(&mut rt).is([0.0, 0.0], theirs()[0]), "{look}: a color");
        }
    }
}

/// ◐ over a theme with a light half and a dark one is solid on both, each side in its own half's ink; over one whose halves
/// are alike its Dark side is hollow, as the sign is everywhere.
#[test]
fn a_themes_both_halves_sign_is_parted_where_its_pages_are() {
    let [light, dark] = theirs();
    for (look, ui) in looks() {
        for (pages, texts, middle) in [([light, dark], [dark, light], light), ([dark, dark], [light, light], dark)] {
            let chip = move |ui: &Ui| {
                let (pages, texts) = (pages.to_vec(), texts.to_vec());
                let chip = HalfChip { glyph: Icon::Both, pages, texts, accent: Color::BLACK, in_use: false, help: "Use it".into() };
                ui.half_chip("it".into(), chip, false, Box::new(|_: &mut Window| ()))
            };
            let pixels = Pixels::of(&mut window(&ui, chip));
            assert!(pixels.is([-6.8, 0.0], pages[0]) && pixels.is([6.5, 0.0], pages[1]), "{look}: the pages");
            assert!(!pixels.is([-6.6, -6.6], pages[0]) && !pixels.is([6.1, 6.1], pages[1]), "{look}: they are a disc");
            assert!(pixels.is([-2.0, 0.0], texts[0]) && pixels.is([1.5, 0.0], middle), "{look}: the sign");
        }
    }
}
/// A swatch whose picker is open is white round its color, and an open dropdown is all white; the pointer changes neither.
#[test]
fn whats_open_is_white_and_stays_so_under_the_pointer() {
    let dropdown = |ui: &Ui, open: bool| ui.button("it", "Persona 3").opens(open).on_press(|_: &mut Window| ()).build();
    for (look, ui) in looks() {
        let white = ui.tokens().c.border_focus;
        for open in [false, true] {
            let mut rt = window(&ui, move |ui| swatch(ui, false, open));
            assert_eq!(Pixels::of(&mut rt).is(FRAME_AT, white), open, "{look}: a swatch");
            let mut rt = window(&ui, move |ui| dropdown(ui, open));
            let rest = Pixels::of(&mut rt);
            assert_eq!(rest.is([0.0, -11.0], white), open, "{look}: a dropdown");
            point_at(&mut rt, true);
            assert_eq!(Pixels::of(&mut rt).data == rest.data, open, "{look}: a dropdown under the pointer");
        }
    }
}

/// A picker's field has the outline every control has, outside the colors, and leaves them as they are.
#[test]
fn a_pickers_field_has_the_controls_outline() {
    for (look, ui) in looks() {
        let white = ui.tokens().c.border_focus;
        let draw = |focused: bool| {
            let field = move |ui: &Ui| {
                let data = PickerData {
                    key: "square",
                    field: PickerField::Square,
                    size: (60.0, 40.0),
                    at: (30.0, 20.0),
                    color: rune::Color::WHITE,
                    focused,
                };
                (ui.blocks().picker)(ui, &data, el().size(60.0, 40.0).fill(theirs()[0]))
            };
            Pixels::of(&mut window(&ui, field))
        };
        let [rest, focused] = [false, true].map(draw);
        let ring = [0.0, -22.8];
        assert!(!rest.is(ring, white) && focused.is(ring, white), "{look}: {:?}", focused.at(ring));
        assert!(rest.is([-20.0, -10.0], theirs()[0]) && rest.same_within(&focused, 13.0), "{look}");
        assert!(!rest.is([0.0, -19.8], theirs()[0]), "{look}: a thin line inside its edge");
    }
}

/// What's picked on the bar has a small triangle beside it, at its height up to either end, and nothing on the colors.
#[test]
fn a_pickers_bar_has_a_triangle_pointing_at_it() {
    for (look, ui) in looks() {
        let white = ui.tokens().c.border_focus;
        for y in [0.0, 13.0, 40.0] {
            let field = move |ui: &Ui| {
                let data = PickerData {
                    key: "bar",
                    field: PickerField::Bar,
                    size: (16.0, 40.0),
                    at: (8.0, y),
                    color: rune::Color::WHITE,
                    focused: false,
                };
                (ui.blocks().picker)(ui, &data, el().size(16.0, 40.0).fill(theirs()[0]))
            };
            let pixels = Pixels::of(&mut window(&ui, field));
            let at = |x: f32, dy: f32| [x - 8.0, y - 20.0 + dy];
            assert!(pixels.is(at(-10.0, 0.0), white), "{look}, {y}: {:?}", pixels.at(at(-10.0, 0.0)));
            assert!(!pixels.is(at(-10.0, 6.0), white) && !pixels.is(at(-3.0, 0.0), white), "{look}, {y}");
            let colors = (3..36).all(|i| pixels.is([0.0, i as f32 - 20.0], theirs()[0]));
            assert!(colors, "{look}, {y}: nothing lies on the colors");
        }
    }
}

/// A card is the box that menus and dialogs are.
#[test]
fn a_cards_edge_is_a_menus() {
    for (look, ui) in looks() {
        let card = |ui: &Ui| el().size(80.0, 40.0).child(ui.card("card", |_| vec![el().size(60.0, 30.0)]));
        let edge = ui.on(crate::ui::Ground::Raised).colors().raised_edge;
        let mut rt = window(&ui, card);
        let [x, y, ..] = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("card")).expect("a card").rect;
        let pixels = Pixels::of(&mut rt);
        assert!(pixels.is([0.0, y - AT], edge), "{look}: along its top");
        assert!(pixels.is([x - AT, y - AT + 4.0], edge), "{look}: and to its corner, which is all but square");
    }
}

#[test]
fn under_reduce_motion_each_is_there_in_one_frame() {
    let (_, ui) = looks().swap_remove(0);
    let parts: [fn(&Ui) -> El; 3] = [|ui| theme_chip(ui, false), |ui| icon_chip(ui, false), |ui| swatch(ui, false, false)];
    for part in parts {
        let mut rt = window(&ui, part);
        rt.set_system_reduced_motion(true);
        wait(&mut rt, 0.3);
        rt.pointer_move(AT, AT);
        rt.frame(FRAME);
        rt.frame(FRAME);
        let first = Pixels::of(&mut rt).data;
        wait(&mut rt, 0.4);
        assert!(Pixels::of(&mut rt).data == first);
        rt.pointer_leave();
        rt.update(|_, tx| tx.focus("it", true));
        rt.frame(FRAME);
        rt.frame(FRAME);
        let first = Pixels::of(&mut rt).data;
        wait(&mut rt, 0.4);
        assert!(Pixels::of(&mut rt).data == first);
    }
}
