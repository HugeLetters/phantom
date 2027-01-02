//! The status bar's notices (#120), generated: notices told (each severity, with more to read or
//! not), and a person clicking the bar, pressing Escape and Tab, clicking outside the popover and dismissing notices
//! in it; around it, rows selected and the row menu opened. A reference model knows the notices,
//! whether the popover is open, the selection and the menu. After
//! every step, through what's drawn:
//! - the bar shows the newest notice's short line in the text's color after a mark of its severity (none for a receipt), then (elements of their own,
//!   which never shrink) a pill counting them, tinted by the worst severity among them, when there
//!   are several, and ›; nothing when there are none;
//! - the popover is drawn exactly while it's open, and shows one notice, the one the model says, under a head: ‹ n of m › when
//!   there are several (‹ and › disabled at the ends), with Dismiss all, which takes them all and
//!   closes it; and × (labelled Dismiss) on the notice's own line;
//! - ‹ and › step to a newer or an older notice, and so do ← and → (the focus is in the popover),
//!   stopping at the ends; what's shown
//!   stays while it's there, whatever is told around it; when it goes (its ×, the oldest dropped)
//!   the next older one is shown, else the nearest newer, else the popover closes;
//! - a click always opens it, at the newest, a lone notice with nothing more to read included: it
//!   never dismisses, only × does;
//! - Escape goes to the popover first (off the link field, which takes the first one): it closes
//!   it and keeps the notices and the selection, and only the next Escape clears the selection;
//!   a click outside closes it;
//! - no notice told opens the popover, an error included: it shows in the bar in its severity's
//!   color with the count, and only a click opens it; one told while it's open leaves it on what
//!   it shows; a notice told never moves the focus, and typed text goes to the field. Errors have
//!   a cap of their own, apart from the others';
//! - one overlay at a time: the popover and the row menu, opening one closing the other;
//! - focus is in the popover while it's open, Tab too, and back on the bar's notice once it closes.
//!
//! 32 cases per `cargo test`; `PROPTEST_CASES` runs more.

use client::display::TRASH;
use proptest::prelude::*;
use proptest::test_runner::Config;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::asleep::Asleep;
use super::{REVEAL, app, settle, tap, torrent};
use crate::bar::machine::{MAX_TOLD, Way};
use crate::commands::{InApp, OnTorrents};
use crate::model::Phantom;
use crate::notice::{Notice, Severity};
use crate::service::MemoryService;
use crate::shortcuts;
use crate::style::AppStyle;
use crate::style::phantom::PHANTOM;
use crate::style::thieves::THIEVES;

#[derive(Debug, Clone)]
enum Step {
    Tell {
        severity: u8,
        more: bool,
    },
    Press,
    Escape,
    Outside,
    /// The × of the notice shown.
    Dismiss,
    /// Dismiss all.
    DismissAll,
    /// A click in the link field: it has the focus.
    Focus,
    /// "x" typed, or pasted: it goes where the focus is.
    Type,
    /// ‹ or › pressed.
    Button(Way),
    /// ← or →.
    Arrow(Way),
    /// A click on row `n`.
    Select(u64),
    /// A right-click on row `n`: its menu opens.
    RowMenu(u64),
    Tab,
}

/// The rows the service lists.
const ROWS: u64 = 2;

#[derive(Debug, Clone)]
struct Shown {
    id: u64,
    short: String,
    severity: u8,
}

#[derive(Debug, Clone, Default)]
struct Model {
    /// Oldest first.
    shown: Vec<Shown>,
    next_id: u64,
    told: usize,
    /// The popover is open, showing this notice.
    open: Option<u64>,
    selected: Option<u64>,
    /// The row menu is open.
    menu: bool,
    /// The world has rows to select.
    rows: bool,
}

impl Model {
    /// The bar's pill: how many, and the worst severity among them; none below two.
    fn pill(&self) -> Option<(usize, u8)> {
        match self.shown.as_slice() {
            [] => None,
            [_] => None,
            all => Some((all.len(), all.iter().map(|s| s.severity).max().unwrap())),
        }
    }

    /// The notices' ids, newest first.
    fn listed(&self) -> Vec<u64> {
        self.shown.iter().rev().map(|s| s.id).collect()
    }

    /// The notice the popover shows.
    fn current(&self) -> Option<&Shown> {
        self.shown.iter().find(|s| Some(s.id) == self.open)
    }

    /// Where the popover's notice is, newest first.
    fn at(&self) -> Option<usize> {
        self.listed().iter().position(|id| Some(*id) == self.open)
    }

    /// The notices changed from `before` (ids, newest first): what's shown stays while it's there;
    /// else the next older one that is, else the nearest newer; else the popover closes.
    fn settle(&mut self, before: &[u64]) {
        let Some(shown) = self.open else { return };
        let now = self.listed();
        if !now.contains(&shown) {
            let at = before.iter().position(|id| *id == shown).unwrap();
            self.open = before[at + 1..].iter().chain(before[..at].iter().rev()).find(|id| now.contains(id)).copied();
        }
    }

    /// One step toward `way`, if there's a notice there.
    fn step(&mut self, way: Way) {
        let (Some(at), list) = (self.at(), self.listed()) else { return };
        let to = match way {
            Way::Newer => at.checked_sub(1),
            Way::Older => Some(at + 1).filter(|to| *to < list.len()),
        };
        if let Some(to) = to {
            self.open = Some(list[to]);
        }
    }

    /// Whether `way` has a notice to go to.
    fn can_step(&self, way: Way) -> bool {
        match (self.at(), way) {
            (Some(at), Way::Newer) => at > 0,
            (Some(at), Way::Older) => at + 1 < self.shown.len(),
            (None, _) => false,
        }
    }

    fn apply(&mut self, step: &Step) {
        let before = self.listed();
        match step {
            Step::Tell { severity, .. } => {
                self.told += 1;
                self.shown.push(Shown { id: self.next_id, short: format!("Told {}", self.told), severity: *severity });
                // No notice told, an error included, opens the popover or moves what it shows.
                self.next_id += 1;
                if self.shown.len() > MAX_TOLD {
                    self.shown.remove(0);
                }
            }
            // Always at the newest; never a dismissal.
            Step::Press => self.open = self.listed().first().copied(),
            // The menu, else the popover, else the page.
            Step::Escape if self.menu => self.menu = false,
            Step::Escape if self.open.is_some() => self.open = None,
            Step::Escape => self.selected = None,
            Step::Outside => self.open = None,
            Step::Dismiss => {
                let id = self.open.expect("open");
                self.shown.retain(|s| s.id != id);
            }
            // Closes the popover.
            Step::DismissAll => {
                self.shown.clear();
                self.open = None;
            }
            Step::Focus | Step::Type => {}
            Step::Button(way) => self.step(*way),
            // The popover is modal: the focus is in it, so the keys are its.
            Step::Arrow(way) => self.step(*way),
            Step::Select(n) => self.selected = Some(*n),
            Step::RowMenu(n) => {
                self.selected = Some(*n);
                self.menu = true;
            }
            Step::Tab => {}
        }
        self.settle(&before);
    }

    /// The overlay drawn: the menu, else the popover.
    fn up(&self) -> Option<&'static str> {
        if self.menu {
            Some("row-menu-menu")
        } else if self.open.is_some() {
            Some("notices-panel")
        } else {
            None
        }
    }

    /// What can be done now: the bar is clicked while it shows something, the popover's parts
    /// while it's open.
    fn can(&self, step: &Step) -> bool {
        match step {
            Step::Press => !self.shown.is_empty() && self.open.is_none() && !self.menu,
            Step::Outside | Step::Tab | Step::Arrow(_) => self.open.is_some(),
            Step::Dismiss => self.current().is_some(),
            Step::DismissAll => self.open.is_some() && self.shown.len() > 1,
            // A disabled button takes no press.
            Step::Button(way) => self.can_step(*way),
            // On the page, which the popover and the menu cover.
            Step::Select(_) | Step::RowMenu(_) => self.rows && self.open.is_none() && !self.menu,
            Step::Focus => self.open.is_none() && !self.menu,
            Step::Tell { .. } | Step::Escape | Step::Type => true,
        }
    }
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        4 => (0..3u8, any::<bool>()).prop_map(|(severity, more)| Step::Tell { severity, more }),
        4 => Just(Step::Press),
        1 => Just(Step::Escape),
        1 => Just(Step::Outside),
        3 => Just(Step::Dismiss),
        2 => Just(Step::DismissAll),
        3 => Just(Step::Focus),
        3 => Just(Step::Type),
        4 => prop_oneof![Just(Way::Newer), Just(Way::Older)].prop_map(Step::Button),
        4 => prop_oneof![Just(Way::Newer), Just(Way::Older)].prop_map(Step::Arrow),
        2 => (0..ROWS).prop_map(Step::Select),
        1 => (0..ROWS).prop_map(Step::RowMenu),
        2 => Just(Step::Tab),
    ]
}

fn notice(short: String, severity: u8, more: bool) -> Notice {
    let severity = [Severity::Info, Severity::Warning, Severity::Error][severity as usize];
    let notice = Notice { severity, ..Notice::new(short) };
    if more { notice.with_text("More to read") } else { notice }
}

fn run(rt: &mut Runtime<Phantom>, m: &Model, step: &Step) {
    match step {
        Step::Tell { severity, more } => {
            let n = notice(format!("Told {}", m.told + 1), *severity, *more);
            rt.update(move |s, _| s.bar.tell(n.clone()));
        }
        Step::Press => tap(rt, "notice-text"),
        // Off the link field, which takes Escape itself.
        Step::Escape => {
            rt.update(|_, tx| tx.blur());
            rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        }
        Step::DismissAll => tap(rt, "notice-dismiss-all"),
        Step::Focus => tap(rt, "magnet-field"),
        // Goes where the focus is: into the field if it has it, and nowhere else.
        // (With no field focused a paste is an add: that's the page's, not this test's.)
        Step::Type => {
            if focused(rt).is_some_and(|f| f.contains("magnet-field")) {
                // A paste may replace what the field had selected: the letter alternates, so what's
                // typed is told from what was there.
                let letter = if rt.state.magnet.text.ends_with('x') { "y" } else { "x" };
                rt.paste(letter);
                settle(rt);
                assert!(rt.state.magnet.text.ends_with(letter), "typed text goes to the field while it has the focus");
            }
        }
        Step::Outside => {
            // Far from the bar and its popover: the list's header.
            rt.pointer_down(480.0, 60.0);
            rt.pointer_up(480.0, 60.0);
        }
        Step::Dismiss => tap(rt, "notice-dismiss"),
        Step::Button(way) => tap(rt, if *way == Way::Newer { "notice-newer" } else { "notice-older" }),
        Step::Arrow(way) => {
            rt.key(KeyEvent { key: if *way == Way::Newer { Key::Left } else { Key::Right }, mods: Mods::default() });
        }
        Step::Select(n) => tap(rt, &format!("rows/{n}/name")),
        Step::RowMenu(n) => {
            let (x, y) = rt.find(&format!("rows/{n}/name")).expect("the row");
            rt.secondary_down(x, y);
            rt.secondary_up(x, y);
        }
        Step::Tab => rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() }),
    }
    settle(rt);
}

/// The path of the element focused now, if any.
pub(super) fn focused(rt: &Runtime<Phantom>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused && !e.exiting).map(|e| e.path)
}

/// Whether `path` is the popover's panel or inside it.
fn in_popover(rt: &Runtime<Phantom>, path: &str) -> bool {
    let panel = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("notices-panel")).expect("the panel");
    path == panel.path || path.starts_with(&format!("{}/", panel.path))
}

/// What's keyed `key` in the bar's notice: its button's `label`, and its ›, `more`.
pub(super) fn in_notice(rt: &Runtime<Phantom>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key) && e.path.split('/').any(|key| key == "notice"))
}

pub(super) fn drawn_text(rt: &Runtime<Phantom>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).and_then(super::said)
}

fn drawn_color(rt: &Runtime<Phantom>, key: &str) -> Option<rune::Color> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).and_then(|e| e.text_color)
}

/// The color of a notice of `severity` (0 info, 1 warning, 2 error) in the look the tests draw.
fn color(severity: u8) -> rune::Color {
    use crate::ui::Tone;
    crate::style::Look::phantom(true).ui.tone_color([Tone::Normal, Tone::Warning, Tone::Error][severity as usize])
}

fn normal() -> rune::Color {
    crate::style::Look::phantom(true).ui.tone_color(crate::ui::Tone::Normal)
}

fn check(rt: &Runtime<Phantom>, m: &Model) {
    // The line, the pill and › are elements of their own (the pill and › never shrink), read apart.
    let newest = m.shown.last();
    assert_eq!(drawn_text(rt, "notice-text"), newest.map(|n| n.short.to_string()), "the bar shows the newest");
    if let Some(newest) = newest {
        assert_eq!(drawn_color(rt, "notice-text"), Some(normal()), "in the text's own color: the mark carries the severity");
        if newest.severity > 0 {
            assert!(rt.find("notice-mark").is_some(), "a warning or an error has its mark before the words");
        }
    }
    let pill = m.pill();
    assert_eq!(
        in_notice(rt, "label").and_then(super::said),
        pill.map(|(n, _)| client::display::app::notices_count(n)),
        "the pill counts the notices, from two up"
    );
    if let Some((_, worst)) = pill {
        assert_eq!(in_notice(rt, "label").and_then(|e| e.text_color), Some(color(worst)), "tinted by the worst of them");
    }
    assert_eq!(in_notice(rt, "after").is_some(), newest.is_some(), "› whenever there's a notice: a click opens it");
    assert_eq!(rt.find("notices-panel").is_some(), m.open.is_some(), "the popover is drawn exactly while open");
    assert_eq!(rt.find("notices-scrim").is_some(), m.open.is_some(), "with a scrim over the page");
    if m.open.is_some() {
        let told = m.shown.len();
        assert_eq!(rt.find("notice-dismiss-all").is_some(), told > 1, "Dismiss all while there are several notices");
        if told > 1 {
            let label = super::generated::texts_under(rt, "notice-dismiss-all");
            assert_eq!(label, [client::display::app::dismiss_all()], "Dismiss all");
        }
    }
    if let (Some(shown), Some(at)) = (m.current(), m.at()) {
        let total = m.shown.len();
        let listed: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("notice/")))
            .map(|e| e.key.unwrap())
            .collect();
        assert_eq!(listed, vec![format!("notice/{}", shown.id)], "the one notice the model says, and no other");
        assert!(rt.find("notice-dismiss").is_some(), "× on every notice: {shown:?}");
        let dismissals = rt.elements().iter().filter(|e| !e.exiting && e.key.as_deref() == Some("notice-dismiss")).count();
        assert!(dismissals <= 1, "× for the shown one alone");
        assert_eq!(
            drawn_text(rt, "notice-place"),
            (total > 1).then(|| client::display::app::notice_place(at, total)),
            "its place among them, when there are several"
        );
        assert_eq!(rt.find("notice-newer").is_some() && rt.find("notice-older").is_some(), total > 1, "‹ and › when there are several");
        if total > 1 {
            let enabled = |key: &str| {
                let elements = rt.elements();
                let wrapper = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).expect("the button").path.clone();
                elements.iter().any(|e| !e.exiting && e.focusable && (e.path == wrapper || e.path.starts_with(&format!("{wrapper}/"))))
            };
            assert_eq!(enabled("notice-newer"), m.can_step(Way::Newer), "‹ is disabled at the newest");
            assert_eq!(enabled("notice-older"), m.can_step(Way::Older), "› is disabled at the oldest");
        }
        // What VoiceOver reads: the control focus lands on inside each button of the head.
        let elements = rt.elements();
        let wrappers = elements.iter().filter(|e| {
            !e.exiting && e.key.as_deref().is_some_and(|k| k == "notice-dismiss" || k == "notice-newer" || k == "notice-older")
        });
        for wrapper in wrappers {
            let control =
                elements.iter().find(|e| e.focusable && (e.path == wrapper.path || e.path.starts_with(&format!("{}/", wrapper.path))));
            let expected = match wrapper.key.as_deref() {
                Some("notice-newer") => client::display::app::newer(),
                Some("notice-older") => client::display::app::older(),
                _ => client::display::app::dismiss(),
            };
            if let Some(control) = control {
                assert_eq!(control.label.as_deref(), Some(expected), "a head button reads what it does");
            }
        }
        let focus = focused(rt);
        assert!(focus.as_deref().is_some_and(|f| in_popover(rt, f)), "focus is in the popover while it's open: {focus:?}");
    }
    let drawn: Vec<&str> = ["notices-panel", "row-menu-menu"].into_iter().filter(|k| rt.find(k).is_some()).collect();
    assert_eq!(drawn, m.up().into_iter().collect::<Vec<_>>(), "one overlay at a time, the one the model says");
    let selected = crate::model::selected_torrents(&rt.state.table);
    assert_eq!(selected, m.selected.into_iter().collect::<Vec<_>>(), "the selection");
}

/// 32 cases, or `PROPTEST_CASES`.
fn config() -> Config {
    let cases = std::env::var("PROPTEST_CASES").ok().and_then(|c| c.parse().ok()).unwrap_or(32);
    Config { cases, ..Config::default() }
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn the_status_bar_shows_its_notices_and_opens_them_as_the_model_says(steps in proptest::collection::vec(step(), 1..24), with_rows in any::<bool>()) {
        let rows = (0..ROWS * u64::from(with_rows)).map(|id| proto::TorrentInfo {
                // Paused: no snapshot changes by itself.
                status: proto::Status::Paused,
                download_bytes_per_sec: 0,
                ..super::torrent(id, &format!("Torrent {id}"))
            }).collect();
        let mut rt = app(MemoryService::new().with_torrents(rows));
        rt.set_viewport((960.0, 600.0), 2.0);
        settle(&mut rt);
        let mut m = Model { rows: with_rows, ..Model::default() };
        check(&rt, &m);
        for step in &steps {
            if !m.can(step) {
                continue;
            }
            let was_open = m.open.is_some();
            run(&mut rt, &m, step);
            m.apply(step);
            check(&rt, &m);
            // Focus goes back to where it was when a click opened the popover: the bar's notice.
            if was_open && m.open.is_none() && matches!(step, Step::Escape | Step::Outside) {
                let trigger = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("notice")).map(|e| e.path);
                let back = focused(&rt).zip(trigger).is_some_and(|(focused, trigger)| focused.starts_with(&trigger));
                prop_assert!(back, "focus goes back to the bar's notice once the popover closes: {:?}", focused(&rt));
            }
        }
    }
}

/// `inner` lies inside `outer`, give or take half a point of rounding.
fn inside(inner: [f32; 4], outer: [f32; 4]) -> bool {
    inner[0] >= outer[0] - 0.5
        && inner[1] >= outer[1] - 0.5
        && inner[0] + inner[2] <= outer[0] + outer[2] + 0.5
        && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
}

proptest! {
    #![proptest_config(Config { cases: 16, ..config() })]

    /// However many notices and whatever the window, down to the smallest (640×320): each notice,
    /// stepped to, shows with the popover above the status bar and inside the window, its head (the
    /// steps and ×) pinned in view, and its explanation scrolling, so its last button can be brought
    /// into view inside the panel, and pressed there.
    #[test]
    fn the_popover_fits_above_the_bar_and_scrolls_to_every_notices_buttons(
        notices in 2..=8usize,
        lines in 1..30usize,
        size in prop_oneof![Just((640.0f32, 320.0f32)), Just((960.0, 600.0)), (640.0..1200.0f32, 320.0..800.0f32)],
    ) {
        let mut rt = app(MemoryService::new());
        rt.set_viewport(size, 2.0);
        settle(&mut rt);
        for i in 0..notices {
            let text = vec!["A long explanation of what happened and what to do about it."; lines].join(" ");
            let action = crate::notice::NoticeAction::new("Do it", |_| {});
            let n = Notice::warning(format!("Told {i}")).with_text(text).with_actions(vec![action]);
            rt.update(move |s, _| s.bar.tell(n.clone()));
        }
        settle(&mut rt);
        tap(&mut rt, "notice-text");
        // Twice: the room above the bar is measured from the frame before.
        settle(&mut rt);
        let rect = |rt: &Runtime<Phantom>, key: &str| super::generated::rect_of(rt, key).unwrap_or_else(|| panic!("no {key}"));
        for shown in 0..notices {
            let panel = rect(&rt, "notices-panel");
            let bar = rect(&rt, "status");
            prop_assert!(panel[1] >= 0.0 && panel[1] + panel[3] <= bar[1] + 0.5, "the panel {:?} is above the bar {:?}, in the window", panel, bar);
            for key in ["notices-head", "notice-newer", "notice-older"] {
                let at = rect(&rt, key);
                prop_assert!(inside(at, panel), "{} at {:?} isn't inside the panel {:?}", key, at, panel);
            }
            rt.update(|_, tx| tx.scroll_into_view("notice-action/0".to_owned()));
            settle(&mut rt);
            let (at, scroll, panel) = (rect(&rt, "notice-action/0"), rect(&rt, "notices-scroll"), rect(&rt, "notices-panel"));
            prop_assert!(inside(at, scroll) && inside(at, panel), "the action at {:?} isn't inside the panel {:?}", at, panel);
            prop_assert_eq!(rt.state.bar.shown().map(|(_, at, _)| at), Some(shown));
            if shown + 1 < notices {
                tap(&mut rt, "notice-older");
                settle(&mut rt);
            }
        }
    }
}

proptest! {
    #![proptest_config(Config { cases: 16, ..config() })]

    /// Whatever the newest notice's line (up to the longest Phantom writes) and however wide the window
    /// (from the smallest, 640), with several notices the count and › are drawn whole inside the bar,
    /// clear of the line and the totals.
    #[test]
    fn the_count_stays_whole_in_the_bar_whatever_the_line_and_the_width(
        notices in 2..=8usize,
        words in 1..4usize,
        width in prop_oneof![Just(640.0f32), 640.0..1600.0f32],
        with_rows in any::<bool>(),
    ) {
        // From the count to the end of ›.
        let button = |rt: &Runtime<Phantom>| {
            let [label, more] = ["label", "after"].map(|key| in_notice(rt, key).unwrap_or_else(|| panic!("no {key}")).rect);
            [label[0], label[1], more[0] + more[2] - label[0], label[3]]
        };
        // The count's width with a short line, where nothing is cut: what it must have with a long one.
        let drawn = |words: usize| {
            let rows = (0..ROWS * u64::from(with_rows)).map(|id| super::torrent(id, &format!("Torrent {id}"))).collect();
            let mut rt = app(MemoryService::new().with_torrents(rows));
            rt.set_viewport((width, 320.0), 2.0);
            settle(&mut rt);
            for i in 0..notices {
                let n = Notice::warning(format!("Told {i}{}", " a long line".repeat(words)));
                rt.update(move |s, _| s.bar.tell(n.clone()));
            }
            settle(&mut rt);
            rt
        };
        let whole = button(&drawn(0))[2];
        let rt = drawn(words);
        // Other elements are keyed "status" too (a cell): the bar is the one at the bottom.
        let bar = rt.elements().into_iter().filter(|e| e.key.as_deref() == Some("status") && !e.exiting).map(|e| e.rect).fold([0.0; 4], |a, r| if r[1] >= a[1] { r } else { a });
        let rect = |key: &str| super::generated::rect_of(&rt, key).unwrap_or_else(|| panic!("no {key}"));
        let (text, count) = (rect("notice-text"), button(&rt));
        prop_assert!(count[2] >= whole - 0.5, "the count {:?} is cut from {} wide", count, whole);
        prop_assert!(inside(count, bar), "the count {:?} isn't inside the bar {:?}", count, bar);
        prop_assert!(text[0] + text[2] <= count[0] + 0.5, "the line {:?} runs over the count {:?}", text, count);
        if let Some(totals) = super::generated::rect_of(&rt, "totals") {
            prop_assert!(count[0] + count[2] <= totals[0] + 0.5, "the count {:?} runs over the totals {:?}", count, totals);
        }
    }
}

proptest! {
    #![proptest_config(Config { cases: 16, ..config() })]

    /// However many errors, however long their lists and whatever the window (down to 640×320),
    /// with the message by Add shown or not: the popover a click opens lies under the toolbar, never over the message by Add, above the bar and
    /// inside the window; its list scrolls instead.
    #[test]
    fn the_error_popover_never_covers_the_toolbar_or_the_message_by_add(
        errors in 1..8usize,
        lines in 1..25usize,
        size in prop_oneof![Just((640.0f32, 320.0f32)), Just((960.0, 600.0)), (640.0..1200.0f32, 320.0..800.0f32)],
        note in any::<bool>(),
    ) {
        let mut rt = app(MemoryService::new());
        rt.set_viewport(size, 2.0);
        settle(&mut rt);
        if note {
            // Add is off for an empty field: it says why.
            tap(&mut rt, "add");
        }
        for i in 0..errors {
            let text = vec!["A long explanation of what failed and what to do about it."; lines].join(" ");
            let n = Notice::error(format!("Failed {i}")).with_text(text);
            rt.update(move |s, _| s.bar.tell(n.clone()));
        }
        settle(&mut rt);
        // A click on the bar opens it (with the note by Add up, a tap would close the note).
        rt.update(|s, _| crate::overlay::press_notices(s));
        // Twice: the room above the bar is measured from the frame before.
        settle(&mut rt);
        settle(&mut rt);
        let rect = |rt: &Runtime<Phantom>, key: &str| super::generated::rect_of(rt, key).unwrap_or_else(|| panic!("no {key}"));
        let (panel, toolbar, bar) = (rect(&rt, "notices-panel"), rect(&rt, "toolbar"), rect(&rt, "status"));
        prop_assert!(panel[1] >= toolbar[1] + toolbar[3] - 0.5, "the popover {:?} is under the toolbar {:?}", panel, toolbar);
        prop_assert!(panel[1] + panel[3] <= bar[1] + 0.5 && panel[0] >= -0.5 && panel[0] + panel[2] <= size.0 + 0.5, "the popover {:?} is above the bar {:?}, in the window", panel, bar);
        if note {
            let add = rect(&rt, "add-note-content");
            prop_assert!(!super::generated::overlaps(panel, add), "the popover {:?} covers the message by Add {:?}", panel, add);
        }
    }
}

/// A notice with a list to read, told as an error.
fn error_with_list(short: String) -> Notice {
    Notice::error(short).with_text("What failed.")
}

/// An example, not a property: where the focus is is a walk through the real elements. Typing in the
/// link field while an error arrives: the popover stays closed, the error shows in the bar in the
/// error color, the field keeps the focus and every key after it, and a click on the bar opens it.
#[test]
fn an_error_arriving_while_typing_stays_in_the_bar_and_leaves_the_focus() {
    let mut rt = app(MemoryService::new());
    rt.set_viewport((960.0, 600.0), 2.0);
    settle(&mut rt);
    tap(&mut rt, "magnet-field");
    rt.paste("abc");
    settle(&mut rt);
    let before = focused(&rt);
    assert!(before.as_deref().is_some_and(|f| f.contains("magnet-field")), "the field has the focus: {before:?}");
    rt.update(|s, _| s.bar.tell(error_with_list("Failed".into())));
    settle(&mut rt);
    assert_eq!(focused(&rt), before, "the error moved no focus");
    assert!(!rt.state.bar.is_open() && rt.find("notices-panel").is_none(), "and opened nothing");
    assert_eq!(drawn_text(&rt, "notice-text").as_deref(), Some("Failed"), "it shows in the bar");
    let tree = rt.accessibility_tree();
    let live = tree.nodes.iter().filter(|(_, n)| n.live() == Some(rune::rune_a11y::Live::Polite));
    let read: Vec<_> = live.filter_map(|(_, n)| n.label().or(n.value()).map(str::to_owned)).collect();
    assert!(read.iter().any(|t| t == "Failed"), "VoiceOver reads it out, politely: {read:?}");
    rt.paste("def");
    settle(&mut rt);
    assert_eq!(rt.state.magnet.text, "abcdef", "and every key after it goes to the field");
    tap(&mut rt, "notice-text");
    assert!(rt.state.bar.is_open(), "a click on the bar opens the popover");
}

/// An example, not a property, for the reason above: from the keyboard, with the focus in the popover,
/// ← and → step the notices; Tab reaches × and Space dismisses with the focus staying on × as the next
/// shows.
#[test]
fn from_the_keyboard_the_popover_steps_and_dismisses_with_the_focus_going_on() {
    let mut rt = app(MemoryService::new());
    rt.set_viewport((960.0, 600.0), 2.0);
    settle(&mut rt);
    for i in 0..3 {
        rt.update(move |s, _| s.bar.tell(error_with_list(format!("Failed {i}"))));
    }
    settle(&mut rt);
    tap(&mut rt, "notice-text");
    let on_dismiss = |rt: &Runtime<Phantom>| focused(rt).is_some_and(|f| f.split('/').any(|p| p == "notice-dismiss"));
    let at = |rt: &Runtime<Phantom>| rt.state.bar.shown().map(|(_, at, _)| at);
    assert_eq!(at(&rt), Some(0), "a click opens it at the newest");
    rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(at(&rt), Some(1), "→ steps to an older notice with the focus in the popover");
    rt.key(KeyEvent { key: Key::Left, mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(at(&rt), Some(0), "and ← to a newer one");
    for _ in 0..40 {
        if on_dismiss(&rt) {
            break;
        }
        rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
        settle(&mut rt);
    }
    assert!(on_dismiss(&rt), "Tab reaches ×");
    for left in [2, 1] {
        rt.key(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
        settle(&mut rt);
        assert_eq!(rt.state.bar.entries().len(), left, "Space on × dismisses one");
        assert!(on_dismiss(&rt), "the focus stays on × as the next notice shows");
    }
    rt.key(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
    settle(&mut rt);
    assert!(rt.state.bar.entries().is_empty() && rt.find("notices-panel").is_none(), "the last one goes, and the popover");
}

/// An example, not a property, for the reason above: Dismiss all from the keyboard (Space) takes
/// every notice and closes the popover; with the bar empty, nothing is left to hold the focus.
#[test]
fn dismiss_all_from_the_keyboard_takes_every_notice_and_closes_the_popover() {
    let mut rt = app(MemoryService::new());
    rt.set_viewport((960.0, 600.0), 2.0);
    settle(&mut rt);
    for i in 0..2 {
        rt.update(move |s, _| s.bar.tell(error_with_list(format!("Failed {i}"))));
    }
    settle(&mut rt);
    tap(&mut rt, "notice-text");
    for _ in 0..40 {
        if focused(&rt).is_some_and(|f| f.split('/').any(|p| p == "notice-dismiss-all")) {
            break;
        }
        rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
        settle(&mut rt);
    }
    assert!(focused(&rt).is_some_and(|f| f.split('/').any(|p| p == "notice-dismiss-all")), "Tab reaches Dismiss all");
    rt.key(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
    settle(&mut rt);
    assert!(rt.state.bar.entries().is_empty(), "every notice goes");
    assert!(rt.find("notices-panel").is_none(), "and the popover is closed");
    assert_eq!(focused(&rt), None, "no notice is left to hold the focus");
}

/// An example, not a property (the generated steps are too few to reach the cap; the machine's table
/// has it for every state): told notices, errors among them, are kept up to the most, the oldest
/// dropped first, whatever they are.
#[test]
fn told_notices_errors_included_are_kept_up_to_the_most_and_the_oldest_goes_first() {
    let mut rt = app(MemoryService::new());
    rt.set_viewport((960.0, 600.0), 2.0);
    settle(&mut rt);
    for i in 0..MAX_TOLD + 3 {
        let n = if i % 2 == 0 { Notice::error(format!("Told {i}")) } else { Notice::new(format!("Told {i}")) };
        rt.update(move |s, _| s.bar.tell(n.clone()));
    }
    settle(&mut rt);
    let shorts: Vec<String> = rt.state.bar.entries().iter().map(|e| e.notice.short.to_string()).collect();
    let expected: Vec<String> = (3..MAX_TOLD + 3).map(|i| format!("Told {i}")).collect();
    assert_eq!(shorts, expected, "the last {MAX_TOLD} stay, the three oldest (two of them errors) went");
    assert!(!rt.state.bar.is_open(), "and none opened the popover");
}

const LONG: &str = "The Complete Collected Works of an Artist With a Remarkably Long Name (Remastered 2008, 24-bit, 96 kHz)";
const FOLDER: &str = "/Volumes/An External Drive With a Long Name/Downloads/A Folder Deep Down";

/// What a notice's list shows: its texts, once the popover is open on it.
fn list_of(rt: &mut Runtime<Phantom>, id: crate::bar::machine::NoticeId) -> String {
    super::generated::show_notice(rt, id);
    let mut list = super::generated::texts_under(rt, &format!("notice/{id}")).join("\n");
    // A path or a link cut in the middle is whole on its hover.
    let cut: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref() == Some("notice-path") && e.text.as_deref().is_some_and(|t| t.contains('…')))
        .collect();
    for path in cut {
        rt.pointer_move(path.rect[0] + path.rect[2] / 2.0, path.rect[1] + path.rect[3] / 2.0);
        super::wait(rt, 1.0);
        if let (Some(shown), Some((whole, _))) = (path.text.as_deref(), rt.help_tooltip().map(|(t, r)| (t.to_owned(), r))) {
            list = list.replace(shown, &whole);
        }
        rt.pointer_move(1.0, 1.0);
    }
    super::generated::close_popover(rt);
    list
}

/// Checks the notices told since `from`: no bar line holds the torrent's name, a file name or a
/// path, the notice has a list, and the list holds what the line left out.
fn only_fixed_words(rt: &mut Runtime<Phantom>, from: usize, outside: &[&str], step: &str) {
    let told: Vec<_> = rt.state.bar.entries().iter().skip(from).map(|e| (e.id, e.notice.short.to_string(), e.notice.has_list())).collect();
    assert!(!told.is_empty(), "{step}: nothing was told");
    for (id, short, has_more) in told {
        for text in outside {
            assert!(!short.contains(text), "{step}: the bar line {short:?} holds {text:?}");
        }
        assert!(short.chars().count() <= 40, "{step}: the bar line {short:?} is not short");
        assert!(!short.contains('/'), "{step}: the bar line {short:?} holds a path");
        assert!(has_more, "{step}: {short:?} left something out, so it has more to read");
        let list = list_of(rt, id);
        for text in outside {
            assert!(list.contains(text), "{step}: the list of {short:?} lacks {text:?}: {list:?}");
        }
    }
}

/// The rule (#281): whatever happens to a torrent called something long, or a file somewhere deep,
/// the bar line says it in Phantom's own few words and the list behind it holds the name or path.
#[test]
fn a_bar_line_holds_only_fixed_words_and_the_names_are_in_the_list() {
    let torrents = vec![torrent(0, LONG), torrent(1, &format!("{LONG} II"))];
    let mut rt = app(MemoryService::new().with_torrents(torrents));
    let at = |rt: &Runtime<Phantom>| rt.state.bar.entries().len();
    let dismiss = |rt: &mut Runtime<Phantom>| rt.update(|s, _| s.bar.dismiss_all());

    tap(&mut rt, "rows/0");
    let from = at(&rt);
    super::row_copy(&mut rt, 0, "Magnet link");
    only_fixed_words(&mut rt, from, &[LONG], "Copy magnet link");
    dismiss(&mut rt);

    let from = at(&rt);
    rt.paste(format!("magnet:?xt=urn:btih:{:040x}&dn=Another+name", 0));
    settle(&mut rt);
    only_fixed_words(&mut rt, from, &[LONG], "an add of one already in the list");
    dismiss(&mut rt);

    for (command, step) in [(OnTorrents::Remove, "Remove"), (OnTorrents::Delete, "Delete")] {
        tap(&mut rt, "rows/0");
        let from = at(&rt);
        rt.key(shortcuts::keys(command)[0].event());
        for _ in 0..30 {
            settle(&mut rt);
        }
        only_fixed_words(&mut rt, from, &[LONG], step);
        dismiss(&mut rt);
        let from = at(&rt);
        rt.update(|_, tx| tx.blur());
        rt.key(shortcuts::keys(InApp::Undo)[0].event());
        for _ in 0..30 {
            settle(&mut rt);
        }
        only_fixed_words(&mut rt, from, &[LONG], &format!("the undo of {step}"));
        dismiss(&mut rt);
    }

    // A failed Open or Reveal: the path and macOS's reason are the list's.
    struct Refusing;
    impl crate::platform::Desktop for Refusing {
        fn show(&mut self, _: &std::path::Path, _: crate::platform::Show) -> Result<(), crate::platform::ShowError> {
            Err(crate::platform::ShowError::NotOnDisk)
        }
        fn exists(&self, _: &std::path::Path) -> bool {
            true
        }
    }
    for how in [crate::platform::Show::Open, crate::platform::Show::Reveal] {
        rt.state.desktop = Box::new(Refusing);
        rt.update(|s, _| s.torrents[0].location = Some(proto::platform::test_path(FOLDER)));
        let from = at(&rt);
        rt.update(|s, _| {
            s.table.select("0");
            crate::model::opening::press_torrents(s, how);
        });
        settle(&mut rt);
        only_fixed_words(&mut rt, from, &[&super::written(FOLDER)], &format!("{how:?} refused"));
        dismiss(&mut rt);
    }
}

/// A Show that fails after the finder took it (Linux runs its commands on a thread) is told when
/// the app next polls, as a failure at once is, with the path and the reason in the list; once.
#[test]
fn a_show_that_fails_later_is_told_with_its_path_and_the_reason() {
    use crate::platform::{Desktop, Failed, Show, ShowError};
    struct Later(Vec<Failed>);
    impl Desktop for Later {
        fn show(&mut self, _: &std::path::Path, _: Show) -> Result<(), ShowError> {
            Ok(())
        }
        fn exists(&self, _: &std::path::Path) -> bool {
            true
        }
        fn failed(&mut self) -> Vec<Failed> {
            std::mem::take(&mut self.0)
        }
    }
    let mut rt = app(MemoryService::new());
    let why = ShowError::CantStart("No such file or directory".into());
    rt.state.desktop = Box::new(Later(vec![("/home/me/Downloads/a.mkv".into(), Show::Reveal, why)]));
    settle(&mut rt);
    settle(&mut rt);
    assert_eq!(rt.state.bar.entries().len(), 1, "told once");
    assert_eq!(rt.state.bar.newest().expect("a notice").short, client::display::app::cant_start_finder());
}

const KEPT: &str = "/Users/me/Library/Application Support/Phantom/records.invalid.db";

/// A torrent list set aside as damaged (#308): a warning that stays until dismissed, the line in
/// Phantom's own words, the list with where it was kept and that the list started empty; told once
/// per set-aside, and not at all when the service started normally.
#[test]
fn a_torrent_list_set_aside_is_told_in_a_warning_with_its_path_in_the_list() {
    let mut rt = app(MemoryService::new().with_records_set_aside(KEPT));
    settle(&mut rt);
    settle(&mut rt);
    assert_eq!(rt.state.bar.entries().len(), 1, "told once");
    assert!(rt.state.torrents.is_empty(), "Phantom started with an empty list");
    let notice = rt.state.bar.newest().cloned().expect("a notice");
    assert_eq!(notice.short, "Couldn't read the torrent list");
    assert_eq!(notice.severity, crate::notice::Severity::Warning);
    assert_eq!(notice.lasts, crate::notice::Lasts::UntilDismissed);
    let id = rt.state.bar.entries()[0].id;
    let list = list_of(&mut rt, id);
    assert!(list.contains(KEPT), "{list}");
    let (empty, saved) = (list.find("Phantom started with an empty list"), list.find("The damaged file was saved as:"));
    assert!(empty.is_some() && saved > empty && list.find(KEPT) > saved, "the empty list, then where the damaged file went: {list}");
    assert!(!list.contains("kept aside"), "{list}");
    assert!(list.ends_with(REVEAL), "the kept file can be shown: {list}");

    let mut rt = app(MemoryService::new());
    settle(&mut rt);
    assert!(rt.state.bar.newest().is_none(), "a normal start tells nothing");
}

/// Torrents whose saved record the service couldn't read: each is told in its own warning that
/// stays until dismissed, a fixed line in the bar and, in the list, the words with its name, or "a
/// torrent" when the name can't be read; told once, and nothing when every record read.
#[test]
fn each_torrent_whose_record_cant_be_read_is_told_in_a_warning_with_its_name_in_the_list() {
    let mut rt = app(MemoryService::new().with_records_unreadable(&[Some("Album"), None, Some("Pack")]));
    settle(&mut rt);
    settle(&mut rt);
    assert_eq!(rt.state.bar.entries().len(), 3, "each told, once");
    let told: Vec<_> = rt.state.bar.entries().iter().map(|e| (e.id, e.notice.clone())).collect();
    let mut lists = Vec::new();
    for (id, notice) in told {
        assert_eq!(notice.short, "Couldn't read a torrent");
        assert_eq!(notice.severity, crate::notice::Severity::Warning);
        assert_eq!(notice.lasts, crate::notice::Lasts::UntilDismissed);
        super::generated::show_notice(&mut rt, id);
        lists.push(super::generated::texts_under(&rt, &format!("notice/{id}")).join("\n"));
    }
    for (list, which) in lists.iter().zip(["\"Album\"", "a torrent", "\"Pack\""]) {
        let words = format!("Couldn't read {which}, so it's no longer in the list. Its files weren't touched.");
        assert!(list.contains(&words), "{list}");
    }

    let mut rt = app(MemoryService::new());
    settle(&mut rt);
    assert!(rt.state.bar.newest().is_none(), "a normal start tells nothing");
}

/// Files saved under names their drive has room for (#1157): told in a warning that stays until dismissed, once,
/// with whose they are and each one's path before and after in the list.
#[test]
fn files_saved_under_other_names_are_told_once_with_both_names() {
    let pair = |a: &str, b: &str| (std::path::PathBuf::from(a), std::path::PathBuf::from(b));
    let one = proto::SavedAs { torrent: "Song".into(), files: vec![pair("Songs?.mp3", "Songs_.mp3")], too_big: Vec::new() };
    let two = proto::SavedAs {
        torrent: "Album".into(),
        files: vec![pair("README", "README (2)"), pair("s/A", "s/A (2)")],
        too_big: vec!["Film.mkv".into()],
    };
    let mut rt = app(MemoryService::new().with_saved_as(one).with_saved_as(two));
    settle(&mut rt);
    settle(&mut rt);
    let told: Vec<_> = rt.state.bar.entries().iter().map(|e| (e.id, e.notice.clone())).collect();
    let mut seen = Vec::new();
    for (id, notice) in told {
        assert_eq!(notice.severity, crate::notice::Severity::Warning);
        assert_eq!(notice.lasts, crate::notice::Lasts::UntilDismissed);
        super::generated::show_notice(&mut rt, id);
        let list = super::generated::texts_under(&rt, &format!("notice/{id}")).join("\n");
        let has = |words: &[&str]| words.iter().all(|w| list.contains(w));
        seen.push((
            notice.short.to_string(),
            has(&["Song", "the name it has", "Songs?.mp3 → Songs_.mp3"]),
            has(&["Album", "README → README (2)", "s/A → s/A (2)", "Too big for this drive", "Film.mkv"]),
        ));
    }
    seen.sort();
    let want = [("1 file saved under another name".into(), true, false), ("2 files saved under other names".into(), false, true)];
    assert_eq!(seen, want, "each told, once");
}

const PART: &str = "/Users/me/Downloads/Pack/b.bin";

/// A Move of a selection (#270) tells how many moved in its few words and, in its list, each
/// torrent that didn't, by name, with why: one skipped because it can't move, one cancelled in its
/// clash dialog.
#[test]
fn a_moves_bar_line_holds_only_fixed_words_and_the_torrents_that_didnt_move_are_in_its_list() {
    let mut fetching = torrent(2, LONG);
    fetching.status = proto::Status::FetchingInfo;
    let service = MemoryService::new().with_torrents(vec![torrent(0, "A"), torrent(1, &format!("{LONG} II")), fetching]).holding("/Films");
    let mut rt = app(service);
    super::wait(&mut rt, 0.5);
    let from = rt.state.bar.entries().len();
    rt.update(|s, _| crate::model::moving::start(s, vec![0, 1, 2], proto::platform::test_path("/Films")));
    settle(&mut rt);
    super::moving::answer(&mut rt, proto::Clash::UseExisting);
    tap(&mut rt, "clash-cancel");
    super::wait(&mut rt, 1.0);
    only_fixed_words(&mut rt, from, &[LONG], "a Move of a selection that moved one of three");
    assert_eq!(super::notice(&rt), Some("Moved 1 of 3"));
    let id = rt.state.bar.entries().last().expect("told").id;
    let list = list_of(&mut rt, id);
    assert!(list.contains("Cancelled") && list.contains(&format!("{LONG} II")), "{list:?}");
}

/// A clash answered for what the dialog showed, which changed by that torrent's turn (#270's
/// review, 1): its Move is refused then, and the notice's list says so in fixed words, with the
/// path; the bar line counts only.
#[test]
fn a_move_whose_new_folder_changed_while_it_waited_is_listed_with_why() {
    let service = MemoryService::new().with_torrents(vec![torrent(0, "A"), torrent(1, LONG)]).holding("/Films").moves_take(2.0);
    let disk = service.disk();
    let mut rt = app(service);
    super::wait(&mut rt, 0.5);
    let from = rt.state.bar.entries().len();
    rt.update(|s, _| crate::model::moving::start(s, vec![0, 1], proto::platform::test_path("/Films")));
    settle(&mut rt);
    tap(&mut rt, "clash-apply-to-rest");
    super::moving::answer(&mut rt, proto::Clash::Replace);
    super::wait(&mut rt, 0.5);
    disk.change(crate::service::DiskChange::Rewritten(proto::platform::native("/Films")));
    super::wait(&mut rt, 3.0);
    only_fixed_words(&mut rt, from, &[LONG], "a Move of a selection one of which was refused at its turn");
    assert_eq!(super::notice(&rt), Some("Moved 1 of 2"));
    let id = rt.state.bar.entries().last().expect("told").id;
    let list = list_of(&mut rt, id);
    assert!(
        list.contains(LONG)
            && super::slashed(&list)
                .contains(&super::slashed(&format!("Its new folder changed while it waited\n{}", super::written("/Films/")))),
        "the path on its own line: {list:?}"
    );
}

/// The connection's state, while it's wrong, has a button in the list's area (#87): Show log, which
/// reveals the service's log in Finder, while the service is unavailable; Restart service, which has the
/// link end it, while it doesn't answer or another build's won't go; Try again, which asks the link to connect anew, once it
/// couldn't be ended; Restart while a newer build
/// replaced it; none while it's fine. The bar keeps its words, short and fixed, and no button.
#[test]
fn a_wrong_connection_offers_its_button_in_the_list() {
    use crate::platform::{Show, Shown};
    use crate::service::Connection;
    use client::connection::Lost;

    let service = MemoryService::new();
    let probe = service.probe();
    let mut rt = app(service);
    settle(&mut rt);
    assert_eq!(drawn_text(&rt, "connection").as_deref(), Some("Connected"));
    assert!(rt.find("show-log").is_none() && rt.find("restart").is_none(), "nothing to do while it's fine");

    rt.update(|s, _| s.connection = Connection::Lost { why: Lost::DidNotStart, retry_at: std::time::Instant::now() });
    settle(&mut rt);
    assert_eq!(drawn_text(&rt, "connection").as_deref(), Some("Disconnected"), "why is the hover's, not the line's");
    let shown = Shown::default();
    rt.state.desktop = Box::new(shown.clone());
    tap(&mut rt, "show-log");
    assert_eq!(shown.all(), vec![(proto::files::data_dir().join("service.log"), Show::Reveal)], "Show log reveals the service's log");

    let cant_end = match cfg!(target_os = "macos") {
        true => "Couldn't stop it. Restart your Mac, then press Try again",
        false => "Couldn't stop it. Restart your computer, then press Try again",
    };
    let silent = |cant_end| Connection::Silent { look_at: std::time::Instant::now(), cant_end };
    let stuck = |cant_end| Connection::Stuck { refused: None, cant_end };
    for (n, (said, before, after)) in [
        ("The Phantom service isn't answering", silent(None), silent(Some(client::connection::Cant::End))),
        ("An older Phantom service won't stop", stuck(None), stuck(Some(client::connection::Cant::End))),
    ]
    .into_iter()
    .enumerate()
    {
        rt.update(|s, _| s.connection = before);
        settle(&mut rt);
        assert_eq!(drawn_text(&rt, "connection").as_deref(), Some(said));
        let waiting = "Your torrents show here once the service answers";
        assert_eq!(super::generated::texts_under(&rt, "unavailable"), [said, waiting, "Restart service"]);
        assert!(rt.find("try-again").is_none() && rt.find("show-log").is_none(), "Restart service alone");
        tap(&mut rt, "restart-service");
        assert_eq!((probe.restarts(), probe.retries()), (n + 1, n), "{said}");

        rt.update(|s, _| s.connection = after);
        settle(&mut rt);
        assert_eq!(super::generated::texts_under(&rt, "unavailable"), [said, cant_end, "Try again"], "what to do is the person's");
        assert!(rt.find("restart-service").is_none(), "it was tried");
        tap(&mut rt, "try-again");
        assert_eq!((probe.restarts(), probe.retries()), (n + 1, n + 1), "{said}");
    }

    rt.update(|s, _| s.connection = Connection::Outdated);
    settle(&mut rt);
    assert_eq!(drawn_text(&rt, "connection").as_deref(), Some("Phantom was updated"));
    assert!(rt.find("restart").is_some() && rt.find("show-log").is_none(), "Restart, in the list");
    let relaunched = crate::platform::Relaunched::default();
    rt.state.relauncher = Box::new(relaunched.clone());
    tap(&mut rt, "restart");
    assert_eq!(relaunched.times(), 1, "Restart starts a relaunch, which waits for the app to quit");
    assert_eq!(rt.state.bar.entries().len(), 0, "and says nothing while it works");
}

/// A second Restart before the app has quit starts no second relaunch: two would open two instances.
#[test]
fn a_second_restart_before_the_app_quits_starts_no_second_relaunch() {
    let mut rt = app(MemoryService::new());
    let relaunched = crate::platform::Relaunched::default();
    rt.state.relauncher = Box::new(relaunched.clone());
    rt.update(|s, tx| {
        crate::platform::restart(s, tx);
        crate::platform::restart(s, tx);
    });
    assert_eq!(relaunched.times(), 1);
}

/// A relaunch that can't start leaves the app running and says so: Phantom's few words in the bar,
/// the system's reason in the list; and Restart can be tried again.
#[test]
fn a_restart_that_cannot_start_says_so_and_can_be_tried_again() {
    struct Fails;
    impl crate::platform::Relauncher for Fails {
        fn relaunch(&mut self) -> Result<(), String> {
            Err("no such file".into())
        }
    }
    let mut rt = app(MemoryService::new());
    rt.state.relauncher = Box::new(Fails);
    rt.update(crate::platform::restart);
    let notice = &rt.state.bar.entries()[0].notice;
    assert_eq!(notice.short, client::display::connection::cant_restart());
    assert_eq!(notice.severity, Severity::Error);
    let why = notice.more.as_ref().map(|m| m.plain()).unwrap_or_default();
    assert!(why.contains("No such file"), "{why:?}");
    let relaunched = crate::platform::Relaunched::default();
    rt.state.relauncher = Box::new(relaunched.clone());
    rt.update(crate::platform::restart);
    assert_eq!(relaunched.times(), 1, "a failed try doesn't lock Restart");
}

/// In a look that cuts what scrolls, nothing lies between the top row and the notice until some of it is scrolled away.
#[test]
fn the_top_row_has_no_hairline_in_a_look_that_cuts() {
    for (style, ruled) in [(&PHANTOM as &'static dyn AppStyle, true), (&THIEVES, false)] {
        let mut rt = app(MemoryService::new());
        super::progress::in_style(&mut rt, style);
        for i in 0..2 {
            rt.update(move |s, _| s.bar.tell(error_with_list(format!("Failed {i}"))));
        }
        settle(&mut rt);
        tap(&mut rt, "notice-text");
        settle(&mut rt);
        assert!(rt.find("notices-head").is_some(), "open");
        assert_eq!(rt.find("notices-head-rule").is_some(), ruled, "{}", style.id());
        let cut = rt.elements().into_iter().any(|e| e.key.as_deref() == Some("cut-top") && e.opacity > 0.0);
        assert!(!cut, "{}: nothing is scrolled away", style.id());
    }
}

/// × and Dismiss all (#87): where they sit, and that each dismisses what it says, the one
/// notice or all of them.
#[test]
fn the_cross_and_dismiss_all_dismiss_the_right_thing() {
    let mut rt = app(MemoryService::new());
    rt.set_viewport((960.0, 600.0), 2.0);
    settle(&mut rt);
    let rect = |rt: &Runtime<Phantom>, key: &str| super::generated::rect_of(rt, key).unwrap_or_else(|| panic!("no {key}"));
    // One notice: × beside its line; no top row.
    rt.update(|s, _| s.bar.tell(error_with_list("Failed 0".into())));
    settle(&mut rt);
    tap(&mut rt, "notice-text");
    assert!(rt.find("notices-head").is_none() && rt.find("notice-dismiss-all").is_none(), "no top row for one");
    let (panel, line, cross) = (rect(&rt, "notices-panel"), rect(&rt, "notice-line"), rect(&rt, "notice-dismiss"));
    assert!(inside(cross, panel) && cross[1] < line[1] + line[3], "× beside the line, in the panel");
    // Several: the pager and Dismiss all on top, a hairline, × on the notice's own line.
    for i in 1..4 {
        rt.update(move |s, _| s.bar.tell(error_with_list(format!("Failed {i}"))));
    }
    settle(&mut rt);
    let (head, all, cross, line) =
        (rect(&rt, "notices-head"), rect(&rt, "notice-dismiss-all"), rect(&rt, "notice-dismiss"), rect(&rt, "notice-line"));
    assert!(inside(all, head), "Dismiss all on the top row");
    assert!(cross[1] >= head[1] + head[3] - 0.5, "× below the top row, with the notice");
    assert!(cross[1] < line[1] + line[3], "on the notice's own line");
    let line_rule = rect(&rt, "notices-head-rule");
    assert!(line_rule[1] >= head[1] + head[3] - 2.0 && line_rule[1] <= cross[1], "a hairline between: {line_rule:?}");
    assert!(line_rule[2] > 100.0 && line_rule[3] <= 1.5, "across the panel");
    // × takes the shown one only; the others stay.
    let shown = rt.state.bar.shown().map(|(e, _, _)| e.notice.short.to_string()).expect("one is shown");
    tap(&mut rt, "notice-dismiss");
    settle(&mut rt);
    assert_eq!(rt.state.bar.entries().len(), 3, "× dismisses the shown notice alone");
    assert!(rt.state.bar.entries().iter().all(|e| e.notice.short != shown.as_str()), "the shown one went");
    // Dismiss all takes every one.
    tap(&mut rt, "notice-dismiss-all");
    settle(&mut rt);
    assert_eq!(rt.state.bar.entries().len(), 0, "Dismiss all clears them");
}

// ---- The notices review (#87): the rules each notice follows.

use crate::model::{AddFailure, FailedAdds};
use crate::platform::Shown as Disk;

/// Whether a text of a list says a path or a link inside its words.
fn has_path(text: &str) -> bool {
    text.contains('/') || text.contains("magnet:")
}

/// Rule 1 and 3: a path or a link has a line of its own, never inside a sentence; a reason is short
/// words under the name and says nothing the line says.
#[test]
fn a_path_is_a_line_of_its_own_and_a_reasons_words_hold_none() {
    use client::display::notice::Line;
    use proto::{CantUndo, Named, NotBack, UndoAction};
    let path = |p: &str| proto::platform::test_path(p);
    let sintel = Named { id: 2, name: "Sintel".into() };
    let not = |why| NotBack { torrent: sintel.clone(), action: UndoAction::Delete, why };
    let stayed = proto::Undone {
        undo: proto::Undoable { seq: 1, action: UndoAction::Delete, torrents: vec![sintel.clone()] },
        refused: Vec::new(),
        stayed: vec![
            proto::InTrash { path: path("/d/Sintel/a.mkv"), why: proto::Stayed::Taken },
            proto::InTrash { path: path("/d/Sintel/b.srt"), why: proto::Stayed::Failed { detail: "Operation not permitted".into() } },
        ],
    };
    let notices = [
        crate::model::not_back_notice(&not(CantUndo::PathTaken { path: path("/d/Sintel") })),
        crate::model::not_back_notice(&not(CantUndo::NotInTrash { path: path("/Users/me/.Trash/Sintel") })),
        crate::model::undo_notices(&Ok(stayed), &Default::default()).remove(0),
        Notice::records_set_aside(std::path::Path::new("/Users/me/Library/Application Support/Phantom/records.invalid.db")),
        Notice::error("Can't open the file")
            .with_listing(client::display::app::show_failed_listing(std::path::Path::new(PART), "it isn't on disk")),
        Notice::error("Couldn't rename the torrent").with_listing(crate::notice::Listing::of_entries([(
            "Album",
            &client::display::torrents::refused_why(&proto::TorrentRefusal::NameOfAnother {
                path: path("/d/Album 2"),
                other: "Beta".into(),
            }),
        )])),
    ];
    for notice in notices {
        let list = notice.more.as_ref().unwrap_or_else(|| panic!("{:?} has a list", notice.short));
        assert!(list.lines().any(|l| matches!(l, Line::Path(_))), "{:?} has a path line: {}", notice.short, list.plain());
        for line in list.lines().filter(|l| !matches!(l, Line::Path(_))) {
            assert!(!has_path(line.text()), "{:?}: a path inside {:?}", notice.short, line.text());
        }
        assert!(!has_path(notice.short.as_str()), "{:?}", notice.short);
    }
}

/// The notice of an undo that left files in the Trash is a warning and says so in its line (#1705),
/// over the list that names them.
#[test]
fn an_undo_that_left_files_in_the_trash_says_so_in_its_line() {
    let torrents = vec![proto::Named { id: 2, name: "Sintel".into() }];
    let taken = proto::InTrash { path: proto::platform::test_path("/d/Sintel/a.mkv"), why: proto::Stayed::Taken };
    let line = |action| {
        let undo = proto::Undoable { seq: 1, action, torrents: torrents.clone() };
        let undone = proto::Undone { undo, refused: Vec::new(), stayed: vec![taken.clone()] };
        let notice = crate::model::undo_notices(&Ok(undone), &Default::default()).remove(0);
        assert_eq!(notice.severity, crate::notice::Severity::Warning);
        notice.short.as_str().to_owned()
    };
    assert_eq!(line(proto::UndoAction::Delete), "Back in the list, but not all its files");
    assert_eq!(line(proto::UndoAction::TrashFiles { count: 1 }), concat!("A file couldn't come back from the ", client::trash!()));
    assert_eq!(line(proto::UndoAction::TrashFiles { count: 3 }), concat!("2 of 3 files are back from the ", client::trash!()));
}

/// Rule 1: a failed magnet add shows the link's `dn=` name if it has one, else the link, on a line of its own (cut in the middle when it's long, its whole on the hover).
#[test]
fn a_failed_magnet_add_shows_its_name_or_the_whole_link() {
    let hash = "00000000000000000000000000000000000000ff";
    let named = format!("magnet:?xt=urn:btih:{hash}&dn=Nobody");
    let bare =
        format!("magnet:?xt=urn:btih:{hash}&tr=udp%3A%2F%2Ftracker.example.org%3A6969%2Fannounce&tr=udp%3A%2F%2Fopen.example.net%3A1337");
    let failed = |what: &str| AddFailure { what: what.to_owned(), why: "No peers have this torrent".into(), request: None };
    let mut rt = app(MemoryService::new());
    rt.set_viewport((640.0, 400.0), 2.0);
    rt.update(|s, _| {
        s.bar.tell(FailedAdds { total: 1, failed: vec![failed(&named)] }.notice());
        s.bar.tell(FailedAdds { total: 1, failed: vec![failed(&bare)] }.notice());
    });
    settle(&mut rt);
    let (first, second) = (rt.state.bar.entries()[0].id, rt.state.bar.entries()[1].id);
    let list = list_of(&mut rt, first);
    assert_eq!(list.lines().collect::<Vec<_>>(), ["Couldn't add the torrent", "Nobody", "No peers have this torrent"], "{list}");
    super::generated::show_notice(&mut rt, second);
    for _ in 0..3 {
        settle(&mut rt);
    }
    let shown = super::generated::texts_under(&rt, &format!("notice/{second}"));
    let drawn = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("notice-path")).expect("the link's line");
    let text = drawn.text.clone().expect("its text");
    assert!(shown.contains(&text), "the link is a line of its own: {shown:?}");
    assert!(text.contains('…') && text.starts_with("magnet:?xt="), "too long for one line: cut in the middle: {text:?}");
    assert!(drawn.rect[2] <= 480.0, "within the popover: {:?}", drawn.rect);
    rt.pointer_move(drawn.rect[0] + drawn.rect[2] / 2.0, drawn.rect[1] + drawn.rect[3] / 2.0);
    super::wait(&mut rt, 1.0);
    assert_eq!(rt.help_tooltip().map(|(t, _)| t.to_owned()).as_deref(), Some(bare.as_str()), "the whole link on its hover");
}

/// Rule 2: a Remove lists the torrent and nothing of why its files stay; a Delete keeps its one note.
#[test]
fn a_remove_lists_no_note_and_a_delete_keeps_its_files_note() {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "Album"), torrent(1, "Film")]));
    for (command, step, expected) in [
        (OnTorrents::Remove, "Remove", format!("Removed\nAlbum\nUndo\n{}", shortcuts::shown("⌘Z"))),
        (OnTorrents::Delete, "Delete", format!("Deleted\nFilm\nIts files are in the {TRASH}\nUndo\n{}", shortcuts::shown("⌘Z"))),
    ] {
        tap(&mut rt, &format!("rows/{}", if step == "Remove" { 0 } else { 1 }));
        let from = rt.state.bar.entries().len();
        rt.key(shortcuts::keys(command)[0].event());
        for _ in 0..30 {
            settle(&mut rt);
        }
        let id = rt.state.bar.entries()[from].id;
        assert_eq!(list_of(&mut rt, id), expected, "{step}");
    }
}

/// Rule 4: a notice whose path is on disk offers Reveal in Finder (the torrent list kept aside,
/// what's in the way of a refused undo); one whose path isn't, doesn't. A failed Open of a
/// file that isn't there offers its folder.
#[test]
fn a_notice_whose_path_is_on_disk_offers_reveal() {
    use proto::{CantUndo, Named, NotBack, UndoAction};
    let stranded = proto::platform::native("/d/Big Buck Bunny");
    let tell = |rt: &mut Runtime<Phantom>| {
        let not = NotBack {
            torrent: Named { id: 2, name: "Sintel".into() },
            action: UndoAction::Delete,
            why: CantUndo::PathTaken { path: proto::platform::test_path("/d/Big Buck Bunny") },
        };
        rt.update(|s, _| {
            s.bar.tell(crate::model::not_back_notice(&not));
            s.bar.tell(Notice::records_set_aside(std::path::Path::new(KEPT)));
        });
        settle(rt);
        rt.state.bar.entries().iter().map(|e| e.id).collect::<Vec<_>>()
    };
    let mut rt = app(MemoryService::new());
    let ids = tell(&mut rt);
    for id in &ids {
        assert!(list_of(&mut rt, *id).ends_with(REVEAL), "Reveal in Finder while it's there");
    }
    // What the first reveals is what's in the way.
    let shown = Disk::default();
    rt.state.desktop = Box::new(shown.clone());
    super::generated::show_notice(&mut rt, ids[0]);
    tap(&mut rt, "notice-action");
    assert_eq!(shown.all(), vec![(stranded.clone(), crate::platform::Show::Reveal)]);
    // Gone from the disk: no button.
    let disk = Disk::default();
    for path in [stranded.as_path(), std::path::Path::new(KEPT)] {
        disk.lose(path);
    }
    rt.update(|s, _| s.desktop = Box::new(disk));
    settle(&mut rt);
    for id in &ids {
        assert!(!list_of(&mut rt, *id).contains(REVEAL), "no button for what isn't on disk");
    }
}

/// Rule 4: a failed Open of a file that isn't on disk offers its folder.
#[test]
fn a_failed_open_offers_the_files_folder_while_that_is_there() {
    struct NoFile(Disk);
    impl crate::platform::Desktop for NoFile {
        fn show(&mut self, p: &std::path::Path, how: crate::platform::Show) -> Result<(), crate::platform::ShowError> {
            match p == std::path::Path::new(PART) {
                true => Err(crate::platform::ShowError::NotOnDisk),
                false => self.0.show(p, how),
            }
        }
        fn exists(&self, p: &std::path::Path) -> bool {
            self.0.exists(p)
        }
    }
    let mut rt = app(MemoryService::new());
    let shown = Disk::default();
    rt.state.desktop = Box::new(NoFile(shown.clone()));
    rt.update(|s, _| crate::model::opening::show(s, std::path::Path::new(PART), crate::platform::Show::Open));
    settle(&mut rt);
    let id = rt.state.bar.entries()[0].id;
    assert_eq!(list_of(&mut rt, id).lines().collect::<Vec<_>>(), ["Can't open the file", PART, "It isn't on disk", "Show folder"]);
    super::generated::show_notice(&mut rt, id);
    tap(&mut rt, "notice-action");
    assert_eq!(
        shown.all(),
        vec![("/Users/me/Downloads/Pack".into(), crate::platform::Show::Reveal)],
        "the folder is revealed, never opened"
    );
}

/// Rule 5: a "Couldn't undo" is an error whatever it was of, in one wording.
#[test]
fn couldnt_undo_is_an_error_for_torrents_and_settings_alike() {
    use proto::{CantUndo, Named, NotBack, UndoAction};
    let outside =
        crate::model::undo_notices(&Err(client::Failure::Error(anyhow::anyhow!("connection reset by peer"))), &Default::default());
    let torrent = crate::model::not_back_notice(&NotBack {
        torrent: Named { id: 2, name: "Sintel".into() },
        action: UndoAction::Delete,
        why: CantUndo::NotKept,
    });
    let (_, list) = client::display::undo::cant_undo_line(
        &proto::Undoable { seq: 1, action: UndoAction::Remove, torrents: vec![Named { id: 2, name: "Sintel".into() }] },
        &CantUndo::NotInList,
    );
    let refused = crate::model::undo_notices(
        &Err(client::Failure::Refused(proto::Refusal::Undo {
            undo: proto::Undoable { seq: 1, action: UndoAction::Remove, torrents: vec![Named { id: 2, name: "Sintel".into() }] },
            why: CantUndo::NotInList,
        })),
        &Default::default(),
    );
    for notice in [&outside[0], &torrent, &refused[0]] {
        assert_eq!(notice.severity, Severity::Error, "{:?}", notice.short);
        assert!(notice.short.as_str().starts_with("Couldn't undo"), "{:?}", notice.short);
    }
    assert_eq!(outside[0].short, "Couldn't undo the change", "the setting's wording is the same one");
    assert!(list.plain().starts_with("Sintel"), "names in the list");
}

/// Rule 6: a Rename lists "old → new", its undo the same way round; a Move to Trash's undo lists the
/// files that came back.
#[test]
fn a_rename_and_its_undo_list_old_arrow_new() {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "Album")]));
    settle(&mut rt);
    rt.update(|s, _| crate::model::rename(s, 0, proto::FileName::new("Album 2").unwrap()));
    for _ in 0..30 {
        settle(&mut rt);
    }
    let renamed = rt.state.bar.entries().last().expect("told").id;
    assert_eq!(list_of(&mut rt, renamed), format!("Renamed\nAlbum → Album 2\nUndo\n{}", shortcuts::shown("⌘Z")));
    rt.update(|_, tx| tx.blur());
    rt.key(shortcuts::keys(InApp::Undo)[0].event());
    for _ in 0..30 {
        settle(&mut rt);
    }
    let back = rt.state.bar.entries().last().expect("told").id;
    assert_eq!(rt.state.bar.entries().last().map(|e| e.notice.short.as_str()), Some("Renamed back"));
    assert_eq!(list_of(&mut rt, back), "Renamed back\nAlbum 2 → Album");
}

/// Rule 7: a receipt of something that didn't happen wears a neutral ⓘ, not the green ✓.
#[test]
fn already_in_the_list_wears_a_neutral_mark_not_a_check() {
    use crate::ui::{Icon, Tone};
    let mark = crate::views::status_bar::mark_of;
    assert_eq!(mark(&Notice::new("Added the torrent").brief()), (Icon::Done, Tone::Good));
    let again = proto::NotBack {
        torrent: proto::Named { id: 2, name: "Sintel".into() },
        action: proto::UndoAction::Remove,
        why: proto::CantUndo::InList,
    };
    assert_eq!(mark(&crate::model::not_back_notice(&again)), (Icon::Info, Tone::Muted), "an undo that found it back");
    let added = proto::Added { id: 1, name: Some("Album".into()), already_existed: true };
    let mut rt = app(MemoryService::new());
    let mut told = None;
    rt.update(|s, tx| told = Some(crate::model::show_added(&mut s.table, &added, tx)));
    assert_eq!(mark(&told.expect("told")), (Icon::Info, Tone::Muted), "an add of one already there");
}

/// Rule 8: no name the user chose is in the bar's line: a theme's change undone says so in
/// fixed words, the theme is the list's.
#[test]
fn a_theme_undo_names_no_theme_in_the_bar() {
    let notice = Notice::new(client::display::settings::theme_undone()).brief().with_names("Delete Evening");
    assert_eq!(notice.short, "Theme change undone");
    assert!(!notice.short.as_str().contains("Evening"));
    assert_eq!(notice.more.as_ref().map(|m| m.plain()), Some("Delete Evening".to_owned()));
}

/// Rule 9: the connection's words are red while its dot is, as an error notice's line is; muted while
/// it's only working. "Phantom was updated" is a warning: the warning's dot, its words in the normal color.
#[test]
fn the_connections_words_are_red_when_its_dot_is() {
    use crate::service::Connection;
    use client::connection::Lost;
    let mut rt = app(MemoryService::new());
    settle(&mut rt);
    let words = |rt: &Runtime<Phantom>| drawn_color(rt, "connection").expect("the words");
    let connected = rt.state.connection.clone();
    let muted = {
        rt.update(|s, _| s.connection = Connection::Connecting);
        settle(&mut rt);
        words(&rt)
    };
    for (state, said) in [
        (Connection::Lost { why: Lost::DidNotStart, retry_at: std::time::Instant::now() }, "Disconnected"),
        (Connection::Stuck { refused: None, cant_end: None }, "An older Phantom service won't stop"),
        (Connection::Silent { look_at: std::time::Instant::now(), cant_end: None }, "The Phantom service isn't answering"),
    ] {
        rt.update(|s, _| s.connection = state);
        settle(&mut rt);
        assert_eq!(drawn_text(&rt, "connection").as_deref(), Some(said));
        assert_eq!(words(&rt), color(2), "{said} in the error color");
        assert_ne!(words(&rt), muted);
    }
    // The dot's pixels, to compare with "Peers can't connect"'s.
    let dot = |rt: &mut Runtime<Phantom>| {
        let [x, y, w, h] = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("status-dot")).expect("the dot").rect;
        let image = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
        let width = image.size().0 as usize;
        let px = |v: f32| (v * 2.0).round() as usize;
        (px(y)..px(y + h))
            .flat_map(|row| image.rgba()[(row * width + px(x)) * 4..(row * width + px(x + w)) * 4].to_vec())
            .collect::<Vec<u8>>()
    };
    let red = dot(&mut rt);
    rt.update(|s, _| {
        s.connection = connected;
        s.unreachable = Some(proto::HardToReach::NoRouter);
    });
    settle(&mut rt);
    assert_eq!(drawn_text(&rt, "reach").as_deref(), Some("Peers can't connect"));
    let warning = dot(&mut rt);
    assert_ne!(warning, red);
    rt.update(|s, _| {
        s.unreachable = None;
        s.connection = Connection::Outdated;
    });
    settle(&mut rt);
    assert_eq!(drawn_text(&rt, "connection").as_deref(), Some("Phantom was updated"));
    assert_eq!(words(&rt), normal(), "Phantom was updated in the normal color");
    assert_eq!(dot(&mut rt), warning, "its dot is the warning's");
}

/// The notices popover is modal for the list's keys (#789): while it's open a torrent's shortcut
/// (⌫ Remove) does nothing, whether a click opened it or not; once it's closed the list's keys
/// (Space: Pause) work again.
#[test]
fn a_list_shortcut_does_nothing_while_the_notices_popover_is_open() {
    let service = MemoryService::new().with_torrents(vec![torrent(0, "A"), torrent(1, "B")]);
    let probe = service.probe();
    let mut rt = app(service);
    settle(&mut rt);
    tap(&mut rt, "rows/0");
    rt.update(|s, _| s.bar.tell(Notice::error("Couldn't pause")));
    settle(&mut rt);
    let remove = shortcuts::keys(OnTorrents::Remove)[0].event();
    let space = KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() };

    // Opened by a click on the bar, the focus in it; then by the model, the focus left on the list.
    tap(&mut rt, "notice-text");
    assert!(rt.state.bar.is_open());
    rt.key(remove.clone());
    settle(&mut rt);
    assert!(probe.commands().is_empty(), "⌫ under the popover, the focus in it: {:?}", probe.commands());
    rt.update(|s, _| {
        s.bar.close();
    });
    tap(&mut rt, "rows/0");
    rt.update(|s, _| crate::overlay::press_notices(s));
    settle(&mut rt);
    assert!(rt.state.bar.is_open());
    rt.key(remove.clone());
    settle(&mut rt);
    assert!(rt.state.bar.is_open(), "still open");
    assert!(probe.commands().is_empty(), "nothing ran under the popover: {:?}", probe.commands());

    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert!(!rt.state.bar.is_open());
    tap(&mut rt, "rows/0");
    rt.key(space);
    settle(&mut rt);
    assert_eq!(probe.commands().len(), 1, "closed, Space pauses: {:?}", probe.commands());
}

/// Escape with the notices popover open closes it and does nothing else: the selection stays,
/// and only the next Escape clears it.
#[test]
fn escape_closes_the_notices_popover_first() {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "A")]));
    settle(&mut rt);
    tap(&mut rt, "rows/0");
    rt.update(|s, _| s.bar.tell(Notice::error("Couldn't pause")));
    settle(&mut rt);
    tap(&mut rt, "notice-text");
    assert!(rt.state.bar.is_open());
    let escape = KeyEvent { key: Key::Escape, mods: Mods::default() };
    rt.key(escape.clone());
    settle(&mut rt);
    assert!(!rt.state.bar.is_open(), "the popover closes");
    assert_eq!(rt.state.table.selected_len(), 1, "the selection stays");
    rt.key(escape);
    settle(&mut rt);
    assert_eq!(rt.state.table.selected_len(), 0, "the next Escape clears it");
}

/// A notice's title is Phantom's own few words and the torrent's name (#87): at the 640 pt minimum a
/// long name is cut in the middle with "…" so the line fits whole next to the mark, the pill and ›,
/// and the whole title is on the hover; a short one is shown whole. Two of one kind with different long
/// names stay apart by the name's two ends.
#[test]
fn a_notices_title_has_the_torrents_name_cut_in_the_middle_to_fit_the_bar() {
    use proto::Action;
    let words = [Action::Pause, Action::SetPriority, Action::TrashFiles, Action::Move, Action::PlaceFiles, Action::Rename, Action::Replace];
    let second = format!("{LONG} — the Director's Cut");
    for action in words {
        let mut rt = app(MemoryService::new());
        rt.set_viewport((640.0, 400.0), 2.0);
        let title = |name: &str| client::display::torrents::command_failed_of(action, name).to_string();
        let fixed = title("");
        assert!(fixed.chars().count() <= 35 + TRASH.len(), "Phantom's own words stay short: {fixed:?}");
        rt.update(|s, _| s.bar.tell(Notice::error(client::display::torrents::command_failed_of(action, "Sintel (4K)"))));
        settle(&mut rt);
        let drawn = |rt: &Runtime<Phantom>| rt.elements().into_iter().find(|e| e.key.as_deref() == Some("notice-text")).expect("the line");
        assert_eq!(drawn(&rt).text.as_deref(), Some(title("Sintel (4K)").as_str()), "a short name is whole");
        for name in [LONG, second.as_str()] {
            rt.update(|s, _| {
                s.bar.dismiss_all();
                s.bar.tell(Notice::error(client::display::torrents::command_failed_of(action, name)));
            });
            settle(&mut rt);
            let line = drawn(&rt);
            let text = line.text.clone().expect("its text");
            assert!(text.starts_with(&fixed[..fixed.find('“').unwrap()]), "{text:?}");
            assert!(text.contains('…') && text.ends_with('”'), "{action:?}: the name is cut in the middle: {text:?}");
            let (pill, open) = (in_notice(&rt, "after").expect("›").rect, line.rect);
            assert!(open[0] + open[2] <= pill[0] + 0.5, "{action:?}: the line {open:?} fits before › {pill:?}");
            rt.pointer_move(line.rect[0] + line.rect[2] / 2.0, line.rect[1] + line.rect[3] / 2.0);
            super::wait(&mut rt, 1.0);
            assert_eq!(rt.help_tooltip().map(|(t, _)| t.to_owned()), Some(title(name)), "{action:?}: the whole title on the hover");
        }
    }
}

/// The window in `style` at `size`, with `notices` told.
fn told(style: &'static dyn crate::style::AppStyle, size: (f32, f32), notices: &[Notice]) -> Runtime<Phantom> {
    let mut rt = app(MemoryService::new());
    super::progress::in_style(&mut rt, style);
    rt.set_viewport(size, 2.0);
    for n in notices {
        let n = n.clone();
        rt.update(move |s, _| s.bar.tell(n.clone()));
    }
    settle(&mut rt);
    settle(&mut rt);
    rt
}

fn rect(rt: &Runtime<Phantom>, key: &str) -> [f32; 4] {
    super::generated::rect_of(rt, key).unwrap_or_else(|| panic!("no {key}"))
}

/// A longer notice takes a shorter one's place, or the other way: the button is beside the new words from the first frame, and
/// never glides over them (#1864).
#[test]
fn a_notices_button_never_crosses_its_words() {
    for style in crate::style::styles().iter().chain(crate::style::begun()).copied() {
        let mut rt = told(style, (960.0, 540.0), &[Notice::warning("Moved".to_owned())]);
        for words in ["Back in the list, with its files, and a good deal more to say", "Moved"] {
            rt.update(move |s, _| {
                s.bar.dismiss_all();
                s.bar.tell(Notice::warning(words.to_owned()));
            });
            let at: Vec<f32> = (0..40)
                .map(|_| {
                    rt.frame(super::FRAME);
                    in_notice(&rt, "after").expect("›").rect[0]
                })
                .collect();
            let what = format!("{}, {words}", style.id());
            assert!(at.iter().all(|x| (x - at[39]).abs() < 0.5), "{what}: {at:?}");
            let text = rect(&rt, "notice-text");
            assert!(text[0] + text[2] <= at[39], "{what}: {text:?}, {}", at[39]);
        }
    }
}

/// What a screen reader meets of the bar's notice: the button that says `line`, and all in it that has a name or a value,
/// each with its role.
fn heard(rt: &mut Runtime<Phantom>, line: &str) -> Vec<String> {
    let tree = rt.accessibility_tree();
    let node = |id| &tree.nodes.iter().find(|(i, _)| *i == id).expect("a node").1;
    fn under<'a>(node: &impl Fn(rune::rune_a11y::NodeId) -> &'a rune::rune_a11y::Node, id: rune::rune_a11y::NodeId, out: &mut Vec<String>) {
        let n = node(id);
        if n.label().is_some() || n.value().is_some() {
            out.push(format!("{:?} {:?} {:?}", n.role(), n.label(), n.value()));
        }
        n.children().iter().for_each(|child| under(node, *child, out));
    }
    let said = |id| {
        let mut out = Vec::new();
        under(&node, id, &mut out);
        out
    };
    let button = tree.nodes.iter().filter(|(_, n)| format!("{:?}", n.role()) == "Button").map(|(id, _)| *id);
    let mut all: Vec<Vec<String>> = button.map(said).filter(|said| said.iter().any(|s| s.contains(line))).collect();
    assert_eq!(all.len(), 1, "one button says {line:?}: {all:?}");
    all.remove(0)
}

/// Whether the focus at `path` is on the bar's notice.
fn on_it(path: &str) -> bool {
    path.split('/').any(|key| key == "notice")
}

/// A look that draws its own notice (#1012) is heard, keyed and opened as Phantom's, its popover where Phantom's is.
#[test]
fn phantom_thieves_notice_is_heard_keyed_and_placed_as_phantoms() {
    let several: Vec<Notice> = (0..3).map(|i| Notice::warning(format!("Told {i}"))).collect();
    for notices in [&several[..1], &several[..], &[error_with_list("Failed".into())], &[Notice::new("Added")]] {
        let [phantom, thieves] = [&PHANTOM as &'static dyn crate::style::AppStyle, &THIEVES].map(|style| {
            let mut rt = told(style, (960.0, 600.0), notices);
            let closed = heard(&mut rt, notices.last().expect("told").short.as_str());
            for _ in 0..40 {
                if focused(&rt).is_some_and(|f| on_it(&f)) {
                    break;
                }
                rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
                settle(&mut rt);
            }
            let focus = focused(&rt);
            rt.key(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
            settle(&mut rt);
            settle(&mut rt);
            assert!(rt.state.bar.is_open(), "{}: Space opens it", style.id());
            // A look's popover grows open on its own clock.
            super::wait(&mut rt, 1.0);
            let (panel, notice) = (rect(&rt, "notices-panel"), rect(&rt, "notice"));
            let inset = notice[0] - panel[0];
            rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
            settle(&mut rt);
            assert_eq!(focused(&rt), focus, "{}: the focus is back on it", style.id());
            (closed, inset, focus.is_some_and(|f| on_it(&f)))
        });
        assert!(phantom.2, "Tab reaches it");
        assert!((phantom.1 - thieves.1).abs() < 0.1, "{notices:?}: {} and {} in from the popover", phantom.1, thieves.1);
        assert_eq!(phantom.0, thieves.0, "{notices:?}");
    }
}

/// Pointing at the notice's words lights its button, and a press on them presses it, in every look; the words stay as they were.
#[test]
fn the_notices_words_light_and_press_its_button() {
    for style in [crate::style::styles()[0], &THIEVES] {
        let mut rt = told(style, (960.0, 600.0), &[Notice::warning("Told 0"), Notice::warning("Told 1")]);
        let (words, button) = (rect(&rt, "notice-text"), in_notice(&rt, "label").expect("the count").rect);
        let shown = |rt: &mut Runtime<Phantom>, at: [f32; 4]| {
            let all = rt.capture_subtree_pixels("kit-root").expect("drawn on the CPU").rgba().to_vec();
            let [x, y, w, h] = at.map(|v| 2 * v as usize);
            (y..y + h).flat_map(|y| all[(y * 1920 + x) * 4..][..4 * w].to_vec()).collect::<Vec<u8>>()
        };
        let (x, y) = (words[0] + 5.0, words[1] + words[3] / 2.0);
        let (text, rest) = (shown(&mut rt, words), shown(&mut rt, button));
        rt.pointer_move(x, y);
        super::wait(&mut rt, 0.5);
        let hovered = shown(&mut rt, button);
        assert!(hovered != rest, "{}: hovered", style.id());
        rt.pointer_down(x, y);
        super::wait(&mut rt, 0.5);
        assert!(shown(&mut rt, button) != hovered, "{}: pressed", style.id());
        assert!(shown(&mut rt, words) == text, "{}: its words", style.id());
        rt.pointer_up(x, y);
        settle(&mut rt);
        assert!(rt.state.bar.is_open(), "{}: a click on the words opens it", style.id());
    }
}

/// Phantom's count is a pill, as high as it's round, in the tint of the worst notice, with › outside it; a lone notice's › has
/// none. Pointed at or held, on the words or on the button, the pill's tint gets stronger and › brighter, held a step further,
/// and nothing fills behind them. The words stay clear of the focus's ring round the button.
#[test]
fn phantoms_button_lights_its_pill_and_arrow_under_the_pointer() {
    let cases = [
        (Notice::new("Told"), 1, None),
        (Notice::new("Told"), 24, Some(0.12)),
        (Notice::warning("Told"), 24, Some(0.18)),
        (Notice::error("Told"), 24, Some(0.18)),
    ];
    for ((notice, count, tint), on_words) in cases.iter().flat_map(|case| [(case, true), (case, false)]) {
        let mut rt = told(&PHANTOM, (960.0, 600.0), &vec![notice.clone(); *count]);
        let part = |rt: &Runtime<Phantom>, key: &str| in_notice(rt, key);
        let (more, area) = (part(&rt, "after").expect("›").rect, part(&rt, "area").expect("the button's area").rect);
        let pill = part(&rt, "pill").map(|pill| pill.rect);
        if let Some(pill) = pill {
            assert!(pill[0] + pill[2] + 5.5 <= more[0], "{count}: › {more:?} is outside the pill {pill:?}");
        }
        let words = rect(&rt, "notice-text");
        // The ring is 2 wide, outside the area.
        assert!(words[0] + words[2] + 1.0 <= area[0] - 2.0, "{count}: the words {words:?} and {area:?}");
        let [x, y, w, h] = if on_words { [words[0], words[1], 10.0, words[3]] } else { area };
        let (x, y) = (x + w / 2.0, y + h / 2.0);
        // What the button's area shows: all of it but the pill and ›, and › alone.
        let shown = |rt: &mut Runtime<Phantom>| {
            let all = rt.capture_subtree_pixels("kit-root").expect("drawn on the CPU").rgba().to_vec();
            let within = |[x, y, w, h]: [f32; 4], px: f32, py: f32| px >= x && px < x + w && py >= y && py < y + h;
            let (mut around, mut arrow) = (Vec::new(), Vec::new());
            for row in (2.0 * area[1]) as usize..(2.0 * (area[1] + area[3])) as usize {
                for column in (2.0 * area[0]) as usize..(2.0 * (area[0] + area[2])) as usize {
                    let (px, py) = ((column as f32 + 0.5) / 2.0, (row as f32 + 0.5) / 2.0);
                    let pixel: [u8; 4] = all[(row * 1920 + column) * 4..][..4].try_into().expect("a pixel");
                    if within(more, px, py) {
                        arrow.push(pixel);
                    } else if !pill.is_some_and(|[x, y, w, h]| within([x - 0.5, y - 0.5, w + 1.0, h + 1.0], px, py)) {
                        around.push(pixel);
                    }
                }
            }
            (around, arrow)
        };
        // How far › stands out from what's behind it, at its strongest.
        let strength = |arrow: &[[u8; 4]], behind: [u8; 4]| {
            arrow.iter().map(|p| (0..3).map(|i| u32::from(p[i].abs_diff(behind[i]))).sum::<u32>()).max().expect("›")
        };
        let lit = |rt: &Runtime<Phantom>, step: f32| {
            let drawn = part(rt, "pill").map(|pill| (pill.rect[3], pill.radius, pill.fill.a));
            match (drawn, tint) {
                (None, None) => {}
                (Some((height, radius, a)), Some(tint)) => {
                    assert_eq!((height, radius), (16.0, 8.0));
                    assert!((a - tint - step).abs() < 0.005, "{count}, on the words {on_words}: {a} for {tint} + {step}");
                }
                _ => panic!("{count}: {drawn:?}"),
            }
            assert_eq!(part(rt, "area").expect("the area").fill.a, 0.0, "{count}: nothing fills");
        };
        lit(&rt, 0.0);
        let (around, rest) = shown(&mut rt);
        rt.pointer_move(x, y);
        super::wait(&mut rt, 0.5);
        lit(&rt, 0.08);
        let (still, hovered) = shown(&mut rt);
        assert!(still == around, "{count}, on the words {on_words}: nothing around them lights");
        let (dim, bright) = (strength(&rest, around[0]), strength(&hovered, around[0]));
        assert!(bright > dim, "{count}, on the words {on_words}: › {dim} then {bright}");
        rt.pointer_down(x, y);
        super::wait(&mut rt, 0.5);
        lit(&rt, 0.16);
        let (still, pressed) = shown(&mut rt);
        assert!(still == around && pressed == hovered, "{count}, on the words {on_words}: pressed, the pill alone goes further");
    }
}

/// In a small window the words give way, and Phantom Thieves' notice keeps the room its plate takes: the line is cut
/// once, to the room it's given, and isn't cut again to make the plate fit.
#[test]
fn phantom_thieves_notice_is_cut_once_in_a_small_window() {
    let long = Notice::error(client::display::torrents::command_failed_of(proto::Action::Move, LONG));
    let rt = told(&THIEVES, (640.0, 320.0), &vec![long; 24]);
    let (bar, notice) = (rect(&rt, "status"), rect(&rt, "notice"));
    let spare = bar[0] + bar[2] - (notice[0] + notice[2]);
    // Shrunk, it ends at the bar's end but for the gaps before the totals.
    assert!(spare > 2.0 * crate::style::Look::phantom(true).ui.spacing().s4 + 0.5, "the notice {notice:?} fills {bar:?}: it shrank");
}

/// Phantom Thieves' button at most brushes the line over the bar, which falls to the right, by a pixel of a sharp screen,
/// where the words end it at the window's side, however wide the count is and however the hover turns it.
#[test]
fn phantom_thieves_notice_at_most_brushes_the_line_over_the_bar() {
    let long = Notice::warning(client::display::torrents::command_failed_of(proto::Action::Move, &LONG.repeat(3)));
    for (width, count) in [(640.0, 1), (640.0, 24), (1400.0, 24)] {
        let mut window = Asleep::new(told(&THIEVES, (width, 320.0), &vec![long.clone(); count]), 3.0, |s| &s.screen.locals);
        let (panel, notice) = (rect(&window.rt, "status-panel"), rect(&window.rt, "notice"));
        assert!(notice[0] + notice[2] > 0.9 * width, "{notice:?} ends far to the right");
        let [x, y, w, h] = in_notice(&window.rt, "after").expect("›").rect;
        let (x, y) = (x + w / 2.0, y + h / 2.0);
        let bar = |window: &mut Asleep<Phantom>| window.rt.capture_subtree_pixels("status-bar").expect("drawn on the CPU").rgba().to_vec();
        let (rest, across) = (bar(&mut window), 2 * panel[2] as usize);
        // The line's last pixel in each column: the first light it has from the top, to its end.
        let light = |x: usize, y: usize| rest[(y * across + x) * 4..][..3].iter().all(|c| *c > 200);
        let under = |x: usize| (0..40).find(|&y| light(x, y) && !light(x, y + 1)).expect("the line");
        let under: Vec<_> = (0..across).map(under).collect();
        assert!(under[across - 1] > under[0] + 6, "it falls to the right");
        for turn in 0..6 {
            window.rt.pointer_move(x, y);
            window.handle();
            for _ in 0..4 {
                window.pass(0.12);
                let now = bar(&mut window);
                assert_eq!(now.len(), rest.len());
                let changed =
                    rest.chunks(4).zip(now.chunks(4)).enumerate().filter(|(_, (a, b))| a != b).map(|(i, _)| (i % across, i / across));
                let past: Vec<_> = changed.filter(|(x, y)| *y < under[*x]).collect();
                assert!(past.is_empty(), "{width} wide, {count} told, hover {turn}: drawn on the line, at {past:?}");
            }
            window.rt.pointer_leave();
            window.handle();
            window.pass(1.0);
        }
    }
}

/// Phantom Thieves' plate is drawn as its buttons are (#1012): it asks for no frame at rest, drifts while hovered and
/// stands then under Reduce Motion, and looks otherwise hovered, pressed and with the keyboard's focus.
#[test]
fn phantom_thieves_notice_is_drawn_as_a_button() {
    let rt = told(&THIEVES, (960.0, 600.0), &[Notice::warning("Told 0"), Notice::warning("Told 1")]);
    let mut window = Asleep::new(rt, 3.0, |s| &s.screen.locals);
    assert_eq!(window.pass(2.0), 0, "at rest");
    let rest = window.pixels();
    let (x, y) = window.middle("notice");
    window.rt.pointer_move(x, y);
    window.handle();
    assert!(window.pass(1.0) > 30, "hovered, its copies drift");
    let hovered = window.pixels();
    assert!(hovered != rest);
    window.rt.pointer_down(x, y);
    window.handle();
    window.pass(1.0);
    assert!(window.pixels() != hovered, "pressed");
    window.rt.pointer_move(x, y - 200.0);
    window.rt.pointer_up(x, y - 200.0);
    window.handle();
    window.pass(3.0);
    assert!(!window.rt.state.bar.is_open());

    window.rt.set_system_reduced_motion(true);
    window.rt.pointer_move(x, y);
    window.handle();
    window.pass(0.5);
    assert_eq!(window.pass(2.0), 0, "hovered, under Reduce Motion");
    assert!(window.pixels() != rest);

    let mut rt = told(&THIEVES, (960.0, 600.0), &[Notice::warning("Told 0"), Notice::warning("Told 1")]);
    let rest = rt.capture_subtree_pixels("kit-root").expect("drawn without a graphics chip").rgba().to_vec();
    for _ in 0..40 {
        if focused(&rt).is_some_and(|f| on_it(&f)) {
            break;
        }
        rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
        settle(&mut rt);
    }
    assert!(rt.capture_subtree_pixels("kit-root").expect("drawn").rgba() != rest, "the keyboard's focus shows");
}

/// Phantom Thieves' count stands on a plate in the worst notice's colors (#1012): black on yellow for a warning, red on
/// white for an error, black on white else.
#[test]
fn phantom_thieves_count_takes_the_worst_notices_colors() {
    let cases = [
        (Notice::new("Added"), "#0b0b0bff", false),
        (Notice::warning("Reset"), "#0b0b0bff", true),
        (Notice::error("Failed"), "#dc0011ff", false),
    ];
    for (notice, ink, yellow) in cases {
        let mut rt = told(&THIEVES, (960.0, 600.0), &[notice.clone(), notice.clone()]);
        let drawn = in_notice(&rt, "label").and_then(|e| e.text_color).map(|c| c.hex().to_lowercase());
        assert_eq!(drawn.as_deref(), Some(ink), "{notice:?}");
        let all = rt.capture_subtree_pixels("kit-root").expect("drawn without a graphics chip").rgba().to_vec();
        // The plate behind the count, without the words' sign.
        let [x, y, w, h] = in_notice(&rt, "label").expect("the count").rect.map(|v| 2 * v as usize);
        let plate: Vec<u8> = (y..y + h).flat_map(|y| all[(y * 1920 + x) * 4..][..4 * w].to_vec()).collect();
        let near = |p: &&[u8]| p[..3].iter().zip([0xff, 0xd4, 0x00]).all(|(a, b)| a.abs_diff(b) <= 6);
        assert_eq!(plate.chunks(4).filter(near).count() > 100, yellow, "{notice:?}");
    }
}
