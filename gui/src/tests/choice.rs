//! A choice as a style's `segments` slot draws it (ADR 0016), for a plain drawing of it and those of Persona 3 Reload's
//! two styles: what it is to the keys, the pointer and a screen reader is Phantom's, whatever the style draws.

use std::rc::Rc;

use rune::{El, Env, Key, KeyEvent, Mods, Runtime, el, row, text};

use super::FRAME;
use crate::style::reload::{BOTH, DARK_HOUR, FULL_MOON};
use crate::style::setting::{Setting, Values};
use crate::style::{AppStyle, Built, Look, Parent, Style, ThemeHalf};
use crate::ui::{Blocks, Locals, SegmentsSlot, Ui};

const AT: (f32, f32) = (60.0, 40.0);

struct Window {
    ui: Ui,
    locals: Locals,
    words: &'static [&'static str],
    selected: usize,
    first_focus: bool,
    picks: Vec<usize>,
}

fn view(s: &Window, cx: &mut rune::Cx<Window>) -> El {
    s.locals.begin();
    let ui = s.ui.in_window(&s.locals);
    ui.motion(cx);
    let choice = ui.segments("tone", "Tone", s.words, s.selected).first_focus(s.first_focus).on_pick(|s: &mut Window, i| {
        s.selected = i;
        s.picks.push(i);
    });
    let before = el().key("before").role("button").focusable(true).size(20.0, 20.0);
    el().key("root").w_full().h_full().child(before).child(choice.absolute(AT.0, AT.1))
}

/// The least a style can draw: its words, each 60 points wide.
fn plain() -> SegmentsSlot {
    SegmentsSlot {
        draw: Rc::new(|_, s, _, wiring| {
            let word = |(i, segment): (usize, &crate::ui::Segment)| {
                let word = row().size(60.0, 28.0).center().child(text(segment.label.clone()).a11y_hidden());
                wiring.ordered(i, wiring.segment(i, word.on_press(wiring.pick(i))))
            };
            wiring.group(row().children(s.segments.iter().enumerate().map(word).collect::<Vec<_>>())).key(s.key.to_owned())
        }),
        width: Rc::new(|_, words, _| 60.0 * words.len() as f32),
    }
}

/// Phantom with its choices drawn by [`plain`].
struct Plain;

impl AppStyle for Plain {}

impl Style for Plain {
    fn id(&self) -> &'static str {
        "plain"
    }
    fn name(&self) -> &'static str {
        "Plain"
    }
    fn settings(&self) -> &'static [Setting] {
        &[]
    }
    fn build(&self, _: &Values, parent: Parent) -> Built {
        let parent = parent(true);
        Built { blocks: Blocks { segments: plain(), ..parent.blocks }, ..parent }
    }
}

/// The plain one and Persona 3 Reload's two, each by its name.
fn drawn() -> Vec<(&'static str, Ui)> {
    vec![("plain", ui_of(&Plain)), (FULL_MOON.name(), ui_of(&FULL_MOON)), (DARK_HOUR.name(), ui_of(&DARK_HOUR))]
}

fn window(ui: Ui, words: &'static [&'static str], selected: usize, reduce: bool) -> Runtime<Window> {
    let state = Window { ui, locals: Locals::default(), words, selected, first_focus: false, picks: Vec::new() };
    let mut rt = Runtime::new(state, view, (500.0, 120.0), Env { system_dark: true, scale: 2.0 });
    rt.set_system_reduced_motion(reduce);
    rt.poll = Some(|s: &mut Window, now, tx| s.locals.poll(now, tx));
    rt.update(|_, tx| crate::style::add_fonts(tx));
    frames(&mut rt, 3);
    rt
}

fn frames(rt: &mut Runtime<Window>, n: usize) {
    for _ in 0..n {
        rt.frame(FRAME);
    }
}

fn tap(rt: &mut Runtime<Window>, key: Key) {
    let ev = KeyEvent { key, mods: Mods::default() };
    rt.key(ev.clone());
    rt.key_up(ev);
    rt.frame(FRAME);
}

fn click(rt: &mut Runtime<Window>, i: usize) {
    let (x, y) = rt.find(&format!("segment{i}")).expect("it's drawn");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

/// Which value has the focus.
fn focused(rt: &Runtime<Window>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused && e.role == "radio").and_then(|e| e.label).map(|l| l.to_string())
}

const THREE: &[&str] = &["Small", "Regular", "Large"];
/// Two, three and more.
const WORDS: [&[&str]; 3] = [&["Light", "Dark"], THREE, &["One", "Two", "Three", "Four", "Five"]];

#[test]
fn it_is_a_named_group_of_radios_one_chosen() {
    for (style, ui) in drawn() {
        for words in WORDS {
            let mut rt = window(ui.clone(), words, 1, false);
            let group = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("tone")).expect("the group has its key");
            assert_eq!((group.role, group.label.as_deref()), ("radiogroup", Some("Tone")), "{style}");
            let radios: Vec<_> = rt.elements().into_iter().filter(|e| e.role == "radio").collect();
            let said: Vec<_> = radios.iter().map(|e| (e.label.clone().unwrap_or_default().to_string(), e.item_selected)).collect();
            let meant: Vec<_> = words.iter().enumerate().map(|(i, w)| ((*w).to_owned(), i == 1)).collect();
            assert_eq!(said, meant, "{style}");
            let last = words.len() - 1;
            assert!(rt.accessibility_action(&format!("segment{last}"), rune::rune_a11y::Action::Click, None), "{style}");
            rt.frame(FRAME);
            assert_eq!(rt.state.selected, last, "{style}: a screen reader picks the last");
        }
    }
}

#[test]
fn tab_reaches_the_one_chosen_and_the_arrows_pick_the_one_beside_it_wrapping() {
    for (style, ui) in drawn() {
        for words in WORDS {
            let mut rt = window(ui.clone(), words, 1, false);
            tap(&mut rt, Key::Tab);
            assert_eq!(focused(&rt), None, "{style}: what's before it comes first");
            tap(&mut rt, Key::Tab);
            assert_eq!(focused(&rt).as_deref(), Some(words[1]), "{style}");
            assert_eq!(rt.state.picks, [0; 0], "{style}: reaching it picks nothing");
            for (key, by) in [(Key::Right, 1), (Key::Left, words.len() - 1)] {
                for _ in 0..words.len() {
                    let to = (rt.state.selected + by) % words.len();
                    tap(&mut rt, key.clone());
                    assert_eq!(rt.state.selected, to, "{style}: {key:?} picks {}", words[to]);
                    assert_eq!(focused(&rt).as_deref(), Some(words[to]), "{style}: with the focus");
                }
            }
            tap(&mut rt, Key::Tab);
            assert_ne!(focused(&rt).as_deref(), Some(words[(rt.state.selected + 1) % words.len()]), "{style}: it's one Tab stop");
        }
    }
}

#[test]
fn first_in_the_tab_order_where_the_screen_says_so() {
    for (style, ui) in drawn() {
        let mut rt = window(ui, THREE, 2, false);
        rt.update(|s, _| s.first_focus = true);
        rt.frame(FRAME);
        tap(&mut rt, Key::Tab);
        assert_eq!(focused(&rt).as_deref(), Some("Large"), "{style}");
    }
}

/// Each pick takes at once, a frame after the last, whatever is still on its way to it, by the pointer and the keys.
#[test]
fn picked_again_on_the_way_it_takes_the_last() {
    for (style, ui) in drawn() {
        let mut rt = window(ui, THREE, 0, false);
        for i in [1, 2, 0, 2] {
            click(&mut rt, i);
            rt.frame(FRAME);
            assert_eq!(rt.state.selected, i, "{style}");
        }
        for to in [1, 0, 2] {
            tap(&mut rt, Key::Left);
            assert_eq!(rt.state.selected, to, "{style}");
        }
        assert_eq!(rt.state.picks, [1, 2, 0, 2, 1, 0, 2], "{style}: each once");
    }
}

/// A row that shows a dropdown where the choice doesn't fit goes by the width it's drawn in.
#[test]
fn its_as_wide_as_it_says() {
    for (style, ui) in drawn() {
        for words in WORDS {
            let rt = window(ui.clone(), words, 0, false);
            let drawn = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("tone")).expect("it's drawn").rect;
            assert_eq!(drawn[2], ui.choice_width(words), "{style}: {words:?}");
        }
    }
}

/// The window's pixels, 1000 by 240.
fn pixels(rt: &mut Runtime<Window>) -> Vec<[u8; 4]> {
    let all = rt.capture_subtree_pixels("root").expect("the window draws on the CPU").rgba().to_vec();
    all.as_chunks::<4>().0.to_vec()
}

fn ui_of(style: &'static dyn AppStyle) -> Ui {
    Look::build(&ThemeHalf::defaults(style)).ui
}

/// Persona 3 Reload's lists have taller rows than Phantom's; a control in a row of settings keeps its height.
#[test]
fn persona_3_reloads_rows_are_taller_and_its_controls_are_not() {
    for style in BOTH {
        let ui = ui_of(style);
        assert_eq!((ui.spacing().row, ui.spacing().control), (30.0, 28.0));
        let rt = window(ui, THREE, 0, false);
        let drawn = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("tone")).expect("it's drawn");
        assert_eq!(drawn.rect[3], 28.0);
    }
}

/// Persona 3 Reload's white part slides over several frames, two values away too, and is there at once under Reduce Motion.
#[test]
fn persona_3_reloads_white_part_slides_and_not_under_reduce_motion() {
    for style in BOTH {
        for reduce in [false, true] {
            let mut rt = window(ui_of(style), THREE, 0, reduce);
            frames(&mut rt, 60);
            click(&mut rt, 2);
            rt.pointer_move(1.0, 1.0);
            let shown: Vec<_> = (0..60)
                .map(|_| {
                    rt.frame(FRAME);
                    pixels(&mut rt)
                })
                .collect();
            let there = shown.iter().position(|p| p == &shown[59]).expect("it rests");
            assert!(if reduce { there == 0 } else { (6..=12).contains(&there) }, "{style}, reduced {reduce}: there on frame {there}");
        }
    }
}

/// Persona 3 Reload's keyboard outline is round the whole choice, whichever value is chosen.
#[test]
fn persona_3_reloads_outline_is_round_the_whole_choice() {
    for style in BOTH {
        for selected in 0..3 {
            let mut rt = window(ui_of(style), THREE, selected, false);
            let [x, y, w, h] = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("tone")).expect("it's drawn").rect;
            tap(&mut rt, Key::Tab);
            frames(&mut rt, 60);
            let before = pixels(&mut rt);
            tap(&mut rt, Key::Tab);
            frames(&mut rt, 60);
            let after = pixels(&mut rt);
            let at = |x: f32, y: f32| (y * 2.0) as usize * 1000 + (x * 2.0) as usize;
            let each = w / 3.0;
            // Over and under the middle of each segment, and off either end.
            let round = (0..3).flat_map(|i| [-2.8, h + 2.8].map(|dy| at(x + each * (i as f32 + 0.5), y + dy)));
            let round: Vec<usize> = round.chain([at(x - 2.8, y + h / 2.0), at(x + w + 2.8, y + h / 2.0)]).collect();
            for i in &round {
                assert!(
                    before[*i] != after[*i] && after[*i] == after[round[0]],
                    "{style}, {selected}: {:?}",
                    round.iter().map(|i| after[*i]).collect::<Vec<_>>()
                );
            }
        }
    }
}

/// As a pick changes the style, its words are in the new one's inks at once, as the pill under them is.
#[test]
fn persona_3_reloads_words_change_look_with_the_pill() {
    let mut rt = window(ui_of(&FULL_MOON), THREE, 1, false);
    frames(&mut rt, 60);
    rt.update(|s, _| s.ui = ui_of(&DARK_HOUR));
    rt.frame(FRAME);
    let at_once = pixels(&mut rt);
    frames(&mut rt, 60);
    assert!(at_once == pixels(&mut rt));
}
