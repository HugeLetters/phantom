//! The Highlight kit part (design/ui-kit.md §2, part 3; ADR 0016), for every style and in each of
//! its shapes: it's hovered and picked where its content is, at its very edges too, and
//! frame after frame; picked, hovered or the cursor, it draws otherwise than at rest; and whatever
//! it draws, its content stays at its place.

use std::cell::Cell;
use std::rc::Rc;

use rune::{El, Env, Runtime, Tx, TxHandler, el};

use super::FRAME;
use crate::style::{AppStyle, Look, ThemeHalf, begun, styles};
use crate::ui::highlight::HIGHLIGHTS;
use crate::ui::wiring::BUILT;
use crate::ui::{Ground, HighlightFlags, Locals, Shape, Ui};

/// Every shape, on what it sits, with its place in its list: a grid's row has none.
type Case = (Shape, Ground, Option<usize>);
const CASES: [Case; 7] = [
    (Shape::Row, Ground::Panel, Some(0)),
    (Shape::Row, Ground::Secondary, Some(0)),
    (Shape::Row, Ground::Secondary, None),
    (Shape::Item, Ground::Raised, Some(0)),
    (Shape::Tab, Ground::Panel, Some(0)),
    (Shape::Segment, Ground::Panel, Some(0)),
    (Shape::Segment, Ground::Raised, Some(0)),
];

/// Where the content is, and its size.
const AT: (f32, f32) = (60.0, 40.0);
const SIZE: (f32, f32) = (160.0, 28.0);

struct Window {
    ui: Ui,
    locals: Locals,
    case: Case,
    selected: bool,
    cursor: bool,
    /// It has a press of its own that picks it; a list's row has none (the table selects it).
    picks_itself: bool,
    picks: Rc<Cell<u32>>,
    /// What the `Ui` of what's in it, the window's, and that of a float over what's in it said they're within.
    told: Rc<Cell<[HighlightFlags; 3]>>,
}

fn view(s: &Window, _: &mut rune::Cx<Window>) -> El {
    s.locals.begin();
    let (shape, on, index) = s.case;
    let ui = s.ui.in_window(&s.locals).on(on).into_owned();
    let picks = s.picks.clone();
    let content = match shape {
        // A tab's content is its label; the tab is as tall as its bar.
        Shape::Tab => rune::text("Files".to_owned()),
        Shape::Row => rune::row().key("content").w_full().h(SIZE.1).child(rune::text("Content".to_owned())),
        _ => rune::row().key("content").size(SIZE.0, SIZE.1).child(rune::text("Content".to_owned())),
    };
    let table = shape == Shape::Row && on == Ground::Panel;
    let lit = ui.highlight("lit", shape).several(table).end_room(if table { ui.spacing().row_step } else { 0.0 });
    // A grid's row picked is in use whole, as the App icon list's is.
    let lit = lit.in_use(index.is_none() && s.selected);
    let lit = index.into_iter().fold(lit, |lit, i| lit.index(i)).selected(s.selected).cursor(s.cursor);
    let lit =
        if s.picks_itself { lit.on_select(TxHandler::new(move |_: &mut Window, _: &mut Tx| picks.set(picks.get() + 1))) } else { lit };
    let lit = lit.build(|inside| {
        s.told.set([inside.within(), ui.within(), inside.on(Ground::Slip).within()]);
        content
    });
    let lit = match shape {
        Shape::Tab => el().key("bar").size(SIZE.0, SIZE.1).child(lit.key("tab")),
        // A row fills its list.
        Shape::Row => el().key("list").size(SIZE.0, SIZE.1).child(lit),
        _ => lit,
    };
    el().key("root").w_full().h_full().child(lit.absolute(AT.0, AT.1))
}

fn poll(s: &mut Window, now: f64, tx: &mut Tx) -> bool {
    s.locals.poll(now, tx)
}

fn window(style: &'static dyn AppStyle, case: Case) -> Runtime<Window> {
    let look = Look::build(&ThemeHalf::defaults(style));
    let state = Window {
        ui: look.ui,
        locals: Locals::default(),
        case,
        selected: false,
        cursor: false,
        picks_itself: true,
        picks: Rc::new(Cell::new(0)),
        told: Rc::default(),
    };
    let mut rt = Runtime::new(state, view, (300.0, 120.0), Env { system_dark: true, scale: 2.0 });
    rt.poll = Some(poll);
    rt.frame(0.0);
    rt.frame(FRAME);
    rt
}

/// Whether `style` draws the Highlight itself, or leaves it to Phantom's.
fn draws_its_own(style: &'static dyn AppStyle) -> bool {
    crate::style::tests::draws_its_own(style, |blocks| &blocks.highlight)
}

/// Whether `style` draws the Highlight of `case` itself: Jose's shop has the lists' rows, the pane's tabs, a choice's segments, the
/// command palette's rows and a sheet's tiles, and leaves the rest to Phantom's.
fn draws(style: &'static dyn AppStyle, case: Case) -> bool {
    let lists = case.1 == Ground::Panel && matches!(case.0, Shape::Row | Shape::Tab);
    let palette = case.1 == Ground::Raised && case.0 == Shape::Item;
    let choices = case.0 == Shape::Segment;
    let tiles = case.0 == Shape::Row && case.1 == Ground::Secondary && case.2.is_none();
    draws_its_own(style) && (style.id() != "joses-shop" || lists || palette || choices || tiles)
}

fn every_style() -> impl Iterator<Item = &'static dyn AppStyle> {
    styles().iter().chain(begun()).copied()
}

fn wait(rt: &mut Runtime<Window>, seconds: f32) {
    for _ in 0..(seconds / FRAME as f32) as usize {
        rt.frame(FRAME);
    }
}

/// The content's place: what takes the pointer. A style that shifts a row's content keys the place as it.
fn content_rect(rt: &Runtime<Window>, shape: Shape) -> [f32; 4] {
    let key = if shape == Shape::Tab { "tab" } else { "content" };
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect("the content is drawn").rect
}

fn last() -> HighlightFlags {
    HIGHLIGHTS.with(|b| b.borrow().iter().rev().find(|e| e.0 == "lit").expect("it was built").2)
}

/// The flags of each build over `frames` frames, the pointer resting at `x`, `y` as a hand does. Something else has each
/// frame built, as the pointer may move a row with no view built.
fn builds(rt: &mut Runtime<Window>, (x, y): (f32, f32), frames: usize) -> Vec<HighlightFlags> {
    let from = HIGHLIGHTS.with(|b| b.borrow().len());
    for i in 0..frames {
        rt.pointer_move(x + if i % 2 == 0 { 0.05 } else { -0.05 }, y);
        rt.update(|_, _| ());
        rt.frame(FRAME);
    }
    HIGHLIGHTS.with(|b| b.borrow()[from..].iter().filter(|e| e.0 == "lit").map(|e| e.2).collect())
}

fn pixels(rt: &mut Runtime<Window>) -> Vec<u8> {
    rt.capture_subtree_pixels("root").expect("the window draws on the CPU").rgba().to_vec()
}

#[test]
fn in_every_style_every_highlight_is_hovered_and_picked_at_its_edges_steadily() {
    for style in every_style() {
        for case in CASES {
            // Rune paints Phantom's hover, but for a grid's row, whose picture is told.
            let told = draws(style, case) || case.2.is_none();
            for (fx, fy) in [(0.02, 0.5), (0.98, 0.5), (0.5, 0.1), (0.5, 0.9)] {
                let mut rt = window(style, case);
                let [x, y, w, h] = content_rect(&rt, case.0);
                let at = format!("{}: {case:?} at {fx}, {fy}", style.id());
                let p = (x + w * fx, y + h * fy);
                rt.pointer_move(p.0, p.1);
                rt.frame(FRAME);
                let during = builds(&mut rt, p, 30);
                assert!(during.iter().all(|f| f.hovered == told) && last().hovered == told, "{at}: hovered, steadily: {during:?}");
                rt.pointer_down(p.0, p.1);
                rt.frame(FRAME);
                let during = builds(&mut rt, p, 10);
                assert!(during.iter().all(|f| f.hovered == told), "{at}: still hovered while held, steadily: {during:?}");
                rt.pointer_up(p.0, p.1);
                rt.frame(FRAME);
                assert_eq!(rt.state.picks.get(), 1, "{at}: the press picked it");
                rt.update(|s, _| s.selected = true);
                let during = builds(&mut rt, p, 30);
                assert!(during.iter().all(|f| f.hovered == told && f.selected), "{at}: picked, still hovered: {during:?}");
                assert_eq!(content_rect(&rt, case.0), [x, y, w, h], "{at}: the content stays at its place");
            }
        }
    }
}

#[test]
fn in_every_style_a_highlight_picked_hovered_or_the_cursor_draws_otherwise_than_at_rest() {
    for style in every_style() {
        for case in CASES {
            // Phantom Thieves' and the shop's tab bars draw all that a tab is doing, and the shop's choice all that a segment is.
            if matches!((style.id(), case.0), ("phantom-thieves" | "joses-shop", Shape::Tab) | ("joses-shop", Shape::Segment)) {
                continue;
            }
            let at = format!("{}: {case:?}", style.id());
            let mut rt = window(style, case);
            let rest = pixels(&mut rt);
            let [x, y, w, h] = content_rect(&rt, case.0);
            rt.pointer_move(x + w / 2.0, y + h / 2.0);
            wait(&mut rt, 0.6);
            let hovered = pixels(&mut rt);
            rt.pointer_move(1.0, 1.0);
            rt.update(|s, _| s.selected = true);
            wait(&mut rt, 0.8);
            let selected = pixels(&mut rt);
            assert!(selected != rest, "{at}: picked draws as at rest");
            // Every hover shows, the palette's item too (the click runs what's under the pointer),
            // but Phantom's details tabs'.
            if !(case.0 == Shape::Tab && !draws_its_own(style)) {
                assert!(hovered != rest, "{at}: hovered draws as at rest");
            }
            // The cursor shows on a list that selects several and wherever a style draws it.
            if case.0 == Shape::Row && case.1 == Ground::Panel {
                rt.update(|s, _| (s.selected, s.cursor) = (false, true));
                wait(&mut rt, 0.8);
                assert!(pixels(&mut rt) != rest, "{at}: the cursor draws as at rest");
            }
        }
    }
}

/// What's in a Highlight of any shape knows what it's doing, by the flags its slot is told, and nothing outside one does,
/// a surface that opens from it neither.
#[test]
fn whats_in_a_highlight_of_any_shape_knows_what_its_doing() {
    for case in CASES {
        let mut rt = window(&crate::style::thieves::THIEVES, case);
        let [x, y, w, h] = content_rect(&rt, case.0);
        let mut seen = vec![rt.state.told.get()];
        rt.pointer_move(x + w / 2.0, y + h / 2.0);
        for state in [(false, false), (true, false), (true, true)] {
            rt.update(|s, _| (s.selected, s.cursor) = state);
            rt.frame(FRAME);
            let [inside, outside, float] = rt.state.told.get();
            assert_eq!(inside, last(), "{case:?}, {state:?}");
            assert!(inside.hovered && (inside.selected, inside.focused) == state, "{case:?}: {inside:?}");
            assert_eq!([outside, float], [HighlightFlags::default(); 2], "{case:?}, {state:?}");
            seen.push([inside, outside, float]);
        }
        assert_eq!(seen[0], [HighlightFlags::default(); 3], "{case:?}, at rest");
        // The one picked where the keys move the choice itself: not among rows that several are selected of, nor in a grid.
        let several = case.0 == Shape::Row && case.1 == Ground::Panel;
        assert_eq!(seen[2][0].sole, case.2.is_some() && !several, "{case:?}");
    }
}
/// A tab bar drawn by a style: its tabs, the one shown, and what the screen heard picked.
struct Tabs {
    ui: Ui,
    locals: Locals,
    on: Ground,
    selected: usize,
}

fn tabs_view(s: &Tabs, _: &mut rune::Cx<Tabs>) -> El {
    s.locals.begin();
    let ui = s.ui.in_window(&s.locals);
    let words = ["Files", "Info", "Peers"];
    let ui = ui.on(s.on);
    let bar = ui
        .segments("bar", "Details", &words, s.selected)
        .tabs()
        .keys(words.map(|w| format!("tab-{}", w.to_lowercase())))
        .on_pick(|s: &mut Tabs, i| s.selected = i);
    el().key("root").w_full().h_full().child(bar.absolute(20.0, 20.0).w(400.0).h(30.0))
}

/// In every style, on a panel (the details pane's) and on the window (Settings'), a tab bar picks a tab on a click, and from
/// the keys: Tab reaches the tab shown, the arrows pick the one beside it, wrapping.
#[test]
fn in_every_style_a_tab_bar_picks_on_a_click_and_on_the_arrows() {
    use rune::{Key, KeyEvent, Mods};
    for style in every_style() {
        for on in [Ground::Panel, Ground::Main] {
            let at = format!("{}: {on:?}", style.id());
            let look = Look::build(&ThemeHalf::defaults(style));
            let state = Tabs { ui: look.ui, locals: Locals::default(), on, selected: 0 };
            let mut rt = Runtime::new(state, tabs_view, (500.0, 80.0), Env { system_dark: true, scale: 2.0 });
            rt.poll = Some(|s: &mut Tabs, now, tx| s.locals.poll(now, tx));
            for _ in 0..3 {
                rt.frame(FRAME);
            }
            // Settings' tabs are rune-kit's own in Phantom's look; the pane's and a style's carry
            // the screen's keys.
            let info = rt.find("tab-info").or_else(|| rt.find("bar/#0/segment1"));
            let Some((x, y)) = info else {
                panic!("{at}: Info is drawn: {:?}", rt.elements().iter().filter_map(|e| e.key.clone()).collect::<Vec<_>>())
            };
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(FRAME);
            assert_eq!(rt.state.selected, 1, "{at}: a click on Info picks it");
            rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
            rt.frame(FRAME);
            rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
            rt.frame(FRAME);
            assert_eq!(rt.state.selected, 2, "{at}: Right picks Peers");
            rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
            rt.frame(FRAME);
            assert_eq!(rt.state.selected, 0, "{at}: and wraps to Files");
        }
    }
}

/// Phantom Thieves' tabs take the pointer where they lie, whatever their cards do, and a pick is drawn as it's painted: no
/// view is built for its frames.
#[test]
fn a_slapped_tab_moves_no_place_and_builds_no_view_on_its_way() {
    for on in [Ground::Panel, Ground::Main] {
        let look = Look::build(&ThemeHalf::defaults(&crate::style::thieves::THIEVES));
        let state = Tabs { ui: look.ui, locals: Locals::default(), on, selected: 0 };
        let mut rt = Runtime::new(state, tabs_view, (500.0, 80.0), Env { system_dark: true, scale: 2.0 });
        rt.poll = Some(|s: &mut Tabs, now, tx| s.locals.poll(now, tx));
        (0..3).for_each(|_| _ = rt.frame(FRAME));
        let places = |rt: &Runtime<Tabs>| {
            let tabs = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("tab-")));
            tabs.map(|e| e.rect).collect::<Vec<_>>()
        };
        let drawn = |rt: &mut Runtime<Tabs>| rt.capture_subtree_pixels("root").expect("the window draws on the CPU").rgba().to_vec();
        let rest = places(&rt);
        let (x, y) = rt.find("tab-info").expect("Info is drawn");
        rt.pointer_move(x, y);
        rt.frame(FRAME);
        rt.pointer_down(x, y);
        (0..6).for_each(|_| _ = rt.frame(FRAME));
        assert_eq!(places(&rt), rest, "{on:?}: held down");
        rt.pointer_up(x, y);
        (0..2).for_each(|_| _ = rt.frame(FRAME));
        assert_eq!(rt.state.selected, 1, "{on:?}");
        let (views, before) = (rt.state.locals.views(), drawn(&mut rt));
        for _ in 0..4 {
            rt.frame(FRAME);
            assert_eq!(places(&rt), rest, "{on:?}: on its way");
        }
        assert_eq!(rt.state.locals.views(), views, "{on:?}: views built on its way");
        assert!(drawn(&mut rt) != before, "{on:?}: it moved");
    }
}
/// Whether `style` draws the tab bar itself, or leaves it to Phantom's.
fn draws_its_own_tabs(style: &'static dyn AppStyle) -> bool {
    crate::style::tests::draws_its_own(style, |blocks| &blocks.segments.draw)
}

/// In a style that draws its own tab bar, the tab shown draws no hover: the pointer on it changes
/// nothing (the user, `fc196a2b`: Phantom Thieves' zigzag peeked out from under the picked tab).
#[test]
fn in_a_styles_own_tab_bar_the_tab_shown_draws_no_hover() {
    for style in every_style().filter(|s| draws_its_own_tabs(*s)) {
        for on in [Ground::Panel, Ground::Main] {
            // The shop leaves a window's tabs to Phantom's.
            if style.id() == "joses-shop" && on == Ground::Main {
                continue;
            }
            let at = format!("{}: {on:?}", style.id());
            let look = Look::build(&ThemeHalf::defaults(style));
            let state = Tabs { ui: look.ui, locals: Locals::default(), on, selected: 0 };
            let mut rt = Runtime::new(state, tabs_view, (500.0, 80.0), Env { system_dark: true, scale: 2.0 });
            rt.poll = Some(|s: &mut Tabs, now, tx| s.locals.poll(now, tx));
            for _ in 0..(1.0 / FRAME) as usize {
                rt.frame(FRAME);
            }
            let rest = rt.capture_subtree_pixels("root").expect("the window draws on the CPU").rgba().to_vec();
            let (x, y) = rt.find("tab-files").unwrap_or_else(|| panic!("{at}: Files is drawn"));
            rt.pointer_move(x, y);
            for _ in 0..(0.6 / FRAME) as usize {
                rt.frame(FRAME);
            }
            let hovered = rt.capture_subtree_pixels("root").expect("the window draws on the CPU").rgba().to_vec();
            assert!(hovered == rest, "{at}: the tab shown draws a hover");
        }
    }
}

/// A segmented choice, alone in a window.
struct Choice {
    ui: Ui,
    locals: Locals,
    selected: usize,
}

fn choice_view(s: &Choice, _: &mut rune::Cx<Choice>) -> El {
    s.locals.begin();
    let ui = s.ui.in_window(&s.locals);
    let choice = ui.segments("tone", "Tone", &["Light", "Dark"], s.selected).on_pick(|s: &mut Choice, i| s.selected = i);
    el().key("root").w_full().h_full().child(choice.absolute(AT.0, AT.1))
}

/// Tab reaches a segmented choice's segment picked, and its highlight hears it has the keyboard
/// focus, so the style draws its focus mark there (Phantom Thieves' never showed: only Rune's
/// own ring did).
#[test]
fn in_every_style_the_segment_tab_reaches_is_the_focused_one() {
    use rune::{Key, KeyEvent, Mods};
    for style in every_style() {
        let at = style.id();
        let look = Look::build(&ThemeHalf::defaults(style));
        let state = Choice { ui: look.ui, locals: Locals::default(), selected: 1 };
        let mut rt = Runtime::new(state, choice_view, (400.0, 120.0), Env { system_dark: true, scale: 2.0 });
        rt.poll = Some(|s: &mut Choice, now, tx| s.locals.poll(now, tx));
        for _ in 0..3 {
            rt.frame(FRAME);
        }
        rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
        let from = HIGHLIGHTS.with(|b| b.borrow().len());
        let built = BUILT.with(|b| b.borrow().len());
        for _ in 0..3 {
            rt.frame(FRAME);
        }
        // A style that draws a choice of two as one control hears it of the whole.
        let one = BUILT.with(|b| b.borrow()[built..].iter().rev().find(|e| e.0 == "tone").map(|e| e.1.focused));
        if let Some(focused) = one {
            assert!(focused, "{at}: the choice has the focus");
            assert!(rt.elements().iter().any(|e| e.focused && e.label.as_deref() == Some("Dark")), "{at}: on Dark, picked");
            continue;
        }
        let focused: Vec<String> = HIGHLIGHTS
            .with(|b| b.borrow()[from..].iter().filter(|e| e.0.starts_with("tone") && e.2.focused).map(|e| e.0.clone()).collect());
        assert!(focused.iter().any(|k| k == "tone\u{0}segment1"), "{at}: Dark, picked, has the focus: {focused:?}");
        assert!(focused.iter().all(|k| k == "tone\u{0}segment1"), "{at}: only Dark has it: {focused:?}");
    }
}

struct Titled {
    ui: Ui,
    locals: Locals,
    presses: u32,
}

/// A section's title that folds has the look's focus and no other: each style's shows, a look that draws none has none.
/// It's as wide as its chevron and words: a press on them folds, one beside them does nothing.
#[test]
fn in_every_style_a_folding_title_draws_the_looks_focus() {
    let view = |s: &Titled, _: &mut rune::Cx<Titled>| {
        s.locals.begin();
        let ui = s.ui.in_window(&s.locals).on(Ground::Panel).into_owned();
        let title = ui.section_title("every", "Every color", Some(false), |s: &mut Titled| s.presses += 1);
        el().key("root").w_full().h_full().child(el().size(200.0, 60.0).absolute(AT.0, AT.1).child(title))
    };
    // How its focus changes what's drawn, and how many presses a click on its words and one beside them run.
    let run = |ui: Ui| {
        let state = Titled { ui, locals: Locals::default(), presses: 0 };
        let mut rt = Runtime::new(state, view, (300.0, 140.0), Env { system_dark: true, scale: 2.0 });
        rt.poll = Some(|s, now, tx| s.locals.poll(now, tx));
        let settled = |rt: &mut Runtime<Titled>| {
            (0..60).for_each(|_| _ = rt.frame(FRAME));
            rt.capture_subtree_pixels("root").expect("the window draws on the CPU").rgba().to_vec()
        };
        let before = settled(&mut rt);
        rt.update(|_, tx| tx.focus("every-section", true));
        let focused = settled(&mut rt);
        let at = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("every-section")).expect("the title").rect;
        assert!(at[2] < 180.0 && at[3] >= 24.0, "round its words, and tall enough to press: {at:?}");
        let mut click = |x: f32| {
            let y = at[1] + at[3] / 2.0;
            rt.pointer_move(x, y);
            rt.frame(FRAME);
            rt.pointer_down(x, y);
            rt.frame(FRAME);
            rt.pointer_up(x, y);
            rt.frame(FRAME);
            rt.state.presses
        };
        // The end of its section, then the control's middle.
        let beside = click(AT.0 + 196.0);
        let on = click(at[0] + at[2] / 2.0);
        (before != focused, beside, on - beside)
    };
    for style in every_style() {
        assert_eq!(run(Look::build(&ThemeHalf::defaults(style)).ui), (true, 0, 1), "{}", style.id());
    }
    let mut bare = crate::style::phantom::built(true);
    bare.blocks.highlight = Rc::new(|_, _, content, _| content.no_focus_ring());
    assert_eq!(run(Ui::of(bare)), (false, 0, 1));
}
