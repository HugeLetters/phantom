//! What a menu does ([`crate::ui`]'s menus: a context menu, a pull-down, a dropdown's list, a submenu), in
//! every style: its rows, submenus, keys and pointer are Phantom's own (#1012). Where its items come from and
//! what they do is tested with their screens.

use super::wired::every_style;
use rune::{Cx, El, Env, Key, KeyEvent, Mods, PointerButton, Runtime, col, el, row};

use crate::style::phantom::PHANTOM;
use crate::style::thieves::THIEVES;
use crate::style::{AppStyle, Look, Style, ThemeHalf};
use crate::ui::{At, Entry, Icon, Locals, Role, Ui, WhyOff};

pub const FRAME: f64 = 1.0 / 60.0;
pub const SIZE: (f32, f32) = (900.0, 420.0);

/// A menu's entries, given which of its submenus are open.
type Entries = fn(&dyn Fn(&str) -> bool) -> Vec<Entry>;

/// A window with one menu, open or not.
pub struct Window {
    ui: Ui,
    locals: Locals,
    pub open: Option<At>,
    entries: Entries,
    /// The submenus that are open.
    pub subs: Vec<String>,
    /// The greyed item whose reason shows.
    pub off: Option<String>,
    /// It has submenus and greyed items that say why, or it's as plain as a dropdown's list.
    steers: bool,
    /// All it was told, in order.
    pub told: Vec<String>,
    size: (f32, f32),
}

fn on_sub(s: &mut Window, id: &str, open: bool) {
    s.told.push(format!("{} {id}", if open { "opens" } else { "closes" }));
    s.subs.retain(|o| o != id);
    if open {
        s.subs.push(id.to_owned());
    }
}

fn on_pick(s: &mut Window, id: &str, _: &mut rune::Tx) {
    s.told.push(format!("picks {id}"));
    match id {
        _ if id.starts_with("sub") => on_sub(s, id, true),
        // A tick leaves its menu open.
        _ if id.starts_with("tick") => {}
        _ => s.open = None,
    }
}

fn view(s: &Window, cx: &mut Cx<Window>) -> El {
    s.locals.begin();
    s.locals.set_reduced(cx.is_reduced_motion());
    let ui = s.ui.in_window(&s.locals);
    ui.in_room(s.size);
    cx.help_look(ui.help_look());
    let mut layer = Vec::new();
    let is_open = |id: &str| s.subs.iter().any(|o| o == id);
    let entries = (s.entries)(&is_open);
    let close = |s: &mut Window| {
        s.told.push("closes".to_owned());
        s.open = None;
    };
    let why = WhyOff {
        shown: s.off.as_deref(),
        press: |s: &mut Window, id: &str| {
            s.told.push(format!("why {id}"));
            s.off = Some(id.to_owned());
        },
    };
    let trigger = el().key("trigger").label("Open").size(80.0, 24.0).focusable(true).on_press(|s: &mut Window| s.open = Some(At::Below));
    let trigger = match (s.open, s.steers) {
        (Some(At::Point(x, y)), true) => {
            ui.context_menu_subs("m", Some((x, y)), Some(s.size), entries, on_pick, on_sub, why, close, &mut layer);
            trigger
        }
        (Some(At::Point(x, y)), false) => {
            ui.context_menu("m", Some((x, y)), Some(s.size), entries, on_pick, close, &mut layer);
            trigger
        }
        (open, true) => ui.pull_down("m", trigger, open.is_some(), entries, on_pick, on_sub, why, close, &mut layer),
        (open, false) => ui.menu_at_least(0.0, "m", trigger, open, entries, on_pick, close, &mut layer),
    };
    let page = col().w_full().h_full().on_press(|s: &mut Window| s.told.push("under".to_owned()));
    ui.root(page.child(row().child(trigger)), layer)
}

pub struct Desk(pub Runtime<Window>);

impl Desk {
    pub fn new(style: &'static dyn AppStyle, dark: bool, entries: Entries, steers: bool) -> Desk {
        Desk::sized(style, dark, entries, steers, SIZE)
    }

    pub fn sized(style: &'static dyn AppStyle, dark: bool, entries: Entries, steers: bool, size: (f32, f32)) -> Desk {
        let half = if style.id() == PHANTOM.id() { ThemeHalf::phantom(dark) } else { ThemeHalf::defaults(style) };
        let ui = Look::build(&half).ui;
        let locals = Locals::default();
        let state = Window { ui, locals, open: None, entries, subs: Vec::new(), off: None, steers, told: Vec::new(), size };
        let mut rt = Runtime::new(state, view, size, Env { system_dark: dark, scale: 1.0 });
        rt.poll = Some(|s, now, tx| s.locals.poll(now, tx));
        rt.frame(0.0);
        let mut desk = Desk(rt);
        desk.frames(2);
        desk
    }

    pub fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.0.frame(FRAME);
        }
    }

    /// Past everything that comes or goes.
    pub fn rest(&mut self) {
        self.frames(40);
        self.0.settle_all();
        self.frames(2);
    }

    pub fn opens(&mut self, at: At) {
        self.0.update(|s, _| s.open = Some(at));
        self.rest();
    }

    pub fn key(&mut self, key: Key) {
        self.0.key(KeyEvent { key, mods: Mods::default() });
        self.frames(1);
    }

    /// The menu item called `label` that's shown and not leaving.
    pub fn item(&self, label: &str) -> Option<rune::ElementInfo> {
        let named = |e: &rune::ElementInfo| e.role.starts_with("menuitem") && e.label.as_deref() == Some(label);
        self.0.elements().into_iter().find(|e| !e.exiting && named(e))
    }

    pub fn middle(&self, label: &str) -> (f32, f32) {
        let [x, y, w, h] = self.item(label).unwrap_or_else(|| panic!("{label} is drawn")).rect;
        (x + w / 2.0, y + h / 2.0)
    }

    pub fn hover(&mut self, label: &str) {
        let (x, y) = self.middle(label);
        self.0.pointer_move(x, y);
        self.frames(1);
    }

    pub fn press(&mut self, (x, y): (f32, f32), button: PointerButton) {
        self.0.pointer_move(x, y);
        self.frames(1);
        self.0.button_down(x, y, button);
        self.frames(1);
        self.0.button_up(x, y, button);
        self.frames(1);
    }

    /// The name of what has the focus, if it's shown.
    pub fn focused(&self) -> Option<String> {
        self.0.elements().into_iter().find(|e| e.focused && !e.exiting).and_then(|e| e.label)
    }

    pub fn told(&mut self) -> Vec<String> {
        std::mem::take(&mut self.0.state.told)
    }
}

pub fn choice(id: &'static str, label: &str) -> Entry {
    Entry::Choice { id: id.into(), label: label.into(), value: None, hint: None, icon: None, checked: None }
}

pub fn off(id: &'static str, label: &str, why: Option<&str>) -> Entry {
    Entry::Disabled { id: id.into(), label: label.into(), hint: None, icon: None, checked: None, why: why.map(Into::into) }
}

pub fn sub(id: &'static str, label: &str, open: bool, entries: Vec<Entry>) -> Entry {
    Entry::Sub { id: id.into(), label: label.into(), icon: None, entries, open }
}

/// One of everything.
pub fn all(open: &dyn Fn(&str) -> bool) -> Vec<Entry> {
    let ticks = vec![
        Entry::Choice {
            id: "tick-a".into(),
            label: "Automatic".into(),
            value: None,
            hint: None,
            icon: Some(Icon::Check),
            checked: Some(true),
        },
        Entry::Choice {
            id: "tick-b".into(),
            label: "By hand".into(),
            value: None,
            hint: Some("⌘7".into()),
            icon: None,
            checked: Some(false),
        },
        off("tick-c", "Never", Some("Something needs it")),
        sub("sub-deep", "Deeper", open("sub-deep"), vec![choice("deep-1", "First"), choice("deep-2", "Second")]),
    ];
    vec![
        Entry::Choice {
            id: "open".into(),
            label: "Open".into(),
            value: None,
            hint: Some("⌘O".into()),
            icon: Some(Icon::Folder),
            checked: None,
        },
        choice("rename", "Rename"),
        off("gone", "Gone", None),
        off("why", "Move", Some("The disk is away")),
        Entry::Separator,
        sub("sub-copy", "Copy", open("sub-copy"), vec![choice("name", "Name"), choice("magnet", "Magnet link and all that follows it")]),
        sub("sub-mode", "Mode", open("sub-mode"), ticks),
        Entry::Separator,
        Entry::Choice {
            id: "delete".into(),
            label: "Delete".into(),
            value: None,
            hint: Some("⌘⌫".into()),
            icon: Some(Icon::Trash),
            checked: None,
        },
    ]
}

pub fn styles() -> [&'static dyn AppStyle; 2] {
    [&PHANTOM, &THIEVES]
}

/// In every style, a menu of [`all`] that's open under its trigger, the focus on what opened it.
fn each(test: impl Fn(&str, Desk)) {
    for style in styles() {
        let mut d = Desk::new(style, true, all, true);
        d.0.update(|_, tx| tx.focus("trigger", true));
        d.opens(At::Below);
        test(style.id(), d);
    }
}

fn text(t: &str) -> Key {
    Key::Text(t.to_owned())
}

/// The arrows go from item to item past the separators and the greyed, and round from one end to the other;
/// Home and End go to the ends, and typing goes to the item it starts.
#[test]
fn keys_go_from_item_to_item() {
    each(|style, mut d| {
        let mut went = Vec::new();
        for key in [Key::Down, Key::Down, Key::Down, Key::Down, Key::Down, Key::Up, Key::Home, Key::End, text("m"), text("c")] {
            // Past the time that joins letters typed into one word.
            d.frames(90);
            d.key(key);
            went.push(d.focused().unwrap_or_default());
        }
        let all = ["Rename", "Copy", "Mode", "Delete", "Open", "Delete", "Open", "Delete", "Mode", "Copy"];
        assert_eq!(went, all, "{style}, from the first, Open");
        assert_eq!(d.told(), [""; 0], "{style}: nothing is picked");
    });
}

/// Return and Space pick the item with the focus.
#[test]
fn return_and_space_pick() {
    for key in [Key::Enter, text(" ")] {
        each(|style, mut d| {
            d.key(Key::Down);
            d.key(key.clone());
            assert_eq!(d.told(), ["picks rename"], "{style} {key:?}");
            d.frames(1);
            assert_eq!(d.focused().as_deref(), Some("Open"), "{style}: the trigger");
            assert!(d.0.elements().iter().any(|e| e.focused && e.key.as_deref() == Some("trigger")), "{style}");
        });
    }
}

/// Into a submenu by →, Return and Space, its first item (or its ticked one) taking the focus, and out by ← and
/// Escape, back to its row; only then does Escape close the menu, and the focus goes back to the trigger.
#[test]
fn keys_go_into_a_submenu_and_out_a_level_at_a_time() {
    for (into, out) in [(Key::Right, Key::Left), (Key::Enter, Key::Escape), (text(" "), Key::Left)] {
        each(|style, mut d| {
            d.key(Key::End);
            d.key(Key::Up);
            d.key(into.clone());
            d.frames(3);
            assert_eq!(d.focused().as_deref(), Some("Automatic"), "{style} {into:?}: the ticked one");
            d.key(Key::End);
            d.key(into.clone());
            d.frames(3);
            assert_eq!(d.focused().as_deref(), Some("First"), "{style} {into:?}");
            assert_eq!(d.told(), ["opens sub-mode", "opens sub-deep"], "{style} {into:?}");
            d.key(out.clone());
            assert_eq!((d.focused().as_deref(), d.told()), (Some("Deeper"), vec!["closes sub-deep".to_owned()]), "{style} {out:?}");
            d.key(out.clone());
            assert_eq!((d.focused().as_deref(), d.told()), (Some("Mode"), vec!["closes sub-mode".to_owned()]), "{style} {out:?}");
            d.key(Key::Left);
            assert_eq!(d.told(), [""; 0], "{style}: ← closes no menu");
            d.key(Key::Escape);
            d.frames(1);
            assert_eq!(d.told(), ["closes"], "{style}");
            assert!(d.0.elements().iter().any(|e| e.focused && e.key.as_deref() == Some("trigger")), "{style}: the focus is back");
        });
    }
}

/// An arrow with ⌘ or ⇧ is a shortcut's, not the menu's.
#[test]
fn an_arrow_with_a_modifier_opens_no_submenu() {
    each(|style, mut d| {
        d.key(Key::End);
        d.key(Key::Up);
        for mods in [Mods { cmd: true, ..Mods::default() }, Mods { shift: true, ..Mods::default() }] {
            d.0.key(KeyEvent { key: Key::Right, mods });
            d.frames(3);
        }
        assert_eq!(d.told(), [""; 0], "{style}");
    });
}

/// The row the pointer is on takes the focus, so there's one lit row; a greyed one doesn't.
#[test]
fn the_pointer_lights_the_row_it_is_on() {
    each(|style, mut d| {
        d.key(Key::Down);
        d.hover("Delete");
        assert_eq!(d.focused().as_deref(), Some("Delete"), "{style}");
        for greyed in ["Gone", "Move"] {
            d.hover("Delete");
            d.hover(greyed);
            assert_ne!(d.focused().as_deref(), Some(greyed), "{style}");
        }
        d.key(Key::Home);
        assert_eq!(d.focused().as_deref(), Some("Open"), "{style}: the keys take it from under the pointer");
        assert_eq!(d.told(), [""; 0], "{style}");
    });
}

/// The lit row is painted in the look's hover color, in Light and Dark; so is one whose submenu has the focus.
#[test]
fn the_lit_row_is_painted() {
    for style in styles() {
        for dark in [false, true] {
            let mut d = Desk::new(style, dark, all, true);
            d.opens(At::Below);
            let paint = |d: &mut Desk, label: &str| {
                let [x, y, w, _] = d.item(label).expect("drawn").rect;
                let picture = d.0.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
                // Clear of its words and its arrow.
                let at = ((y + 4.0) as usize * picture.size().0 as usize + (x + w - 40.0) as usize) * 4;
                <[u8; 4]>::try_from(&picture.rgba()[at..at + 4]).expect("a point")
            };
            d.key(Key::Home);
            d.rest();
            let (lit, bare) = (paint(&mut d, "Open"), paint(&mut d, "Mode"));
            assert_ne!(lit, bare, "{} dark {dark}", style.id());
            d.key(Key::End);
            d.key(Key::Up);
            d.key(Key::Right);
            d.rest();
            assert_eq!(d.focused().as_deref(), Some("Automatic"));
            assert_eq!((paint(&mut d, "Mode"), paint(&mut d, "Open")), (lit, bare), "{} dark {dark}", style.id());
        }
    }
}

/// A submenu opens once the pointer has rested on its row for 200 ms, and closes 100 ms after it rests on another.
#[test]
fn a_submenu_opens_and_closes_as_the_pointer_rests() {
    each(|style, mut d| {
        d.hover("Copy");
        d.frames(10);
        assert_eq!(d.told(), [""; 0], "{style}: not yet");
        d.frames(4);
        assert_eq!(d.told(), ["opens sub-copy"], "{style}");
        d.rest();
        assert_eq!(d.focused().as_deref(), Some("Copy"), "{style}: the focus stays on its row");
        // Away from the submenu, so it isn't on its way there.
        d.hover("Rename");
        d.frames(4);
        assert_eq!(d.told(), [""; 0], "{style}: not yet");
        d.frames(4);
        assert_eq!(d.told(), ["closes sub-copy"], "{style}");
    });
}

/// The pointer that heads for an open submenu crosses another's row on its way, and that one stays closed.
#[test]
fn a_slide_to_a_submenu_keeps_it_open() {
    each(|style, mut d| {
        d.hover("Copy");
        d.rest();
        d.told();
        // From the foot of its row, near its left end.
        let [x, y, _, h] = d.item("Copy").expect("drawn").rect;
        let (x, y) = (x + 20.0, y + h - 3.0);
        d.0.pointer_move(x, y);
        d.frames(1);
        let (to_x, to_y) = d.middle("Magnet link and all that follows it");
        let (steps, mut crossed) = (30, false);
        for i in 1..=steps {
            let k = i as f32 / steps as f32;
            d.0.pointer_move(x + (to_x - x) * k, y + (to_y - y) * k);
            d.frames(1);
            crossed |= d.focused().as_deref() == Some("Mode");
        }
        assert!(crossed, "{style}: over Mode on its way");
        assert_eq!(d.focused().as_deref(), Some("Magnet link and all that follows it"), "{style}");
        d.rest();
        assert_eq!(d.told(), [""; 0], "{style}: Copy stays open, Mode closed");
        // But one that stops on Mode wants Mode.
        d.hover("Mode");
        d.rest();
        assert_eq!(d.told(), ["closes sub-copy", "opens sub-mode"], "{style}");
    });
}

/// A press on an item picks it, and closes the submenus that are open; on a tick, it leaves them and the menu open.
#[test]
fn a_press_picks() {
    each(|style, mut d| {
        d.press(d.middle("Mode"), PointerButton::Primary);
        d.rest();
        assert_eq!(d.told(), ["picks sub-mode", "opens sub-mode"], "{style}: a submenu's row at once");
        d.press(d.middle("By hand"), PointerButton::Primary);
        d.rest();
        assert_eq!(d.told(), ["picks tick-b"], "{style}");
        assert!(d.item("By hand").is_some(), "{style}: still open");
        d.press(d.middle("Rename"), PointerButton::Primary);
        assert_eq!(d.told(), ["closes sub-mode", "picks rename"], "{style}");
    });
}

/// A press that starts on one item and ends on another picks neither, and the menu stays open.
#[test]
fn a_press_dragged_to_another_item_picks_nothing() {
    each(|style, mut d| {
        let (from, to) = (d.middle("Open"), d.middle("Rename"));
        d.0.pointer_move(from.0, from.1);
        d.0.pointer_down(from.0, from.1);
        d.frames(1);
        d.0.pointer_move(to.0, to.1);
        d.frames(3);
        d.0.pointer_up(to.0, to.1);
        d.frames(1);
        assert_eq!(d.told(), [""; 0], "{style}");
        assert!(d.item("Open").is_some(), "{style}");
    });
}

/// A greyed item takes neither focus nor pick. A press on one that says why asks for its reason, which shows under
/// it; the menu stays open. The pointer resting on it shows no tip.
#[test]
fn a_press_on_a_greyed_item_says_why() {
    each(|style, mut d| {
        d.press(d.middle("Gone"), PointerButton::Primary);
        assert_eq!(d.told(), [""; 0], "{style}: it has no reason");
        d.hover("Move");
        d.frames(120);
        assert!(d.0.help_tooltip().is_none(), "{style}");
        d.press(d.middle("Move"), PointerButton::Primary);
        d.rest();
        assert_eq!(d.told(), ["why why"], "{style}");
        let [_, y, _, h] = d.item("Move").expect("still open").rect;
        let note = d.0.elements().into_iter().find(|e| e.key.as_deref() == Some("m-off-why-note-content")).expect("its reason");
        assert!((note.rect[1] - y - h).abs() < 8.0, "{style}: {:?} under {y} + {h}", note.rect);
    });
}

/// A press outside closes the menu and does nothing else, and so does one with the middle button; a middle press
/// inside does nothing.
#[test]
fn a_press_outside_closes_the_menu() {
    for button in [PointerButton::Primary, PointerButton::Middle] {
        each(|style, mut d| {
            d.hover("Copy");
            d.rest();
            d.told();
            if button == PointerButton::Middle {
                d.press(d.middle("Rename"), button);
                d.press(d.middle("Name"), button);
                assert_eq!(d.told().iter().filter(|t| *t == "closes").count(), 0, "{style}");
                d.hover("Copy");
                d.rest();
                d.told();
            }
            d.press((890.0, 410.0), button);
            assert_eq!(d.told(), ["closes sub-copy", "closes"], "{style} {button:?}");
        });
    }
}

/// What a screen reader hears: each menu's name, each item's role, name, key and state, and why it's greyed.
#[test]
fn a_screen_reader_hears_the_items() {
    each(|style, mut d| {
        d.press(d.middle("Mode"), PointerButton::Primary);
        d.rest();
        let heard: Vec<_> = (d.0.elements().into_iter())
            .filter(|e| e.role.starts_with("menu"))
            .map(|e| (e.role, e.accessible_name.unwrap_or_default(), e.disabled, e.expanded, e.description))
            .collect();
        let item = |name: &str| ("menuitem", name.to_owned(), false, None, None);
        let tick = |name: &str| ("menuitemcheckbox", name.to_owned(), false, None, None);
        let of = |name: &str, open| ("menuitem", name.to_owned(), false, Some(open), None);
        let grey = |name: &str, why: Option<&str>| ("menuitem", name.to_owned(), true, None, why.map(str::to_owned));
        let mut want = vec![
            ("menu", String::new(), false, None, None),
            item("Open"),
            item("Rename"),
            grey("Gone", None),
            grey("Move", Some("The disk is away")),
            of("Copy", false),
            of("Mode", true),
            item("Delete"),
            ("menu", "Mode".to_owned(), false, None, None),
            tick("Automatic"),
            tick("By hand"),
            grey("Never", Some("Something needs it")),
            of("Deeper", false),
        ];
        let mut heard = heard;
        // Rune says of the row it's in, not of what's greyed by its own word, that it's disabled.
        for list in [&mut heard, &mut want] {
            list.iter_mut().for_each(|e| e.2 = false);
        }
        assert_eq!(heard, want, "{style}");
        let json = d.0.a11y_json();
        assert_eq!(json.matches("\"dis\":true").count(), 3, "{style}: the greyed are said to be");
        assert!(json.contains("Meta+O"), "{style}: a key is said");
    });
}

/// A submenu opens on its row's right, or, where there's no room, on its left; a context menu slides up from the
/// window's foot.
#[test]
fn a_menu_stays_in_its_window() {
    for style in styles() {
        let mut d = Desk::new(style, true, all, true);
        d.opens(At::Point(880.0, 410.0));
        d.hover("Mode");
        d.rest();
        let rects = |d: &Desk, key: &str| d.0.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).expect(key).rect;
        let (menu, sub) = (rects(&d, "m-menu"), rects(&d, "m-item6-sub-menu"));
        for [x, y, w, h] in [menu, sub] {
            assert!(x >= 0.0 && y >= 0.0 && x + w <= SIZE.0 && y + h <= SIZE.1, "{}: {x} {y} {w} {h}", style.id());
        }
        assert!(sub[0] + sub[2] <= menu[0] + 4.0, "{}: {sub:?} left of {menu:?}", style.id());

        let mut d = Desk::new(style, true, all, true);
        // Room on both sides.
        d.opens(At::Point(300.0, 300.0));
        d.hover("Mode");
        d.rest();
        let (menu, sub) = (rects(&d, "m-menu"), rects(&d, "m-item6-sub-menu"));
        assert!(sub[0] >= menu[0] + menu[2] - 4.0, "{}: {sub:?} right of {menu:?}", style.id());
        assert!((menu[1] + menu[3] - (SIZE.1 - 8.0)).abs() < 0.5, "{}: only as far up as it must: {menu:?}", style.id());
    }
}

fn many(_: &dyn Fn(&str) -> bool) -> Vec<Entry> {
    let long = format!("A name {}", "that goes on ".repeat(20));
    let mut out: Vec<_> = (0..30).map(|i| choice("item", &format!("Item {i}"))).collect();
    out.push(choice("long", &long));
    out
}

/// A menu taller than its window scrolls: to the item with the focus, and by the wheel. One wider has its long
/// names cut, whole to a screen reader and in a tip.
#[test]
fn a_menu_larger_than_its_window_scrolls_and_cuts() {
    for style in styles() {
        let mut d = Desk::new(style, true, many, false);
        d.opens(At::Point(10.0, 10.0));
        let menu = d.0.elements().into_iter().find(|e| e.key.as_deref() == Some("m-menu")).expect("open").rect;
        assert!(menu[0] + menu[2] <= SIZE.0 && menu[1] + menu[3] <= SIZE.1, "{}: {menu:?}", style.id());
        d.key(Key::End);
        d.rest();
        let last = d.0.elements().into_iter().find(|e| e.focused).expect("the last");
        assert!(last.rect[1] + last.rect[3] <= SIZE.1, "{}: in sight, {:?}", style.id(), last.rect);
        assert_eq!(last.help, last.accessible_name, "{}", style.id());
        assert!(last.help.is_some_and(|h| h.len() > 200), "{}", style.id());
        d.0.wheel(100.0, 100.0, 4000.0);
        d.rest();
        assert!(d.item("Item 0").expect("built").rect[1] >= 0.0, "{}: back at the top", style.id());
        // Closed, it leaves scrolled as it was.
        d.key(Key::End);
        d.rest();
        let first = |d: &Desk| d.0.elements().into_iter().find(|e| e.label.as_deref() == Some("Item 0")).map(|e| e.rect[1]);
        let was = first(&d).expect("built");
        assert!(was < 0.0, "{}: scrolled, {was}", style.id());
        // Its view built once more and not drawn, as when what closes it comes with other news.
        d.0.update(|_, _| ());
        d.key(Key::Escape);
        assert!(d.0.state.open.is_none());
        for frame in 0..4 {
            let now = first(&d).unwrap_or_else(|| panic!("{}: gone in frame {frame}", style.id()));
            assert!((now - was).abs() < 0.5, "{}: frame {frame} of its leaving: {was} to {now}", style.id());
            d.frames(1);
        }
    }
}

/// A closed menu leaves: for some frames it's to be seen, and takes nothing. With Reduce Motion Phantom's fades where
/// it is; Phantom Thieves', which moves as it leaves, is gone at once.
#[test]
fn a_closed_menu_leaves() {
    for reduced in [false, true] {
        for style in styles() {
            let mut d = Desk::new(style, true, all, true);
            d.0.set_system_reduced_motion(reduced);
            d.opens(At::Point(200.0, 20.0));
            let there = |d: &Desk| d.0.elements().into_iter().find(|e| e.key.as_deref() == Some("m-menu"));
            let open = there(&d).expect("open").rect;
            d.key(Key::Escape);
            d.frames(1);
            if reduced && style.id() == THIEVES.id() {
                assert!(there(&d).is_none());
            } else {
                let leaving = there(&d).unwrap_or_else(|| panic!("{}: it's still seen", style.id()));
                assert!(leaving.exiting || leaving.inert, "{}", style.id());
                assert!(leaving.opacity > 0.0 && leaving.opacity < 1.0, "{}: {}", style.id(), leaving.opacity);
                assert!(!reduced || leaving.rect == open, "{}: {:?} from {open:?}", style.id(), leaving.rect);
            }
            d.told();
            d.press((250.0, 40.0), PointerButton::Primary);
            assert_eq!(d.told(), ["under"], "{}: the page has the press", style.id());
            d.rest();
            assert!(there(&d).is_none(), "{}", style.id());
        }
    }
}

fn ticked(_: &dyn Fn(&str) -> bool) -> Vec<Entry> {
    let tick =
        |id: &'static str, on| Entry::Choice { id: id.into(), label: id.into(), value: None, hint: None, icon: None, checked: Some(on) };
    vec![tick("Low", false), tick("Normal", false), tick("High", true)]
}

/// A menu opens on its ticked item. As it closes the focus goes to its trigger, though nothing had it before.
#[test]
fn a_menu_opens_on_its_ticked_item_and_gives_the_focus_to_its_trigger() {
    for style in styles() {
        let mut d = Desk::new(style, true, ticked, false);
        assert_eq!(d.focused(), None, "{}", style.id());
        d.opens(At::Below);
        assert_eq!(d.focused().as_deref(), Some("High"), "{}", style.id());
        d.key(Key::Escape);
        d.frames(1);
        assert!(d.0.elements().iter().any(|e| e.focused && e.key.as_deref() == Some("trigger")), "{}", style.id());
    }
}

/// What's painted at a point of the window, seen on the CPU.
fn painted(rt: &mut Runtime<Window>, points: &[(f32, f32)]) -> Vec<[u8; 4]> {
    let picture = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
    let at = |&(x, y): &(f32, f32)| {
        let i = (y as usize * picture.size().0 as usize + x as usize) * 4;
        <[u8; 4]>::try_from(&picture.rgba()[i..i + 4]).expect("a point")
    };
    points.iter().map(at).collect()
}

fn is_red([r, g, b, _]: [u8; 4]) -> bool {
    r > 180 && g < 50 && b < 60
}

fn thieves(steers: bool) -> Desk {
    let mut d = Desk::new(&THIEVES, true, all, steers);
    d.opens(At::Point(200.0, 20.0));
    d
}

/// Rune moves a menu and its submenu as they're painted: no view is built for a frame of their coming.
#[test]
fn a_menu_comes_without_a_view_for_each_frame() {
    let mut d = Desk::new(&THIEVES, true, all, true);
    let mut comes = |change: fn(&mut Window), label: &str| {
        d.0.update(move |s, _| change(s));
        // The keys go to it in the view after its first.
        d.frames(3);
        let (built, from) = (d.0.state.locals.views(), d.item(label).expect("its item").rect);
        d.frames(30);
        assert_ne!(d.item(label).expect("its item").rect, from, "it was on its way");
        assert_eq!(d.0.state.locals.views(), built, "{label}");
    };
    comes(|s| s.open = Some(At::Point(200.0, 20.0)), "Rename");
    comes(|s| s.subs.push("sub-mode".to_owned()), "By hand");
}

/// The left edge of `label`'s row in each of the next frames that show it.
fn path(d: &mut Desk, label: &str) -> Vec<f32> {
    let mut xs = Vec::new();
    for _ in 0..30 {
        d.frames(1);
        let shows = d.0.elements().into_iter().find(|e| e.label.as_deref() == Some(label) && e.opacity > 0.001);
        xs.extend(shows.map(|e| e.rect[0]));
    }
    xs
}

/// Phantom Thieves' submenu slides out over its item and back, whichever side of its menu it's on.
#[test]
fn a_submenu_slides_from_its_items_side() {
    for (x, side) in [(100.0, 1.0), (SIZE.0 - 20.0, -1.0)] {
        let mut d = Desk::new(&THIEVES, true, all, true);
        d.opens(At::Point(x, 20.0));
        d.key(Key::End);
        d.key(Key::Up);
        d.rest();
        d.0.key(KeyEvent { key: Key::Right, mods: Mods::default() });
        let comes = path(&mut d, "By hand");
        d.0.key(KeyEvent { key: Key::Left, mods: Mods::default() });
        let goes = path(&mut d, "By hand");
        let (item, rest) = (d.item("Mode").expect("its item").rect[0], comes[comes.len() - 1]);
        assert_eq!((rest - item).signum(), side, "opened at {x}");
        // How far from where it rests, away from its item.
        let out = |xs: &[f32]| xs.iter().map(|x| (x - rest) * side).collect::<Vec<_>>();
        let (comes, goes) = (out(&comes), out(&goes));
        assert!(comes[0] < -5.0 && comes.windows(2).all(|w| w[1] >= w[0]), "comes {side}: {comes:?}");
        assert!(goes[goes.len() - 1] < -5.0 && goes.windows(2).all(|w| w[1] <= w[0]), "goes {side}: {goes:?}");
    }
}

/// The rows of `labels` that Phantom Thieves' band lies on.
fn banded(d: &mut Desk, labels: &[&'static str]) -> Vec<&'static str> {
    // Clear of its words and its arrow.
    let at = |label: &&str| d.item(label).map(|e| (e.rect[0] + e.rect[2] - 44.0, e.rect[1] + 6.0)).expect("drawn");
    let points: Vec<_> = labels.iter().map(at).collect();
    painted(&mut d.0, &points).into_iter().zip(labels).filter_map(|(c, label)| is_red(c).then_some(*label)).collect()
}

const PLAIN: [&str; 5] = ["Open", "Rename", "Copy", "Mode", "Delete"];

/// Phantom Thieves' band lies on one row, whether the keys or the pointer moved the focus last; on none once the
/// pointer has left them all, and back on the row with the focus at a key.
#[test]
fn keys_and_the_pointer_move_one_band() {
    let mut d = thieves(false);
    d.key(Key::Home);
    d.rest();
    assert_eq!(banded(&mut d, &PLAIN), ["Open"], "by a key");
    d.hover("Delete");
    d.rest();
    assert_eq!(banded(&mut d, &PLAIN), ["Delete"], "the pointer takes it");
    d.key(Key::Up);
    d.rest();
    assert_eq!(banded(&mut d, &PLAIN), ["Mode"], "a key takes it from under the pointer");
    d.hover("Rename");
    d.rest();
    assert_eq!(banded(&mut d, &PLAIN), ["Rename"]);
    d.0.pointer_move(SIZE.0 - 5.0, SIZE.1 - 5.0);
    d.rest();
    assert_eq!(banded(&mut d, &PLAIN), [""; 0], "the pointer is on none");
    d.key(Key::Down);
    d.rest();
    assert_eq!(banded(&mut d, &PLAIN).len(), 1, "a key shows it again");
    for greyed in ["Gone", "Move"] {
        d.hover(greyed);
        d.rest();
        assert_eq!(banded(&mut d, &[greyed]), [""; 0], "a greyed row takes none");
    }
}

/// With a submenu open the band lies on its item and on the lit row in it, and on no other.
#[test]
fn an_open_submenus_item_keeps_its_band() {
    let mut d = thieves(true);
    d.key(Key::End);
    d.key(Key::Up);
    d.key(Key::Right);
    d.rest();
    let ends = |d: &Desk, label: &str| d.item(label).map(|e| (e.rect[0] + 6.0, e.rect[1] + 14.0)).expect("drawn");
    let points: Vec<_> = PLAIN.iter().chain(&["Automatic", "By hand"]).map(|l| ends(&d, l)).collect();
    let lit: Vec<bool> = painted(&mut d.0, &points).into_iter().map(is_red).collect();
    assert_eq!(lit, [false, false, false, true, false, true, false]);
}

/// Phantom Thieves' band reaches past both edges of its panel, uncut, also in a menu that scrolls; a press on what
/// hangs out there is a press outside.
#[test]
fn the_band_hangs_out_of_its_menu() {
    for (entries, scrolls) in [(all as Entries, false), (long as Entries, true)] {
        let mut d = Desk::new(&THIEVES, true, entries, false);
        d.opens(At::Point(200.0, 20.0));
        d.key(Key::End);
        d.rest();
        let panel = d.0.elements().into_iter().find(|e| e.key.as_deref() == Some("m-menu")).expect("open").rect;
        let row = d.0.elements().into_iter().find(|e| e.focused).expect("lit").rect;
        let y = row[1] + row[3] / 2.0;
        let (left, right) = ((panel[0] - 8.0, y + 1.0), (panel[0] + panel[2] + 6.0, y - 4.0));
        let seen = painted(&mut d.0, &[left, right]);
        assert!(seen.iter().all(|c| is_red(*c)), "scrolls {scrolls}: {seen:?}");
        d.told();
        d.press(left, PointerButton::Primary);
        assert_eq!(d.told(), ["closes"], "scrolls {scrolls}");
    }
}

fn long(_: &dyn Fn(&str) -> bool) -> Vec<Entry> {
    (0..40)
        .map(|i| Entry::Choice {
            id: format!("{i}").into(),
            label: format!("Item {i}"),
            value: None,
            hint: None,
            icon: None,
            checked: None,
        })
        .collect()
}

/// An open menu asks for frames only while something in it is on its way.
#[test]
fn a_menu_at_rest_draws_no_frames() {
    let mut d = thieves(true);
    d.hover("Open");
    d.rest();
    let mut window = super::asleep::Asleep::new(d.0, 0.5, |s| &s.locals);
    assert_eq!(window.pass(2.0), 0, "a lit row, at rest");
    window.rt.key(KeyEvent { key: Key::Down, mods: Mods::default() });
    window.handle();
    let moving = window.pass(1.0);
    assert!((5..50).contains(&moving), "the band moves to the next, then rests: {moving} frames");
    assert_eq!(window.pass(2.0), 0);
    window.rt.set_system_reduced_motion(true);
    window.handle();
    window.pass(1.0);
    window.rt.key(KeyEvent { key: Key::Down, mods: Mods::default() });
    window.handle();
    // Its words' ink still fades; the band is where it goes at once.
    let row = window.rt.elements().into_iter().find(|e| e.focused).expect("lit").rect;
    let left = (row[0] - 10.0, row[1] + row[3] / 2.0 + 1.0);
    let right = (row[0] + row[2] + 6.0, row[1] + row[3] / 2.0 - 4.0);
    assert!(painted(&mut window.rt, &[left, right]).into_iter().all(is_red), "under Reduce Motion it's there at once");
}

/// A menu too tall for its window ends as the look ends what scrolls: Phantom's fades, and Phantom Thieves' is cut at
/// its panel's rim.
#[test]
fn a_menu_that_scrolls_fades_only_where_the_look_fades() {
    for style in styles() {
        let mut d = Desk::sized(style, true, all, true, (400.0, 160.0));
        d.opens(At::Below);
        let edges = d.0.instances.iter().map(|i| i.fade).chain(d.0.spatial_nodes().iter().map(|n| n.fade));
        let fades = edges.into_iter().any(|fade| rune::render::unpack_fade(fade).0[3] > 0.0);
        assert_eq!(fades, style.id() == PHANTOM.id(), "{}", style.id());
    }
}

fn keyed(d: &Desk, key: &str) -> Vec<[f32; 4]> {
    d.0.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| e.rect).collect()
}

/// Full Moon's and Dark Hour's is a plain upright bar in the white of what's chosen, dark by day, with no track; a lit row
/// passes under it.
#[test]
fn persona_3s_scroll_bar_is_whole_over_a_lit_row() {
    for style in crate::style::reload::BOTH {
        let mut d = Desk::new(style, true, forty, false);
        d.opens(At::Point(200.0, 20.0));
        let [x, y, w, h] = keyed(&d, "look-thumb")[0];
        assert_eq!(w, 4.0, "{style}");
        for key in ["label", "shortcut", "chevron"] {
            let ends = keyed(&d, key).into_iter().map(|[x, _, w, _]| x + w).fold(0.0, f32::max);
            assert!(ends > 0.0 && ends < x, "{style}: {key} ends at {ends}, the bar starts at {x}");
        }
        let white = crate::style::Look::build(&crate::style::ThemeHalf::defaults(style)).ui.tokens().c.border_focus;
        d.key(Key::Home);
        d.rest();
        let lit = d.0.elements().into_iter().find(|e| e.focused).expect("lit").rect;
        let row = lit[1] + lit[3] / 2.0;
        // Its corners, square, and its sides over the lit row; then beside it there, and the track under it.
        let on = [(x + 0.5, y + 0.5), (x + w - 0.5, y + 0.5), (x + 0.5, y + h - 0.5), (x + 0.5, row), (x + w - 0.5, row)];
        let off = [(x - 1.5, row), (x + w / 2.0, y + h + 2.0)];
        let is = |seen: [u8; 4]| {
            let white = crate::style::setting::Rgb::of(white).srgb();
            seen.iter().zip(white).all(|(a, b)| a.abs_diff(b) <= 4)
        };
        assert!(painted(&mut d.0, &on).into_iter().all(is), "{style}");
        assert!(!painted(&mut d.0, &off).into_iter().any(is), "{style}");
    }
}
/// `n` items with keys, after one with a submenu.
fn hinted(n: usize) -> Vec<Entry> {
    let item = |i| Entry::Choice {
        id: format!("{i}").into(),
        label: format!("Item {i}"),
        value: None,
        hint: Some("⌘⌫".into()),
        icon: None,
        checked: None,
    };
    std::iter::once(sub("sub", "More", false, Vec::new())).chain((0..n).map(item)).collect()
}

fn forty(_: &dyn Fn(&str) -> bool) -> Vec<Entry> {
    hinted(40)
}

fn three_hundred(_: &dyn Fn(&str) -> bool) -> Vec<Entry> {
    hinted(300)
}

/// Phantom Thieves' menu too tall for its window has its scroll bar inside it, clear of what's in its rows, and takes
/// the pointer 14 points in from the menu's edge; the thumb follows the pointer that drags it. A menu that fits has none.
#[test]
fn a_menus_scroll_bar_lies_inside_it_and_drags() {
    let mut fits = thieves(false);
    fits.rest();
    assert_eq!(keyed(&fits, "look-thumb"), [[0.0; 4]; 0]);

    let mut d = Desk::new(&THIEVES, true, forty, false);
    d.opens(At::Point(200.0, 20.0));
    let [mx, my, mw, mh] = keyed(&d, "m-menu")[0];
    let [x, y, w, h] = keyed(&d, "look-thumb")[0];
    assert!(x > mx && x + w < mx + mw && y > my && y + h < my + mh, "{:?} in {:?}", [x, y, w, h], [mx, my, mw, mh]);
    for key in ["label", "shortcut", "chevron"] {
        let ends = keyed(&d, key).into_iter().map(|[x, _, w, _]| x + w).fold(0.0, f32::max);
        assert!(ends > 0.0 && ends <= x, "{key} ends at {ends}, the thumb starts at {x}");
    }
    // A lit row's band is painted over it, the menu's own paper under it.
    d.key(Key::Home);
    d.rest();
    let lit = d.0.elements().into_iter().find(|e| e.focused).expect("lit").rect;
    let across = x + w / 2.0;
    let seen = painted(&mut d.0, &[(across, lit[1] + lit[3] / 2.0), (across, y + h - 8.0)]);
    let paper = |[r, g, b, _]: [u8; 4]| r > 200 && g > 200 && b > 190;
    assert!(is_red(seen[0]) && paper(seen[1]), "{seen:?}");
    // By the thumb, and by the strip's far side from the edge.
    for from in [x + w / 2.0, mx + mw - 13.0] {
        let top = |d: &Desk| (keyed(d, "look-thumb")[0][1], d.item("Item 0").expect("built").rect[1]);
        let (thumb, row) = top(&d);
        let grip = thumb + h / 2.0;
        d.0.pointer_move(from, grip);
        d.frames(1);
        d.0.button_down(from, grip, PointerButton::Primary);
        d.frames(1);
        d.0.pointer_move(from, grip + 40.0);
        d.rest();
        let (dragged, scrolled) = top(&d);
        assert!((dragged - thumb - 40.0).abs() < 1.0, "from {from}: the thumb went from {thumb} to {dragged}");
        assert!(scrolled < row - 40.0, "from {from}: the rows went from {row} to {scrolled}");
        d.0.button_up(from, grip + 40.0, PointerButton::Primary);
        d.0.wheel(mx + 20.0, my + 20.0, 4000.0);
        d.rest();
        assert_eq!(top(&d).0, thumb, "back at the top");
    }
    assert_eq!(d.told(), [""; 0], "a drag picks nothing and closes nothing");
    let mut window = super::asleep::Asleep::new(d.0, 0.5, |s| &s.locals);
    assert_eq!(window.pass(2.0), 0, "at rest");

    let mut long = Desk::new(&THIEVES, true, three_hundred, false);
    // Under its trigger, as a dropdown's list is.
    long.opens(At::Below);
    assert_eq!(keyed(&long, "look-thumb")[0][3], 24.0, "as short as a thumb gets");
}

/// Hotkeys and, where `subs`, a submenu under them.
fn keys_beside(subs: bool) -> Vec<Entry> {
    let mut entries = hinted(3).split_off(1);
    if subs {
        entries.push(sub("sub", "More", false, Vec::new()));
    }
    entries
}

/// Hotkeys end at one line whether or not the menu has a submenu, and the tip of a submenu's arrow is level with them.
#[test]
fn hotkeys_and_a_submenus_arrow_end_at_the_right_edge() {
    let entries: [Entries; 2] = [|_| keys_beside(false), |_| keys_beside(true)];
    for style in styles().into_iter().chain(crate::style::reload::BOTH.map(|s| s as &'static dyn AppStyle)) {
        let [without, with] = entries.map(|entries| {
            let mut d = Desk::new(style, true, entries, true);
            d.opens(At::Point(200.0, 20.0));
            let [mx, _, mw, _] = keyed(&d, "m-menu")[0];
            // How far short of the menu's edge the ink of each of them ends.
            ["shortcut", "chevron"].map(|key| {
                let boxes = keyed(&d, key);
                boxes.into_iter().map(|b| mx + mw - ink_end(&mut d.0, b)).collect::<Vec<_>>()
            })
        });
        let [[without, none], [with, arrow]] = [without, with];
        assert_eq!((without.len(), none.len(), arrow.len()), (3, 0, 1), "{}", style.id());
        assert_eq!(with, without, "{}", style.id());
        // The looks' arrows are drawn a little apart in their boxes, and a key's last letter has its font's room.
        assert!(with.iter().all(|end| (end - arrow[0]).abs() <= 3.0), "{}: keys {with:?}, arrow {}", style.id(), arrow[0]);
    }
}

/// Where what's drawn in a box on a menu's plain panel ends on the right.
fn ink_end(rt: &mut Runtime<Window>, [x, y, w, h]: [f32; 4]) -> f32 {
    let column = |x: f32| (0..h as usize).map(|i| (x, y + i as f32)).collect::<Vec<_>>();
    let panel = painted(rt, &[(x + w + 1.0, y)])[0];
    let inked = |c: [u8; 4]| c.into_iter().zip(panel).any(|(c, p)| c.abs_diff(p) > 60);
    let right = (0..w.ceil() as usize).rev().map(|i| x + i as f32).find(|&x| painted(rt, &column(x)).into_iter().any(inked));
    right.expect("something drawn") + 1.0
}

/// Items with keys as each platform writes them, one of them off.
fn keyed_items(_: &dyn Fn(&str) -> bool) -> Vec<Entry> {
    let (id, icon, checked) = (|i: &'static str| i.into(), None, None);
    let item =
        |label: &str, hint: &str| Entry::Choice { id: id("a"), label: label.into(), value: None, hint: Some(hint.into()), icon, checked };
    let off = Entry::Disabled { id: id("off"), label: "Delete".into(), hint: Some("⌘⌫".into()), icon, checked, why: None };
    vec![item("Add from a .torrent file…", "⇧⌘A"), off, item("Copy magnet link", "Ctrl+Shift+C"), item("Settings", "⌘,")]
}

/// Phantom Thieves draws each key of a menu's shortcuts on a chip of its own: the primary's, black on the lit row, grey
/// on one that's off. Phantom writes the shortcut as one text. In both the menu is wide enough for its labels and keys,
/// which end at one edge.
#[test]
fn a_menus_shortcuts_are_the_looks() {
    let written = ["⇧⌘A", "⌘⌫", "Ctrl+Shift+C", "⌘,"];
    for style in styles() {
        let mut d = Desk::new(style, true, keyed_items, false);
        d.opens(At::Below);
        d.key(Key::Home);
        d.rest();
        let elements = d.0.elements();
        let shortcuts: Vec<_> = elements.iter().filter(|e| !e.exiting && e.key.as_deref() == Some("shortcut")).collect();
        assert_eq!(shortcuts.len(), written.len(), "{}", style.id());
        let labels = keyed(&d, "label");
        let [mx, _, mw, _] = keyed(&d, "m-menu")[0];
        for (e, label) in shortcuts.iter().zip(&labels) {
            let [x, _, w, _] = e.rect;
            assert!(label[0] + label[2] + 7.5 <= x && x + w < mx + mw, "{}: {label:?}, {:?}", style.id(), e.rect);
            assert!((x + w - shortcuts[0].rect[0] - shortcuts[0].rect[2]).abs() < 0.6, "{}: they end at one edge", style.id());
        }
        let ui = &d.0.state.ui.on(crate::ui::Ground::Raised);
        for (label, entry) in labels.iter().zip(keyed_items(&|_| false)) {
            let (Entry::Choice { label: whole, .. } | Entry::Disabled { label: whole, .. }) = entry else { unreachable!() };
            assert!(label[2] + 0.5 >= ui.label_width(&whole), "{}: {whole} is cut", style.id());
        }
        if style.id() == PHANTOM.id() {
            let font = ui.tokens().ty.small_medium.lh(11.0);
            for (e, written) in shortcuts.iter().zip(written) {
                assert_eq!(e.text.as_deref(), Some(written));
                let (w, h) = rune::text::measure(written, &[], font, None);
                assert!((e.rect[2] - w).abs() < 0.6 && (e.rect[3] - h).abs() < 0.6, "{written}: {:?}, not {w} by {h}", e.rect);
            }
            continue;
        }
        let chips = |e: &rune::ElementInfo| -> Vec<(String, (f32, f32))> {
            let inside = elements.iter().filter(|t| t.path.starts_with(&format!("{}/", e.path)));
            // Left of the letter, where the chip alone is.
            inside.filter_map(|t| t.text.clone().map(|key| (key, (t.rect[0] - 1.0, t.rect[1] + t.rect[3] / 2.0)))).collect()
        };
        for (i, (e, written)) in shortcuts.iter().zip(written).enumerate() {
            let (keys, points): (Vec<_>, Vec<_>) = chips(e).into_iter().unzip();
            assert_eq!(keys, crate::ui::keys_of(written));
            for seen in painted(&mut d.0, &points) {
                let [r, g, b, _] = seen;
                let right = match i {
                    0 => r.max(g).max(b) < 30,
                    1 => r > 40 && r.max(g).max(b) - r.min(g).min(b) < 12,
                    _ => is_red(seen),
                };
                assert!(right, "{written}: {seen:?}");
            }
        }
    }
}

fn noted_item(_: &dyn Fn(&str) -> bool) -> Vec<Entry> {
    let value = Some("Default".into());
    vec![Entry::Choice { id: "a".into(), label: "Downloads".into(), value, hint: None, icon: None, checked: None }]
}

/// A row's quiet words are drawn as a value, in every style, and as no shortcut: at the row's end, clear of its
/// label, which is whole.
#[test]
fn a_menus_quiet_words_are_no_shortcut() {
    for style in every_style() {
        let mut d = Desk::new(style, true, noted_item, false);
        d.opens(At::Below);
        assert!(keyed(&d, "shortcut").is_empty(), "{}", style.id());
        let elements = d.0.elements();
        let words = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some("value")).expect("drawn");
        assert_eq!(words.text.as_deref(), Some("Default"), "{}", style.id());
        let ui = &d.0.state.ui.on(crate::ui::Ground::Raised);
        let ([x, _, w, _], [lx, _, lw, _], [mx, _, mw, _]) = (words.rect, keyed(&d, "label")[0], keyed(&d, "m-menu")[0]);
        let value = ui.text(Role::Value, "Default").quiet().line(16.0).width();
        assert!((w - value).abs() < 0.6, "{}: {w}, not {value}", style.id());
        assert!(lw + 0.5 >= ui.label_width("Downloads") && lx + lw < x && x + w < mx + mw, "{}", style.id());
    }
}
