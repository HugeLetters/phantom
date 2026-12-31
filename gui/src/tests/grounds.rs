//! Every part is built with the `Ui` of what it sits on (design/ui-kit.md §2): in a look whose ink
//! differs by [`Ground`], every text and icon has the ink of the surface it's in. The surfaces are
//! whatever the headless scenes show, and a scene added for a new one is held to it as well. What sits on
//! what is the kit's own word: whatever makes a ground marks it (`ui::ground`), and anything over a
//! window's page that no ground marks fails too.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};

use rune::Color;
use rune_kit::Kit;

use super::*;
use crate::platform::app_icon::{Manifest, manifest_dir};
use crate::scenes::{MAIN, SETTINGS, Scene};
use crate::style::setting::{Setting, Values};
use crate::style::theme::{Appearance, Looks};
use crate::style::{AppStyle, Built, Style, ThemeHalf, phantom::PHANTOM};
use crate::ui::{Ground, Grounds, Tokens, inked};

const GROUNDS: [Ground; 6] = [Ground::Main, Ground::Panel, Ground::Secondary, Ground::Raised, Ground::Slip, Ground::Chosen];

/// The ink of everything on `ground`, a color Phantom has nowhere.
fn ink(ground: Ground) -> Color {
    let [r, g, b] = match ground {
        Ground::Main => [0.91, 0.13, 0.17],
        Ground::Panel => [0.71, 0.09, 0.83],
        Ground::Secondary => [0.11, 0.83, 0.19],
        Ground::Raised => [0.23, 0.29, 0.97],
        Ground::Slip => [0.97, 0.61, 0.13],
        Ground::Chosen => [0.87, 0.79, 0.07],
    };
    Color { r, g, b, a: 1.0 }
}

/// Phantom, its ink telling the ground.
struct Inked {
    /// A chosen row the keys act on has an ink of its own, [`KEYS`]'s.
    keyed: bool,
}

static INKED: Inked = Inked { keyed: false };
static KEYED: Inked = Inked { keyed: true };

/// The ground whose ink a chosen row the keys act on has in [`KEYED`]: none of what's on it is on that one.
const KEYS: Ground = Ground::Slip;

impl AppStyle for Inked {}

impl Style for Inked {
    fn id(&self) -> &'static str {
        "inked"
    }
    fn name(&self) -> &'static str {
        "Inked"
    }
    fn settings(&self) -> &'static [Setting] {
        PHANTOM.settings()
    }
    fn build(&self, settings: &Values, parent: crate::style::Parent) -> Built {
        let parent = PHANTOM.build(settings, parent);
        let kit = |ground: Ground| -> Kit {
            let mut kit = parent.tokens.clone();
            inked(&mut kit, ink(ground));
            kit
        };
        let on = |ground: Ground| Some(Tokens { kit: kit(ground), colors: parent.colors.clone() });
        let grounds = Grounds {
            panel: on(Ground::Panel),
            secondary: on(Ground::Secondary),
            raised: on(Ground::Raised),
            slip: on(Ground::Slip),
            foot: None,
            chosen: Rc::new({
                let keyed = self.keyed;
                move |ui| {
                    let row = ui.within();
                    Some(ink(if keyed && (row.focused || row.sole) { KEYS } else { Ground::Chosen }))
                }
            }),
        };
        Built { tokens: kit(Ground::Main), grounds, ..parent }
    }
}

/// The ground whose ink `color` is, however see-through.
fn told(color: Color) -> Option<Ground> {
    let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
    GROUNDS.into_iter().find(|g| {
        let i = ink(*g);
        near(i.r, color.r) && near(i.g, color.g) && near(i.b, color.b)
    })
}

/// Checks what a window draws: each text and icon that isn't in the ink of what it sits on, in `wrong`;
/// how many are, by ground, in `right`.
fn check<S: 'static>(scene: &str, rt: &Runtime<S>, right: &[AtomicUsize; 6], wrong: &mut BTreeSet<String>) {
    let elements = rt.elements();
    for e in elements.iter().filter(|e| !e.exiting) {
        if let Some(text) = e.text.as_deref().filter(|t| crate::ui::has_sign(t)) {
            wrong.insert(format!("{scene}: {text:?} at {} has a sign written as a letter", e.path));
        }
        let Some(built) = e.text_color.and_then(told) else { continue };
        let mut above = Some(e);
        let sits = loop {
            let Some(at) = above else { break None };
            if let Some(ground) = at.trace_name.and_then(|name| GROUNDS.into_iter().find(|g| name == g.mark())) {
                break Some(ground);
            }
            above = at.parent.map(|i| &elements[i]);
        };
        if sits == Some(built) {
            right[built as usize].fetch_add(1, Ordering::Relaxed);
        } else {
            wrong.insert(format!(
                "{scene}: {:?} at {} is built for {built:?} and sits on {sits:?}",
                e.text.as_deref().unwrap_or("an icon"),
                e.path
            ));
        }
    }
}

/// Sets both halves of `looks` in `style`, which has Phantom's settings.
fn dress(looks: &Rc<RefCell<Looks>>, style: &'static dyn AppStyle) {
    for half in Appearance::BOTH {
        let settings = looks.borrow().theme().get(half).settings.clone();
        let settings =
            if looks.borrow().theme().get(half).style.id() == PHANTOM.id() { settings } else { Values::defaults(PHANTOM.settings()) };
        looks.borrow_mut().set(half, ThemeHalf { style, settings });
    }
}

/// Makes a scene's window, as its setter has it, in a style.
pub(super) type Open<W> = fn(fn(&mut W), &'static dyn AppStyle) -> Runtime<W>;

/// What `check` finds wrong with each of `scenes`, settled in the window `open` makes of it in `style`.
pub(super) fn wrong_in<W: 'static>(
    scenes: &'static [Scene<W>],
    open: Open<W>,
    style: &'static dyn AppStyle,
    check: impl Fn(&str, &mut Runtime<W>, &mut BTreeSet<String>) + Sync,
) -> BTreeSet<String> {
    let next = AtomicUsize::new(0);
    std::thread::scope(|threads| {
        let work = || {
            let mut wrong = BTreeSet::new();
            while let Some((name, set)) = scenes.get(next.fetch_add(1, Ordering::Relaxed)) {
                let mut rt = open(*set, style);
                rt.frame(0.0);
                settle(&mut rt);
                check(name, &mut rt, &mut wrong);
            }
            wrong
        };
        let all: Vec<_> = (0..4).map(|_| threads.spawn(work)).collect();
        all.into_iter().flat_map(|t| t.join().expect("the scenes show")).collect()
    })
}

/// Holds every one of `scenes` to it, in the window `open` makes of a scene.
fn hold<W: 'static>(scenes: &'static [Scene<W>], open: Open<W>, shown: &[Ground]) {
    let right = [const { AtomicUsize::new(0) }; 6];
    let wrong = wrong_in(scenes, open, &INKED, |name, rt, wrong| check(name, rt, &right, wrong));
    assert!(wrong.is_empty(), "{} parts are built with the `ui` of another ground:\n{}", wrong.len(), Vec::from_iter(wrong).join("\n"));
    for ground in shown {
        assert!(right[*ground as usize].load(Ordering::Relaxed) > 0, "no scene shows a part on {ground:?}");
    }
}

const ENV: Env = Env { system_dark: true, scale: 1.0 };

/// The main window as `set` has it, in `style`.
pub(super) fn main_window(set: fn(&mut Phantom), style: &'static dyn AppStyle) -> Runtime<Phantom> {
    let mut s = Phantom::new(Box::new(MemoryService::new()));
    set(&mut s);
    dress(&s.looks, style);
    let mut rt = Runtime::new(s, views::view, (960.0, 600.0), ENV);
    rt.poll = Some(poll);
    rt
}

/// Settings as `set` has it, in `style`.
pub(super) fn settings_window(set: fn(&mut SettingsWindow), style: &'static dyn AppStyle) -> Runtime<SettingsWindow> {
    let mut s = SettingsWindow::detached();
    // The icons there are: without them the App icon's sheet and Edit App icon show nothing.
    let manifest = Manifest::load(&manifest_dir()).expect("the shipped icons");
    s.app_icon = AppIcon::new(Some(manifest), None, Looks::default().app_icons(), |_| {});
    set(&mut s);
    dress(&s.looks, style);
    let mut rt = Runtime::new(s, views::settings::view, (760.0, 640.0), ENV);
    rt.poll = Some(crate::settings_poll);
    rt
}

#[test]
fn every_part_of_the_main_window_is_built_for_what_it_sits_on() {
    hold(MAIN, main_window, &GROUNDS);
}

#[test]
fn every_part_of_settings_is_built_for_what_it_sits_on() {
    // Settings says nothing under a control.
    let shown = GROUNDS.into_iter().filter(|g| *g != Ground::Slip).collect::<Vec<_>>();
    hold(SETTINGS, settings_window, &shown);
}

/// What's in a selected row is told whether the keys act on it: the row they move from in a list that selects several, its
/// cells too, and the one picked in a list that picks one.
#[test]
fn whats_in_a_selected_row_is_told_whether_the_keys_act_on_it() {
    let drawn = |rt: &Runtime<Phantom>, text: &str| {
        let elements = rt.elements();
        let found = |e: &&rune::ElementInfo| !e.exiting && e.text.as_deref() == Some(text);
        elements.iter().find(found).and_then(|e| e.text_color).and_then(told).expect("a text in an ink of the style's")
    };
    let mut rt = app(MemoryService::new().with_torrents((1..=3).map(|i| torrent(i, &format!("Torrent {i}"))).collect()).paused());
    super::progress::in_style(&mut rt, &KEYED);
    tap(&mut rt, "rows/1");
    let inks = |rt: &mut Runtime<Phantom>| {
        settle(rt);
        [1, 2, 3].map(|i| drawn(rt, &format!("Torrent {i}")))
    };
    let shift_down = KeyEvent { key: Key::Down, mods: Mods { shift: true, ..Mods::default() } };
    rt.key(shift_down);
    assert_eq!(inks(&mut rt), [Ground::Chosen, KEYS, Ground::Panel], "both selected, the keys on the second");

    rt.key(KeyEvent { key: Key::Command('p'), mods: Mods { cmd: true, ..Mods::default() } });
    settle(&mut rt);
    let first = crate::model::palette::offered(&rt.state)[0].label.clone();
    assert_eq!(drawn(&rt, &first), KEYS, "the palette's {first}");
}
