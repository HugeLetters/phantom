//! Phantom Thieves' chips (☀ ☾ ◐) in Settings: what marks each state on each background, what takes the pointer, Reduce
//! Motion, and the frames they ask for (#1503).

use rune::{Env, Pick, Runtime};

use super::asleep::Asleep;
use super::settings::manifest;
use super::{FRAME, wait};
use crate::model::settings::{AppIcon, SettingsWindow};
use crate::style::theme::{Appearance, Looks};
use crate::style::thieves::THIEVES;
use crate::style::{AppStyle, ThemeHalf, begun, styles};
use crate::ui::{CHIP, CHIPS_APART};
use crate::{scenes, views};

/// Twelve saved themes, the first in use.
const THEMES: &str = "thieves-settings-chips";
/// The App icon's sheet, one icon in both halves: its row is the style's red.
const ICONS: &str = "thieves-settings-icons-one";

/// Settings on `scene`, in `style`.
fn window(scene: &str, style: &'static dyn AppStyle) -> Runtime<SettingsWindow> {
    let mut s = SettingsWindow::detached();
    s.app_icon = AppIcon::new(Some(manifest()), None, Looks::default().app_icons(), |_| {});
    let wear = |s: &SettingsWindow| {
        for half in Appearance::BOTH {
            s.looks.borrow_mut().set(half, ThemeHalf::defaults(style));
        }
    };
    // The scene saves the theme the window wears, and wears its own, where a test finds that style by its name.
    wear(&s);
    (scenes::SETTINGS.iter().find(|(name, _)| *name == scene).expect("a scene").1)(&mut s);
    wear(&s);
    let mut rt = Runtime::new(
        s,
        views::settings::view,
        (640.0, if scene == THEMES { 480.0 } else { 1400.0 }),
        Env { system_dark: true, scale: 2.0 },
    );
    rt.poll = Some(crate::settings_poll);
    wait(&mut rt, 1.0);
    rt
}

/// The chip's box: what takes its pointer, which has its key, may reach past it.
fn rect(rt: &Runtime<SettingsWindow>, key: &str) -> [f32; 4] {
    let elements = rt.elements();
    let keyed = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
    let around = keyed.parent.map(|p| elements[p].rect);
    around.filter(|r| (r[2] - CHIP).abs() < 0.01 && (r[3] - CHIP).abs() < 0.01).unwrap_or(keyed.rect)
}

fn middle(rt: &Runtime<SettingsWindow>, key: &str) -> (f32, f32) {
    let [x, y, w, h] = rect(rt, key);
    (x + w / 2.0, y + h / 2.0)
}

/// The row's pixels around its chip keyed `key`, out to 20 points, each with where it is from the chip's middle.
fn around(rt: &mut Runtime<SettingsWindow>, key: &str) -> Vec<([f32; 2], [u8; 3])> {
    const REACH: i32 = 20;
    let row = key.rsplit_once('-').expect("the row's key, then the half's").0;
    let (x, y) = middle(rt, key);
    let [left, top, ..] = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(row)).expect("its row").rect;
    let pixels = rt.capture_subtree_pixels(row).expect("the row draws on the CPU");
    let ((w, h), data) = (pixels.size(), pixels.rgba());
    let at = |dx: i32, dy: i32| {
        let (px, py) = (((x - left) * 2.0) as i32 + dx, ((y - top) * 2.0) as i32 + dy);
        let inside = (0..w as i32).contains(&px) && (0..h as i32).contains(&py);
        let i = (py * w as i32 + px) as usize * 4;
        inside.then(|| ([dx as f32 / 2.0, dy as f32 / 2.0], [data[i], data[i + 1], data[i + 2]]))
    };
    (-REACH * 2..REACH * 2).flat_map(|dy| (-REACH * 2..REACH * 2).map(move |dx| (dx, dy))).filter_map(|(dx, dy)| at(dx, dy)).collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct State {
    hovered: bool,
    pressed: bool,
    focused: bool,
}

const REST: State = State { hovered: false, pressed: false, focused: false };
const HOVERED: State = State { hovered: true, ..REST };
const PRESSED: State = State { pressed: true, ..HOVERED };
const FOCUSED: State = State { focused: true, ..REST };

/// Puts the chip keyed `key` in `state`, from whichever it was in, and lets it land.
fn put(rt: &mut Runtime<SettingsWindow>, key: &str, state: State) {
    let (x, y) = middle(rt, key);
    // A press let go beside the chip does nothing.
    rt.pointer_move(1.0, 1.0);
    rt.pointer_up(1.0, 1.0);
    // A press took the focus, as the mouse gives it: with no mark.
    rt.update(|_, tx| tx.blur());
    rt.frame(FRAME);
    if state.focused {
        let key = key.to_owned();
        rt.update(move |_, tx| tx.focus(key, true));
    }
    if state.hovered {
        rt.pointer_move(x, y);
        rt.frame(FRAME);
    }
    if state.pressed {
        rt.pointer_down(x, y);
    }
    wait(rt, 0.4);
}

/// What a chip's pixels say: a cyan copy past its upper left, one past its lower right, and a red card.
#[derive(Debug, PartialEq)]
struct Marks {
    hover: bool,
    focus: bool,
    red: bool,
}

fn marks(rt: &mut Runtime<SettingsWindow>, key: &str) -> Marks {
    let near = |p: [u8; 3], color: [u8; 3]| p.iter().zip(color).all(|(a, b)| a.abs_diff(b) <= 10);
    let (cyan, red) = ([0x3f, 0xe0, 0xf0], [0xe6, 0x00, 0x12]);
    let pixels = around(rt, key);
    let count = |on: &dyn Fn([f32; 2]) -> bool, color| pixels.iter().filter(|(at, p)| on(*at) && near(*p, color)).count();
    Marks {
        hover: count(&|[x, y]| x + y < -14.0, cyan) > 12,
        focus: count(&|[x, y]| x + y > 14.0, cyan) > 12,
        red: count(&|[x, y]| x.abs() < 7.0 && y.abs() < 7.0, red) > 60,
    }
}

/// Every state of every chip has its own marks, and one in use that's hovered or focused has both its marks and theirs.
fn told_apart(scene: &str, free: &[&str], in_use: &[&str]) {
    let mut rt = window(scene, &THIEVES);
    for (key, taken) in free.iter().map(|k| (*k, false)).chain(in_use.iter().map(|k| (*k, true))) {
        for state in [REST, HOVERED, PRESSED, FOCUSED, State { focused: true, ..HOVERED }] {
            put(&mut rt, key, state);
            // A press shows the button's red; in use it does nothing, and shows nothing of its own.
            let want = Marks { hover: state.hovered, focus: state.focused, red: taken || state.pressed };
            assert_eq!(marks(&mut rt, key), want, "{key}: {state:?}");
        }
    }
}

#[test]
fn a_themes_chip_shows_each_state_and_in_use_both() {
    told_apart(THEMES, &["preset-2-both", "preset-2-light", "preset-2-dark"], &["preset-0-dark"]);
}

/// On the sheet's grey, and on the red of the row in use.
#[test]
fn an_icons_chip_shows_each_state_and_in_use_both() {
    told_apart(ICONS, &["icon-phantom-both", "icon-full-moon-light", "icon-full-moon-dark"], &["icon-full-moon-both"]);
}

/// A chip keeps its place and size in every style, and all of it takes the pointer.
#[test]
fn in_every_style_a_chip_is_as_large_as_far_from_the_next_and_takes_the_pointer_to_its_corners() {
    for style in styles().iter().chain(begun()).copied() {
        let rt = window(THEMES, style);
        let chips = ["preset-0-both", "preset-0-light", "preset-0-dark"].map(|k| (k, rect(&rt, k)));
        for (key, [x, y, w, h]) in chips {
            assert!((w - CHIP).abs() < 0.01 && (h - CHIP).abs() < 0.01, "{}: {key} is {w} by {h}", style.id());
            for (px, py) in [(x + 1.0, y + 1.0), (x + w - 1.0, y + 1.0), (x + 1.0, y + h - 1.0), (x + w - 1.0, y + h - 1.0)] {
                assert!(rt.element_at_in_with(key, px, py, Pick::new().interactive(true)).is_some(), "{}: {key} at {px}, {py}", style.id());
            }
        }
        for pair in chips.windows(2) {
            assert!((pair[1].1[0] - pair[0].1[0] - CHIP - CHIPS_APART).abs() < 0.01, "{}: {pair:?}", style.id());
        }
    }
}

/// A press applies nothing in use, so nothing shows: compared under Reduce Motion, where a hovered chip stands still.
#[test]
fn a_press_shows_on_a_chip_unless_its_in_use() {
    let mut rt = window(THEMES, &THIEVES);
    rt.set_system_reduced_motion(true);
    for (key, in_use) in [("preset-2-light", false), ("preset-0-light", true)] {
        let [hovered, pressed] = [HOVERED, PRESSED].map(|state| {
            put(&mut rt, key, state);
            around(&mut rt, key)
        });
        assert_eq!(hovered == pressed, in_use, "{key}");
    }
}

#[test]
fn under_reduce_motion_a_chips_states_come_and_go_in_one_frame() {
    let mut rt = window(THEMES, &THIEVES);
    rt.set_system_reduced_motion(true);
    wait(&mut rt, 1.0);
    let key = "preset-2-light";
    let (x, y) = middle(&rt, key);
    let rest = around(&mut rt, key);
    rt.pointer_move(x, y);
    rt.frame(FRAME);
    let first = around(&mut rt, key);
    assert!(first != rest, "hovered, in the first frame");
    wait(&mut rt, 1.0);
    assert!(around(&mut rt, key) == first, "whole from that frame, and still");
    rt.pointer_leave();
    rt.frame(FRAME);
    assert!(around(&mut rt, key) == rest, "gone in the first frame");
}

/// Twelve themes' chips stand still: no frame is drawn for them at rest, in use, focused, or once a
/// hover is over.
#[test]
fn in_every_style_chips_ask_for_no_frame_at_rest() {
    for style in styles().iter().chain(begun()).copied() {
        for key in ["preset-0-both", "preset-2-light"] {
            let rt = window(THEMES, style);
            let (x, y) = middle(&rt, key);
            let mut window = Asleep::new(rt, 0.5, |s| &s.locals);
            window.pass(2.0);
            assert_eq!(window.pass(2.0), 0, "{}, {key}: at rest", style.id());
            window.rt.pointer_move(x, y);
            window.handle();
            window.pass(1.0);
            window.rt.pointer_leave();
            window.handle();
            window.pass(2.0);
            assert_eq!(window.pass(2.0), 0, "{}, {key}: the pointer gone", style.id());
            window.rt.update(|_, tx| tx.focus(key, true));
            window.handle();
            window.pass(2.0);
            assert_eq!(window.pass(2.0), 0, "{}, {key}: focused", style.id());
        }
    }
}

/// A screen reader hears a chip in every style: what a press does or, in use, why it does nothing, and that it's in use.
#[test]
fn in_every_style_a_chip_has_its_name_and_says_whether_its_in_use() {
    let keys = ["preset-0-both", "preset-0-light", "preset-0-dark", "preset-1-dark", "preset-3-light"];
    for style in styles().iter().chain(begun()).copied() {
        let rt = window(THEMES, style);
        let heard_in = rt.accessibility_tree();
        let says = keys.map(|key| {
            let part = rt.elements().into_iter().find(|e| e.role == "button" && e.path.contains(&format!("/{key}/")));
            let name = part.unwrap_or_else(|| panic!("{}: {key} is a button", style.id())).accessible_name.expect("a name");
            let node = heard_in.nodes.iter().find(|(_, n)| n.label().is_some_and(|l| *l == *name));
            (name, node.expect("a screen reader finds it").1.is_selected())
        });
        for (name, in_use) in &says {
            assert_eq!(*in_use, Some(name.ends_with(" already")), "{}: {name}", style.id());
        }
        assert!(says[0].1 == Some(true) && says[4].1 == Some(false), "{}: one of each", style.id());
    }
}
