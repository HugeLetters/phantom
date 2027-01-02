//! What a tab shows as another is picked ([`crate::ui::Ui::tab_page`]), in every style: the details pane's and Settings'.

use rune::Runtime;

use super::progress::in_style;
use super::{app, settle, torrent};
use crate::model::Phantom;
use crate::model::settings::{SettingsWindow, Tab, show_tab};
use crate::service::MemoryService;

const TICK: f64 = 1.0 / 120.0;

fn pages<S: 'static>(rt: &Runtime<S>) -> Vec<(String, bool)> {
    let last = |p: &str| p.rsplit('/').next().unwrap_or_default().to_owned();
    rt.elements()
        .into_iter()
        .map(|e| (last(&e.path), e.exiting, e.opacity))
        .filter(|(k, _, o)| k.starts_with("tab-page-") && *o > 0.0)
        .map(|(k, e, _)| (k, e))
        .collect()
}

fn settings(style: &'static dyn crate::style::AppStyle) -> Runtime<SettingsWindow> {
    let mut rt =
        Runtime::new(SettingsWindow::detached(), crate::views::settings::view, (640.0, 460.0), rune::Env { system_dark: true, scale: 2.0 });
    rt.poll = Some(crate::settings_poll);
    (crate::scenes::SETTINGS.iter().find(|(n, _)| *n == "settings-appearance").expect("a scene").1)(&mut rt.state);
    for half in crate::style::theme::Appearance::BOTH {
        let settings = crate::style::setting::Values::defaults(style.settings());
        rt.state.looks.borrow_mut().set(half, crate::style::ThemeHalf { style, settings });
    }
    rt.window_focus(true);
    (0..10).for_each(|_| _ = rt.frame(0.1));
    rt
}

fn pick(rt: &mut Runtime<SettingsWindow>, tab: Tab) {
    rt.update(move |s, tx| {
        show_tab(s, tab);
        tx.animated();
    });
}

/// As another tab is picked, the last one's page is gone in the first frame, and all of the new one is where it ends up, its
/// cards whole; only how opaque what's on them is still changes, with no view built for it. A short window, scrolled down,
/// too. Motion reduced, it's whole at once.
#[test]
fn in_every_style_only_the_tab_picked_shows() {
    for style in crate::style::styles().iter().chain(crate::style::begun()).copied() {
        for (height, reduced) in [(460.0, false), (260.0, false), (460.0, true)] {
            let mut rt = settings(style);
            rt.set_viewport((640.0, height), 2.0);
            rt.set_system_reduced_motion(reduced);
            (0..4).for_each(|_| _ = rt.frame(0.5));
            rt.wheel(300.0, 200.0, -90.0);
            (0..4).for_each(|_| _ = rt.frame(0.5));
            for tab in [Tab::General, Tab::Network, Tab::Appearance, Tab::Network, Tab::General, Tab::Appearance] {
                pick(&mut rt, tab);
                rt.frame(TICK);
                let on = format!("{}, {height}, {reduced}: {tab:?}", style.id());
                assert_eq!(pages(&rt), [(format!("tab-page-{}", tab.label()), false)], "{on}");
                let at = |rt: &Runtime<SettingsWindow>| {
                    let all = rt.elements().into_iter().filter(|e| e.path.contains("/tab-page-"));
                    all.map(|e| (e.path, e.rect, e.opacity)).collect::<Vec<_>>()
                };
                let (first, built) = (at(&rt), rt.state.locals.views());
                let card = first.iter().find(|(path, ..)| path.ends_with("-card")).expect("a card");
                assert_eq!(card.2, 1.0, "{on}: the card is whole");
                (0..16).for_each(|_| _ = rt.frame(TICK));
                let (last, later) = (at(&rt), rt.state.locals.views());
                let places = |all: &[(String, [f32; 4], f32)]| all.iter().map(|e| (e.0.clone(), e.1)).collect::<Vec<_>>();
                assert_eq!(places(&first), places(&last), "{on}: nothing moves");
                assert_eq!(first == last, reduced, "{on}: it fades in");
                assert_eq!(later, built, "{on}: no view is built on the way");
            }
        }
    }
}
/// `PHANTOM_COUNT`: a style, `pane` or `settings`, and how many times the tab changes. Counted from outside, `perf stat`.
#[test]
#[ignore = "counted by hand"]
fn count() {
    let asked = std::env::var("PHANTOM_COUNT").expect("style view times");
    let [id, view, times] = asked.split(' ').collect::<Vec<_>>().try_into().expect("three words");
    let style = crate::style::styles().iter().chain(crate::style::begun()).copied().find(|s| s.id() == id).expect("a style");
    let times: usize = times.parse().expect("a number");
    let (mut views, mut at) = (0, 0);
    if view == "settings" {
        let mut rt = settings(style);
        let before = rt.state.locals.views();
        for k in 0..times {
            pick(&mut rt, [Tab::Network, Tab::Appearance][k % 2]);
            (0..24).for_each(|_| _ = rt.frame(1.0 / 60.0));
        }
        (views, at) = (rt.state.locals.views() - before, rt.state.locals.views());
    } else {
        let service = MemoryService::new().with_torrents((0..40).map(|i| torrent(i, &format!("Torrent {i}"))).collect()).paused();
        let mut rt: Runtime<Phantom> = app(service);
        in_style(&mut rt, style);
        rt.set_viewport((960.0, 600.0), 2.0);
        let (x, y) = rt.find("rows/1").expect("a row");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        (0..10).for_each(|_| settle(&mut rt));
        let before = rt.state.screen.locals.views();
        for k in 0..times {
            rt.update(move |s, tx| {
                s.prefs.set_tab(crate::model::layout::PaneTab::ALL[1 - k % 2]);
                tx.animated();
            });
            (0..24).for_each(|_| _ = rt.frame(1.0 / 60.0));
        }
        (views, at) = (rt.state.screen.locals.views() - before, rt.state.screen.locals.views());
    }
    println!("{asked}: {views} views ({at})");
}
