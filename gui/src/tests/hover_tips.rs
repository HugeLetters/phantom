//! The tooltips of `.help` in a look that draws its own ([`crate::ui::Locals::hovered`]): Phantom Thieves' slip
//! comes and goes with Rune's tooltip, in its box, wherever that's from. Each test holds the slip on screen to what
//! a person did, not to Rune's own state.

use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, ScrollSpec, Transition, col, el, row};

use crate::service::MemoryService;
use crate::style::phantom::PHANTOM;
use crate::style::theme::Appearance;
use crate::style::thieves::THIEVES;
use crate::style::{AppStyle, Look, Style, ThemeHalf};
use crate::ui::{Asks, DialogButtons, Locals, Ui};

const FRAME: f64 = 1.0 / 60.0;
const PATH: &str = "/Users/someone/Movies/Open movies/Blender Foundation/Tears of Steel (2012), the 4K remastered edition/A folder \
    with a name long enough that no line of a small window could ever hold it whole/Tears of Steel (2012) 2160p.mkv";

struct Window {
    ui: Ui,
    locals: Locals,
    zoom: f32,
    dialog: bool,
    /// The first of the two controls is there, and says this.
    one: Option<&'static str>,
}

fn view(s: &Window, cx: &mut Cx<Window>) -> El {
    s.locals.begin();
    let ui = s.ui.in_window(&s.locals);
    cx.help_look(ui.help_look());
    cx.zoom(s.zoom);
    s.locals.set_reduced(cx.is_reduced_motion());
    let mut layer = Vec::new();
    if s.dialog {
        let asks = Asks { key: "ask", title: "Ask", name: None, kind: None, window: Some((600.0, 400.0)) };
        let content = |ui: &Ui| {
            let verb = ui.button("verb", "OK").on_press(|_: &mut Window| {}).build();
            (el().key("in-dialog").size(200.0, 20.0).help("In the dialog"), DialogButtons::new(verb))
        };
        ui.dialog(asks, content, |s: &mut Window| s.dialog = false, |_, _, _| false, &mut layer);
    }
    let control = |key: &'static str, help: &'static str| {
        el().key(key).label(key).size(80.0, 24.0).focusable(true).help(help).on_press(|_: &mut Window| {}).transition(Transition::none())
    };
    let controls = row().h(24.0).gap(4.0).children(s.one.map(|help| control("one", help))).child(control("two", "Two's"));
    let list = col().key("list").w_full().h(100.0).scroll(ScrollSpec { stick_bottom: false }).child(el().h(1000.0));
    let foot = row().w_full().child(control("path", PATH)).child(el().grow(1.0)).child(control("corner", PATH));
    ui.root(col().w_full().h_full().child(controls).child(list).child(el().grow(1.0)).child(foot), layer)
}

struct Desk(Runtime<Window>);

impl Desk {
    fn new(style: &'static dyn AppStyle) -> Desk {
        let ui = Look::build(&ThemeHalf::defaults(style)).ui;
        let state = Window { ui, locals: Locals::default(), zoom: 1.0, dialog: false, one: Some("One's") };
        let mut rt = Runtime::new(state, view, (600.0, 400.0), Env { system_dark: true, scale: 1.0 });
        rt.poll = Some(|s, now, tx| s.locals.poll(now, tx));
        let mut desk = Desk(rt);
        desk.wait(0.1);
        desk
    }

    /// A frame, and what `main` does after it.
    fn frame(&mut self) {
        self.0.frame(FRAME);
        self.0.state.locals.hovered(self.0.help_tooltip());
    }

    fn wait(&mut self, secs: f64) {
        for _ in 0..(secs / FRAME).round() as usize {
            self.frame();
        }
    }

    fn set(&mut self, set: impl FnOnce(&mut Window)) {
        self.0.update(|s, _| set(s));
        self.frame();
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        let found = self.0.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
        found.unwrap_or_else(|| panic!("no {key}")).rect
    }

    fn go(&mut self, key: &str) -> (f32, f32) {
        let [x, y, w, h] = self.rect(key);
        let at = (x + w / 2.0, y + h / 2.0);
        self.0.pointer_move(at.0, at.1);
        self.frame();
        at
    }

    /// The pointer on `key` until its tooltip is there and at rest.
    fn rest_on(&mut self, key: &str) -> (f32, f32) {
        let at = self.go(key);
        self.wait(1.0);
        at
    }

    /// The slips on screen: what each says and its box as laid out, before it's tilted, those shown, and those leaving.
    fn slips(&self) -> [Vec<(String, [f32; 4])>; 2] {
        let elements = self.0.elements();
        let slips = |leaving: bool| {
            let of = elements.iter().enumerate().filter(|(_, e)| e.key.as_deref() == Some("hover-tip-content"));
            of.filter(|(_, e)| e.path.contains("leaving") == leaving)
                .map(|(i, e)| {
                    let words = elements[i..].iter().find_map(|e| e.text.clone()).expect("a slip says something");
                    (words, e.target)
                })
                .collect()
        };
        [slips(false), slips(true)]
    }

    fn says(&self) -> Vec<String> {
        self.slips()[0].iter().map(|(words, _)| words.clone()).collect()
    }
}

/// It comes once the pointer has rested half a second, under its control and as wide as its words, at any zoom.
/// Phantom's window shows none: there it's Rune's own.
#[test]
fn a_slip_comes_after_the_wait_under_its_control() {
    for zoom in [1.0, 1.5] {
        let mut d = Desk::new(&THIEVES);
        d.set(|s| s.zoom = zoom);
        d.go("one");
        d.wait(0.4);
        // A move starts the wait again.
        let [x, y, ..] = d.rect("one");
        d.0.pointer_move(x + 5.0, y + 5.0);
        d.wait(0.45);
        assert!(d.says().is_empty(), "not yet");
        d.wait(0.1);
        assert_eq!(d.says(), ["One's"], "zoom {zoom}");
        d.wait(0.5);
        let ([x, y, w, h], (_, slip)) = (d.rect("one"), d.slips()[0][0].clone());
        assert!((slip[1] - (y + h) - 4.0).abs() < 1.5, "zoom {zoom}: 4 points under it: {slip:?}");
        assert!(slip[2] < 80.0, "zoom {zoom}: as wide as its words: {slip:?}");
        assert!(slip[0] < x + w && slip[0] + slip[2] > x, "zoom {zoom}: beside it: {slip:?}");
    }
    let mut d = Desk::new(&PHANTOM);
    d.rest_on("one");
    assert!(d.says().is_empty() && d.0.help_tooltip().is_some(), "Rune's");
}

/// Whatever hides Rune's hides the slip, at once, and it stays away while the pointer stays on the control.
#[test]
fn a_press_a_key_a_scroll_or_another_window_hides_it_and_it_stays_away() {
    type Act = fn(&mut Desk, (f32, f32));
    let acts: [(&str, Act); 4] = [
        ("press", |d, (x, y)| {
            d.0.pointer_down(x, y);
            d.0.pointer_up(x, y);
        }),
        ("key", |d, _| d.0.key(KeyEvent { key: Key::Down, mods: Mods::default() })),
        ("scroll", |d, (x, y)| d.0.wheel(x, y, -30.0)),
        ("another window", |d, _| d.0.window_focus(false)),
    ];
    for (name, act) in acts {
        let mut d = Desk::new(&THIEVES);
        let at = d.rest_on("one");
        assert_eq!(d.says(), ["One's"], "{name}");
        act(&mut d, at);
        d.wait(0.05);
        assert!(d.says().is_empty(), "{name}: hidden");
        d.wait(0.2);
        assert!(d.slips().iter().all(Vec::is_empty), "{name}: gone");
        d.wait(1.0);
        assert!(d.says().is_empty(), "{name}: it doesn't come back by itself");
    }
}

/// On to the neighbour: the first one's slip leaves, and the second's comes after a wait of its own.
#[test]
fn it_leaves_as_the_pointer_does_and_the_neighbours_waits_its_turn() {
    let mut d = Desk::new(&THIEVES);
    d.rest_on("one");
    let was = d.slips()[0][0].1;
    d.go("two");
    d.frame();
    let [shown, leaving] = d.slips();
    assert!(shown.is_empty() && leaving.len() == 1, "{shown:?} {leaving:?}");
    assert_eq!(leaving[0].1, was, "from where it was");
    d.wait(0.4);
    assert!(d.slips().iter().all(Vec::is_empty), "nothing between the two");
    d.wait(0.6);
    assert_eq!(d.says(), ["Two's"]);
    d.0.pointer_leave();
    d.wait(0.2);
    assert!(d.slips().iter().all(Vec::is_empty), "out of the window");
}

/// A control that goes takes its slip with it; one that says something else has its slip say it.
#[test]
fn it_follows_its_control() {
    let mut d = Desk::new(&THIEVES);
    d.rest_on("one");
    d.set(|s| s.one = Some("One's, but longer"));
    d.wait(0.05);
    let slips = d.slips();
    assert_eq!((d.says(), slips[1].len()), (vec!["One's, but longer".to_owned()], 0), "the same slip");
    d.set(|s| s.one = None);
    d.0.pointer_move(300.0, 300.0);
    d.wait(0.2);
    assert!(d.slips().iter().all(Vec::is_empty));
}

/// In a dialog it's over the dialog; what the dialog covers says nothing.
#[test]
fn over_a_dialog_and_none_from_under_it() {
    let mut d = Desk::new(&THIEVES);
    d.set(|s| s.dialog = true);
    d.wait(1.0);
    d.rest_on("in-dialog");
    assert_eq!(d.says(), ["In the dialog"]);
    let order: Vec<_> = d.0.elements().into_iter().filter_map(|e| e.key).collect();
    let at = |key: &str| order.iter().position(|k| k == key).unwrap_or_else(|| panic!("no {key}"));
    assert!(at("hover-tip-content") > at("ask-dialog"), "{order:?}");
    d.rest_on("one");
    assert!(d.says().is_empty(), "under the scrim");
}

/// A long path wraps, whole, and stays in the window with its tilt, at the window's foot too, where it's over its
/// control; and no line is cut.
#[test]
fn a_long_path_wraps_and_stays_in_the_window() {
    for size in [(960.0, 600.0), (640.0, 320.0), (320.0, 240.0)] {
        for key in ["path", "corner"] {
            let mut d = Desk::new(&THIEVES);
            d.0.set_viewport(size, 1.0);
            d.wait(0.1);
            d.rest_on(key);
            let (words, [.., h]) = d.slips()[0].first().cloned().expect("a slip");
            assert_eq!(words, PATH);
            // As it lies, tilted.
            let [x, y, w, tall] = d.rect("hover-tip-content");
            assert!(x >= 0.0 && x + w <= size.0 && y >= 0.0, "{key} at {size:?}: {:?}", [x, y, w, tall]);
            assert!(y + tall <= d.rect(key)[1] + 2.0, "{key} at {size:?}: over its control: {:?}", [x, y, w, tall]);
            // Its box holds its lines: Rune measured the words it's in.
            let text = d.0.elements().into_iter().find(|e| e.text.as_deref() == Some(PATH) && !e.exiting).expect("its words");
            assert!(text.target[3] <= h && text.target[3] > 18.0 && !text.text_cut, "{key} at {size:?}: {:?} in {h}", text.target);
            let [.., tip] = d.0.help_tooltip().expect("Rune's").1;
            assert!((h - tip).abs() < 1.0, "{key} at {size:?}: the box Rune placed: {h} of {tip}");
        }
    }
}

/// A screen reader hears it from the control, once: the slip is a picture, that takes no pointer, focus or key.
#[test]
fn a_screen_reader_hears_the_control_not_the_slip() {
    let mut d = Desk::new(&THIEVES);
    d.0.update(|_, tx| tx.focus("two", true));
    d.rest_on("one");
    let elements = d.0.elements();
    let of = |key: &str| elements.iter().find(|e| e.key.as_deref() == Some(key)).expect("there");
    assert_eq!(of("one").help.as_deref(), Some("One's"));
    assert!(of("hover-tip-content").inert && !of("hover-tip-content").focusable);
    assert!(of("two").focused, "the focus stays");
    let heard = |d: &Desk| format!("{:?}", d.0.accessibility_tree()).matches("One's").count();
    let mut phantom = Desk::new(&PHANTOM);
    phantom.rest_on("one");
    assert!(heard(&d) > 0 && heard(&d) == heard(&phantom), "as in Phantom, whose tooltip Rune draws");
}

/// With Reduce Motion it's whole in its first frame and gone in the first after.
#[test]
fn with_reduce_motion_it_comes_and_goes_at_once() {
    let mut d = Desk::new(&THIEVES);
    d.0.set_system_reduced_motion(true);
    d.go("one");
    while d.says().is_empty() {
        d.frame();
    }
    let picture = |d: &mut Desk| d.0.capture_subtree_pixels("kit-root").expect("drawn on the CPU").rgba().to_vec();
    let first = picture(&mut d);
    d.wait(1.0);
    let then = picture(&mut d);
    assert!(first == then, "nothing moved");
    d.0.pointer_leave();
    d.frame();
    d.frame();
    assert!(d.slips().iter().all(Vec::is_empty));
}

/// The view isn't built while nothing shows, whatever the pointer does over a control, nor while a slip rests.
#[test]
fn it_costs_no_view_but_as_it_comes_and_goes() {
    let mut d = Desk::new(&THIEVES);
    d.go("one");
    d.wait(0.2);
    let views = d.0.state.locals.views();
    let [x, y, ..] = d.rect("one");
    for i in 0..60 {
        d.0.pointer_move(x + 10.0 + i as f32, y + 10.0);
        d.frame();
    }
    assert_eq!(d.0.state.locals.views(), views, "moving over a control");
    d.wait(1.0);
    assert_eq!(d.says(), ["One's"]);
    let views = d.0.state.locals.views();
    d.wait(2.0);
    assert_eq!(d.0.state.locals.views(), views, "at rest");
    assert!(d.0.next_wake().is_none(), "the window sleeps");
}

/// Every control of the main window and of Settings with something to say on hover says it on a slip, and Rune
/// paints nothing of its own.
#[test]
fn no_tooltip_of_the_app_escapes_it() {
    let service = MemoryService::new().with_torrents(vec![super::torrent(0, "A torrent"), super::torrent(1, "B")]);
    let mut rt = super::wired::in_style_with(&THIEVES, service);
    super::tap(&mut rt, "rows/1");
    super::settle(&mut rt);
    let main = every_one(&mut rt, crate::drawn);
    assert!(main > 3, "the toolbar's and the lists': {main}");
    let mut settings = super::settings::appearance_tab();
    settings.main.update(|s, _| {
        for half in [Appearance::Light, Appearance::Dark] {
            s.looks.borrow_mut().set(half, ThemeHalf::defaults(&THIEVES));
        }
    });
    settings.settings.update(|_, _| {});
    settings.settle();
    let settings = every_one(&mut settings.settings, crate::settings_drawn);
    assert!(settings > 1, "{settings}");
}

/// A line that lists keys has each on a chip of its own after its words, in the box Rune gave the words: as tall, and
/// no wider. A screen reader hears the words, the same as in Phantom.
#[test]
fn a_tooltip_that_lists_keys_draws_each_on_a_chip() {
    let open = |style: &'static dyn AppStyle, size: (f32, f32)| {
        let service = MemoryService::new().with_torrents(vec![super::torrent(0, "A torrent")]);
        let mut rt = super::wired::in_style_with(style, service);
        rt.set_viewport(size, 1.0);
        rt.key(crate::shortcuts::keys(crate::commands::InApp::Palette)[0].event());
        super::settle(&mut rt);
        rest(&mut rt, "search-icon");
        rt
    };
    let heard = |rt: &Runtime<crate::model::Phantom>| {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some("search-icon")).and_then(|e| e.help).expect("its help")
    };
    for size in [(960.0, 600.0), (640.0, 320.0)] {
        let rt = open(&THIEVES, size);
        let (words, tip) = rt.help_tooltip().expect("Rune's");
        assert_eq!(chips(&rt).concat(), words.split_whitespace().collect::<String>(), "all it says, at {size:?}");
        assert_eq!(keys(&rt), words.lines().map(|line| line.split(' ').filter(|w| KEYS.contains(w)).count()).collect::<Vec<_>>());
        let slip = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("hover-tip-content")).expect("the slip").target;
        assert!((slip[3] - tip[3]).abs() < 1.0 && slip[2] <= tip[2] + 0.5, "{slip:?} in {tip:?} at {size:?}");
        let ends: Vec<f32> = rt.elements().iter().filter(|e| e.key.as_deref() == Some("keys")).map(|e| e.target[0] + e.target[2]).collect();
        assert!(ends.iter().all(|end| (end - ends[0]).abs() < 0.5), "every line's keys end at the right: {ends:?} at {size:?}");
        assert_eq!(heard(&rt), heard(&open(&PHANTOM, size)), "heard as in Phantom");
    }
    let mut rt = super::wired::in_style_with(&THIEVES, MemoryService::new());
    rest(&mut rt, "add-file");
    let hint = crate::shortcuts::keycaps(crate::commands::InApp::AddFile);
    assert_eq!(chips(&rt)[0], "Adda.torrentfile");
    assert_eq!((keys(&rt), chips(&rt)[1..].concat()), (vec![hint.len()], hint.concat()));
}

/// A look whose keys are wider than the letters Rune sized the box for has its slip as wide as they need, about the same
/// middle and inside the window.
#[test]
fn a_slip_grows_to_hold_keys_wider_than_their_letters() {
    const WIDER: f32 = 60.0;
    struct WideKeys;
    impl AppStyle for WideKeys {}

    impl Style for WideKeys {
        fn id(&self) -> &'static str {
            "wide-keys"
        }
        fn name(&self) -> &'static str {
            "Wide keys"
        }
        fn settings(&self) -> &'static [crate::style::setting::Setting] {
            THIEVES.settings()
        }
        fn build(&self, settings: &crate::style::setting::Values, parent: crate::style::Parent) -> crate::style::Built {
            let mut built = THIEVES.build(settings, parent);
            let [draws, measures] = [built.blocks.text.clone(), built.blocks.text.clone()];
            built.blocks.text.draw = std::rc::Rc::new(move |ui, d, shown| {
                let el = (draws.draw)(ui, d, shown);
                if d.role == crate::ui::Role::Key { el.pr(WIDER) } else { el }
            });
            built.blocks.text.measure = std::rc::Rc::new(move |ui, d, shown, wrap| {
                let (w, h) = (measures.measure)(ui, d, shown, wrap);
                if d.role == crate::ui::Role::Key { (w + WIDER, h) } else { (w, h) }
            });
            built
        }
    }
    static WIDE: WideKeys = WideKeys;
    for size in [(960.0, 600.0), (640.0, 320.0)] {
        let service = MemoryService::new().with_torrents(vec![super::torrent(0, "A torrent")]);
        let mut rt = super::wired::in_style_with(&WIDE, service);
        rt.set_viewport(size, 1.0);
        rt.key(crate::shortcuts::keys(crate::commands::InApp::Palette)[0].event());
        super::settle(&mut rt);
        rest(&mut rt, "search-icon");
        let tip = rt.help_tooltip().expect("Rune's").1;
        let elements = rt.elements();
        let [x, _, w, _] = elements.iter().find(|e| e.key.as_deref() == Some("hover-tip-content")).expect("the slip").target;
        assert!(w > tip[2] + 1.0, "wider than Rune's: {w} of {} at {size:?}", tip[2]);
        assert!(x >= 0.0 && x + w <= size.0, "in the window: {x} + {w} at {size:?}");
        for keys in elements.iter().filter(|e| e.key.as_deref() == Some("keys")) {
            assert!(keys.target[0] + keys.target[2] <= x + w, "the keys are in it: {:?} at {size:?}", keys.target);
        }
    }
}
/// The keys the palette's tooltip names, on every platform.
const KEYS: [&str; 6] = ["Return", "Esc", "⇧", "⌘", "Shift", "Ctrl"];

/// The pointer on `key` until its tooltip is there and at rest.
fn rest(rt: &mut Runtime<crate::model::Phantom>, key: &str) {
    // What's opening has opened.
    for _ in 0..60 {
        rt.frame(FRAME);
    }
    let [x, y, w, h] = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect;
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    for _ in 0..90 {
        rt.frame(FRAME);
        crate::drawn(rt);
    }
}

/// What the slip says, text by text, with no spaces.
fn chips(rt: &Runtime<crate::model::Phantom>) -> Vec<String> {
    let elements = rt.elements();
    let slip = elements.iter().find(|e| e.key.as_deref() == Some("hover-tip-content")).expect("a slip");
    let inside = elements.iter().filter(|e| e.path.starts_with(&slip.path));
    inside.filter_map(|e| e.text.as_ref()).map(|t| t.split_whitespace().collect()).collect()
}

/// How many chips each line of the slip has.
fn keys(rt: &Runtime<crate::model::Phantom>) -> Vec<usize> {
    let elements = rt.elements();
    let rows = elements.iter().filter(|e| e.key.as_deref() == Some("keys"));
    rows.map(|row| elements.iter().filter(|e| e.text.is_some() && e.path.starts_with(&format!("{}/", row.path))).count()).collect()
}

/// Rests on each element with a `.help` that shows one, and how many did.
fn every_one<S: 'static>(rt: &mut Runtime<S>, drawn: fn(&Runtime<S>)) -> usize {
    let helps: Vec<_> = rt.elements().into_iter().filter(|e| e.help.is_some() && e.visible[2] > 0.0).map(|e| (e.path, e.rect)).collect();
    let mut shown = 0;
    for (path, [x, y, w, h]) in helps {
        let frame = |rt: &mut Runtime<S>, secs: f64| {
            rt.frame(secs);
            drawn(rt);
        };
        rt.pointer_move(1.0, 1.0);
        frame(rt, FRAME);
        rt.pointer_move(x + w / 2.0, y + h / 2.0);
        // It rests, it's open, it's drawn.
        [FRAME, 0.6, FRAME].into_iter().for_each(|secs| frame(rt, secs));
        let Some((words, tip)) = rt.help_tooltip().map(|(words, tip)| (words.to_owned(), tip)) else { continue };
        let elements = rt.elements();
        let slip = elements.iter().position(|e| e.key.as_deref() == Some("hover-tip-content")).unwrap_or_else(|| panic!("{path}: no slip"));
        let first = elements[slip..].iter().find_map(|e| e.text.as_deref()).expect("it says something");
        // One that lists keys has its words in a text of their own, before the chips.
        let keyed = elements[slip..].iter().any(|e| e.key.as_deref() == Some("keys"));
        assert!(first == words || keyed && words.starts_with(first), "{path}: {first}");
        let card = rt.instances.iter().rev().find(|i| (0..4).all(|n| (i.rect[n] - tip[n] * 2.0).abs() <= 1.0));
        let card = card.unwrap_or_else(|| panic!("{path}: no box at {tip:?}"));
        assert!(card.fill[3] == 0.0 && card.border[3] == 0.0, "{path}: Rune's own is to be seen");
        shown += 1;
    }
    shown
}

/// A look says by itself whether it draws its tooltips, whatever its floats' way out: with no exit, its slip goes at
/// once; and one whose floats have an exit may leave them to Rune.
#[test]
fn a_look_says_by_itself_that_it_draws_its_tooltips() {
    struct Tips(bool, Option<f32>);
    impl AppStyle for Tips {}

    impl Style for Tips {
        fn id(&self) -> &'static str {
            "tips"
        }
        fn name(&self) -> &'static str {
            "Tips"
        }
        fn settings(&self) -> &'static [crate::style::setting::Setting] {
            PHANTOM.settings()
        }
        fn build(&self, settings: &crate::style::setting::Values, parent: crate::style::Parent) -> crate::style::Built {
            let mut built = PHANTOM.build(settings, parent);
            let draw = built.blocks.backdrop.draw.clone();
            built.blocks.backdrop = crate::ui::Backdrop { draw, exit: self.1, draws_tips: self.0, ..built.blocks.backdrop };
            built
        }
    }
    static DRAWS: Tips = Tips(true, None);
    static LEAVES: Tips = Tips(false, Some(0.2));
    let mut d = Desk::new(&DRAWS);
    d.rest_on("one");
    assert_eq!(d.says(), ["One's"]);
    d.0.pointer_leave();
    d.wait(2.0 * FRAME);
    assert!(d.slips().iter().all(Vec::is_empty), "gone at once");
    let mut d = Desk::new(&LEAVES);
    d.rest_on("one");
    assert!(d.says().is_empty() && d.0.help_tooltip().is_some(), "Rune's");
}
