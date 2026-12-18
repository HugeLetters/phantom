//! Styles build their own controls, Phantom wires them (ADR 0016): where the wiring goes, what
//! it hands the slot, an element's local state and the spring helper; then, for every style, that
//! every wired control can be pressed where it's drawn and draws its focus.

use std::cell::RefCell;
use std::rc::Rc;

use rune::{Color, El, Env, Runtime, Tx, el};

use super::{FRAME, app, settle, torrent};
use crate::service::MemoryService;
use crate::style::theme::Appearance;
use crate::style::{Colors, Motion, Spacing, Style, ThemeHalf, begun, styles};
use crate::ui::wiring::{Attach, Flags, PRESSED, WIRED};
use crate::ui::{BlockOverrides, Blocks, ButtonData, Locals, Spring, Ui, Wiring};

/// Where a test's slot puts the wiring.
#[derive(Clone, Copy)]
enum Place {
    /// Nowhere: Phantom attaches it to all the slot drew.
    Default,
    /// On the slab, right of a decoration that overflows it.
    Inner,
    /// On the slab, tracking no hover.
    NoHover,
}

/// Where the slab is in the window, and its size; what overflows it is left of it.
const AT: (f32, f32) = (100.0, 50.0);
const SLAB: (f32, f32) = (100.0, 40.0);
const DECOR: f32 = 60.0;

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
}

fn slot(place: Place) -> crate::ui::blocks::Button {
    Rc::new(move |_: &Ui, b: &ButtonData, wiring: &Wiring| {
        SEEN.with(|s| s.borrow_mut().push(b.flags));
        let slab = el().size(SLAB.0, SLAB.1).fill(Color::WHITE);
        match place {
            Place::Default => slab,
            Place::Inner | Place::NoHover => {
                let part = match place {
                    Place::NoHover => wiring.attach_with(slab, Attach { hover: false, ..Attach::ALL }),
                    _ => wiring.attach(slab),
                };
                el().size(DECOR + SLAB.0, SLAB.1)
                    .child(el().absolute(0.0, 0.0).size(DECOR, SLAB.1).fill(Color::BLACK))
                    .child(part.absolute(DECOR, 0.0))
            }
        }
    })
}

fn view(s: &Window, _: &mut rune::Cx<Window>) -> El {
    s.locals.begin();
    let ui = s.ui.in_window(&s.locals);
    let mut root = el().w_full().h_full();
    if s.shown {
        let button = ui.button("b", "Go").on_press(|s: &mut Window| s.presses += 1).build();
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
    let state = Window { ui, locals: Locals::default(), presses: 0, shown: true, target: None };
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
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "A")]));
    rt.update(move |s, _| {
        for half in [Appearance::Light, Appearance::Dark] {
            s.looks.borrow_mut().set(half, ThemeHalf::defaults(style));
        }
        s.magnet = rune::TextEdit::new("magnet:?xt=urn:btih:00000000000000000000000000000000000000aa&dn=Big+Buck+Bunny");
    });
    settle(&mut rt);
    rt
}

/// Each wired control's key and the rect of the part that took its wiring, if it's on.
fn wired<S: 'static>(rt: &Runtime<S>) -> Vec<(String, [f32; 4])> {
    let elements = rt.elements();
    elements
        .iter()
        .enumerate()
        .filter(|(_, e)| e.test_id.as_deref() == Some(WIRED) && !e.exiting)
        .filter_map(|(i, e)| {
            let part = elements.iter().find(|p| p.parent == Some(i))?;
            part.focusable.then(|| (e.key.clone().expect("a wired control has its key"), part.rect))
        })
        .collect()
}

/// Every style there is, and those begun.
fn every_style() -> impl Iterator<Item = &'static dyn Style> {
    styles().iter().chain(begun()).copied()
}

#[test]
fn in_every_style_every_wired_control_takes_a_press_where_its_drawn() {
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
        }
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
