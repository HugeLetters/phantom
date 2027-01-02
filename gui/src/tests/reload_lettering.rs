//! Persona 3 Reload's letters that shutter (#12): when they do, that nothing is drawn or built for them in between, where they
//! stand still, and that they stay the text they are. The rule for the stripes is tested beside it (`style::reload::shutter`).

use super::asleep::Asleep;
use super::{app_in, settle, torrent, with_an_album};
use crate::model::Phantom;
use crate::service::{Connection, MemoryService};
use crate::style::reload::{BOTH, FULL_MOON, Reload, fonts};
use crate::style::theme::Appearance;
use crate::style::{Look, ThemeHalf};
use crate::ui::{Role, Tone};
use proto::{Status, TorrentInfo};

/// Seconds from one shutter of a text to its next, whatever text it is.
const ROUND: f64 = 5.0;
/// The most frames a shutter takes: its stripes' and its edge's, and one at each of its ends.
const FRAMES: usize = 92;

const NAME: &str = "Sintel (4K).mkv";

fn window(style: &'static Reload, torrents: usize) -> Asleep<Phantom> {
    let names = [NAME, "進撃の巨人 Сталкер"];
    let torrents = names[..torrents].iter().zip(0..).map(|(name, id)| torrent(id, name)).collect();
    shown(style, MemoryService::new().with_torrents(torrents), "0")
}

/// The window with the torrent `selected` in the pane, if it's there.
fn shown(style: &'static Reload, service: MemoryService, selected: &str) -> Asleep<Phantom> {
    let mut rt = app_in(service.paused(), true);
    rt.update(|s, _| {
        s.looks.borrow_mut().set(Appearance::Dark, ThemeHalf::defaults(style));
        if !s.torrents.is_empty() {
            s.table.select(selected);
        }
    });
    settle(&mut rt);
    Asleep::new(rt, 1.0, |s| &s.screen.locals)
}

/// What each text that shutters is told: where the stripes' front is, and past what edge it's all outlined.
fn told(window: &Asleep<Phantom>) -> Vec<[f32; 2]> {
    let shutters = window.rt.element_shaders().iter().filter(|s| s.param_count == 7);
    shutters.map(|s| [s.params[0][0], s.params[0][1]]).collect()
}

fn filled([front, _]: [f32; 2]) -> bool {
    front < -1e4
}

/// `window` goes on to `at`, on its own clock.
fn goes_to(window: &mut Asleep<Phantom>, at: f64) -> usize {
    window.pass(at - window.rt.clock())
}

/// The start of the next shutter of the name.
fn next(window: &Asleep<Phantom>) -> f64 {
    (window.rt.clock() / ROUND).ceil() * ROUND
}

#[test]
fn the_name_shutters_and_nothing_is_drawn_in_between() {
    for style in BOTH {
        let mut window = window(style, 1);
        assert_eq!(told(&window).len(), 1, "the name");
        let start = next(&window);
        goes_to(&mut window, start - 0.1);
        let built = window.rt.state.screen.locals.views();
        assert!(told(&window).into_iter().all(filled));
        goes_to(&mut window, start + 0.6);
        assert!(!told(&window).into_iter().any(filled));
        let frames = goes_to(&mut window, start + 2.1);
        assert!(frames <= FRAMES, "{frames}");
        assert!(told(&window).into_iter().all(filled));
        assert_eq!(goes_to(&mut window, start + ROUND - 0.1), 0, "asleep until its next");
        assert_eq!(window.rt.state.screen.locals.views(), built, "no view is built for it");
    }
}

#[test]
fn a_text_that_changes_midway_is_filled_and_waits_for_its_next() {
    for style in BOTH {
        let mut window = window(style, 2);
        let start = next(&window);
        goes_to(&mut window, start + 0.6);
        assert!(!told(&window).into_iter().all(filled));
        window.rt.update(|s, _| s.table.select("1"));
        window.handle();
        window.pass(0.05);
        assert!(told(&window).into_iter().all(filled), "another name, whole at once: {:?}", told(&window));
        goes_to(&mut window, start + ROUND + 0.6);
        assert!(!told(&window).into_iter().all(filled), "then in its own turn");
    }
}

#[test]
fn letters_are_still_under_reduce_motion_and_behind_another_app() {
    for style in BOTH {
        let mut window = window(style, 1);
        let start = next(&window);
        goes_to(&mut window, start + 0.6);
        window.rt.set_system_reduced_motion(true);
        window.handle();
        assert_eq!(told(&window), Vec::<[f32; 2]>::new(), "Reduce Motion");
        window.pass(1.0);
        assert_eq!(window.pass(60.0), 0);
        window.rt.set_system_reduced_motion(false);
        window.handle();
        window.rt.window_focus(false);
        window.handle();
        window.pass(1.0);
        assert_eq!((told(&window).len(), window.pass(60.0)), (0, 0), "behind another app");
    }
}

#[test]
fn under_a_dialog_the_page_is_still_and_the_dialogs_title_shutters() {
    for style in BOTH {
        let mut window = shown(style, with_an_album(), "1");
        // Over the name's own turn.
        let start = next(&window);
        goes_to(&mut window, start - 1.5);
        window.rt.update(|s, _| {
            s.pane.files.select("1");
            crate::model::placing::open_folders(s);
        });
        window.handle();
        window.pass(0.5);
        assert_eq!(told(&window).len(), 2, "the name and the dialog's title");
        let title = told(&window)[1];
        let mut shuttered = false;
        for _ in 0..240 {
            window.handle();
            let told = told(&window);
            assert!(filled(told[0]), "under the dialog: {told:?}");
            shuttered |= !filled(told[1]);
        }
        assert!(shuttered && filled(title), "its own title does, once it has been there");
    }
}

/// What the screen gave is what's heard, once, whatever is drawn.
#[test]
fn they_stay_the_text_they_are() {
    for style in BOTH {
        let mut window = window(style, 1);
        let start = next(&window);
        goes_to(&mut window, start + 0.6);
        let heard = format!("{:?}", window.rt.accessibility_tree());
        assert!(heard.contains(NAME));
        assert!(!heard.contains(&NAME.to_uppercase()), "capitals are only drawn");
    }
}

/// The biggest words shutter, whatever they say: also over a window that had the name over the details.
#[test]
fn a_windows_biggest_words_shutter_whatever_is_wrong() {
    for style in BOTH {
        for (torrents, lost) in [(0, false), (0, true), (1, true)] {
            let mut window = window(style, torrents);
            if lost {
                window.rt.update(|s, _| {
                    let (why, retry_at) = (client::connection::Lost::DidNotStart, std::time::Instant::now());
                    s.apply(crate::service::Live::Connection(Connection::Lost { why, retry_at }));
                });
                window.handle();
                // The pane has gone.
                window.pass(3.0);
            }
            assert_eq!(told(&window).len(), 1, "{torrents} torrents, lost: {lost}");
            let start = next(&window);
            goes_to(&mut window, start + 0.6);
            assert!(!filled(told(&window)[0]), "{torrents} torrents, lost: {lost}");
        }
    }
}

/// The app's own state is in capitals that stand still: as wide as it measures, and heard as it's given.
#[test]
fn the_apps_state_is_in_capitals_that_stand_still() {
    for style in BOTH {
        for (connection, said, tone) in [
            (None, "Connected", Tone::Normal),
            (Some(Connection::Stuck { refused: None, cant_end: false }), "An older Phantom service won't stop", Tone::Error),
        ] {
            let mut window = window(style, 0);
            if let Some(connection) = connection {
                window.rt.update(|s, _| s.connection = connection);
                window.handle();
                window.pass(1.0);
            }
            let words = Look::build(&ThemeHalf::defaults(style)).ui;
            let words = words.text(Role::State, said).tone(tone);
            let capitals = rune::text::measure(&said.to_uppercase(), &[], fonts::title(16.5, 0.0).tracking(0.22), None).0;
            assert!((words.width() - capitals).abs() < 0.5, "{style}: {said} measured {}, drawn {capitals}", words.width());
            let at = window.rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("connection")).expect("the state");
            let [x, _, w, _] = at.rect;
            assert!((w - capitals).abs() <= 1.0, "{style}: {said} is {} wide, not {capitals}", w);
            assert!(x + w <= 640.0, "{style}: {said} fits the narrowest window");
            // Only the dialog-sized title shutters here: the state stands still.
            assert_eq!(told(&window).len(), 1, "{style}: the empty list's words alone");
            let heard = format!("{:?}", window.rt.accessibility_tree());
            assert!(heard.contains(said) && !heard.contains(&said.to_uppercase()), "{style}");
        }
    }
}

/// "No files yet" shutters as the big words do, but never while the name over it does.
#[test]
fn the_words_under_the_name_shutter_between_its_turns() {
    for style in BOTH {
        let fetching = TorrentInfo { status: Status::FetchingInfo, content: None, ..torrent(0, NAME) };
        let mut window = shown(style, MemoryService::new().with_torrents(vec![fetching]), "0");
        assert_eq!(told(&window).len(), 2, "{style}: the name and the words under it");
        let start = next(&window);
        goes_to(&mut window, start - 0.1);
        let mut turns = [0, 0];
        let mut was = [true, true];
        // The clock stands where the last frame left it while the window sleeps, so each step is to a time.
        for tenth in 0..(20.0 * ROUND) as u32 - 1 {
            goes_to(&mut window, start + f64::from(tenth) / 10.0);
            let is: Vec<bool> = told(&window).into_iter().map(filled).collect();
            assert!(is[0] || is[1], "{style}: both at once at {}", window.rt.clock());
            for (turns, (was, &is)) in turns.iter_mut().zip(was.iter_mut().zip(&is)) {
                *turns += usize::from(*was && !is);
                *was = is;
            }
        }
        // The name is told first: it's built before what's under it.
        assert_eq!(turns, [2, 2], "{style}");
        assert!(format!("{:?}", window.rt.accessibility_tree()).contains("No files yet"), "{style}");
    }
}

/// A long name has its turn exactly as often as a short one, whatever its torrent does, and so have the big words of an empty window.
#[test]
fn every_text_shutters_as_often() {
    const LONG: &str = "Leningrad Cowboys Go America 1989 REMASTERED 1080p BluRay x265 10bit FLAC 2.0 Finnish English Subs";
    let of = |status, name| shown(&FULL_MOON, MemoryService::new().with_torrents(vec![TorrentInfo { status, ..torrent(0, name) }]), "0");
    let windows = [
        ("short", of(Status::Downloading, "Sintel")),
        ("long", of(Status::Downloading, LONG)),
        ("short, paused", of(Status::Paused, "Sintel")),
        ("long, paused", of(Status::Paused, LONG)),
        ("empty", shown(&FULL_MOON, MemoryService::new(), "0")),
    ];
    for (which, mut window) in windows {
        assert_eq!(told(&window).len(), 1, "{which}");
        let start = next(&window);
        goes_to(&mut window, start - 0.1);
        let (mut began, mut was) = (Vec::new(), true);
        for tenth in 0..(40.0 * ROUND) as u32 - 1 {
            goes_to(&mut window, start + f64::from(tenth) / 10.0);
            let is = filled(told(&window)[0]);
            if was && !is {
                began.push(tenth);
            }
            was = is;
        }
        assert_eq!(began.len(), 4, "{which}: {began:?}");
        assert!(began.windows(2).all(|b| b[1].abs_diff(b[0] + 50) <= 1), "{which}: {began:?}");
    }
}
