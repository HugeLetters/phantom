//! Styles build their own controls, Phantom wires them (ADR 0016): where the wiring goes, what
//! it hands the slot, an element's local state and the spring helper; then, for every style, that
//! every wired control can be pressed where it's drawn and draws its focus, and that each toggle
//! flips Phantom's value from the pointer and from Space and draws the value it's handed.

use std::cell::RefCell;
use std::rc::Rc;

use rune::{Color, El, Env, Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime, Tx, el};

use super::{Desk, FRAME, app, settle, torrent};
use crate::model::settings::{Switch, Tab};
use crate::service::MemoryService;
use crate::style::setting::{Setting, Values};
use crate::style::theme::Appearance;
use crate::style::{AppStyle, Built, Colors, Style, ThemeHalf, begun, styles};
use crate::ui::highlight::HIGHLIGHTS;
use crate::ui::wiring::{Attach, BUILT, Flags, PRESSED, TAP, WIRED};
use crate::ui::{
    Blocks, ButtonData, ButtonWiring, HighlightAttach, HighlightData, HighlightFlags, HighlightWiring, Locals, Shape, Spring, Tokens, Ui,
};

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
    /// As `Reach`, the copy there only while it's hovered.
    ReachOnHover,
    /// On the slab, without the key or the press: the style keys the slab and its decoration
    /// together and puts the press on both.
    Own,
    /// A kit button, given the control's press ([ADR 0016], kit components).
    KitButton,
    /// Both attached and given to a kit button: refused.
    AttachThenKit,
    /// Given to a kit button, then attached: refused.
    KitThenAttach,
    /// A kit button given the press twice: refused.
    KitTwice,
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
    /// The button is off.
    disabled: bool,
    /// The button is the window's default: Return presses it wherever the focus is.
    default: bool,
    /// Its press turns it off, as Add's does, taking the link from the field.
    off_once_pressed: bool,
    /// The button is in a label, words at its left.
    labelled: bool,
    /// The button asks before it acts.
    asks: bool,
}

fn slot(place: Place) -> crate::ui::blocks::Button {
    Rc::new(move |ui: &Ui, b: &ButtonData, wiring: &ButtonWiring| {
        SEEN.with(|s| s.borrow_mut().push(b.flags));
        let slab = el().size(SLAB.0, SLAB.1).fill(Color::WHITE);
        match place {
            Place::Default => slab,
            Place::KitButton => kit_button::<Window>(ui, b, wiring),
            Place::AttachThenKit => {
                let part = wiring.attach(slab);
                let _ = wiring.on_press::<Window>();
                part
            }
            Place::KitThenAttach => {
                let _ = wiring.on_press::<Window>();
                wiring.attach(slab)
            }
            Place::KitTwice => {
                let _ = (wiring.on_press::<Window>(), wiring.on_press::<Window>());
                slab
            }
            Place::Reach | Place::ReachOnHover => {
                let swell = if b.flags.hovered { SWELL } else { 1.0 };
                let copy = matches!(place, Place::Reach) || b.flags.hovered;
                let copy = copy.then(|| wiring.reach(el().size(SLAB.0, SLAB.1).scale(swell).instant_changes()).absolute(0.0, 0.0));
                let part = wiring.attach(slab.children(copy));
                el().size(DECOR + SLAB.0, SLAB.1).child(part.absolute(DECOR, 0.0))
            }
            Place::Inner | Place::NoHover | Place::Own => {
                let part = match place {
                    Place::NoHover => wiring.attach_with(slab, Attach { hover: false, ..Attach::ALL }),
                    // The press on the slab, as the wiring would, and on the decoration too.
                    Place::Own => wiring
                        .attach_with(slab, Attach { key: false, press: false, ..Attach::ALL })
                        .on_press(wiring.press().expect("the button has a press")),
                    _ => wiring.attach(slab),
                };
                let decoration = el().absolute(0.0, 0.0).size(DECOR, SLAB.1).fill(Color::BLACK);
                let whole = el()
                    .size(DECOR + SLAB.0, SLAB.1)
                    .child(match place {
                        Place::Own => decoration.on_press(wiring.press().expect("the button has a press")),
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

/// A button built from rune-kit's own: the wiring hands it the press, the kit draws hover, press
/// and focus, and the control is put in place.
fn kit_button<S: 'static>(ui: &Ui, b: &ButtonData, wiring: &ButtonWiring) -> El {
    // rune-kit's text button draws no icon: an icon alone stays Phantom's.
    if b.icon.is_some() && b.label.is_empty() {
        return (crate::style::phantom::built(true).blocks.button)(ui, b, wiring);
    }
    let button = rune_kit::Button::new(b.label).disabled(b.flags.disabled).on_press(wiring.on_press::<S>());
    wiring.hand_over(button.build(ui.tokens()))
}

/// What a kit field was handed, by the field's key: what changes its text, and what submits it.
pub(super) type KitField = (Rc<dyn Fn(&mut crate::model::Phantom, String, &mut Tx)>, Rc<dyn Fn(&mut crate::model::Phantom, &mut Tx)>);

thread_local! {
    /// Each kit field's handlers, as its last build handed them out.
    pub(super) static KIT_FIELDS: RefCell<Vec<(String, KitField)>> = const { RefCell::new(Vec::new()) };
}

/// A field a kit component would draw: Phantom's own drawing, handed over, with the field's
/// change and submit taken from its wiring ([`KIT_FIELDS`]), as a kit's text input would be given
/// them.
fn kit_field(ui: &Ui, d: &crate::ui::FieldData, editor: crate::ui::Editor, wiring: &crate::ui::FieldWiring) -> El {
    assert_eq!(wiring.value().is_empty(), d.flags.empty, "the wiring holds the field's text");
    let handlers: KitField = (Rc::new(wiring.on_change::<crate::model::Phantom>()), Rc::new(wiring.on_submit::<crate::model::Phantom>()));
    KIT_FIELDS.with(|f| f.borrow_mut().push((d.key.to_owned(), handlers)));
    let drawn = (crate::style::phantom::built(true).blocks.field)(ui, d, editor, wiring);
    wiring.hand_over(drawn)
}

/// A style whose buttons are rune-kit's own, with the kit's handlers ([ADR 0016]): what the
/// wiring hands out instead of attaching.
struct KitStyle;

static KIT: KitStyle = KitStyle;

/// The kit sample style, for other tests.
pub(super) fn kit_style() -> &'static dyn AppStyle {
    &KIT
}

impl AppStyle for KitStyle {}

impl Style for KitStyle {
    fn id(&self) -> &'static str {
        "kit-sample"
    }
    fn name(&self) -> &'static str {
        "Kit sample"
    }
    fn settings(&self) -> &'static [Setting] {
        &[]
    }
    fn build(&self, _: &Values, parent: crate::style::Parent) -> Built {
        let parent = parent(false);
        let tokens = rune_kit::Kit::neutral(false);
        Built {
            colors: Colors::of(&tokens),
            tokens,
            blocks: Blocks { button: Rc::new(kit_button::<crate::model::Phantom>), field: Rc::new(kit_field), ..parent.blocks },
            ..parent
        }
    }
}

fn view(s: &Window, _: &mut rune::Cx<Window>) -> El {
    s.locals.begin();
    let ui = s.ui.in_window(&s.locals);
    let mut root = el().w_full().h_full();
    if s.shown {
        let button = ui.button("b", "Go").on_press(|s: &mut Window| s.presses += 1);
        let button = button.disabled(s.disabled || (s.off_once_pressed && s.presses > 0));
        let button = if s.default { button.default_button() } else { button };
        let button = if s.asks { button.asks_first("Sure?", "Press again") } else { button };
        let button = if s.labelled {
            let words = el().w(DECOR).child(rune::text("Words"));
            button.build_in_label(|button| rune::row().center_y().child(words).child(button))
        } else {
            button.build()
        };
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
    let blocks = Blocks { button: slot(place), ..crate::style::phantom::built(true).blocks };
    let moves = (Default::default(), Default::default(), crate::style::phantom::PANE_MOTION, Default::default());
    let ui =
        Ui::new(Tokens { kit: k.clone(), colors: Colors::of(&k) }, Default::default(), crate::style::phantom::spacing(), blocks, moves);
    let state = Window {
        ui,
        locals: Locals::default(),
        presses: 0,
        shown: true,
        target: None,
        disabled: false,
        default: false,
        off_once_pressed: false,
        labelled: false,
        asks: false,
    };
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

/// The words at the left of the button in a label, and the button's own slab.
const WORDS_AT: (f32, f32) = (AT.0 - DECOR + 10.0, SLAB_AT.1);
const LABELLED_AT: (f32, f32) = (AT.0 + DECOR + 10.0, SLAB_AT.1);

/// In a label the words are the button too, wherever its slot puts the wiring: pointing at them hovers it, and so all the way
/// across to its own part; a press on them holds it pressed, presses it once and leaves the focus on it. It's one Tab stop, and
/// a screen reader finds one control, which says the words and its label.
#[test]
fn in_a_label_the_words_hover_and_press_the_button() {
    for place in [Place::Default, Place::Inner, Place::Reach] {
        let mut rt = window(place);
        rt.state.labelled = true;
        rt.frame(FRAME);
        rt.frame(FRAME);
        assert!(!last_seen().hovered);
        rt.pointer_move(WORDS_AT.0, WORDS_AT.1);
        rt.frame(FRAME);
        rt.frame(FRAME);
        let from = SEEN.with(|s| s.borrow().len());
        for x in (WORDS_AT.0 as i32..=LABELLED_AT.0 as i32).step_by(3) {
            rt.pointer_move(x as f32, WORDS_AT.1);
            rt.frame(FRAME);
        }
        assert!(SEEN.with(|s| s.borrow()[from..].iter().all(|f| f.hovered)) && last_seen().hovered, "hovered from the words to it");
        rt.pointer_move(WORDS_AT.0, WORDS_AT.1);
        rt.pointer_down(WORDS_AT.0, WORDS_AT.1);
        assert!(steady(&mut rt, 10, |f| f.pressed), "a press on the words shows on it");
        rt.pointer_up(WORDS_AT.0, WORDS_AT.1);
        rt.frame(FRAME);
        assert_eq!(rt.state.presses, 1);
        click(&mut rt, LABELLED_AT.0, LABELLED_AT.1);
        assert_eq!(rt.state.presses, 2, "and one on it is one press");
        let focusable = rt.elements().into_iter().filter(|e| e.focused).map(|e| e.test_id).collect::<Vec<_>>();
        assert_eq!(focusable, [Some(WIRED.to_owned())]);

        let tree = rt.accessibility_tree();
        let role = |role: &str| tree.nodes.iter().filter(|(_, n)| format!("{:?}", n.role()) == role).count();
        assert_eq!(role("Button"), 1);
        let said: Vec<_> =
            tree.nodes.iter().filter_map(|(_, n)| n.label().or(n.value())).filter(|said| ["Words", "Go"].contains(said)).collect();
        assert_eq!(said, ["Words", "Go"]);
    }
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
    // A key press shows for a tap at least, however quickly the key comes up.
    super::wait(&mut rt, TAP);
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

/// The reach comes with the first click's hover, so the second click lands on another element than the first did.
#[test]
fn a_double_click_on_a_reach_that_came_with_the_hover_only_asks() {
    for (x, y) in [SLAB_AT, PAST] {
        let mut rt = window(Place::ReachOnHover);
        rt.update(|s, _| s.asks = true);
        rt.frame(FRAME);
        let click = |rt: &mut Runtime<Window>, x: f32| {
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(FRAME);
            rt.frame(FRAME);
        };
        let asking = |rt: &Runtime<Window>| rt.elements().iter().any(|e| e.label.as_deref() == Some("Press again"));
        // The first on the slab, by its end; the rest where the copy is, on the slab or past it.
        click(&mut rt, x.min(AT.0 + SLAB.0 - 1.0));
        for clicks in 1..=3 {
            assert!(rt.state.presses == 0 && asking(&rt), "at {x}: {clicks} clicks only ask");
            click(&mut rt, x);
        }
        assert!(rt.state.presses == 0 && asking(&rt), "at {x}: nor does the fourth act");
        super::wait(&mut rt, 0.6);
        click(&mut rt, x);
        assert_eq!(rt.state.presses, 1, "at {x}: a click of its own acts");

        // By key: held on it asks alone, and another press acts, however soon.
        rt.key(space());
        for _ in 0..5 {
            rt.physical_input(PhysicalInput::Key {
                key: PhysicalKeyCode::Space,
                mods: Mods::default(),
                pressed: true,
                repeat: true,
                text: Some(" ".into()),
                consumed_mods: Mods::default(),
            });
            rt.frame(FRAME);
        }
        assert!(rt.state.presses == 1 && asking(&rt), "at {x}: Space held");
        rt.key_up(space());
        rt.key(space());
        rt.frame(FRAME);
        assert_eq!(rt.state.presses, 2, "at {x}: Space again");
    }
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
fn a_key_press_that_turns_the_control_off_still_shows_briefly() {
    let mut rt = window(Place::Default);
    rt.update(|s, tx| {
        s.off_once_pressed = true;
        tx.focus("b", true);
    });
    rt.frame(FRAME);
    rt.key(space());
    rt.frame(FRAME);
    assert_eq!(rt.state.presses, 1);
    let seen = last_seen();
    assert!(seen.disabled && seen.pressed, "off at once, the key let go, and still shown pressed: {seen:?}");
    rt.frame(FRAME);
    assert!(last_seen().pressed, "still");
    super::wait(&mut rt, TAP);
    assert!(!last_seen().pressed, "for a tap");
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
fn a_spring_at_rest_sets_off_when_its_target_changes_however_long_it_rested() {
    let mut rt = window(Place::Default);
    rt.update(|s, _| s.target = Some(0.0));
    rt.frame(FRAME);
    // Landed, and nothing to draw for a while.
    super::wait(&mut rt, 2.0);
    GLIDED.with(|g| g.borrow_mut().clear());
    rt.update(|s, _| s.target = Some(1.0));
    rt.frame(FRAME);
    rt.frame(FRAME);
    let glided = GLIDED.with(|g| g.borrow().clone());
    assert!(glided.iter().all(|&x| x < 0.3), "it starts from where it rested, a frame at a time: {glided:?}");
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
fn in_style(style: &'static dyn AppStyle) -> Runtime<crate::model::Phantom> {
    in_style_with(style, MemoryService::new().with_torrents(vec![torrent(0, "A")]))
}

/// [`in_style`] on `service`.
pub(super) fn in_style_with(style: &'static dyn AppStyle, service: MemoryService) -> Runtime<crate::model::Phantom> {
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
pub(super) fn every_style() -> impl Iterator<Item = &'static dyn AppStyle> {
    styles().iter().chain(begun()).copied().chain([&KIT as &'static dyn AppStyle])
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
fn builds_of<S: 'static>(rt: &mut Runtime<S>, key: &str, (x, y): (f32, f32), frames: usize) -> (Vec<Flags>, Flags) {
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
    // Not a kit component's: the kit draws hover and press itself, and the wiring tracks none.
    for style in every_style().filter(|s| s.id() != KIT.id()) {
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
    // Hovered, the slab swells 3.2% of its width past either end: a point past the idle shape's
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
fn phantom_thieves_add_takes_the_pointer_on_every_corner_of_its_loose_slab_and_holds_it() {
    // The slab is the sketch's loose quad, whose corners stand past a leaned box by up to 4.4
    // points; the part that takes the pointer is the leaned box holding it and its rim. Just in
    // from each corner of the face and of the rim, at rest, the pointer lands and stays.
    let thieves = begun().iter().copied().find(|s| s.id() == "phantom-thieves").expect("Phantom Thieves is begun");
    let rt = in_style(thieves);
    let [x, y, w, h] = wired(&rt).into_iter().find(|(k, _)| k == "add").expect("Add").1;
    let (slab, hit): (Vec<[f32; 2]>, crate::style::thieves::Leaned) = crate::style::thieves::idle("add", 57.6, 26.0);
    assert!((hit.w - w).abs() < 0.6 && (hit.h - h).abs() < 0.6, "the part is the cover: {hit:?} against {w} × {h}");
    let (cx, cy) = (slab.iter().map(|p| p[0]).sum::<f32>() / 4.0, slab.iter().map(|p| p[1]).sum::<f32>() / 4.0);
    let rim = crate::style::thieves::inflate(&slab, 2.0);
    for (name, pts) in [("face", &slab), ("rim", &rim)] {
        for (i, p) in pts.iter().enumerate() {
            // 1.5 points in toward the centre, in the window.
            let l = ((cx - p[0]).powi(2) + (cy - p[1]).powi(2)).sqrt();
            let (px, py) = (x + p[0] + (cx - p[0]) / l * 1.5 - hit.x, y + p[1] + (cy - p[1]) / l * 1.5 - hit.y);
            let mut rt = in_style(thieves);
            assert!(lands(&rt, "add", px, py), "the {name}'s corner {i} at ({px}, {py}) takes the pointer");
            rt.pointer_move(px, py);
            rt.frame(FRAME);
            let (during, last) = builds_of(&mut rt, "add", (px, py), 40);
            assert!(during.iter().all(|f| f.hovered) && last.hovered, "the {name}'s corner {i}: hovered, steadily: {during:?}");
        }
    }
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
fn pixels_around<S: 'static>(rt: &mut Runtime<S>, rect: [f32; 4], margin: f32) -> Vec<u8> {
    // The first of the largest, which `max_by` takes from the end: a layer over the page is as large as the root.
    let root = rt
        .elements()
        .into_iter()
        .rev()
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
        // Nothing else moves, so only the focus changes what's drawn.
        rt.set_system_reduced_motion(true);
        super::settle(&mut rt);
        for (key, rect) in wired(&rt) {
            rt.update(|_, tx| tx.blur());
            super::wait(&mut rt, 0.5);
            let unfocused = pixels_around(&mut rt, rect, 8.0);
            let k = key.clone();
            rt.update(move |_, tx| tx.focus(k, true));
            super::wait(&mut rt, 0.5);
            let part_focused = rt.elements().into_iter().any(|e| e.focused && ["button", "switch", "checkbox"].contains(&e.role));
            assert!(part_focused, "{}: {key} took the focus", style.id());
            let focused = pixels_around(&mut rt, rect, 8.0);
            assert!(unfocused != focused, "{}: {key} focused draws as unfocused", style.id());
        }
    }
}

/// The middle of the control keyed "b".
fn middle(rt: &Runtime<Window>) -> (f32, f32) {
    let [x, y, w, h] = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("b")).expect("the control is keyed").rect;
    (x + w / 2.0, y + h / 2.0)
}

/// What a mouse press and Space do to the control in `place`, which is a kit component; `presses`
/// is how many it ran, `focused` whether the focus took.
fn kit_control(place: Place, disabled: bool) -> (u32, bool) {
    let mut rt = window(place);
    rt.update(move |s, _| s.disabled = disabled);
    rt.frame(FRAME);
    let (x, y) = middle(&rt);
    click(&mut rt, x, y);
    let after_click = rt.state.presses;
    rt.update(|_, tx| tx.focus("b", true));
    rt.frame(FRAME);
    let focused = rt.elements().into_iter().any(|e| e.focused && e.test_id.as_deref() == Some(WIRED));
    rt.key(space());
    rt.frame(FRAME);
    rt.key_up(space());
    rt.frame(FRAME);
    let total = rt.state.presses;
    assert_eq!(total, after_click + u32::from(!disabled), "Space presses once as the click did");
    (after_click, focused)
}

#[test]
fn a_kit_button_takes_the_wirings_press_from_the_mouse_and_space_once_each() {
    // The wiring attached nothing: one press each, not two.
    assert_eq!(kit_control(Place::KitButton, false), (1, true));
}

#[test]
fn a_disabled_kit_control_does_nothing() {
    let (presses, focused) = kit_control(Place::KitButton, true);
    assert_eq!(presses, 0);
    assert!(!focused, "it takes no focus");
}

#[test]
#[should_panic(expected = "two press handlers and two focus owners")]
fn a_control_attached_and_then_given_to_a_kit_component_is_refused() {
    window(Place::AttachThenKit);
}

#[test]
#[should_panic(expected = "two press handlers and two focus owners")]
fn a_control_given_to_a_kit_component_and_then_attached_is_refused() {
    window(Place::KitThenAttach);
}

#[test]
#[should_panic(expected = "its press is handed out once")]
fn a_controls_press_goes_to_one_handler() {
    window(Place::KitTwice);
}

/// Settings open on `tab`, both halves in `style`.
fn settings_in(style: &'static dyn AppStyle, tab: Tab) -> Desk {
    let mut d = super::desk(MemoryService::new());
    d.main.update(move |s, _| {
        for half in [Appearance::Light, Appearance::Dark] {
            s.looks.borrow_mut().set(half, ThemeHalf::defaults(style));
        }
    });
    d.main.set_viewport((960.0, 900.0), 2.0);
    d.settings.set_viewport((600.0, 900.0), 2.0);
    d.settle();
    d.main.update(|_, tx| tx.blur());
    d.key(KeyEvent { key: Key::Command(','), mods: Mods { cmd: true, ..Default::default() } });
    d.wait(0.5);
    d.settle();
    d.settings.update(move |s, _| s.sheet.as_mut().expect("Settings is open").tab = tab);
    d.settle();
    d
}

/// The clash dialog of a Move of three torrents into a folder holding a file of each, its "Apply
/// to the remaining 2" checkbox showing, in `style`.
fn clash_in(style: &'static dyn AppStyle) -> Runtime<crate::model::Phantom> {
    let torrents = vec![torrent(0, "A"), torrent(1, "B"), torrent(2, "C")];
    let mut rt = in_style_with(style, MemoryService::new().with_torrents(torrents).moves_take(2.0).holding("/Films"));
    let to = proto::platform::test_path("/Films");
    rt.update(move |s, _| crate::model::moving::start(s, vec![0, 1, 2], to.clone()));
    // A style's may take a moment to open, growing into place.
    super::wait(&mut rt, 0.5);
    settle(&mut rt);
    rt
}

/// The part of the toggle keyed `key`, as `rt` draws it.
fn part<S: 'static>(rt: &Runtime<S>, key: &str) -> [f32; 4] {
    wired(rt).into_iter().find(|(k, _)| k == key).unwrap_or_else(|| panic!("{key} is wired")).1
}

/// A click at `x`, `y`, the pointer left there.
fn click_at<S: 'static>(rt: &mut Runtime<S>, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.frame(FRAME);
    rt.pointer_down(x, y);
    rt.frame(FRAME);
    rt.pointer_up(x, y);
    rt.frame(FRAME);
}

/// That the toggle keyed `key` in `rt` flips `value` from a click on its part and from Space with
/// the focus on it, draws on and off differently once its springs land, and draws its focus.
/// `settle` lets the value come back (from the service, for a setting).
fn flips<S: 'static, D>(d: &mut D, rt: fn(&mut D) -> &mut Runtime<S>, settle: fn(&mut D), key: &str, value: impl Fn(&D) -> bool, at: &str) {
    let before = value(d);
    let rect = part(rt(d), key);
    rt(d).pointer_move(1.0, 1.0);
    super::wait(rt(d), 1.5);
    let drawn_before = pixels_around(rt(d), rect, 8.0);
    click_at(rt(d), (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0));
    settle(d);
    assert_eq!(value(d), !before, "{at}: a click flips it");
    rt(d).update(|_, tx| tx.blur());
    rt(d).pointer_move(1.0, 1.0);
    super::wait(rt(d), 1.5);
    assert!(pixels_around(rt(d), rect, 8.0) != drawn_before, "{at}: it draws on as it draws off");
    let k = key.to_owned();
    rt(d).update(move |_, tx| tx.focus(k, true));
    rt(d).frame(FRAME);
    rt(d).key(space());
    rt(d).frame(FRAME);
    rt(d).key_up(space());
    settle(d);
    assert_eq!(value(d), before, "{at}: Space, focused, flips it back");
    // Focused from the keyboard, and not.
    super::wait(rt(d), 1.5);
    let focused = pixels_around(rt(d), rect, 8.0);
    rt(d).update(|_, tx| tx.blur());
    super::wait(rt(d), 1.5);
    assert!(pixels_around(rt(d), rect, 8.0) != focused, "{at}: focused, it draws as unfocused");
}

/// The value of the switch `which` the service sent Settings.
fn stored(d: &Desk, which: Switch) -> bool {
    d.settings.state.sheet.as_ref().and_then(|s| s.service.as_ref()).map(|s| which.stored(s)).expect("the service's settings")
}

#[test]
fn in_every_style_a_click_and_space_flip_each_switch_and_the_stored_setting_and_it_draws_both() {
    // The kit sample's buttons are written for the main window's state, not Settings'.
    for style in every_style().filter(|s| s.id() != KIT.id()) {
        for (tab, which) in [(Tab::General, Switch::StartNewTorrents), (Tab::General, Switch::KeepAwake), (Tab::Network, Switch::Upnp)] {
            let mut d = settings_in(style, tab);
            let at = format!("{}: {}", style.id(), which.key());
            flips(&mut d, |d| &mut d.settings, Desk::settle, which.key(), move |d| stored(d, which), &at);
        }
    }
}

#[test]
fn in_every_style_a_click_and_space_tick_the_clash_dialogs_checkbox_and_it_draws_both() {
    for style in every_style() {
        let mut rt = clash_in(style);
        let at = format!("{}: the clash's checkbox", style.id());
        let ticked = |rt: &Runtime<crate::model::Phantom>| rt.state.moving.dialog().expect("the clash dialog").apply_to_rest;
        flips(&mut rt, |rt| rt, settle, "clash-apply-to-rest", ticked, &at);
    }
}

/// That the pointer just inside either end of `key`'s part, near its corners and at its middle,
/// keeps it hovered and pressed, frame after frame, and that the press lands (`pressed` counts).
fn steady_at_edges<S: 'static>(rt: &mut Runtime<S>, key: &str, pressed: impl Fn(&Runtime<S>) -> usize, at: &str) {
    for (fx, fy) in [0, 1].into_iter().flat_map(|fx| [0.1, 0.5, 0.9].map(|fy| (fx, fy))) {
        let rect = part(rt, key);
        let (left, right, py) = ends(rt, key, rect, fy);
        let px = if fx == 0 { left + 0.75 } else { right - 0.75 };
        let at = format!("{at} at its {} end, {fy} down", ["left", "right"][fx]);
        rt.pointer_move(px, py);
        rt.frame(FRAME);
        let (during, last) = builds_of(rt, key, (px, py), 40);
        assert!(during.iter().all(|f| f.hovered) && last.hovered, "{at}: hovered, steadily: {during:?}");
        rt.pointer_down(px, py);
        rt.frame(FRAME);
        let (during, last) = builds_of(rt, key, (px, py), 40);
        assert!(during.iter().all(|f| f.pressed) && last.pressed, "{at}: pressed, steadily: {during:?}");
        let before = pressed(rt);
        rt.pointer_up(px, py);
        rt.frame(FRAME);
        assert_eq!(pressed(rt), before + 1, "{at}: let go, it's pressed");
        // Away, so the next point comes in from outside.
        rt.pointer_move(1.0, 1.0);
        super::wait(rt, 0.5);
    }
}

/// How many times `key`'s press ran.
fn presses_of<S>(key: &'static str) -> impl Fn(&Runtime<S>) -> usize {
    move |_| PRESSED.with(|p| p.borrow().iter().filter(|k| *k == key).count())
}

#[test]
fn in_every_style_a_pointer_at_a_toggles_edge_keeps_its_hover_and_press_steady() {
    // The kit sample's buttons are written for the main window's state, not Settings'.
    for style in every_style().filter(|s| s.id() != KIT.id()) {
        let mut d = settings_in(style, Tab::Network);
        let key = Switch::Upnp.key();
        steady_at_edges(&mut d.settings, key, presses_of(key), &format!("{}: {key}", style.id()));
        let mut rt = clash_in(style);
        let key = "clash-apply-to-rest";
        steady_at_edges(&mut rt, key, presses_of(key), &format!("{}: {key}", style.id()));
    }
}

/// A window with one switch keyed "t", which a style draws as rune-kit's `Switch`, handed the
/// toggle's wiring ([ADR 0016], kit components).
struct Switched {
    ui: Ui,
    locals: Locals,
    on: bool,
}

/// rune-kit's switch, given the value and what sets it.
fn kit_switch(ui: &Ui, t: &crate::ui::ToggleData, wiring: &crate::ui::ToggleWiring) -> El {
    let (on, set) = (wiring.checked(), wiring.on_toggle::<Switched>());
    let switch = rune_kit::Switch::new(on).label(t.label).on_toggle_tx(move |s, tx| set(s, !on, tx));
    wiring.hand_over(switch.build(ui.tokens()))
}

fn switched_view(s: &Switched, _: &mut rune::Cx<Switched>) -> El {
    s.locals.begin();
    let ui = s.ui.in_window(&s.locals);
    let toggle = ui.toggle("t", "Go", s.on, crate::ui::ToggleKind::Switch).on_toggle(|s: &mut Switched| s.on = !s.on).build();
    el().w_full().h_full().child(toggle.absolute(AT.0, AT.1))
}

#[test]
fn a_kit_switch_takes_the_wirings_toggle_from_the_mouse_and_space_once_each() {
    let k = rune_kit::Kit::neutral(true);
    let blocks = Blocks { toggle: Rc::new(kit_switch), ..crate::style::phantom::built(true).blocks };
    let moves = (Default::default(), Default::default(), crate::style::phantom::PANE_MOTION, Default::default());
    let ui =
        Ui::new(Tokens { kit: k.clone(), colors: Colors::of(&k) }, Default::default(), crate::style::phantom::spacing(), blocks, moves);
    let mut rt = Runtime::new(
        Switched { ui, locals: Locals::default(), on: false },
        switched_view,
        (400.0, 200.0),
        Env { system_dark: true, scale: 1.0 },
    );
    rt.frame(FRAME);
    let [x, y, w, h] = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("t")).expect("the switch is keyed").rect;
    click_at(&mut rt, (x + w / 2.0, y + h / 2.0));
    // The wiring attached nothing: one flip, not two.
    assert!(rt.state.on, "a click turns it on");
    rt.update(|_, tx| tx.focus("t", true));
    rt.frame(FRAME);
    assert!(rt.elements().into_iter().any(|e| e.focused && e.test_id.as_deref() == Some(WIRED)), "it takes the focus");
    rt.key(space());
    rt.frame(FRAME);
    rt.key_up(space());
    rt.frame(FRAME);
    assert!(!rt.state.on, "Space, focused, turns it off");
}

/// A window with a switch and a checkbox, drawn by a style's own blocks.
struct Pair {
    ui: Ui,
    locals: Locals,
    on: [bool; 2],
    off: bool,
    flips: u32,
}

fn pair_view(s: &Pair, _: &mut rune::Cx<Pair>) -> El {
    s.locals.begin();
    let ui = s.ui.in_window(&s.locals);
    let flip = |i: usize| {
        move |s: &mut Pair| {
            s.on[i] = !s.on[i];
            s.flips += 1;
        }
    };
    let switch = ui.toggle("sw", "Go", s.on[0], crate::ui::ToggleKind::Switch).on_toggle(flip(0)).disabled(s.off).build();
    let checkbox = ui.toggle("ck", "Apply to all", s.on[1], crate::ui::ToggleKind::Checkbox).on_toggle(flip(1)).disabled(s.off).build();
    el().key("pair")
        .w_full()
        .h_full()
        .child(switch.absolute(AT.0, AT.1))
        .child(el().size(220.0, 30.0).child(checkbox).absolute(AT.0, AT.1 + 70.0))
}

fn pair_poll(s: &mut Pair, now: f64, tx: &mut Tx) -> bool {
    s.locals.poll(now, tx)
}

#[test]
fn in_every_style_a_disabled_toggle_draws_its_off_look_and_ignores_hover_and_press() {
    // The kit sample's blocks are written for the main window's state.
    let mut failed: Vec<String> = Vec::new();
    for style in every_style().filter(|s| s.id() != KIT.id()) {
        for dark in [true, false] {
            for on in [false, true] {
                let ui = crate::style::Look::build(&ThemeHalf::defaults(style)).ui;
                let mut rt = Runtime::new(
                    Pair { ui, locals: Locals::default(), on: [on; 2], off: false, flips: 0 },
                    pair_view,
                    (400.0, 240.0),
                    Env { system_dark: dark, scale: 2.0 },
                );
                rt.poll = Some(pair_poll);
                rt.frame(0.0);
                rt.frame(FRAME);
                for key in ["sw", "ck"] {
                    let at = format!("{}, {}, {}: {key}", style.id(), if dark { "dark" } else { "light" }, if on { "on" } else { "off" });
                    let rect = part(&rt, key);
                    rt.pointer_move(1.0, 1.0);
                    super::wait(&mut rt, 1.5);
                    let enabled = pixels_around(&mut rt, rect, 12.0);
                    rt.update(|s, _| s.off = true);
                    super::wait(&mut rt, 1.5);
                    let disabled = pixels_around(&mut rt, rect, 12.0);
                    if disabled == enabled {
                        failed.push(format!("{at}: disabled, it draws its off look"));
                    }
                    let centre = (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
                    rt.pointer_move(centre.0, centre.1);
                    super::wait(&mut rt, 1.5);
                    if pixels_around(&mut rt, rect, 12.0) != disabled {
                        failed.push(format!("{at}: a hover changes nothing"));
                    }
                    rt.pointer_down(centre.0, centre.1);
                    super::wait(&mut rt, 1.5);
                    if pixels_around(&mut rt, rect, 12.0) != disabled {
                        failed.push(format!("{at}: a press changes nothing"));
                    }
                    rt.pointer_up(centre.0, centre.1);
                    rt.frame(FRAME);
                    if (rt.state.flips, rt.state.on) != (0, [on; 2]) {
                        failed.push(format!("{at}: a click flips nothing"));
                    }
                    // Back on, away from the pointer, it draws as it did.
                    rt.pointer_move(1.0, 1.0);
                    rt.update(|s, _| s.off = false);
                    super::wait(&mut rt, 1.5);
                    if pixels_around(&mut rt, rect, 12.0) != enabled {
                        failed.push(format!("{at}: enabled again, it draws as it did"));
                    }
                }
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Rows (ADR 0016): the list's three torrents in `style`, nothing selected.
fn rows_in(style: &'static dyn AppStyle) -> Runtime<crate::model::Phantom> {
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
        .find(|e| !e.exiting && e.path.contains("/rows/") && e.key.as_deref() == Some(key.as_str()))
        .unwrap_or_else(|| panic!("row {id} is drawn"))
        .rect
}

/// A screen reader hears where a row is in its list ("2 of 3") in every style, though a style may put an
/// element of its own round the row, which the list then counts instead.
#[test]
fn in_every_style_a_row_says_its_place_in_the_list_and_its_own_box() {
    fn row(v: &serde_json::Value) -> Option<&serde_json::Value> {
        if v["role"] == "row" && v["key"] == "1" {
            return Some(v);
        }
        v["children"].as_array()?.iter().find_map(row)
    }
    for style in every_style() {
        let mut rt = rows_in(style);
        let [x, y, w, h] = row_rect(&rt, 1);
        // Its box is the row's own at rest, on its way as it's hovered, and there.
        for frames in [0, 4, 60] {
            for _ in 0..frames {
                rt.pointer_move(x + w / 2.0, y + h / 2.0);
                rt.frame(FRAME);
            }
            let tree = serde_json::from_str(&rt.accessibility_json().to_string()).expect("JSON");
            let row = row(&tree).expect("the row is told");
            assert_eq!(row["position"], 2, "{}", style.id());
            let bounds: Vec<f32> = row["bounds"].as_array().expect("a box").iter().map(|n| n.as_f64().unwrap() as f32).collect();
            assert_eq!(bounds, [x, y, w, h], "{}: hovered for {frames} frames", style.id());
        }
    }
}

/// The flags each build of row `id` handed its slot over `frames` frames, the pointer resting at
/// `x`, `y` as a hand does ([`builds_of`]), and at their end.
fn row_builds(
    rt: &mut Runtime<crate::model::Phantom>,
    id: u64,
    (x, y): (f32, f32),
    frames: usize,
) -> (Vec<HighlightFlags>, HighlightFlags) {
    let key = id.to_string();
    let from = HIGHLIGHTS.with(|b| b.borrow().len());
    for i in 0..frames {
        rt.pointer_move(x + if i % 2 == 0 { 0.05 } else { -0.05 }, y);
        rt.frame(FRAME);
    }
    HIGHLIGHTS.with(|b| {
        let b = b.borrow();
        let during = b[from..].iter().filter(|e| e.0 == key && e.1 == Shape::Row).map(|e| e.2).collect();
        (during, b.iter().rev().find(|e| e.0 == key && e.1 == Shape::Row).expect("it was built").2)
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
                assert_eq!(rt.state.screen.hot, Some(id), "{at}: hovered at {fx}");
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

fn last_row(id: u64) -> HighlightFlags {
    let key = id.to_string();
    HIGHLIGHTS.with(|b| b.borrow().iter().rev().find(|e| e.0 == key && e.1 == Shape::Row).expect("the row was built").2)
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
                // Rune paints Phantom's hover: the row's slot isn't told.
                let told = crate::style::tests::draws_its_own(style, |blocks| &blocks.highlight);
                let [x, y, w, h] = row_rect(&rt, 1);
                let (px, py) = (if fx == 0 { x + 0.75 } else { x + w - 0.75 }, y + h * fy);
                let at = format!("{}: row 1 at its {} end, {fy} down", style.id(), ["left", "right"][fx]);
                rt.pointer_move(px, py);
                rt.frame(FRAME);
                let (during, last) = row_builds(&mut rt, 1, (px, py), 40);
                assert!(during.iter().all(|f| f.hovered == told) && last.hovered == told, "{at}: hovered, steadily: {during:?}");
                assert_eq!(rt.state.screen.hot, Some(1), "{at}: the list hears it");
                rt.pointer_down(px, py);
                rt.frame(FRAME);
                rt.pointer_up(px, py);
                rt.frame(FRAME);
                let (during, last) = row_builds(&mut rt, 1, (px, py), 40);
                assert!(
                    during.iter().all(|f| f.hovered == told && f.selected) && last.selected,
                    "{at}: selected, still hovered: {during:?}"
                );
                assert_eq!(rt.state.table.selected_len(), 1, "{at}: the click selected it");
            }
        }
    }
}

/// Phantom leaves no room past the list's edges (`Spacing::list_bleed` is 0): the window's margin
/// beside a row is no part of it, so the pointer there neither hovers it nor, with a click, selects it.
#[test]
fn in_phantom_the_margin_beside_a_row_is_no_part_of_it() {
    let style: &'static dyn AppStyle = &crate::style::phantom::PHANTOM;
    for fx in [0, 1] {
        let mut rt = rows_in(style);
        let margin = crate::style::phantom::spacing().margin;
        let [x, y, w, h] = row_rect(&rt, 1);
        let at = format!("the margin at row 1's {} end", ["left", "right"][fx]);
        let px = if fx == 0 { x - margin / 2.0 } else { x + w + margin / 2.0 };
        assert!(px > 0.0, "{at}: the row starts past the window's margin: {x}");
        let py = y + h / 2.0;
        rt.pointer_move(px, py);
        rt.frame(FRAME);
        let (during, last) = row_builds(&mut rt, 1, (px, py), 20);
        assert!(during.iter().all(|f| !f.hovered) && !last.hovered, "{at}: not hovered: {during:?}");
        rt.pointer_down(px, py);
        rt.frame(FRAME);
        rt.pointer_up(px, py);
        settle(&mut rt);
        assert_eq!(rt.state.table.selected_len(), 0, "{at}: a click there selects nothing");
        assert!(!last_row(1).selected, "{at}: drawn unselected");
    }
}

/// Whatever room a style leaves past the list's edges, the list's columns start as far into the list as
/// Phantom's, so by the window's margin alone further in: the room is past the panel, never in it (a column is at least its cells' padding wide).
#[test]
fn in_every_style_the_lists_columns_sit_where_phantoms_do() {
    let name_header = |rt: &Runtime<crate::model::Phantom>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.role == "columnheader" && e.key.as_deref() == Some("name"))
            .expect("the Name column's header is drawn")
            .rect
    };
    let phantom = name_header(&rows_in(&crate::style::phantom::PHANTOM));
    for style in every_style() {
        let rect = name_header(&rows_in(style));
        let margin = crate::style::Look::build(&ThemeHalf::defaults(style)).ui.spacing().margin - crate::style::phantom::spacing().margin;
        assert!((rect[0] - margin - phantom[0]).abs() < 0.5, "{}: Name's header at {rect:?}, Phantom's at {phantom:?}", style.id());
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

fn own_row(_: &Ui, h: &HighlightData, cells: El, wiring: &HighlightWiring) -> El {
    // Only the torrent list's rows; every other highlight as Phantom attaches it.
    let Some(menu) = wiring.on_menu().filter(|_| h.shape == Shape::Row) else { return cells };
    let menu = el().pin(None, Some(0.0), Some(0.0), Some(0.0)).w(MENU_PART).on_secondary_press_local_handler(menu);
    wiring.attach_highlight(cells, HighlightAttach { menu: false, hover: false, ..HighlightAttach::ALL }).child(menu)
}

impl AppStyle for OwnRow {}

impl Style for OwnRow {
    fn id(&self) -> &'static str {
        "own-row"
    }
    fn name(&self) -> &'static str {
        "Own row"
    }
    fn settings(&self) -> &'static [crate::style::setting::Setting] {
        crate::style::phantom::PHANTOM.settings()
    }
    fn build(&self, settings: &crate::style::setting::Values, parent: crate::style::Parent) -> crate::style::Built {
        let mut built = crate::style::phantom::PHANTOM.build(settings, parent);
        built.blocks.highlight = Rc::new(own_row);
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

#[test]
fn phantom_thieves_switch_grows_its_words_without_setting_their_type_anew_or_jumping() {
    // Set at each size on the way, a word snaps its baseline to whole pixels and hops as it creeps
    // to rest, which going off does (no overshoot carries it there).
    let thieves = begun().iter().copied().find(|s| s.id() == "phantom-thieves").expect("Phantom Thieves is begun");
    // Each letter's type size, its centre and its opacity.
    let letters = |rt: &Runtime<Pair>| -> Vec<(f32, [f32; 2], f32)> {
        rt.elements()
            .into_iter()
            .filter(|e| e.text.as_ref().is_some_and(|t| t.chars().count() == 1))
            .map(|e| {
                let [x, y, w, h] = e.rect;
                (e.text_style.expect("a letter is text").size, [x + w / 2.0, y + h / 2.0], e.opacity)
            })
            .collect()
    };
    for on in [false, true] {
        let ui = crate::style::Look::build(&ThemeHalf::defaults(thieves)).ui;
        let mut rt = Runtime::new(
            Pair { ui, locals: Locals::default(), on: [on; 2], off: false, flips: 0 },
            pair_view,
            (400.0, 240.0),
            Env { system_dark: true, scale: 2.0 },
        );
        rt.poll = Some(pair_poll);
        rt.frame(0.0);
        rt.frame(FRAME);
        let [x, y, w, h] = part(&rt, "sw");
        let (x, y) = (x + w / 2.0, y + h / 2.0);
        rt.pointer_move(x, y);
        super::wait(&mut rt, 1.5);
        let mut before = letters(&rt);
        assert_eq!(before.len(), 10, "ON and OFF, big and small");
        rt.pointer_down(x, y);
        for frame in 0..180 {
            if frame == 10 {
                rt.pointer_up(x, y);
            }
            rt.frame(1.0 / 120.0);
            let now = letters(&rt);
            for (i, (a, b)) in before.iter().zip(&now).enumerate() {
                let at = format!("going {}, frame {frame}, letter {i}", if on { "off" } else { "on" });
                assert_eq!(a.0, b.0, "{at}: its type isn't set anew");
                let moved = (a.1[0] - b.1[0]).hypot(a.1[1] - b.1[1]);
                assert!(moved < 2.0, "{at}: it moved {moved} points in one frame");
            }
            before = now;
        }
        assert_eq!(rt.state.flips, 1, "it was flipped");
    }
}

/// An icon-only button is the kit Button's (`ui.button(..).icon(..)`), so a style draws them all:
/// rune-kit's icon button is named only by Phantom's drawing of the Button and by its dialog frame's ×.
#[test]
fn only_the_button_part_and_the_dialog_frame_build_an_icon_button() {
    fn sources(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("a folder of sources") {
            let path = entry.expect("an entry").path();
            match path.is_dir() {
                true => sources(&path, found),
                false => found.push(path),
            }
        }
    }
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&src, &mut files);
    let may = ["style/phantom/button.rs", "style/phantom/surface.rs", "tests/wired.rs"].map(|f| src.join(f));
    for file in files.iter().filter(|f| f.extension().is_some_and(|e| e == "rs") && !may.contains(f)) {
        let source = std::fs::read_to_string(file).expect("a source file");
        assert!(!source.contains("IconButton"), "{}: build it with `ui.button(..).icon(..)`", file.display());
    }
}

#[test]
fn phantom_thieves_icon_buttons_take_the_pointer_wherever_phantoms_do() {
    let phantom = styles()[0];
    let thieves = begun().iter().copied().find(|s| s.id() == "phantom-thieves").expect("Phantom Thieves is begun");
    let (ours, theirs) = (in_style(thieves), in_style(phantom));
    let middle = |rt: &Runtime<crate::model::Phantom>, key: &str| {
        let e = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect("drawn");
        (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)
    };
    // Points half a point apart around each button's middle.
    let offsets = |n: i32| (-n..n).map(|i| i as f32 / 2.0 + 0.25);
    // macOS has its menu bar, and no ☰.
    let menu = (!cfg!(target_os = "macos")).then_some("main-menu-button");
    for key in menu.into_iter().chain(["toggle-button-0"]) {
        let ((x, y), (px, py)) = (middle(&ours, key), middle(&theirs, key));
        let points: Vec<_> = offsets(40)
            .flat_map(|dx| offsets(30).map(move |dy| (dx, dy)))
            .filter(|&(dx, dy)| lands(&theirs, key, px + dx, py + dy))
            .collect();
        assert!(!points.is_empty(), "{key}: Phantom's takes the pointer somewhere");
        for (dx, dy) in points {
            assert!(lands(&ours, key, x + dx, y + dy), "{key}: not {dx}, {dy} from its middle, which Phantom's takes");
        }
    }
}

/// A window with Phantom Thieves' switch, or a choice of two in its place under the same key.
struct TwoWords {
    ui: Ui,
    locals: Locals,
    /// The words of the choice; `None`: the switch.
    words: Option<[&'static str; 2]>,
    first: bool,
    off: bool,
    picks: u32,
}

fn two_words_view(s: &TwoWords, cx: &mut rune::Cx<TwoWords>) -> El {
    s.locals.begin();
    let ui = s.ui.in_window(&s.locals);
    ui.motion(cx);
    let drawn = match s.words {
        None => ui.toggle("two", "Go", s.first, crate::ui::ToggleKind::Switch).disabled(s.off).on_toggle(|s: &mut TwoWords| {
            s.first = !s.first;
            s.picks += 1;
        }),
        Some(words) => {
            let drawn = ui.segments("two", "Go", &words, usize::from(!s.first)).keys(words.map(|word| format!("two-{word}"))).on_pick(
                |s: &mut TwoWords, i| {
                    s.first = i == 0;
                    s.picks += 1;
                },
            );
            // The slot centres the control, 20 points tall with its rim, in a row's height: placed so it lies where the
            // bare switch does.
            let above = (ui.spacing().row - 20.0) / 2.0;
            return el().key("root").w_full().h_full().child(drawn.absolute(AT.0, AT.1 - above));
        }
    };
    el().key("root").w_full().h_full().child(drawn.build().absolute(AT.0, AT.1))
}

fn two_words(words: Option<[&'static str; 2]>, first: bool, reduce: bool) -> Runtime<TwoWords> {
    let ui = crate::style::Look::build(&ThemeHalf::defaults(&crate::style::thieves::THIEVES)).ui;
    let mut rt = Runtime::new(
        TwoWords { ui, locals: Locals::default(), words, first, off: false, picks: 0 },
        two_words_view,
        (300.0, 120.0),
        Env { system_dark: true, scale: 2.0 },
    );
    if reduce {
        rt.set_system_reduced_motion(true);
    }
    rt.poll = Some(|s: &mut TwoWords, now, tx| s.locals.poll(now, tx));
    // Its own faces: the words are measured in them.
    rt.update(|_, tx| crate::style::add_fonts(tx));
    for _ in 0..3 {
        rt.frame(FRAME);
    }
    rt
}

fn drawn(rt: &mut Runtime<TwoWords>) -> Vec<u8> {
    rt.capture_subtree_pixels("root").expect("the window draws on the CPU").rgba().to_vec()
}

/// Every letter and drawing's place, and how much of it shows.
fn placed(rt: &Runtime<TwoWords>) -> Vec<([f32; 4], f32, Option<String>)> {
    rt.elements().into_iter().filter(|e| e.text.is_some()).map(|e| (e.rect, e.opacity, e.text.map(|t| t.to_string()))).collect()
}

/// The middle of the control, and a point on its other word.
const ON_TWO: (f32, f32) = (AT.0 + 41.0, AT.1 + 10.0);
const ON_OTHER: (f32, f32) = (AT.0 + 66.0, AT.1 + 10.0);

#[derive(Clone, Copy, Debug)]
enum Hand {
    To((f32, f32)),
    Down,
    Up,
    Tab,
    /// Space, held, and let go.
    Space,
    SpaceUp,
    Blur,
    Rest,
}

/// A choice of two is the switch: with its words, it draws the switch's frames under the same hand,
/// hovered, pressed, dragged off, flipped there and back, focused and flipped by Space. Its second word alone has other
/// colors, so there the letters' places and strengths are compared.
#[test]
fn phantom_thieves_choice_of_two_is_its_switch_frame_by_frame() {
    use Hand::*;
    let away = To((1.0, 1.0));
    let hands = [
        To(ON_TWO),
        Rest,
        Down,
        Rest,
        Up,
        Rest,
        away,
        Rest,
        To(ON_OTHER),
        Down,
        Up,
        Rest,
        away, // flipped there and back
        Tab,
        Rest,
        To(ON_TWO),
        Down,
        Up,
        Rest,
        Down,
        Up,
        away,
        Rest, // from the keyboard's focus, which still shows
        Space,
        Rest,
        SpaceUp,
        Rest,
        Space,
        SpaceUp,
        Rest, // held, and tapped
        To(ON_TWO),
        Down,
        Rest,
        away,
        Rest,
        Up,
        Rest, // pressed, and let go elsewhere
        Blur,
        Rest,
        To(ON_TWO),
        Down,
        Up,
        away,
        Rest,
        Space,
        SpaceUp,
        Rest, // from the pointer's focus, which doesn't show
    ];
    for reduce in [false, true] {
        let mut both = [None, Some(["ON", "OFF"])].map(|words| two_words(words, true, reduce));
        let (mut moved, mut alike) = (0, 0);
        let mut before = Vec::new();
        for (step, hand) in hands.into_iter().enumerate() {
            for rt in &mut both {
                match hand {
                    To((x, y)) => rt.pointer_move(x, y),
                    Down => {
                        let (x, y) = rt.pointer().expect("it moved");
                        rt.pointer_down(x, y);
                    }
                    Up => {
                        let (x, y) = rt.pointer().expect("it moved");
                        rt.pointer_up(x, y);
                    }
                    Tab => {
                        rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
                    }
                    Space => {
                        rt.key(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
                    }
                    SpaceUp => {
                        rt.key_up(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
                    }
                    Blur => rt.update(|_, tx| tx.blur()),
                    Rest => {}
                }
            }
            for frame in 0..if matches!(hand, Rest) { 45 } else { 4 } {
                let at = format!("reduced {reduce}, step {step} ({hand:?}), frame {frame}");
                let [switch, choice] = &mut both;
                switch.frame(FRAME);
                let flags = last_two();
                choice.frame(FRAME);
                assert_eq!(flags, last_two(), "{at}: what it's drawn from");
                assert_eq!((switch.state.first, switch.state.picks), (choice.state.first, choice.state.picks), "{at}: its value");
                let letters = placed(switch);
                // The small word stands in the middle of its wedge, which the choice finds by measuring it
                // and the switch keeps where the user approved it, under two points away along its tilt.
                for (a, b) in letters.iter().zip(placed(choice)) {
                    let near = a.0.iter().zip(b.0).zip([2.0, 0.3, 0.01, 0.01]).all(|((a, b), off)| (a - b).abs() < off);
                    assert!(near && a.1 == b.1 && a.2 == b.2, "{at}: a letter, {a:?} and {b:?}");
                }
                moved += usize::from(letters != before);
                let small = letters.iter().filter(|(_, opacity, _)| *opacity > 0.0).count() > 2;
                before = letters;
                if switch.state.first && frame > 40 && !small {
                    alike += 1;
                    assert!(drawn(switch) == drawn(choice), "{at}: its pixels");
                }
            }
        }
        assert_eq!(both[0].state.picks, 8, "the hand flipped it");
        // How much it moves under Reduce Motion is the switch's to say.
        assert!((reduce || moved > 100) && alike > 10, "it moved in {moved} frames, and its pixels were compared in {alike}");
    }
}

/// `<key>` pressed and let go.
fn tap(rt: &mut Runtime<TwoWords>, key: Key) {
    let ev = KeyEvent { key, mods: Mods::default() };
    rt.key(ev.clone());
    rt.frame(FRAME);
    rt.key_up(ev);
    rt.frame(FRAME);
}

/// It stays a choice: two named radios in a named group, for a screen reader and the keys. Tab
/// reaches the one chosen, an arrow picks the other and moves the focus to it, and Space or a press of
/// the pointer anywhere on it picks the other, as on a switch, which the arrows go on from.
#[test]
fn phantom_thieves_choice_of_two_is_two_named_options_to_the_keys_and_a_screen_reader() {
    let mut rt = two_words(Some(["sRGB", "P3"]), true, false);
    let radios = |rt: &Runtime<TwoWords>| -> Vec<(String, bool, bool)> {
        rt.elements()
            .into_iter()
            .filter(|e| e.role == "radio")
            .map(|e| (e.label.unwrap_or_default().to_string(), e.item_selected, e.focused))
            .collect()
    };
    let said = |srgb: (bool, bool), p3: (bool, bool)| vec![("sRGB".to_owned(), srgb.0, srgb.1), ("P3".to_owned(), p3.0, p3.1)];
    assert_eq!(radios(&rt), said((true, false), (false, false)));
    // Nothing else of the control is read out: no letters, no button.
    fn node<'a>(v: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
        if v["key"] == key { Some(v) } else { v["children"].as_array()?.iter().find_map(|c| node(c, key)) }
    }
    let tree = serde_json::from_str(&rt.accessibility_json().to_string()).expect("JSON");
    let group = node(&tree, "two").unwrap_or_else(|| panic!("the group is read out: {tree}"));
    let heard: Vec<_> = group["children"]
        .as_array()
        .expect("its options")
        .iter()
        .map(|c| (c["key"].as_str(), c["children"].as_array().map_or(0, Vec::len)))
        .collect();
    assert_eq!(heard, [(Some("two-sRGB"), 0), (Some("two-P3"), 0)], "{group}");
    assert!(rt.accessibility_action("two-P3", rune::rune_a11y::Action::Click, None), "a screen reader picks P3");
    rt.frame(FRAME);
    assert!(!rt.state.first);
    assert!(rt.accessibility_action("two-sRGB", rune::rune_a11y::Action::Click, None), "and sRGB");
    rt.frame(FRAME);
    assert!(rt.state.first);
    rt.state.picks = 0;
    tap(&mut rt, Key::Tab);
    assert_eq!(radios(&rt), said((true, true), (false, false)), "Tab reaches the one chosen");
    for (key, srgb) in [(Key::Right, false), (Key::Right, true), (Key::Left, false), (Key::Left, true)] {
        tap(&mut rt, key.clone());
        assert_eq!(rt.state.first, srgb, "{key:?} picks the other");
        assert_eq!(radios(&rt), said((srgb, srgb), (!srgb, !srgb)), "{key:?} moves the focus with it");
        assert!(last_two().focused, "{key:?}: it shows the keyboard focus");
    }
    super::wait(&mut rt, TAP + 0.1);
    for srgb in [false, true] {
        tap(&mut rt, Key::Text(" ".into()));
        assert_eq!(rt.state.first, srgb, "Space picks the other");
        assert_eq!(radios(&rt), said((srgb, srgb), (!srgb, !srgb)), "and moves the focus with it");
        assert!(last_two().focused, "which still shows");
    }
    assert_eq!(rt.state.picks, 6);
    tap(&mut rt, Key::Home);
    assert_eq!((rt.state.first, rt.state.picks), (true, 6), "the first option, chosen, stays so");
    assert!(rt.accessibility_action("two-sRGB", rune::rune_a11y::Action::Click, None));
    rt.frame(FRAME);
    assert_eq!((rt.state.first, rt.state.picks), (true, 6), "a screen reader picking the one chosen changes nothing");
    // Either end of it, as the switch.
    for (x, y) in [ON_TWO, ON_OTHER, (AT.0 + 8.0, AT.1 + 10.0), ON_OTHER] {
        let before = rt.state.first;
        click_at(&mut rt, (x, y));
        rt.frame(FRAME);
        assert_eq!(rt.state.first, !before, "a press at {x} picks the other");
        assert_eq!(radios(&rt), said((!before, !before), (before, before)), "a press at {x}: which takes the focus");
    }
    tap(&mut rt, Key::Right);
    assert!(!rt.state.first, "an arrow goes on from there");
    rt.update(|_, tx| tx.blur());
    rt.frame(FRAME);
    click_at(&mut rt, ON_TWO);
    rt.frame(FRAME);
    assert_eq!(radios(&rt), said((true, true), (false, false)), "a press gives it the focus, as the switch's does");
    assert!(!last_two().focused, "the pointer's, which doesn't show");
    tap(&mut rt, Key::Right);
    assert!(last_two().focused, "an arrow shows where it went");
}

fn last_two() -> Flags {
    BUILT.with(|b| b.borrow().iter().rev().find(|e| e.0 == "two").expect("it was built").1)
}

/// At rest, hovered or not, it asks for no frames.
#[test]
fn phantom_thieves_choice_of_two_draws_no_frame_at_rest() {
    let mut rt = two_words(Some(["sRGB", "P3"]), true, false);
    for hovered in [false, true] {
        if hovered {
            rt.pointer_move(ON_TWO.0, ON_TWO.1);
        }
        super::wait(&mut rt, 2.0);
        let views = rt.state.locals.views();
        super::wait(&mut rt, 1.0);
        assert_eq!(rt.state.locals.views(), views, "hovered {hovered}: at rest the view isn't built again");
    }
}

/// The bar grows only for words that need it, and holds each word clear of the other's wedge.
#[test]
fn phantom_thieves_choice_of_two_is_as_wide_as_its_words_need() {
    let ui = crate::style::Look::build(&ThemeHalf::defaults(&crate::style::thieves::THIEVES)).ui;
    let width = |words: [&str; 2]| ui.choice_width(&words);
    assert_eq!(width(["ON", "OFF"]), 82.0, "the switch's");
    assert!(width(["Square", "Round"]) > 82.0);
    for words in [["sRGB", "P3"], ["Light", "Dark"], ["Square", "Round"]] {
        for first in [true, false] {
            let mut rt = two_words(Some(words), first, false);
            rt.pointer_move(ON_TWO.0, ON_TWO.1);
            super::wait(&mut rt, 1.5);
            let shown: Vec<_> = placed(&rt).into_iter().filter(|(_, opacity, _)| *opacity > 0.5).collect();
            assert_eq!(shown.len(), words[0].len() + words[1].len(), "{words:?}: both words show, hovered");
            // The words in order, the first's letters left of the second's.
            let (one, two) = shown.split_at(words[0].len());
            let right = one.iter().map(|(r, ..)| r[0] + r[2]).fold(f32::MIN, f32::max);
            let left = two.iter().map(|(r, ..)| r[0]).fold(f32::MAX, f32::min);
            assert!(
                right <= left,
                "{words:?}, the {} chosen: the first ends at {right}, the second starts at {left}",
                if first { "first" } else { "second" }
            );
        }
    }
}
