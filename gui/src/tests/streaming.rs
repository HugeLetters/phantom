//! Open of a video that isn't whole streams it to the system's default app for it, if that's a player
//! that's IINA or declares `http` (#126); every other Open is of the file on disk, as ever.

use proto::{File, Priority, TorrentCommand};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::{MIB, app, finder, notice, settle, shift, shortcut, tap, torrent};
use crate::commands::OnTorrents;
use crate::model::Phantom;
use crate::platform::player::Kind;
use crate::platform::{Show, Shown};
use crate::service::{Connection, MemoryService};

const IINA: &str = "com.colliderli.iina";
const ALL: [&str; 6] = ["a.mkv", "b.MP4", "c.txt", "off.mkv", "whole.mkv", "none"];

/// A torrent of several files: two videos, a text, a video that's Off and one that's whole, and one of
/// no kind.
fn season() -> MemoryService {
    let file = |index: usize| File {
        original: None,
        index,
        path: ALL[index].into(),
        size_bytes: 100 * MIB,
        progress_bytes: Some(if ALL[index] == "whole.mkv" { 100 * MIB } else { 10 * MIB }),
        priority: if ALL[index] == "off.mkv" { Priority::Off } else { Priority::Normal },
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    };
    MemoryService::new().with_torrents(vec![torrent(1, "Season.mkv")]).with_files(1, (0..ALL.len()).map(file).collect()).stalled()
}

/// A torrent of one video.
fn film() -> MemoryService {
    MemoryService::new().with_torrents(vec![torrent(0, "Film.mkv")]).stalled()
}

/// The app, the system's default app for each file being `default`, with the season's first `n` files
/// selected.
fn with_files(service: MemoryService, default: &str, n: usize) -> (Runtime<Phantom>, Shown) {
    let mut rt = super::files::selected(service, 0, n);
    let shown = finder(&mut rt);
    shown.opens_with(default);
    (rt, shown)
}

fn the_url(id: u64, file: usize) -> String {
    format!("http://127.0.0.1:51414/{id}/{file}")
}

/// The names of the files opened from the disk.
fn opened(shown: &Shown) -> Vec<String> {
    let opens = shown.all().into_iter().filter(|(_, how)| *how == Show::Open);
    opens.map(|(path, _)| path.file_name().unwrap().to_string_lossy().into_owned()).collect()
}

fn played(shown: &Shown) -> Vec<(Kind, String)> {
    shown.played().into_iter().map(|(player, url)| (player.kind, url.as_str().to_owned())).collect()
}

#[test]
fn open_streams_the_videos_that_arent_whole_and_opens_the_rest_from_the_disk() {
    let (mut rt, shown) = with_files(season(), IINA, ALL.len());
    shortcut(&mut rt, OnTorrents::Open);
    // A URL's answer comes a frame after it's asked for, and the next is asked then.
    for _ in 0..ALL.len() {
        settle(&mut rt);
    }
    assert_eq!(played(&shown), [(Kind::Iina, the_url(1, 0)), (Kind::Iina, the_url(1, 1))]);
    let there = opened(&shown);
    assert!(!there.contains(&"a.mkv".into()) && !there.contains(&"b.MP4".into()), "streamed alone: {there:?}");
    assert!(["c.txt", "whole.mkv", "none"].iter().all(|f| there.contains(&(*f).into())), "from the disk: {there:?}");
    assert_eq!(notice(&rt), None);
}

/// Off isn't streamed: Open does what it does without a player.
#[test]
fn a_file_thats_off_opens_as_ever() {
    let open = |default| {
        let mut rt = super::files::selected(season(), 3, 1);
        let shown = finder(&mut rt);
        shown.opens_with(default);
        shortcut(&mut rt, OnTorrents::Open);
        (shown.all(), played(&shown))
    };
    assert_eq!(open(IINA), open(""));
    assert_eq!(open(IINA).1, []);
}

#[test]
fn only_iina_and_an_app_that_declares_http_is_given_a_url() {
    for (default, http, kind) in [
        (IINA, false, Some(Kind::Iina)),
        ("org.videolan.vlc", true, Some(Kind::Http)),
        ("io.mpv", true, Some(Kind::Http)),
        ("some.new.player", true, Some(Kind::Http)),
        ("com.apple.QuickTimePlayerX", false, None),
        ("com.firecore.infuse", false, None),
        ("", false, None),
    ] {
        let mut rt = super::files::selected(season(), 0, 1);
        let shown = finder(&mut rt);
        if http {
            shown.opens_with_http_app(default);
        } else {
            shown.opens_with(default);
        }
        shortcut(&mut rt, OnTorrents::Open);
        let expected: Vec<_> = kind.map(|kind| (kind, the_url(1, 0))).into_iter().collect();
        assert_eq!(played(&shown), expected, "{default}");
        assert_eq!(opened(&shown), if kind.is_some() { vec![] } else { vec!["a.mkv"] }, "{default}");
    }
}

/// Its row, with ⌘O, Return, a double-click and the menu.
#[test]
fn a_torrent_of_one_video_streams_it_by_every_route_and_a_paused_one_stays_paused() {
    for service in [film(), film().paused()] {
        let probe = service.probe();
        let mut rt = app(service);
        let shown = finder(&mut rt);
        shown.opens_with(IINA);
        tap(&mut rt, "rows/0");
        shortcut(&mut rt, OnTorrents::Open);
        rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        settle(&mut rt);
        let (x, y) = rt.find("rows/0/name").expect("its row");
        for _ in 0..2 {
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
        }
        settle(&mut rt);
        super::row_pick(&mut rt, 0, "Open");
        assert_eq!(played(&shown), vec![(Kind::Iina, the_url(0, 0)); 4]);
        assert_eq!(opened(&shown), Vec::<String>::new());
        assert_eq!(probe.commands(), [], "nothing's done to the torrent");
    }
}

/// A folder, even one named as a video.
#[test]
fn a_torrent_of_several_files_opens_its_folder() {
    let mut rt = app(season());
    let shown = finder(&mut rt);
    shown.opens_with(IINA);
    shown.folder("Season.mkv");
    tap(&mut rt, "rows/1");
    shortcut(&mut rt, OnTorrents::Open);
    assert_eq!((played(&shown), opened(&shown)), (vec![], vec!["Season.mkv".to_owned()]));
}

/// Whatever Open does then, it's the same with a player and without.
#[test]
fn a_torrent_being_checked_or_missing_files_opens_as_ever() {
    for check in [true, false] {
        let open = |default| {
            let mut rt = app(if check { film() } else { film().with_missing(0, &[0]) });
            let shown = finder(&mut rt);
            shown.opens_with(default);
            tap(&mut rt, "rows/0");
            if check {
                rt.update(|s, _| crate::model::command(&mut *s.service, &[0], TorrentCommand::Check));
            }
            shortcut(&mut rt, OnTorrents::Open);
            (shown.all(), played(&shown))
        };
        assert_eq!(open(IINA), open(""), "checked: {check}");
        assert_eq!(open(IINA).1, [], "checked: {check}");
    }
}

#[test]
fn a_url_that_cant_be_had_opens_the_file() {
    // The service refuses.
    let (mut rt, shown) = with_files(season().refusing_streams(), IINA, 1);
    shortcut(&mut rt, OnTorrents::Open);
    assert_eq!((played(&shown), opened(&shown)), (vec![], vec!["a.mkv".to_owned()]));
    assert_eq!(notice(&rt), None, "nothing's said of it");
    // There's none to ask: not asked.
    let (mut rt, shown) = with_files(season(), IINA, 1);
    rt.update(|s, _| s.connection = Connection::Outdated);
    crate::model::opening::open_file(&mut rt.state);
    assert_eq!(opened(&shown), ["a.mkv"], "at once");
}

/// Several torrents, one streamed and two whose locations are gone: what failed is one notice.
#[test]
fn what_failed_of_an_open_that_streams_some_is_one_notice() {
    let service = MemoryService::new().with_torrents((0..3).map(|i| torrent(i, &format!("{i}.mkv"))).collect()).stalled();
    let mut rt = app(service);
    let shown = finder(&mut rt);
    shown.opens_with(IINA);
    tap(&mut rt, "rows/0");
    rt.key(shift(Key::Down));
    rt.key(shift(Key::Down));
    settle(&mut rt);
    for t in &rt.state.torrents[1..] {
        shown.lose(t.location.as_deref().expect("a location"));
    }
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(played(&shown), [(Kind::Iina, the_url(0, 0))]);
    assert_eq!(notice(&rt), Some("Can't open 2 files"));
    assert_eq!(rt.state.bar.entries().len(), 1, "one notice");
}

/// More than ten ask first, as ever; then each is streamed.
#[test]
fn eleven_videos_ask_before_theyre_streamed() {
    let service = MemoryService::new().with_torrents((0..11).map(|i| torrent(i, &format!("{i}.mkv"))).collect()).stalled();
    let mut rt = app(service);
    let shown = finder(&mut rt);
    shown.opens_with(IINA);
    tap(&mut rt, "rows/0");
    rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Default::default() } });
    settle(&mut rt);
    shortcut(&mut rt, OnTorrents::Open);
    assert_eq!(super::open_many_asks(&rt).as_deref(), Some("Open 11 torrents?"));
    assert_eq!(played(&shown), []);
    tap(&mut rt, "open-many-open");
    for _ in 0..11 {
        settle(&mut rt);
    }
    assert_eq!(played(&shown).len(), 11);
}
