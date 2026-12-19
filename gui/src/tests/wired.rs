//! Styles build their own controls, Phantom wires them (ADR 0016): where the wiring goes, what
//! it hands the slot, an element's local state and the spring helper; then, for every style, that
//! every wired control can be pressed where it's drawn and draws its focus.

use std::cell::RefCell;
use std::rc::Rc;

use rune::{Color, El, Env, Key, KeyEvent, Mods, Runtime, Tx, el};

use super::{FRAME, app, settle, torrent};
use crate::service::MemoryService;
use crate::style::theme::Appearance;
use crate::style::{Colors, Motion, Spacing, Style, ThemeHalf, begun, styles};
use crate::ui::row::ROWS;
use crate::ui::wiring::{Attach, BUILT, Flags, PRESSED, TAP, WIRED};
use crate::ui::{BlockOverrides, Blocks, ButtonData, Locals, RowAttach, RowData, RowFlags, RowWiring, Spring, Ui, Wiring};

/// Where a test's slot puts the wiring.
#[derive(Clone, Copy)]
enum Place {
    /// Nowhere: Phantom attaches it to all the slot drew.
    Default,
    /// On the slab, right of a decoration that overflows it.
    Inner,
    /// On the slab, tracking no hover.
    NoHover,
    /// On the slab, reaching a copy of it that swells to [`SWELL`] while it's hovered.
    Reach,
    /// On the slab, without the key or the press: the style keys the slab and its decoration
    /// together and puts the press on both.
    Own,
}

/// Where the slab is in the window, and its size; what overflows it is left of it.
const AT: (f32, f32) = (100.0, 50.0);
const SLAB: (f32, f32) = (100.0, 40.0);
const DECOR: f32 = 60.0;
/// How much a [`Place::Reach`] slab's copy swells, hovered.
const SWELL: f32 = 1.3;

thread_local! {
    /// The flags each build of the button handed its slot.
    static SEEN: RefCell<Vec<Flags>> = const { RefCell::new(Vec::new()) };
    /// What each build's spring returned.
    static GLIDED: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
}

struct Window {
    ui: Ui,
    locals: Locals,
    presses: u32,
    /// Whether the button is drawn.
    shown: bool,
    /// The spring's target, when there's one.
    target: Option<f32>,
    /// The button is the window's default: Return presses it wherever the focus is.
    default: bool,
}

fn slot(place: Place) -> crate::ui::blocks::Button {
    Rc::new(move |_: &Ui, b: &ButtonData, wiring: &Wiring| {
        SEEN.with(|s| s.borrow_mut().push(b.flags));
        let slab = el().size(SLAB.0, SLAB.1).fill(Color::WHITE);
        match place {
            Place::Default => slab,
            Place::Reach => {
                let swell = if b.flags.hovered { SWELL } else { 1.0 };
                let copy = wiring.reach(el().size(SLAB.0, SLAB.1).scale(swell).instant_changes());
                let part = wiring.attach(slab.child(copy.absolute(0.0, 0.0)));
                el().size(DECOR + SLAB.0, SLAB.1).child(part.absolute(DECOR, 0.0))
            }
            Place::Inner | Place::NoHover | Place::Own => {
                let part = match place {
                    Place::NoHover => wiring.attach_with(slab, Attach { hover: false, ..Attach::ALL }),
                    // The press on the slab, as the wiring would, and on the decoration too.
                    Place::Own => wiring
                        .attach_with(slab, Attach { key: false, press: false, ..Attach::ALL })
                        .on_press_handler(wiring.press().expect("the button has a press")),
                    _ => wiring.attach(slab),
                };
                let decoration = el().absolute(0.0, 0.0).size(DECOR, SLAB.1).fill(Color::BLACK);
                let whole = el()
                    .size(DECOR + SLAB.0, SLAB.1)
                    .child(match place {
                        Place::Own => decoration.on_press_handler(wiring.press().expect("the button has a press")),
                        _ => decoration,
                    })
                    .child(part.absolute(DECOR, 0.0));
                match place {
                    Place::Own => whole.key(wiring.key()),
                    _ => whole,
                }
            }
        }
    })
}

fn view(s: &Window, _: &mut rune::Cx<Window>) -> El {
    s.locals.begin();
    let ui = s.ui.in_window(&s.locals);
    let mut root = el().w_full().h_full();
    if s.shown {
        let button = ui.button("b", "Go").on_press(|s: &mut Window| s.presses += 1);
        let button = if s.default { button.default_button() } else { button }.build();
        root = root.child(button.absolute(AT.0 - DECOR, AT.1));
    }
    if let Some(target) = s.target {
        let at = ui.spring("s", "x", target, Spring { omega: 17.0, zeta: 0.62 });
        GLIDED.with(|g| g.borrow_mut().push(at));
    }
    root
}

fn poll(s: &mut Window, now: f64, tx: &mut Tx) -> bool {
    s.locals.poll(now, tx)
}

/// A window with the button drawn by a slot that places its wiring as `place` says.
fn window(place: Place) -> Runtime<Window> {
    let k = rune_kit::Kit::neutral(true);
    let blocks = Blocks::phantom(crate::style::phantom::icon).over(&BlockOverrides { button: Some(slot(place)), ..Default::default() });
    let ui = Ui::new(k.clone(), Colors::of(&k), Spacing::phantom(), blocks, Motion::default());
    let state = Window { ui, locals: Locals::default(), presses: 0, shown: true, target: None, default: false };
    let mut rt = Runtime::new(state, view, (400.0, 200.0), Env { system_dark: true, scale: 1.0 });
    rt.poll = Some(poll);
    SEEN.with(|s| s.borrow_mut().clear());
    rt.frame(0.0);
    rt.frame(FRAME);
    rt
}

fn last_seen() -> Flags {
    SEEN.with(|s| *s.borrow().last().expect("the slot drew"))
}

fn click(rt: &mut Runtime<Window>, x: f32, y: f32) {
    rt.pointer_move(x, y);
    rt.frame(FRAME);
    rt.pointer_down(x, y);
    rt.frame(FRAME);
    rt.pointer_up(x, y);
    rt.frame(FRAME);
}

/// The slab's centre, and a point on what overflows it.
const SLAB_AT: (f32, f32) = (AT.0 + SLAB.0 / 2.0, AT.1 + SLAB.1 / 2.0);
const DECOR_AT: (f32, f32) = (AT.0 - DECOR / 2.0, AT.1 + SLAB.1 / 2.0);

#[test]
fn left_alone_the_wiring_goes_on_all_the_slot_drew_and_its_flags_come_back_to_it() {
    let mut rt = window(Place::Default);
    // All it drew is the slab, at AT less the room a decoration would take.
    let at = (AT.0 - DECOR + SLAB.0 / 2.0, SLAB_AT.1);
    assert_eq!(last_seen(), Flags::default());
    rt.pointer_move(at.0, at.1);
    rt.frame(FRAME);
    assert!(last_seen().hovered, "hovered, on the next build");
    rt.pointer_down(at.0, at.1);
    rt.frame(FRAME);
    assert!(last_seen().pressed, "pressed while it's held");
    rt.pointer_up(at.0, at.1);
    rt.frame(FRAME);
    assert_eq!(rt.state.presses, 1);
    assert!(!last_seen().pressed, "let go");
    assert!(rt.find("b").is_some(), "it has its key");
}

#[test]
fn on_an_inner_part_the_wiring_leaves_what_overflows_it_to_the_pointer_beneath() {
    let mut rt = window(Place::Inner);
    click(&mut rt, DECOR_AT.0, DECOR_AT.1);
    assert_eq!(rt.state.presses, 0, "the decoration takes no press");
    assert!(!last_seen().hovered, "nor the hover");
    click(&mut rt, SLAB_AT.0, SLAB_AT.1);
    assert_eq!(rt.state.presses, 1, "the slab does");
    let keyed = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("b")).expect("its key").rect;
    assert_eq!((keyed[0], keyed[2]), (AT.0, SLAB.0), "the key is the slab's");
}

#[test]
fn attached_without_hover_the_flag_stays_off_and_the_press_still_works() {
    let mut rt = window(Place::NoHover);
    rt.pointer_move(SLAB_AT.0, SLAB_AT.1);
    rt.frame(FRAME);
    assert!(!last_seen().hovered);
    click(&mut rt, SLAB_AT.0, SLAB_AT.1);
    assert_eq!(rt.state.presses, 1);
}

#[test]
fn without_the_key_and_the_press_the_style_puts_them_on_its_own_elements() {
    let mut rt = window(Place::Own);
    let keyed = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("b")).expect("its key").rect;
    assert_eq!((keyed[0], keyed[2]), (AT.0 - DECOR, DECOR + SLAB.0), "the key is on the slab and its decoration");
    click(&mut rt, DECOR_AT.0, DECOR_AT.1);
    assert_eq!(rt.state.presses, 1, "the press is where the style put it: the decoration too");
    click(&mut rt, SLAB_AT.0, SLAB_AT.1);
    assert_eq!(rt.state.presses, 2, "and the slab");
    // The decoration's press had no hold on the slab: it showed as a tap.
    super::wait(&mut rt, TAP);
    rt.update(|_, tx| tx.focus("b", true));
    rt.frame(FRAME);
    rt.key(space());
    rt.frame(FRAME);
    assert_eq!(rt.state.presses, 3, "Space, on the press the style put on the part");
    assert!(last_seen().pressed, "the wiring still shows the key held");
    rt.key_up(space());
    rt.frame(FRAME);
    assert!(!last_seen().pressed);
}

/// Past the slab's right edge, inside its copy swollen to [`SWELL`].
const PAST: (f32, f32) = (AT.0 + SLAB.0 + SLAB.0 * (SWELL - 1.0) / 4.0, SLAB_AT.1);

/// The flags each build handed the slot over `frames` frames, and at their end: once `flag` is
/// on, it stays on.
fn steady(rt: &mut Runtime<Window>, frames: usize, flag: fn(&Flags) -> bool) -> bool {
    let from = SEEN.with(|s| s.borrow().len());
    for _ in 0..frames {
        rt.frame(FRAME);
    }
    SEEN.with(|s| s.borrow()[from..].iter().all(flag)) && flag(&last_seen())
}

#[test]
fn what_reaches_past_the_part_takes_the_pointer_while_its_there() {
    let mut rt = window(Place::Reach);
    rt.pointer_move(PAST.0, PAST.1);
    assert!(steady(&mut rt, 20, |f| !f.hovered), "at rest the copy is the slab's size: past it, no hover");
    rt.pointer_move(SLAB_AT.0, SLAB_AT.1);
    assert!(steady(&mut rt, 5, |f| f.hovered), "the slab takes it");
    rt.pointer_move(PAST.0, PAST.1);
    assert!(steady(&mut rt, 30, |f| f.hovered), "the swollen copy keeps it, frame after frame");
    rt.pointer_down(PAST.0, PAST.1);
    assert!(steady(&mut rt, 30, |f| f.pressed && f.hovered), "and takes a press, held");
    rt.pointer_up(PAST.0, PAST.1);
    rt.frame(FRAME);
    assert_eq!(rt.state.presses, 1, "a press there is the button's");
    let focused = rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.test_id);
    assert_eq!(focused.as_deref(), Some(WIRED), "and leaves the focus on it, as a press on the slab does");
}

fn space() -> KeyEvent {
    KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() }
}

#[test]
fn a_key_press_shows_pressed_while_the_key_is_down_as_a_pointer_press_does() {
    let mut rt = window(Place::Default);
    rt.update(|_, tx| tx.focus("b", true));
    rt.frame(FRAME);
    assert!(last_seen().focused);
    rt.key(space());
    rt.frame(FRAME);
    assert_eq!(rt.state.presses, 1, "Space presses it as it goes down");
    assert!(last_seen().pressed, "and it shows pressed while Space is down");
    super::wait(&mut rt, 0.5);
    assert!(last_seen().pressed, "held");
    rt.key_up(space());
    rt.frame(FRAME);
    assert!(!last_seen().pressed, "Space up lets it go");
    assert_eq!(rt.state.presses, 1, "once");
}

#[test]
fn a_press_with_no_hold_of_its_own_shows_pressed_briefly() {
    let mut rt = window(Place::Default);
    rt.update(|s, _| s.default = true);
    rt.frame(FRAME);
    let ret = KeyEvent { key: Key::Enter, mods: Mods::default() };
    // Return presses the default button with the focus nowhere near it: one event, no hold.
    rt.key(ret.clone());
    rt.frame(FRAME);
    assert_eq!(rt.state.presses, 1);
    assert!(last_seen().pressed, "pressed, at once");
    rt.key_up(ret);
    rt.frame(FRAME);
    assert!(last_seen().pressed, "still: a tap lasts {TAP} s, whenever the key comes up");
    super::wait(&mut rt, TAP);
    assert!(!last_seen().pressed, "then it's let go, with no input to draw it again");
}

#[test]
fn an_elements_local_state_goes_when_the_element_does() {
    let mut rt = window(Place::Default);
    assert_eq!(rt.state.locals.len(), 1, "the button's flags");
    rt.update(|s, _| s.shown = false);
    // The frame draws the view without it; the next one's poll lets its state go.
    rt.frame(FRAME);
    rt.frame(FRAME);
    assert_eq!(rt.state.locals.len(), 0);
    rt.update(|s, _| s.shown = true);
    rt.frame(FRAME);
    assert_eq!(rt.state.locals.len(), 1, "made afresh");
}

#[test]
fn a_spring_glides_past_its_target_and_lands_on_it_drawing_frames_until_it_does() {
    let mut rt = window(Place::Default);
    rt.update(|s, _| s.target = Some(0.0));
    rt.frame(FRAME);
    rt.update(|s, _| s.target = Some(1.0));
    GLIDED.with(|g| g.borrow_mut().clear());
    // Only frames from here: each one is drawn because the spring is still on its way.
    let mut frames = 0;
    while GLIDED.with(|g| g.borrow().last() != Some(&1.0)) {
        rt.frame(FRAME);
        frames += 1;
        assert!(frames < 120, "landed within 2 s of the window's clock");
    }
    let glided = GLIDED.with(|g| g.borrow().clone());
    assert!(glided.iter().any(|&x| x > 1.0), "a bounce below ζ 1: {glided:?}");
    let drawn = glided.len();
    for _ in 0..10 {
        rt.frame(FRAME);
    }
    assert_eq!(GLIDED.with(|g| g.borrow().len()), drawn, "landed, it asks for no more");
}

/// The main window in `style`, both Appearances, with Add able to add and a torrent listed.
fn in_style(style: &'static dyn Style) -> Runtime<crate::model::Phantom> {
    in_style_with(style, MemoryService::new().with_torrents(vec![torrent(0, "A")]))
}

/// [`in_style`] on `service`.
fn in_style_with(style: &'static dyn Style, service: MemoryService) -> Runtime<crate::model::Phantom> {
    let mut rt = app(service);
    rt.update(move |s, _| {
        for half in [Appearance::Light, Appearance::Dark] {
            s.looks.borrow_mut().set(half, ThemeHalf::defaults(style));
        }
        s.magnet = rune::TextEdit::new("magnet:?xt=urn:btih:00000000000000000000000000000000000000aa&dn=Big+Buck+Bunny");
    });
    settle(&mut rt);
    rt
}

/// Each wired control's key and the rect of the part that took its wiring, if it's on. The key
/// is on the part or an element around it, wherever the style put it.
fn wired<S: 'static>(rt: &Runtime<S>) -> Vec<(String, [f32; 4])> {
    let elements = rt.elements();
    elements
        .iter()
        .filter(|e| e.test_id.as_deref() == Some(WIRED) && !e.exiting && e.focusable)
        .map(|part| {
            let key = std::iter::successors(Some(part), |e| e.parent.map(|p| &elements[p]))
                .find_map(|e| e.key.clone())
                .expect("a wired control has its key, on its part or around it");
            (key, part.rect)
        })
        .collect()
}

/// Every style there is, and those begun.
fn every_style() -> impl Iterator<Item = &'static dyn Style> {
    styles().iter().chain(begun()).copied()
}

#[test]
fn in_every_style_every_wired_control_takes_a_press_where_its_drawn_and_from_space() {
    for style in every_style() {
        let keys = wired(&in_style(style));
        assert!(keys.iter().any(|(k, _)| k == "add"), "{}: Add is wired and on: {keys:?}", style.id());
        for (key, _) in keys {
            // A window each, as a press acts.
            let mut rt = in_style(style);
            let [x, y, w, h] = wired(&rt).into_iter().find(|(k, _)| *k == key).expect("still there").1;
            for (fx, fy) in [(0.5, 0.5), (0.3, 0.5), (0.7, 0.5)] {
                let (px, py) = (x + w * fx, y + h * fy);
                PRESSED.with(|p| p.borrow_mut().clear());
                rt.pointer_move(px, py);
                rt.frame(FRAME);
                rt.pointer_down(px, py);
                rt.frame(FRAME);
                rt.pointer_up(px, py);
                rt.frame(FRAME);
                let pressed = PRESSED.with(|p| p.borrow().clone());
                assert_eq!(pressed, std::slice::from_ref(&key), "{}: a press at {fx}, {fy} of {key}'s part", style.id());
                // Back to as it was, for the next point: the press may have changed the window.
                rt = in_style(style);
            }
            // And Space on it, focused: a style that turned off the wiring's press presses it
            // itself.
            PRESSED.with(|p| p.borrow_mut().clear());
            let k = key.clone();
            rt.update(move |_, tx| tx.focus(k, true));
            rt.frame(FRAME);
            rt.key(space());
            rt.frame(FRAME);
            rt.key_up(space());
            rt.frame(FRAME);
            let pressed = PRESSED.with(|p| p.borrow().clone());
            assert_eq!(pressed, std::slice::from_ref(&key), "{}: Space on {key}, focused", style.id());
        }
    }
}

/// `key`'s flags at every build over `frames` frames, the pointer resting at `x`, `y` as a hand
/// does, a twentieth of a point either way each frame (Rune finds what's under a pointer when it
/// moves), and its flags at their end.
fn builds_of(rt: &mut Runtime<crate::model::Phantom>, key: &str, (x, y): (f32, f32), frames: usize) -> (Vec<Flags>, Flags) {
    let from = BUILT.with(|b| b.borrow().len());
    for i in 0..frames {
        rt.pointer_move(x + if i % 2 == 0 { 0.05 } else { -0.05 }, y);
        rt.frame(FRAME);
    }
    BUILT.with(|b| {
        let b = b.borrow();
        let of_key = |e: &&(String, Flags)| e.0 == key;
        let during = b[from..].iter().filter(of_key).map(|e| e.1).collect();
        (during, b.iter().rev().find(of_key).expect("it was built").1)
    })
}

/// Whether the pointer at `x`, `y` lands on the control keyed `key`, as it's drawn now.
fn lands<S: 'static>(rt: &Runtime<S>, key: &str, x: f32, y: f32) -> bool {
    rt.element_at_in_with(key, x, y, rune::Pick::new().interactive(true)).is_some()
}

/// Where the control keyed `key`, its part's rect `rect`, ends at `fy` of its height, left and
/// right: the first points in from the rect's sides it lands on (a leaned part's rect is wider).
fn ends<S: 'static>(rt: &Runtime<S>, key: &str, [x, y, w, h]: [f32; 4], fy: f32) -> (f32, f32, f32) {
    let mid = y + h * fy;
    let steps = (0..(w * 4.0) as usize).map(|i| i as f32 / 4.0);
    let left = steps.clone().map(|d| x + d).find(|&px| lands(rt, key, px, mid)).expect("it lands somewhere");
    let right = steps.map(|d| x + w - d).find(|&px| lands(rt, key, px, mid)).expect("it lands somewhere");
    (left, right, mid)
}

#[test]
fn in_every_style_a_pointer_at_a_controls_edge_keeps_its_hover_and_press_steady() {
    // Just inside the part that took the wiring, at either end, near its corners and at its
    // middle, where a tilt or a press shrinking what's drawn (Phantom Thieves') would move the
    // shape out from under it.
    for style in every_style() {
        for (key, _) in wired(&in_style(style)) {
            for (fx, fy) in [0, 1].into_iter().flat_map(|fx| [0.1, 0.5, 0.9].map(|fy| (fx, fy))) {
                let mut rt = in_style(style);
                let rect = wired(&rt).into_iter().find(|(k, _)| *k == key).expect("still there").1;
                let (left, right, py) = ends(&rt, &key, rect, fy);
                // A point just in from its end.
                let px = if fx == 0 { left + 0.75 } else { right - 0.75 };
                let at = format!("{}: {key} at its {} end, {fy} down", style.id(), ["left", "right"][fx]);
                rt.pointer_move(px, py);
                rt.frame(FRAME);
                let (during, last) = builds_of(&mut rt, &key, (px, py), 40);
                assert!(during.iter().all(|f| f.hovered) && last.hovered, "{at}: hovered, steadily: {during:?}");
                rt.pointer_down(px, py);
                rt.frame(FRAME);
                let (during, last) = builds_of(&mut rt, &key, (px, py), 40);
                assert!(during.iter().all(|f| f.pressed) && last.pressed, "{at}: pressed, steadily: {during:?}");
                PRESSED.with(|p| p.borrow_mut().clear());
                rt.pointer_up(px, py);
                rt.frame(FRAME);
                assert_eq!(PRESSED.with(|p| p.borrow().clone()), std::slice::from_ref(&key), "{at}: let go, it's pressed");
            }
        }
    }
}

#[test]
fn phantom_thieves_add_takes_the_pointer_where_its_hover_swelled_it() {
    let thieves = begun().iter().copied().find(|s| s.id() == "phantom-thieves").expect("Phantom Thieves is begun");
    let mut rt = in_style(thieves);
    let rect = wired(&rt).into_iter().find(|(k, _)| k == "add").expect("Add").1;
    let (left, right, py) = ends(&rt, "add", rect, 0.5);
    // Hovered, the slab swells 4% of its width past either end: a point past the idle shape's
    // right end, on the swell, at mid-height.
    let px = right + 1.0;
    rt.pointer_move(px, py);
    rt.frame(FRAME);
    let (_, last) = builds_of(&mut rt, "add", (px, py), 30);
    assert!(!last.hovered, "at rest, past the slab takes no pointer");
    let _ = builds_of(&mut rt, "add", ((left + right) / 2.0, py), 40);
    assert!(lands(&rt, "add", px, py), "hovered, the swell is past the idle end");
    rt.pointer_move(px, py);
    rt.frame(FRAME);
    let (during, last) = builds_of(&mut rt, "add", (px, py), 40);
    assert!(during.iter().all(|f| f.hovered) && last.hovered, "the swell keeps the hover, steadily: {during:?}");
    rt.pointer_down(px, py);
    rt.frame(FRAME);
    let (during, last) = builds_of(&mut rt, "add", (px, py), 40);
    assert!(during.iter().all(|f| f.pressed) && last.pressed, "and a press there holds, though the slab shrinks: {during:?}");
    PRESSED.with(|p| p.borrow_mut().clear());
    rt.pointer_up(px, py);
    rt.frame(FRAME);
    assert_eq!(PRESSED.with(|p| p.borrow().clone()), ["add"], "and is Add's");
}

#[test]
fn in_every_style_a_click_on_add_hands_the_focus_to_the_field_once_its_link_is_added() {
    // Phantom's rule (the link field takes the focus back from Add, `refocus_link`) holds only
    // if a click on Add leaves the focus on it, wherever on Add it lands.
    for style in every_style() {
        let mut rt = in_style_with(style, MemoryService::new().with_default_destination(Some("/srv/torrents".into())));
        let rect = wired(&rt).into_iter().find(|(k, _)| k == "add").expect("Add").1;
        let (left, right, py) = ends(&rt, "add", rect, 0.5);
        let px = (left + right) / 2.0;
        rt.pointer_move(px, py);
        rt.frame(FRAME);
        rt.pointer_down(px, py);
        rt.frame(FRAME);
        rt.pointer_up(px, py);
        super::settle(&mut rt);
        assert_eq!(rt.state.torrents.len(), 1, "{}: the add landed", style.id());
        let focused = rt.elements().into_iter().find(|e| e.focused && !e.exiting).map(|e| e.path);
        assert!(focused.as_deref().is_some_and(|p| p.contains("magnet-field")), "{}: the field has the focus: {focused:?}", style.id());
    }
}

/// The window's pixels around `rect`, `margin` points out.
fn pixels_around(rt: &mut Runtime<crate::model::Phantom>, rect: [f32; 4], margin: f32) -> Vec<u8> {
    let root = rt
        .elements()
        .into_iter()
        .filter(|e| e.key.is_some() && !e.exiting)
        .max_by(|a, b| (a.rect[2] * a.rect[3]).total_cmp(&(b.rect[2] * b.rect[3])))
        .expect("a root")
        .key
        .unwrap();
    let pixels = rt.capture_subtree_pixels(&root).expect("the window draws on the CPU");
    let (pw, ph) = pixels.size();
    let scale = 2.0;
    let (x0, y0) = (((rect[0] - margin) * scale).max(0.0) as u32, ((rect[1] - margin) * scale).max(0.0) as u32);
    let (x1, y1) = ((((rect[0] + rect[2] + margin) * scale) as u32).min(pw), (((rect[1] + rect[3] + margin) * scale) as u32).min(ph));
    let data = pixels.rgba();
    let mut out = Vec::new();
    for y in y0..y1 {
        let row = (y * pw) as usize * 4;
        out.extend_from_slice(&data[row + x0 as usize * 4..row + x1 as usize * 4]);
    }
    out
}

#[test]
fn in_every_style_a_focused_control_draws_otherwise_than_an_unfocused_one() {
    for style in every_style() {
        let mut rt = in_style(style);
        for (key, rect) in wired(&rt) {
            rt.update(|_, tx| tx.blur());
            super::wait(&mut rt, 0.5);
            let unfocused = pixels_around(&mut rt, rect, 8.0);
            let k = key.clone();
            rt.update(move |_, tx| tx.focus(k, true));
            super::wait(&mut rt, 0.5);
            let part_focused = rt.elements().into_iter().any(|e| e.focused && e.role == "button");
            assert!(part_focused, "{}: {key} took the focus", style.id());
            let focused = pixels_around(&mut rt, rect, 8.0);
            assert!(unfocused != focused, "{}: {key} focused draws as unfocused", style.id());
        }
    }
}

/// Rows (ADR 0016): the list's three torrents in `style`, nothing selected.
fn rows_in(style: &'static dyn Style) -> Runtime<crate::model::Phantom> {
    let mut rt = in_style_with(style, MemoryService::new().with_torrents(vec![torrent(0, "A"), torrent(1, "B"), torrent(2, "C")]));
    rt.update(|s, _| s.table.clear_selection());
    settle(&mut rt);
    rt
}

/// The rect of torrent `id`'s row: its cells, as the list laid them out.
fn row_rect<S: 'static>(rt: &Runtime<S>, id: u64) -> [f32; 4] {
    let key = id.to_string();
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.role == "row" && e.key.as_deref() == Some(key.as_str()))
        .unwrap_or_else(|| panic!("row {id} is drawn"))
        .rect
}

/// The flags each build of row `id` handed its slot over `frames` frames, the pointer resting at
/// `x`, `y` as a hand does ([`builds_of`]), and at their end.
fn row_builds(rt: &mut Runtime<crate::model::Phantom>, id: u64, (x, y): (f32, f32), frames: usize) -> (Vec<RowFlags>, RowFlags) {
    let key = id.to_string();
    let from = ROWS.with(|b| b.borrow().len());
    for i in 0..frames {
        rt.pointer_move(x + if i % 2 == 0 { 0.05 } else { -0.05 }, y);
        rt.frame(FRAME);
    }
    ROWS.with(|b| {
        let b = b.borrow();
        let during = b[from..].iter().filter(|e| e.0 == key).map(|e| e.1).collect();
        (during, b.iter().rev().find(|e| e.0 == key).expect("it was built").1)
    })
}

/// Holds Shift down (`pressed`) or lets it go, as the window reports modifiers.
fn shift(rt: &mut Runtime<crate::model::Phantom>, pressed: bool) {
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods { shift: pressed, ..Mods::default() }));
}

#[test]
fn in_every_style_every_row_takes_a_click_a_shift_click_and_a_right_click_where_its_drawn() {
    for style in every_style() {
        for (id, other) in [(0, 2), (1, 0), (2, 1)] {
            let mut rt = rows_in(style);
            let [x, y, w, h] = row_rect(&rt, id);
            let at = format!("{}: row {id}", style.id());
            // At its left end, past the toggle, and at its right end: where a hover's step and
            // nudge or a band would draw, not only at the middle.
            for fx in [0.12, 0.5, 0.98] {
                let (px, py) = (x + w * fx, y + h / 2.0);
                rt.pointer_move(px, py);
                rt.frame(FRAME);
                rt.pointer_down(px, py);
                rt.frame(FRAME);
                rt.pointer_up(px, py);
                settle(&mut rt);
                let key = id.to_string();
                assert!(rt.state.table.is_selected(&key) && rt.state.table.selected_len() == 1, "{at}: a click at {fx} selects it alone");
                assert!(last_row(id).hovered, "{at}: hovered at {fx}");
            }
            // ⇧-click another: the rows between too.
            let [ox, oy, ow, oh] = row_rect(&rt, other);
            shift(&mut rt, true);
            rt.pointer_move(ox + ow / 2.0, oy + oh / 2.0);
            rt.frame(FRAME);
            rt.pointer_down(ox + ow / 2.0, oy + oh / 2.0);
            rt.pointer_up(ox + ow / 2.0, oy + oh / 2.0);
            // The press reaches the row at the next frame, with the modifiers held then.
            rt.frame(FRAME);
            shift(&mut rt, false);
            settle(&mut rt);
            let span = id.abs_diff(other) as usize + 1;
            assert_eq!(rt.state.table.selected_len(), span, "{at}: ⇧-click on {other} selects from {id} to it");
            assert!(last_row(id).selected && last_row(other).selected, "{at}: both drawn selected");
            // A right-click opens its menu, for the selection it's in.
            let (px, py) = (x + w * 0.98, y + h / 2.0);
            rt.secondary_down(px, py);
            rt.secondary_up(px, py);
            settle(&mut rt);
            assert_eq!(
                rt.state.menu,
                crate::menu::Menu::Open(crate::menu::Open::Row { id, at: (px, py) }),
                "{at}: a right-click at its right end opens its menu"
            );
            assert_eq!(rt.state.table.selected_len(), span, "{at}: on a row in the selection, the menu is the selection's");
        }
    }
}

fn last_row(id: u64) -> RowFlags {
    let key = id.to_string();
    ROWS.with(|b| b.borrow().iter().rev().find(|e| e.0 == key).expect("the row was built").1)
}

#[test]
fn in_every_style_a_pointer_at_a_rows_edge_stays_on_it_hovered_and_selected() {
    // Just inside the row's ends, near its top and bottom and at its middle: where a style's step,
    // nudge, band or tilt would move a shape out from under the pointer as the hover comes, or as
    // a click selects it.
    for style in every_style() {
        for fy in [0.1, 0.5, 0.9] {
            for fx in [0, 1] {
                let mut rt = rows_in(style);
                let [x, y, w, h] = row_rect(&rt, 1);
                let (px, py) = (if fx == 0 { x + 0.75 } else { x + w - 0.75 }, y + h * fy);
                let at = format!("{}: row 1 at its {} end, {fy} down", style.id(), ["left", "right"][fx]);
                rt.pointer_move(px, py);
                rt.frame(FRAME);
                let (during, last) = row_builds(&mut rt, 1, (px, py), 40);
                assert!(during.iter().all(|f| f.hovered) && last.hovered, "{at}: hovered, steadily: {during:?}");
                rt.pointer_down(px, py);
                rt.frame(FRAME);
                rt.pointer_up(px, py);
                rt.frame(FRAME);
                let (during, last) = row_builds(&mut rt, 1, (px, py), 40);
                assert!(during.iter().all(|f| f.hovered && f.selected) && last.selected, "{at}: selected, still hovered: {during:?}");
                assert_eq!(rt.state.table.selected_len(), 1, "{at}: the click selected it");
            }
        }
    }
}

/// The window's pixels over row `id`.
fn row_pixels(rt: &mut Runtime<crate::model::Phantom>, id: u64) -> Vec<u8> {
    let rect = row_rect(rt, id);
    pixels_around(rt, rect, 0.0)
}

#[test]
fn in_every_style_the_rows_cursor_draws_otherwise_than_a_row_it_isnt_on() {
    // Row 0 selected in both, the pointer off the list: once with the list's cursor on it, once
    // on row 1 (⇧-click from 1 to 0 leaves the cursor on 0; from 0 to 1, on 1).
    for style in every_style() {
        let mut drawn = Vec::new();
        for (from, to) in [(1, 0), (0, 1)] {
            let mut rt = rows_in(style);
            let click = |rt: &mut Runtime<crate::model::Phantom>, id: u64| {
                let [x, y, w, h] = row_rect(rt, id);
                rt.pointer_down(x + w / 2.0, y + h / 2.0);
                rt.pointer_up(x + w / 2.0, y + h / 2.0);
            };
            click(&mut rt, from);
            settle(&mut rt);
            shift(&mut rt, true);
            click(&mut rt, to);
            // The press reaches the row at the next frame, with the modifiers held then.
            rt.frame(FRAME);
            shift(&mut rt, false);
            rt.pointer_move(1.0, 1.0);
            super::wait(&mut rt, 0.8);
            assert_eq!(rt.state.table.cursor(), Some(to.to_string().as_str()), "{}: the cursor on {to}", style.id());
            assert_eq!(rt.state.table.selected_len(), 2, "{}: both selected", style.id());
            assert_eq!(last_row(0).focused, to == 0, "{}: row 0's flag follows the cursor", style.id());
            drawn.push(row_pixels(&mut rt, 0));
        }
        assert!(drawn[0] != drawn[1], "{}: row 0 with the cursor on it draws as without", style.id());
    }
}

/// A style whose row slot turns off the wiring's menu and hover, and puts the menu on the row's
/// right part only.
struct OwnRow;

static OWN_ROW: OwnRow = OwnRow;

/// How wide [`OwnRow`]'s part with the menu is, at the row's right end.
const MENU_PART: f32 = 200.0;

fn own_row(_: &Ui, _: &RowData, cells: El, wiring: &RowWiring) -> El {
    let menu = el().pin(None, Some(0.0), Some(0.0), Some(0.0)).w(MENU_PART).on_secondary_press_local_handler(wiring.menu());
    wiring.attach_with(cells, RowAttach { menu: false, hover: false }).child(menu)
}

impl Style for OwnRow {
    fn id(&self) -> &'static str {
        "own-row"
    }
    fn name(&self) -> &'static str {
        "Own row"
    }
    fn parent(&self) -> Option<&'static dyn Style> {
        Some(&crate::style::phantom::PHANTOM)
    }
    fn settings(&self) -> &'static [crate::style::setting::Setting] {
        crate::style::phantom::PHANTOM.settings()
    }
    fn build(&self, settings: &crate::style::setting::Values) -> crate::style::Built {
        let mut built = crate::style::phantom::PHANTOM.build(settings);
        built.blocks.row = Some(Rc::new(own_row));
        built
    }
}

#[test]
fn a_rows_wiring_without_the_menu_or_the_hover_leaves_them_to_the_style() {
    let mut rt = rows_in(&OWN_ROW);
    let [x, y, w, h] = row_rect(&rt, 0);
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    super::wait(&mut rt, 0.2);
    assert!(!last_row(0).hovered, "the hover flag stays off");
    assert_eq!(
        rt.state.screen.hot.map(|id| id.to_string()).as_deref(),
        Some("0"),
        "Phantom still hears the pointer: the toggle's strength"
    );
    rt.secondary_down(x + 20.0, y + h / 2.0);
    rt.secondary_up(x + 20.0, y + h / 2.0);
    settle(&mut rt);
    assert_eq!(rt.state.menu, crate::menu::Menu::Closed, "no menu where the style put none");
    rt.secondary_down(x + w - MENU_PART / 2.0, y + h / 2.0);
    rt.secondary_up(x + w - MENU_PART / 2.0, y + h / 2.0);
    settle(&mut rt);
    assert!(
        matches!(rt.state.menu, crate::menu::Menu::Open(crate::menu::Open::Row { id, .. }) if id.to_string() == "0"),
        "the menu where it put it"
    );
}
