//! What floats over a window ([`Ui::floats`](crate::ui::Ui)), in Phantom, which leaves it to Rune's fade, and in
//! Phantom Thieves and Persona 3's Full Moon, whose floats have an exit of their own: what closes each kind, where the focus goes, and
//! what's left to see and to press as it leaves.

use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, TextEdit, Transition, col, el, row};

use crate::model::{AddNote, Phantom};
use crate::notice::Notice;
use crate::service::MemoryService;
use crate::style::phantom::PHANTOM;
use crate::style::reload::FULL_MOON;
use crate::style::thieves::THIEVES;
use crate::style::thieves::palette::Palette;
use crate::style::{AppStyle, Look, ThemeHalf};
use crate::ui::{Asks, DialogButtons, Locals, NoticeParts, Ui};

const FRAME: f64 = 1.0 / 60.0;

pub(super) struct Window {
    ui: Ui,
    locals: Locals,
    pub(super) popover: bool,
    pub(super) refusal: bool,
    /// Which of two controls says something under it.
    pub(super) tip: Option<&'static str>,
    dialog: bool,
    /// The two controls are there.
    controls: bool,
    under: usize,
    acted: usize,
    /// How tall what the popover says is.
    tall: f32,
}

fn view(s: &Window, cx: &mut Cx<Window>) -> El {
    s.locals.begin();
    s.locals.set_reduced(cx.is_reduced_motion());
    let ui = s.ui.in_window(&s.locals);
    let mut layer = Vec::new();
    if s.dialog {
        let asks = Asks { key: "ask", title: "Ask", name: None, kind: None, window: Some((600.0, 400.0)) };
        let content = |ui: &Ui| {
            let verb = ui.button("verb", "OK").first_focus(true).on_press(|_: &mut Window| {}).build();
            (el().key("in-dialog").size(200.0, 20.0), DialogButtons::new(verb))
        };
        ui.dialog(asks, content, |s: &mut Window| s.dialog = false, |_, _, _| false, &mut layer);
    }
    let button = |key: &'static str| el().key(key).label(key).size(80.0, 24.0).focusable(true).on_press(|_: &mut Window| {});
    let trigger = button("bell").on_press(|s: &mut Window| s.popover = true);
    let parts = |ui: &Ui| {
        let act = ui.button("act", "Act").tab_stop().on_press(|s: &mut Window| (s.popover, s.acted) = (false, s.acted + 1));
        NoticeParts {
            width: 320.0,
            head: None,
            content: el().h(s.tall).items_start().child(el().key("words").size(50.0, 20.0)).child(act.build()),
        }
    };
    let bell =
        ui.notice_panel("notices", trigger, parts, 200.0, s.popover, |s: &mut Window| s.popover = false, |_, _, _| false, &mut layer);
    let add = ui.note("add-note", button("add"), "Not a link", s.refusal, |s: &mut Window| s.refusal = false, &mut layer);
    if let Some(at) = s.tip {
        ui.tooltip_below("tip", at, "Why", &mut layer);
    }
    // They go at once, with no fade that keeps them a while.
    let control = |key| button(key).transition(Transition::none());
    let controls = s.controls.then(|| row().gap(60.0).child(control("one")).child(control("two")).transition(Transition::none()));
    let page = col().w_full().h_full().on_press(|s: &mut Window| s.under += 1);
    ui.root(page.child(add).child(el().h(40.0)).children(controls).child(el().h(160.0)).child(bell), layer)
}

pub(super) struct Desk(pub(super) Runtime<Window>);

impl Desk {
    pub(super) fn new(style: &'static dyn AppStyle) -> Desk {
        let ui = Look::build(&ThemeHalf::defaults(style)).ui;
        let state = Window {
            ui,
            locals: Locals::default(),
            popover: false,
            refusal: false,
            tip: None,
            dialog: false,
            controls: true,
            under: 0,
            acted: 0,
            tall: 60.0,
        };
        let mut rt = Runtime::new(state, view, (600.0, 400.0), Env { system_dark: true, scale: 1.0 });
        rt.poll = Some(|s, now, tx| s.locals.poll(now, tx));
        rt.frame(0.0);
        let mut desk = Desk(rt);
        desk.frames(2);
        desk
    }

    pub(super) fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.0.frame(FRAME);
        }
    }

    /// Past everything that comes or goes.
    pub(super) fn rest(&mut self) {
        self.frames(40);
        self.0.settle_all();
        self.frames(2);
    }

    pub(super) fn set(&mut self, set: impl FnOnce(&mut Window)) {
        self.0.update(|s, _| set(s));
        self.frames(1);
    }

    fn press(&mut self, x: f32, y: f32) {
        self.0.pointer_move(x, y);
        self.frames(1);
        self.0.pointer_down(x, y);
        self.frames(1);
        self.0.pointer_up(x, y);
        self.frames(1);
    }

    pub(super) fn escape(&mut self) {
        self.0.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        self.frames(1);
    }

    /// Each element keyed so, still there or leaving: its rect, and whether it's inert.
    pub(super) fn all(&self, key: &str) -> Vec<([f32; 4], bool)> {
        self.0.elements().into_iter().filter(|e| e.key.as_deref() == Some(key)).map(|e| (e.rect, e.inert || e.exiting)).collect()
    }

    /// What's painted near the left end of `rect`, clear of its words.
    pub(super) fn drawn(&mut self, [x, y, _, h]: [f32; 4]) -> [u8; 4] {
        let picture = self.0.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
        let at = ((y + h / 2.0) as usize * picture.size().0 as usize + x as usize + 5) * 4;
        picture.rgba()[at..at + 4].try_into().expect("a point")
    }

    fn focused(&self) -> String {
        self.0.elements().into_iter().find(|e| e.focused && !e.exiting).map(|e| e.path).unwrap_or_default()
    }

    fn at(&self, key: &str) -> usize {
        self.0.elements().iter().position(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} is drawn"))
    }
}

fn styles() -> [&'static dyn AppStyle; 3] {
    [&PHANTOM, &THIEVES, &FULL_MOON]
}

/// The popover takes the focus and gives it back, whether Escape or a press outside closes it, and the window
/// has its keys and presses back at once, with the popover still to be seen.
#[test]
fn a_closed_popover_gives_the_window_back_at_once() {
    for style in styles() {
        for by_key in [true, false] {
            let mut d = Desk::new(style);
            d.0.update(|_, tx| tx.focus("bell", true));
            d.set(|s| s.popover = true);
            d.rest();
            assert!(d.focused().contains("notices-panel"), "{}: {}", style.id(), d.focused());
            if by_key {
                d.escape()
            } else {
                d.press(590.0, 60.0)
            }
            assert!(!d.0.state.popover, "{}: closed", style.id());
            d.frames(1);
            assert!(d.all("notices-panel").iter().all(|(_, gone)| *gone) && !d.all("notices-panel").is_empty(), "{}: leaving", style.id());
            assert!(d.focused().ends_with("bell"), "{}: {}", style.id(), d.focused());
            let under = d.0.state.under;
            d.press(590.0, 60.0);
            assert_eq!(d.0.state.under, under + 1, "{}: a press is the window's", style.id());
            d.rest();
            assert!(d.all("notices-panel").is_empty(), "{}: gone", style.id());
        }
    }
}

/// What's pressed in a popover runs at once and once: the picture that leaves can't be pressed.
#[test]
fn a_press_in_a_popover_acts_as_it_leaves() {
    for style in styles() {
        let mut d = Desk::new(style);
        d.set(|s| s.popover = true);
        d.rest();
        let [x, y, w, h] = d.all("act")[0].0;
        d.press(x + w / 2.0, y + h / 2.0);
        assert_eq!((d.0.state.acted, d.0.state.popover), (1, false), "{}", style.id());
        d.press(x + w / 2.0, y + h / 2.0);
        assert_eq!(d.0.state.acted, 1, "{}", style.id());
    }
}

/// A refusal goes at a press outside, and leaves the focus where it was all along.
#[test]
fn a_refusal_goes_at_a_press_and_takes_no_focus() {
    for style in styles() {
        let mut d = Desk::new(style);
        d.0.update(|_, tx| tx.focus("add", true));
        d.set(|s| s.refusal = true);
        d.rest();
        assert!(d.focused().ends_with("add"), "{}: {}", style.id(), d.focused());
        d.press(590.0, 200.0);
        assert!(!d.0.state.refusal, "{}", style.id());
        assert!(d.all("add-note-scrim").iter().all(|(_, gone)| *gone), "{}: no scrim is left", style.id());
        d.rest();
        assert!(d.all("add-note-content").is_empty(), "{}", style.id());
    }
}

/// One control's tip leaves where it was as its neighbour's comes, each once.
#[test]
fn a_tip_leaves_its_own_control_as_the_next_ones_comes() {
    let mut d = Desk::new(&THIEVES);
    d.set(|s| s.tip = Some("one"));
    d.rest();
    let [(first, _)] = d.all("tip-content")[..] else { panic!("one tip") };
    d.set(|s| s.tip = Some("two"));
    d.frames(2);
    let mut tips = d.all("tip-content");
    tips.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
    let [(was, _), (now, _)] = tips[..] else { panic!("one leaves, one is shown: {tips:?}") };
    assert!((was[0] - first[0]).abs() < 0.5 && now[0] > first[0] + 100.0, "{first:?}: {tips:?}");
    d.rest();
    assert_eq!(d.all("tip-content").len(), 1);
}

/// A long popover scrolled down leaves with the words that were in it, where they were: what's read never jumps back
/// to its top. In the window as `main` makes it: Rune has a change no input caused land at once there, which
/// `Runtime::new` doesn't.
#[test]
fn a_popover_scrolled_down_leaves_as_it_was_read() {
    for style in styles() {
        let mut rt = rune::App::new(crate::spec()).headless_runtime((960.0, 540.0), Env { system_dark: true, scale: 2.0 });
        rt.state = Phantom::new(Box::new(MemoryService::new()));
        super::progress::in_style(&mut rt, style);
        let frames = |rt: &mut Runtime<Phantom>, n: usize| (0..n).for_each(|_| _ = rt.frame(FRAME));
        frames(&mut rt, 2);
        let lines: Vec<_> = (0..60).map(|i| format!("Line {i}")).collect();
        rt.update(move |s, _| {
            s.bar.tell(Notice::error("Couldn't move").with_text(lines.join("\n")));
            s.bar.press();
        });
        frames(&mut rt, 60);
        // Where the words are in the popover, which may shrink with them as it leaves.
        let read = |rt: &Runtime<Phantom>| {
            let elements = rt.elements();
            let rect = |key: &str| elements.iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect);
            let ([_, top, _, tall], [_, y, ..]) = (rect("notices-panel")?, rect("notice-listing")?);
            Some((y - top) / tall)
        };
        let at_the_top = read(&rt).expect("open");
        let (x, y) = rt.find("notices-scroll").expect("it scrolls");
        rt.wheel(x, y, -120.0);
        frames(&mut rt, 60);
        let was = read(&rt).expect("open");
        assert!(was < at_the_top - 0.2, "{}: scrolled, {at_the_top} to {was}", style.id());
        // Its view built once more and not drawn, as when what closes it comes with other news.
        rt.update(|_, _| ());
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        rt.frame(FRAME);
        assert!(!rt.state.bar.is_open(), "{}: closed", style.id());
        let mut seen = 0;
        while let Some(now) = read(&rt) {
            assert!((now - was).abs() < 0.002, "{}: frame {seen} of its leaving: {was} to {now}", style.id());
            (seen, _) = (seen + 1, rt.frame(FRAME));
            assert!(seen < 60, "{}: it goes", style.id());
        }
        assert!(seen >= 5, "{}: {seen} frames of its leaving", style.id());
    }
}

/// A tip whose control goes with it leaves from where it was, in every frame of its leaving.
#[test]
fn a_tip_outlives_its_control() {
    let mut d = Desk::new(&THIEVES);
    d.set(|s| s.tip = Some("two"));
    d.rest();
    let [(was, _)] = d.all("tip-content")[..] else { panic!("one tip") };
    let nothing = Desk::new(&THIEVES).drawn(was);
    d.set(|s| (s.tip, s.controls) = (None, false));
    for frame in 0..5 {
        let [(now, true)] = d.all("tip-content")[..] else { panic!("frame {frame}: {:?}", d.all("tip-content")) };
        assert!((0..4).all(|i| (was[i] - now[i]).abs() < 0.5), "frame {frame}: {was:?} to {now:?}");
        assert_ne!(d.drawn(was), nothing, "frame {frame}: it's there to see");
        d.frames(1);
    }
    d.rest();
    assert!(d.all("tip-content").is_empty());
}

/// A tip in a dialog leaves over it; one still there as the dialog closes goes with it, drawn once.
#[test]
fn a_tip_over_a_dialog_leaves_over_it() {
    let mut d = Desk::new(&THIEVES);
    d.set(|s| (s.dialog, s.tip) = (true, Some("in-dialog")));
    d.rest();
    d.set(|s| s.tip = None);
    d.frames(2);
    assert!(d.at("tip-content") > d.at("ask-dialog"), "over the dialog");
    d.rest();
    d.set(|s| s.tip = Some("in-dialog"));
    d.rest();
    d.set(|s| (s.dialog, s.tip) = (false, None));
    d.frames(2);
    assert_eq!(d.all("tip-content").len(), 1, "with the dialog");
    d.rest();
    assert!(d.all("tip-content").is_empty() && d.all("ask-dialog").is_empty());
}

/// Opened again on its way out it's live at once, and doesn't come in afresh from its tail.
#[test]
fn a_popover_opened_again_as_it_leaves_comes_back_from_where_it_is() {
    let mut d = Desk::new(&THIEVES);
    d.set(|s| s.popover = true);
    d.rest();
    let full = d.all("notices-panel")[0].0;
    d.set(|s| s.popover = false);
    d.frames(3);
    d.set(|s| s.popover = true);
    for _ in 0..12 {
        let [(now, false)] = d.all("notices-panel")[..] else { panic!("{:?}", d.all("notices-panel")) };
        assert!(now[2] > full[2] * 0.93, "no smaller than it leaves at: {now:?} of {full:?}");
        d.frames(1);
    }
    d.escape();
    assert!(!d.0.state.popover);
}

/// With Reduce Motion each is there, whole, in its first frame, and gone in the first after it closes.
#[test]
fn with_reduce_motion_a_float_comes_and_goes_at_once() {
    let mut d = Desk::new(&THIEVES);
    d.0.set_system_reduced_motion(true);
    d.set(|s| (s.popover, s.tip) = (true, Some("one")));
    let first = (d.all("notices-panel"), d.all("tip-content"));
    d.rest();
    assert_eq!(first, (d.all("notices-panel"), d.all("tip-content")), "whole at once");
    d.set(|s| (s.popover, s.tip) = (false, None));
    d.frames(1);
    assert!(d.all("notices-panel").is_empty() && d.all("tip-content").is_empty());
}

/// The error sign is one drawing wherever it's shown (#1012): the style's red with a white "!", painted so on the
/// bar, in the popover and on a refusal's slip.
#[test]
fn phantom_thieves_error_sign_is_red_with_a_white_mark_on_every_ground() {
    let mut rt = super::wired::in_style_with(&THIEVES, MemoryService::new());
    rt.update(|s, _| {
        s.bar.tell(Notice::error("Couldn't move"));
        s.magnet = TextEdit::new("hello");
        s.add_note = Some(AddNote::about(&s.magnet, "Not a link"));
    });
    let painted = |rt: &mut Runtime<Phantom>, key: &str, within: &str| {
        for _ in 0..40 {
            rt.frame(FRAME);
        }
        let found = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key) && e.path.contains(within));
        let [x, y, w, h] = found.unwrap_or_else(|| panic!("no {key} in {within}")).rect.map(|v| v * 2.0);
        let picture = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
        let row = picture.size().0 as usize;
        let rgba = picture.rgba();
        [Palette::default().primary, Palette::default().white].map(|color| {
            let want = [color.r, color.g, color.b].map(|c| (rune::color::srgb_encode(c) * 255.0).round() as u8);
            (y as usize..(y + h) as usize)
                .flat_map(|py| (x as usize..(x + w) as usize).map(move |px| (py * row + px) * 4))
                .filter(|&at| rgba[at..at + 3].iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 3))
                .count()
        })
    };
    let bar = painted(&mut rt, "notice-mark", "");
    let slip = painted(&mut rt, "add-note-icon", "");
    rt.update(|s, _| {
        s.add_note = None;
        s.bar.press();
    });
    let popover = painted(&mut rt, "notice-mark", "notices-panel");
    for (place, [red, white]) in [("bar", bar), ("slip", slip), ("popover", popover)] {
        assert!(red >= 100 && white >= 8, "{place}: {red} pixels of red, {white} of white");
    }
}
