//! A button that asks before it acts ([`crate::ui::Button::asks_first`]), as a saved theme's Delete does (#1782): what asks,
//! what answers, what puts it back, and that asking resizes nothing.

use rune::{Env, Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime, col, el};

use super::super::{Desk, FRAME, settle};
use super::{appearance_tab, blur_front, cmd, press, press_now, tab_to};
use crate::model::settings::{Tab, themes};
use crate::model::zoom::{STEPS, Step};
use crate::style::theme::Appearance;
use crate::style::{AppStyle, Look, ThemeHalf, begun, styles};
use crate::ui::{Icon, Locals, Ui};

const DELETE: &str = "preset-0-delete";
const OTHER: &str = "preset-1-delete";

/// Past the time two clicks count as a double-click.
const APART: f64 = 0.6;

fn all_styles() -> impl Iterator<Item = &'static dyn AppStyle> {
    styles().iter().chain(begun()).copied()
}

/// Settings at its themes, "System" and "Night" saved, in `style`.
fn themes_in(style: &'static dyn AppStyle) -> Desk {
    let mut d = appearance_tab();
    for half in Appearance::BOTH {
        d.main.state.looks.borrow_mut().set(half, ThemeHalf::defaults(style));
    }
    d.wait(1.0);
    d.settle();
    d.settings.take_announcements();
    d
}

fn saved(d: &Desk) -> Vec<String> {
    d.settings.state.saved.list().iter().map(|p| p.name.as_str().to_owned()).collect()
}

/// What a screen reader calls the button `key`.
fn name(d: &Desk, key: &str) -> String {
    let els = d.settings.elements();
    let own = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
    let button = els.iter().find(|e| !e.exiting && e.path.starts_with(&own.path) && e.role == "button").expect("a button");
    button.label.clone().unwrap_or_default()
}

fn asks(d: &Desk, key: &str) -> bool {
    name(d, key).starts_with("Press again to delete ")
}

/// The pointer moved onto `key` and pressed, as a mouse does it: over it, a style may draw a part past the button that takes
/// the press.
fn point(d: &mut Desk, key: &str) {
    let (x, y) = d.settings.find(key).unwrap_or_else(|| panic!("no {key}"));
    d.settings.pointer_move(x, y);
    d.settle();
    d.settings.pointer_down(x, y);
    d.settings.frame(FRAME);
    d.settings.pointer_up(x, y);
    d.settle();
}

fn space(d: &mut Desk) {
    d.settings.key(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
    d.settings.key_up(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
    d.settle();
}

/// The space bar held down on, as the system repeats it.
fn held(d: &mut Desk) {
    d.settings.physical_input(PhysicalInput::Key {
        key: PhysicalKeyCode::Space,
        mods: Mods::default(),
        pressed: true,
        repeat: true,
        text: Some(" ".into()),
        consumed_mods: Mods::default(),
    });
    d.settle();
}

fn escape(d: &mut Desk) {
    d.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    d.settle();
}

/// The first press asks, in what a screen reader reads and hears, and deletes nothing; the second deletes, and the next
/// theme's Delete, in its place, asks nothing. ⌘Z brings the theme back.
#[test]
fn in_every_style_a_themes_delete_asks_first() {
    for style in all_styles() {
        for by_keys in [false, true] {
            let id = format!("{}, by keys {by_keys}", style.id());
            let mut d = themes_in(style);
            if by_keys {
                blur_front(&mut d);
                tab_to(&mut d, DELETE);
            }
            d.settings.take_announcements();
            let act = |d: &mut Desk| if by_keys { space(d) } else { point(d, DELETE) };
            assert_eq!(name(&d, DELETE), "Delete System", "{id}");
            act(&mut d);
            assert_eq!(saved(&d), ["System", "Night"], "{id}: only asked");
            assert_eq!(name(&d, DELETE), "Press again to delete System", "{id}");
            let told: Vec<String> = d.settings.take_announcements().into_iter().map(|(said, _)| said).collect();
            assert_eq!(told, ["Press again to delete System"], "{id}");
            assert!(!asks(&d, OTHER), "{id}: only the one pressed");
            // It asks for as long as nothing else happens.
            d.wait(60.0);
            assert!(asks(&d, DELETE), "{id}: still");
            act(&mut d);
            assert_eq!(saved(&d), ["Night"], "{id}: deleted");
            assert_eq!(name(&d, DELETE), "Delete Night", "{id}");
            d.key(cmd('z'));
            d.settle();
            assert_eq!(saved(&d), ["System", "Night"], "{id}: undone");
            assert!(!asks(&d, DELETE) && !asks(&d, OTHER), "{id}: nor does it ask then");
        }
    }
}

/// A press anywhere else, the focus leaving it or Escape puts it back, and so does what takes it from the view.
#[test]
fn anything_else_puts_an_asking_button_back() {
    type Act = fn(&mut Desk);
    let page = |d: &Desk| d.settings.find("sheet-body").expect("the page");
    let cases: [(&str, Act); 7] = [
        ("another control pressed", |d| press(d, "preset-1-light")),
        ("Tab", |d| {
            d.settings.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
        }),
        ("the focus gone", |d| d.settings.update(|_, tx| tx.blur())),
        ("Escape", escape),
        ("the button right-clicked", |d| {
            let (x, y) = d.settings.find(DELETE).expect("Delete");
            d.settings.secondary_down(x, y);
            d.settings.secondary_up(x, y);
        }),
        ("another tab, and back", |d| {
            // By the model: no press puts it back first.
            let other = Tab::ALL.into_iter().find(|t| *t != Tab::Appearance).expect("another tab");
            for t in [other, Tab::Appearance] {
                d.settings.update(move |s, _| crate::model::settings::show_tab(s, t));
                d.settle();
            }
        }),
        ("the themes changed", |d| {
            // Night takes System's place, and the button's key.
            d.settings.update(|s, _| themes::delete(s, 0));
        }),
    ];
    for style in all_styles() {
        for (what, act) in cases {
            let id = format!("{}, {what}", style.id());
            let mut d = themes_in(style);
            press(&mut d, DELETE);
            assert!(asks(&d, DELETE), "{id}");
            act(&mut d);
            d.settle();
            assert!(!asks(&d, DELETE), "{id}: put back");
            // So the next press only asks.
            let before = saved(&d);
            d.wait(APART);
            press(&mut d, DELETE);
            assert_eq!(saved(&d), before, "{id}: nothing deleted");
            assert!(asks(&d, DELETE), "{id}: it asks again");
        }
        // A press on the page itself, on no control.
        let mut d = themes_in(style);
        press(&mut d, DELETE);
        let (x, _) = page(&d);
        let card = super::super::generated::rect_of(&d.settings, "themes-card").expect("the card");
        d.settings.pointer_down(x, card[1] - 4.0);
        d.settings.pointer_up(x, card[1] - 4.0);
        d.settle();
        assert!(!asks(&d, DELETE), "{}: a press on the page", style.id());
    }
}

/// One of two asks at a time.
#[test]
fn another_delete_takes_the_question_over() {
    for style in all_styles() {
        let mut d = themes_in(style);
        press(&mut d, DELETE);
        press(&mut d, OTHER);
        assert_eq!((asks(&d, DELETE), asks(&d, OTHER)), (false, true), "{}", style.id());
        assert_eq!(saved(&d).len(), 2);
    }
}

/// Escape puts back the button alone, held too; the next one closes Settings, as it does with nothing asked.
#[test]
fn escape_puts_back_only_the_button() {
    let mut d = themes_in(styles()[0]);
    press(&mut d, DELETE);
    escape(&mut d);
    d.settings.physical_input(PhysicalInput::Key {
        key: PhysicalKeyCode::Escape,
        mods: Mods::default(),
        pressed: true,
        repeat: true,
        text: None,
        consumed_mods: Mods::default(),
    });
    d.settle();
    assert!(d.settings.state.sheet.is_some() && !asks(&d, DELETE), "Settings stays");
    escape(&mut d);
    assert!(d.settings.state.sheet.is_none(), "Settings closes");
}

/// The second click of a double-click deletes nothing, nor does the third of three; nor does a held key.
#[test]
fn a_double_click_or_a_held_key_only_asks() {
    for style in all_styles() {
        let id = style.id();
        let mut d = themes_in(style);
        press_now(&mut d, DELETE);
        for click in [2, 3] {
            d.settings.frame(FRAME);
            press_now(&mut d, DELETE);
            d.settings.frame(FRAME);
            assert_eq!(saved(&d).len(), 2, "{id}: click {click}");
            assert!(asks(&d, DELETE), "{id}: click {click}");
        }
        d.wait(APART);
        press(&mut d, DELETE);
        assert_eq!(saved(&d), ["Night"], "{id}: a click of its own");

        let mut d = themes_in(style);
        blur_front(&mut d);
        tab_to(&mut d, DELETE);
        d.settings.key(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
        for _ in 0..5 {
            held(&mut d);
        }
        assert!(saved(&d).len() == 2 && asks(&d, DELETE), "{id}: Space held");
    }
}

/// Every element of the window but what's inside the button, and the button itself: where it is.
fn places(d: &Desk) -> Vec<(String, [f32; 4])> {
    let els = d.settings.elements();
    let own = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some(DELETE)).expect("Delete").path.clone();
    let inside = format!("{own}/");
    els.into_iter().filter(|e| !e.exiting && !e.path.starts_with(&inside)).map(|e| (e.path, e.rect)).collect()
}

/// Nothing in Settings moves or changes size as Delete asks, in every style and at every zoom, wide and narrow.
#[test]
fn asking_moves_nothing() {
    for style in all_styles() {
        let mut d = themes_in(style);
        // From the smallest zoom to the largest.
        while d.settings.state.zoom.borrow_mut().step(Step::Out) {}
        for zoom in STEPS {
            for width in [480.0, 900.0] {
                let id = format!("{} at {zoom} %, {width} wide", style.id());
                d.settings.set_viewport((width, 900.0), 2.0);
                assert_eq!(d.settings.state.zoom.borrow().get().percent(), zoom);
                d.wait(1.0);
                d.settle();
                press(&mut d, DELETE);
                assert!(asks(&d, DELETE), "{id}");
                d.settings.pointer_leave();
                d.wait(APART);
                let asked = places(&d);
                escape(&mut d);
                d.wait(APART);
                assert!(!asks(&d, DELETE), "{id}");
                assert_eq!(places(&d), asked, "{id}");
            }
            d.settings.state.zoom.borrow_mut().step(Step::In);
        }
    }
}

/// A window with one such button beside a neighbour, of any label and size.
struct Alone {
    ui: Ui,
    locals: Locals,
    label: &'static str,
    asks: &'static str,
    small: bool,
    after: usize,
    pressed: u32,
}

fn alone(s: &Alone, _: &mut rune::Cx<Alone>) -> rune::El {
    s.locals.begin();
    let ui = s.ui.in_window(&s.locals);
    let button = ui.button("b", s.label).asks_first(s.asks, "Press again").on_press(|s: &mut Alone| s.pressed += 1);
    let button = if s.small { button.small() } else { button };
    let button = match s.after {
        0 => button,
        1 => button.hint(Some("⌘Z".into())),
        _ => button.icon_after(Icon::Into),
    };
    col().child(rune::row().child(button.build()).child(el().key("beside").size(10.0, 10.0)))
}

/// The button is as wide as the wider of its labels from the start, whichever that is, small or not, and with what stands
/// after its label.
#[test]
fn a_button_that_asks_has_the_room_of_both_labels() {
    for style in all_styles() {
        let look = Look::build(&ThemeHalf::defaults(style));
        for (label, asks) in [("Delete", "Sure?"), ("Go", "Really, really go?"), ("Delete", "Delete")] {
            for (small, after) in [(false, 0), (true, 0), (false, 1), (false, 2)] {
                let id = format!("{} {label} {asks} small {small} after {after}", style.id());
                let s = Alone { ui: look.ui.clone(), locals: Locals::default(), label, asks, small, after, pressed: 0 };
                let mut rt = Runtime::new(s, alone, (400.0, 200.0), Env { system_dark: true, scale: 2.0 });
                rt.poll = Some(|s, now, tx| s.locals.poll(now, tx));
                settle(&mut rt);
                let at = |rt: &Runtime<Alone>| ["b", "beside"].map(|key| super::super::generated::rect_of(rt, key).expect(key));
                let rest = at(&rt);
                let (x, y) = rt.find("b").expect("the button");
                let click = |rt: &mut Runtime<Alone>| {
                    rt.pointer_down(x, y);
                    rt.pointer_up(x, y);
                    settle(rt);
                };
                click(&mut rt);
                let name = |rt: &Runtime<Alone>| rt.elements().into_iter().find(|e| e.role == "button").and_then(|e| e.label);
                assert_eq!(name(&rt).as_deref(), Some("Press again"), "{id}");
                assert_eq!(at(&rt), rest, "{id}");
                super::super::wait(&mut rt, APART);
                click(&mut rt);
                assert_eq!((rt.state.pressed, name(&rt).as_deref()), (1, Some(label)), "{id}");
            }
        }
    }
}

/// How many of the button's pixels are redder than anything on it at rest: Phantom's red is a pale fill over its row.
fn red(d: &mut Desk) -> usize {
    let pixels = d.settings.capture_subtree_pixels(DELETE).expect("the button draws on the CPU");
    pixels.rgba().as_chunks::<4>().0.iter().filter(|p| p[0] > p[1].saturating_add(15) && p[0] > p[2].saturating_add(15)).count()
}

/// At rest it's as plain as Edit… beside it, and it's red while it asks. Under Reduce Motion Phantom Thieves' slab has
/// turned at once; Phantom's changes only color, which Rune fades.
#[test]
fn an_asking_button_is_red_and_moves_nothing_under_reduce_motion() {
    for style in styles().iter().copied().filter(|s| ["phantom", "phantom-thieves"].contains(&s.id())) {
        for dark in [false, true] {
            let id = format!("{}, dark {dark}", style.id());
            let mut d = themes_in(style);
            d.settings.set_system_dark(dark);
            d.settings.set_system_reduced_motion(true);
            d.settings.pointer_leave();
            d.wait(1.0);
            assert_eq!(red(&mut d), 0, "{id}: plain at rest");
            press_now(&mut d, DELETE);
            d.settings.frame(FRAME);
            assert!(asks(&d, DELETE), "{id}: from the first frame");
            let picture = |d: &mut Desk| d.settings.capture_subtree_pixels(DELETE).expect("drawn").rgba().to_vec();
            let first = (places(&d), picture(&mut d));
            d.wait(1.0);
            let after = (places(&d), picture(&mut d));
            assert_eq!(first.0, after.0, "{id}: nothing moves");
            assert!(style.id() == "phantom" || first.1 == after.1, "{id}: whole from the first frame");
            let count = red(&mut d);
            assert!(count > 50, "{id}: red as it asks, {count} pixels");
            escape(&mut d);
            d.wait(1.0);
            assert_eq!(red(&mut d), 0, "{id}: plain again");
        }
    }
}

/// Phantom Thieves' slab turns red under the press's red wipe, with no white in between, by pointer and by key.
#[test]
fn a_slab_that_asks_turns_red_without_a_flash() {
    let thieves = all_styles().find(|s| s.id() == "phantom-thieves").expect("Phantom Thieves");
    for by_keys in [false, true] {
        let mut d = themes_in(thieves);
        let light = |d: &mut Desk| {
            let pixels = d.settings.capture_subtree_pixels(DELETE).expect("the button draws on the CPU");
            pixels.rgba().as_chunks::<4>().0.iter().filter(|p| p.iter().all(|c| *c > 200)).count()
        };
        if by_keys {
            blur_front(&mut d);
            tab_to(&mut d, DELETE);
            d.settings.key(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
        } else {
            let (x, y) = d.settings.find(DELETE).expect("Delete");
            d.settings.pointer_down(x, y);
            d.wait(0.2);
            d.settings.pointer_up(x, y);
        }
        let mut most = 0;
        for frame in 0..40 {
            if by_keys && frame == 12 {
                d.settings.key_up(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
            }
            d.settings.frame(FRAME);
            most = most.max(light(&mut d));
        }
        assert!(asks(&d, DELETE));
        d.wait(1.0);
        let after = light(&mut d);
        assert!(after > 0 && most < 2 * after, "by keys {by_keys}: {most} light pixels on the way, {after} after");
    }
}
