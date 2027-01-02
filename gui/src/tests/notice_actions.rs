//! The buttons of a failure's notice (#367): Try again and the Move to… and Check beside it. Per
//! button: it's shown while it applies, left out once it doesn't (torrent gone, command already
//! gone through), and it runs the ordinary command.

use proto::{Action, Status};
use rune::Runtime;

use super::generated::{show_notice, texts_under};
use super::{REVEAL, app, settle, tap, torrent, wait};
use crate::bar::machine::NoticeId;
use crate::model::{AddFailure, Asked, FailedAdds, Phantom, retry};
use crate::notice::Notice;
use crate::service::{AddRequest, DiskChange, MemoryService};

const MAGNET: &str = "magnet:?xt=urn:btih:00000000000000000000000000000000000000aa&dn=Big+Buck+Bunny";

/// The texts of notice `id`'s list, its buttons last.
fn list_of(rt: &mut Runtime<Phantom>, id: NoticeId) -> Vec<String> {
    show_notice(rt, id);
    let list = texts_under(rt, &format!("notice/{id}"));
    super::generated::close_popover(rt);
    list
}

fn newest(rt: &Runtime<Phantom>) -> NoticeId {
    rt.state.bar.entries().last().expect("a notice").id
}

/// Presses button `at` of notice `id`.
fn press(rt: &mut Runtime<Phantom>, id: NoticeId, at: usize) {
    show_notice(rt, id);
    tap(rt, &format!("notice-action/{at}"));
}

fn told(rt: &mut Runtime<Phantom>, notice: Notice) -> NoticeId {
    rt.update(|s, _| s.bar.tell(notice));
    settle(rt);
    newest(rt)
}

fn paused(id: u64, name: &str) -> proto::TorrentInfo {
    proto::TorrentInfo { status: Status::Paused, ..torrent(id, name) }
}

/// Row: Couldn't delete. Try again deletes what's left and tells its own failure; the notice it
/// was pressed on is gone, so it can't run twice.
#[test]
fn a_failed_delete_offers_try_again_which_deletes_again_once() {
    let service = MemoryService::new().with_torrents(vec![torrent(0, "A"), torrent(1, "B")]).trash_refusing("A");
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::remove_ids(s, vec![0], true));
    wait(&mut rt, 1.0);
    let first = newest(&rt);
    assert_eq!(super::notice(&rt), Some("Couldn't delete “A”"));
    assert_eq!(list_of(&mut rt, first).last().map(String::as_str), Some("Try again"));
    press(&mut rt, first, 0);
    wait(&mut rt, 1.0);
    let ids: Vec<_> = rt.state.bar.entries().iter().map(|e| e.id).collect();
    assert_eq!(ids.len(), 1, "the notice it was pressed on is gone; the retry's refusal is told once");
    assert_ne!(ids[0], first);
    assert_eq!(super::notice(&rt), Some("Couldn't delete “A”"), "the ordinary Delete refused it again");
}

/// Row: Couldn't delete, torrent gone: nothing to try again.
#[test]
fn try_again_is_not_offered_for_a_torrent_that_is_gone() {
    let service = MemoryService::new().with_torrents(vec![torrent(0, "A"), torrent(1, "B")]).trash_refusing("A");
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::remove_ids(s, vec![0], true));
    wait(&mut rt, 1.0);
    let id = newest(&rt);
    rt.update(|s, _| {
        crate::model::command(&mut *s.service, &[0], proto::TorrentCommand::Remove);
    });
    wait(&mut rt, 1.0);
    assert!(!list_of(&mut rt, id).contains(&"Try again".to_owned()), "its torrent was removed");
}

/// Row: Couldn't pause or resume. Try again acts on the ones still stopped; one that runs already
/// is left out, and with none left the button isn't there.
#[test]
fn try_again_for_a_resume_acts_on_the_failed_ones_that_still_apply() {
    let mut rt = app(MemoryService::new().with_torrents(vec![paused(0, "A"), paused(1, "B"), torrent(2, "C")]));
    wait(&mut rt, 0.5);
    let again = retry::command(&rt.state, &[0, 1, 2], Action::Resume);
    let id = told(&mut rt, Notice::error("Couldn't resume 3 of 3").with_actions(vec![again]));
    assert_eq!(list_of(&mut rt, id).last().map(String::as_str), Some("Try again"));
    press(&mut rt, id, 0);
    wait(&mut rt, 1.0);
    let status = |rt: &Runtime<Phantom>, id| rt.state.torrents.iter().find(|t| t.id == id).map(|t| t.status.clone());
    assert_ne!(status(&rt, 0), Some(Status::Paused));
    assert_ne!(status(&rt, 1), Some(Status::Paused));
    assert!(rt.state.bar.entries().iter().all(|e| e.id != id), "pressed, its notice goes");
    // Everything it was for runs now: another notice of the same failure has nothing to offer.
    let again = retry::command(&rt.state, &[0, 1], Action::Resume);
    let again = told(&mut rt, Notice::error("Couldn't resume 2 of 2").with_actions(vec![again]));
    assert!(!list_of(&mut rt, again).contains(&"Try again".to_owned()), "already resumed");
}

/// Row: Couldn't add. Try again sends the failed adds again, as the first time.
#[test]
fn try_again_for_a_failed_add_adds_it_again() {
    let mut rt = app(MemoryService::new());
    wait(&mut rt, 0.5);
    let request = AddRequest::link(MAGNET).expect("a link");
    let failed = AddFailure {
        what: "Big Buck Bunny".into(),
        why: "No peers have this torrent".into(),
        request: Some(Asked { request, to: None, by_field: false }),
    };
    let refused = AddFailure { what: "notes.txt".into(), why: "Not a torrent file".into(), request: None };
    let id = told(&mut rt, FailedAdds { total: 2, failed: vec![failed, refused] }.notice());
    assert_eq!(list_of(&mut rt, id).last().map(String::as_str), Some("Try again"));
    press(&mut rt, id, 0);
    wait(&mut rt, 2.0);
    assert_eq!(rt.state.torrents.len(), 1, "the link was added");
    assert!(rt.state.bar.entries().iter().all(|e| e.id != id));
}

/// Row: Couldn't add, nothing sent before: no button for what never reached the service.
#[test]
fn a_failed_add_that_was_never_sent_offers_nothing() {
    let mut rt = app(MemoryService::new());
    let refused = AddFailure { what: "notes.txt".into(), why: "Not a torrent file".into(), request: None };
    let id = told(&mut rt, FailedAdds { total: 1, failed: vec![refused] }.notice());
    assert!(!list_of(&mut rt, id).contains(&"Try again".to_owned()));
}

/// A Move of two torrents of which one was cancelled in its clash dialog: "Moved 1 of 2".
fn partial_move() -> (Runtime<Phantom>, NoticeId) {
    let service = MemoryService::new().with_torrents(vec![torrent(0, "A"), torrent(1, "B")]).holding("/Films");
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::moving::start(s, vec![0, 1], proto::platform::test_path("/Films")));
    settle(&mut rt);
    super::moving::answer(&mut rt, proto::Clash::UseExisting);
    tap(&mut rt, "clash-cancel");
    wait(&mut rt, 1.0);
    assert_eq!(super::notice(&rt), Some("Moved 1 of 2"));
    let id = newest(&rt);
    (rt, id)
}

/// Row: Couldn't move, or moved only some. Try again and Move to… are for the ones left; Try again
/// asks again, its clash dialog coming back.
#[test]
fn a_partial_move_offers_try_again_and_move_to_for_the_ones_left() {
    let (mut rt, id) = partial_move();
    let list = list_of(&mut rt, id);
    assert_eq!(&list[list.len() - 2..], ["Try again", "Move to…"], "{list:?}");
    press(&mut rt, id, 0);
    settle(&mut rt);
    assert!(rt.find("clash-use-existing").is_some(), "the same Move, its clash asked again");
    assert!(rt.state.bar.entries().iter().all(|e| e.id != id));
}

/// Row: Couldn't move, torrents gone from the list: nothing to move again.
#[test]
fn a_partial_move_offers_nothing_once_its_torrents_are_gone() {
    let (mut rt, id) = partial_move();
    rt.update(|s, _| {
        crate::model::command(&mut *s.service, &[0, 1], proto::TorrentCommand::Remove);
    });
    wait(&mut rt, 1.0);
    let list = list_of(&mut rt, id);
    assert!(!list.contains(&"Try again".to_owned()) && !list.contains(&"Move to…".to_owned()), "{list:?}");
}

/// Row: Can't open a file that isn't on disk. Check follows Show folder, and checks the torrent.
#[test]
fn a_failed_open_offers_check_which_checks_the_torrent() {
    use crate::commands::OnTorrents;
    let mut rt = app(super::with_an_album());
    let shown = super::finder(&mut rt);
    let location =
        rt.state.torrents.iter().find(|t| t.id == 1).and_then(crate::model::reveal_target).map(std::path::Path::to_owned).unwrap();
    tap(&mut rt, "rows/1");
    shown.lose(&location);
    rt.key(super::shortcuts::keys(OnTorrents::Open)[1].event());
    settle(&mut rt);
    let id = newest(&rt);
    let list = list_of(&mut rt, id);
    assert!(list.ends_with(&["Check".to_owned()]), "{list:?}");
    let status = |rt: &Runtime<Phantom>| rt.state.torrents.iter().find(|t| t.id == 1).map(|t| t.status.clone());
    let before = status(&rt);
    press(&mut rt, id, list_len_of_actions(&list) - 1);
    wait(&mut rt, 0.2);
    assert_ne!(status(&rt), before, "it was checked");
}

/// How many buttons a list ends with: those of the two this scene has.
fn list_len_of_actions(list: &[String]) -> usize {
    list.iter().rev().take_while(|t| ["Show folder", "Check"].contains(&t.as_str())).count()
}

/// The popover's width in points.
fn width(rt: &Runtime<Phantom>) -> f32 {
    super::generated::rect_of(rt, "notices-panel").expect("the panel")[2]
}

/// The width is the widest notice's need, the same on every page; the minimum fits the pager and
/// Dismiss all; a path counts for its real width, until it's cut at 480.
#[test]
fn the_popover_is_as_wide_as_the_widest_notice_needs_on_every_page() {
    let mut rt = app(MemoryService::new());
    told(&mut rt, Notice::new("Copied"));
    let last = newest(&rt);
    show_notice(&mut rt, last);
    let alone = width(&rt);
    assert_eq!(alone, 320.0, "a short notice: the minimum");
    // The notices are told while the popover is open; its width follows them.
    super::generated::close_popover(&mut rt);
    let short_path = "/Films/A.torrent";
    told(&mut rt, Notice::error("Couldn't add the torrent").with_listing(crate::notice::Listing::new(short_path, "")));
    let last = newest(&rt);
    show_notice(&mut rt, last);
    let with_path = width(&rt);
    assert!(with_path < 480.0, "a short path counts for its own width, not 480: {with_path}");
    let long = "/Volumes/An External Drive With a Long Name/Downloads/A Folder Deep Down/And Deeper/And Deeper Still/file.torrent";
    super::generated::close_popover(&mut rt);
    told(&mut rt, Notice::error("Couldn't add the torrent").with_listing(crate::notice::Listing::new(long, "")));
    let last = newest(&rt);
    show_notice(&mut rt, last);
    assert_eq!(width(&rt), 480.0, "a long path is cut at 480");
    // Stepping to the narrowest notice keeps it.
    tap(&mut rt, "notice-older");
    tap(&mut rt, "notice-older");
    assert_eq!(width(&rt), 480.0, "the same on every page");
}

/// A long path is cut in the middle with "…" on one line (its start and its file's name stay), and
/// the whole path is on its hover; a long reason wraps whole. Inside the popover, the popover inside
/// the window, at 960x600 and at the 640x320 minimum.
#[test]
fn a_long_path_is_cut_in_the_middle_with_its_hover_and_a_long_reason_wraps_whole() {
    let path = "/Volumes/An External Drive With a Long Name/Downloads/A Folder Deep Down/And Deeper/And Deeper Still/file.torrent";
    let line = "The folder it was going into was moved, renamed or deleted while it waited";
    for (w, h) in [(960.0, 600.0), (640.0, 320.0)] {
        let mut rt = app(MemoryService::new());
        rt.set_viewport((w, h), 2.0);
        let id = told(
            &mut rt,
            Notice::error("Couldn't add the torrent")
                .with_listing(client::display::app::show_failed_listing(std::path::Path::new(path), line)),
        );
        show_notice(&mut rt, id);
        for _ in 0..3 {
            settle(&mut rt);
        }
        let shown = super::generated::texts_under(&rt, "notices-panel");
        assert!(shown.iter().any(|t| t == line), "{w}x{h}: the reason whole in {shown:?}");
        let panel = super::generated::rect_of(&rt, "notices-panel").expect("the panel");
        assert!(panel[0] >= 0.0 && panel[1] >= 0.0 && panel[0] + panel[2] <= w && panel[1] + panel[3] <= h, "{w}x{h}: panel {panel:?}");
        assert!(panel[2] <= 0.7 * w + 0.5, "{w}x{h}: at most 70 % of the window: {panel:?}");
        let drawn = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("notice-path")).expect("the path");
        let text = drawn.text.clone().expect("its text");
        assert!(
            text.contains('…') && text.starts_with(&super::reads(path)[..8]) && text.ends_with("/file.torrent"),
            "{w}x{h}: cut in the middle: {text:?}"
        );
        assert!(drawn.rect[3] <= 24.0, "{w}x{h}: one line: {:?}", drawn.rect);
        assert!(drawn.help.as_deref().is_some_and(|whole| whole.starts_with("/Volumes/")), "{w}x{h}: whole on hover: {:?}", drawn.help);
        assert!(super::generated::rect_of(&rt, "notice-path-line").is_some(), "{w}x{h}: shown by paths::path");
        assert!(
            drawn.rect[0] >= panel[0] && drawn.rect[0] + drawn.rect[2] <= panel[0] + panel[2],
            "{w}x{h}: path {:?} in {panel:?}",
            drawn.rect
        );
        let title = super::generated::rect_of(&rt, "notice-line").expect("the line");
        assert!(title[0] + title[2] <= panel[0] + panel[2], "{w}x{h}: line {title:?} in {panel:?}");
        // The whole path is one hover away.
        rt.pointer_move(drawn.rect[0] + drawn.rect[2] / 2.0, drawn.rect[1] + drawn.rect[3] / 2.0);
        super::wait(&mut rt, 1.0);
        let tip = rt.help_tooltip().map(|(t, _)| t.to_owned());
        assert_eq!(tip.as_deref(), Some(path), "{w}x{h}: the hover has the whole path");
    }
}

/// Row: Couldn't rename, another torrent keeps its files at the name. Rename… selects the torrent
/// and opens its name field; Reveal in Finder shows what's in the way. (The person's files there
/// ask the clash dialog instead: `tests::renaming`.)
#[test]
fn a_rename_that_found_something_there_offers_rename_and_reveal() {
    let taken = proto::platform::native(crate::service::DOWNLOADS).join("a");
    let album = proto::File {
        original: None,
        index: 0,
        path: "a.mkv".into(),
        size_bytes: 1,
        progress_bytes: Some(0),
        priority: proto::Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    };
    let service = MemoryService::new().with_torrents(vec![torrent(0, "a"), torrent(1, "Album")]).with_files(1, vec![album]);
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::rename(s, 1, proto::FileName::new("a".to_owned()).unwrap()));
    wait(&mut rt, 1.0);
    let id = newest(&rt);
    assert_eq!(super::notice(&rt), Some("Couldn't rename “Album”"));
    let list = list_of(&mut rt, id);
    assert_eq!(&list[list.len() - 2..], ["Rename…", REVEAL], "{list:?}");
    // Reveal in Finder shows what is in the way.
    let shown = crate::platform::Shown::default();
    rt.state.desktop = Box::new(shown.clone());
    press(&mut rt, id, 1);
    assert_eq!(shown.all(), vec![(taken.clone(), crate::platform::Show::Reveal)]);
    // Rename… selects it and opens the field.
    press(&mut rt, id, 0);
    settle(&mut rt);
    assert_eq!(rt.state.rename.id, Some(1));
    assert_eq!(crate::model::selected_torrents(&rt.state.table), vec![1]);
    // The torrent is gone: no Rename…; what's in the way is still on disk.
    let gone = retry::rename(&rt.state, 7);
    let again = told(&mut rt, Notice::error("Couldn't rename the torrent").with_actions(vec![gone]));
    assert!(!list_of(&mut rt, again).contains(&"Rename…".to_owned()), "no torrent 7");
}

/// Row: Can't restart Phantom. Try again is the same restart.
#[test]
fn a_restart_that_could_not_start_offers_try_again_which_restarts() {
    struct Fails;
    impl crate::platform::Relauncher for Fails {
        fn relaunch(&mut self) -> Result<(), String> {
            Err("no such file".into())
        }
    }
    let mut rt = app(MemoryService::new());
    rt.state.relauncher = Box::new(Fails);
    rt.update(crate::platform::restart);
    settle(&mut rt);
    let id = newest(&rt);
    assert_eq!(list_of(&mut rt, id).last().map(String::as_str), Some("Try again"));
    let working = crate::platform::Relaunched::default();
    rt.state.relauncher = Box::new(working.clone());
    press(&mut rt, id, 0);
    assert_eq!(working.times(), 1, "restarted");
    assert!(rt.state.bar.entries().iter().all(|e| e.id != id));
}

/// Row: Couldn't move, its target gone from disk. Try again would go to a folder that isn't there,
/// so only Move to… is offered (a folder to pick instead), while the torrent can move.
#[test]
fn a_move_whose_target_vanished_still_offers_move_to_but_not_try_again() {
    let (mut rt, id) = partial_move();
    let disk = crate::platform::Shown::default();
    disk.lose(&proto::platform::native("/Films"));
    rt.state.desktop = Box::new(disk);
    settle(&mut rt);
    let list = list_of(&mut rt, id);
    assert!(list.last().map(String::as_str) == Some("Move to…") && !list.contains(&"Try again".to_owned()), "{list:?}");
}

/// An id given out again (the torrent list was set aside and begun anew) is another torrent: a
/// Delete's Try again neither shows for it nor, pressed as it changes, touches it.
#[test]
fn a_button_never_acts_on_another_torrent_with_its_id() {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "A"), torrent(1, "B")]).trash_refusing("A"));
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::remove_ids(s, vec![0], true));
    wait(&mut rt, 1.0);
    let id = newest(&rt);
    show_notice(&mut rt, id);
    let before = rt.state.bar.entries().last().unwrap().notice.actions[0].clone();
    // Another list, its torrent 0 another torrent.
    rt.update(|s, _| {
        let other = proto::TorrentInfo { info_hash: "another".into(), ..torrent(0, "A") };
        s.service = Box::new(MemoryService::new().with_torrents(vec![other, torrent(1, "B")]));
        s.latest = (0, 0);
    });
    wait(&mut rt, 0.5);
    assert_eq!(rt.state.torrents[0].info_hash, "another");
    assert!(!texts_under(&rt, &format!("notice/{id}")).contains(&"Try again".to_owned()), "not offered");
    rt.update(move |s, tx| (before.run)(s, tx, id));
    wait(&mut rt, 1.0);
    assert_eq!(rt.state.torrents.len(), 2, "nothing deleted");
}

/// Space pressed again on Try again, two failed Deletes told: it runs once, for its own torrent. The
/// next notice's button doesn't get the focus.
#[test]
fn space_again_on_try_again_runs_only_its_own() {
    for at_once in [false, true] {
        let service = MemoryService::new().with_torrents(vec![torrent(0, "A"), torrent(1, "B")]).trash_refusing("A").trash_refusing("B");
        let probe = service.probe();
        let mut rt = app(service);
        wait(&mut rt, 0.5);
        for id in [0, 1] {
            rt.update(|s, _| crate::model::remove_ids(s, vec![id], true));
            wait(&mut rt, 1.0);
        }
        let deletes = || probe.commands().iter().filter(|(_, c)| *c == proto::TorrentCommand::Delete).count();
        assert_eq!(deletes(), 2);
        let last = newest(&rt);
        show_notice(&mut rt, last);
        let on_button = |rt: &Runtime<Phantom>| rt.elements().iter().any(|e| e.focused && e.path.contains("notice-action"));
        let tab = || rune::KeyEvent { key: rune::Key::Tab, mods: Default::default() };
        for _ in 0..8 {
            if on_button(&rt) {
                break;
            }
            rt.key(tab());
            settle(&mut rt);
        }
        assert!(on_button(&rt), "reached by Tab");
        for _ in 0..3 {
            rt.key(rune::KeyEvent { key: rune::Key::Text(" ".into()), mods: Default::default() });
            if !at_once {
                settle(&mut rt);
            }
        }
        wait(&mut rt, 1.0);
        assert_eq!(deletes(), 3, "only the one it was on");
    }
}

/// The pager, at its longest, and Dismiss all fit the narrowest popover.
#[test]
fn the_pager_fits_the_narrowest_popover() {
    let mut rt = app(MemoryService::new());
    for _ in 0..crate::bar::machine::MAX_TOLD {
        rt.update(|s, _| s.bar.tell(Notice::error("Copied")));
    }
    settle(&mut rt);
    let last = newest(&rt);
    show_notice(&mut rt, last);
    assert_eq!(width(&rt), 320.0);
    let [older, all, panel] =
        ["notice-older", "notice-dismiss-all", "notices-panel"].map(|k| super::generated::rect_of(&rt, k).expect("drawn"));
    assert!(older[0] + older[2] <= all[0], "{older:?} {all:?}");
    assert!(all[0] + all[2] <= panel[0] + panel[2] - 8.0, "{all:?} {panel:?}");
}

/// Drawing never looks at the disk itself: a drive that doesn't answer would hang the window.
#[test]
fn drawing_a_notice_never_looks_at_the_disk() {
    struct Hangs;
    impl crate::platform::Desktop for Hangs {
        fn show(&mut self, _: &std::path::Path, _: crate::platform::Show) -> Result<(), crate::platform::ShowError> {
            unreachable!()
        }
        fn exists(&self, _: &std::path::Path) -> bool {
            panic!("looked")
        }
        fn seen(&self, _: &std::path::Path) -> bool {
            true
        }
    }
    let (mut rt, id) = partial_move();
    rt.state.desktop = Box::new(Hangs);
    let path = std::path::Path::new("/Volumes/Dead/a");
    told(&mut rt, Notice::error("Couldn't undo the change").with_actions(vec![crate::notice::NoticeAction::reveal(path)]));
    assert!(list_of(&mut rt, id).contains(&"Try again".to_owned()));
}

/// An add into a chosen folder is tried again into that folder, not the default one.
#[test]
fn try_again_for_an_add_keeps_the_folder_chosen_for_it() {
    let mut rt = app(MemoryService::new().with_default_destination(None).rejecting(MAGNET));
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::add(s, vec![AddRequest::link(MAGNET).expect("a link")], Vec::new()));
    wait(&mut rt, 2.0);
    rt.resolve_file_dialog(Some("/Films".into())).expect("no default folder: asked for one");
    wait(&mut rt, 2.0);
    let id = newest(&rt);
    rt.update(|s, _| s.service = Box::new(MemoryService::new().with_default_destination(None)));
    press(&mut rt, id, 0);
    wait(&mut rt, 2.0);
    assert!(rt.file_dialog().is_none(), "not asked again");
    rt.update(|s, _| s.latest = (0, 0));
    wait(&mut rt, 2.0);
    assert_eq!(rt.state.bar.entries().last().map(|e| e.notice.severity), Some(crate::notice::Severity::Info), "added");
}

/// The field's add tried again empties the field, which still held its link.
#[test]
fn try_again_for_the_fields_add_empties_the_field() {
    let mut rt = app(MemoryService::new());
    wait(&mut rt, 0.5);
    rt.update(|s, _| s.magnet = rune::TextEdit::new(MAGNET));
    let request = Some(Asked { request: AddRequest::link(MAGNET).expect("a link"), to: None, by_field: true });
    let failed = AddFailure { what: "Big Buck Bunny".into(), why: "No peers have this torrent".into(), request };
    let id = told(&mut rt, FailedAdds { total: 1, failed: vec![failed] }.notice());
    press(&mut rt, id, 0);
    wait(&mut rt, 2.0);
    assert_eq!(rt.state.magnet.text, "");
}

/// A double-click on Try again, both presses before the next frame, runs it once.
#[test]
fn a_double_click_on_try_again_runs_it_once() {
    let service = MemoryService::new().with_torrents(vec![torrent(0, "A")]).trash_refusing("A");
    let probe = service.probe();
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::remove_ids(s, vec![0], true));
    wait(&mut rt, 1.0);
    let id = newest(&rt);
    show_notice(&mut rt, id);
    let (x, y) = rt.find("notice-action/0").expect("the button");
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }
    wait(&mut rt, 1.0);
    assert_eq!(probe.commands().len(), 2, "the Delete, and its one Try again");
}

// Move to… and Rename… keep their notice until the Move or the Rename is sent.

fn notice_is_there(rt: &Runtime<Phantom>, id: NoticeId) -> bool {
    rt.state.bar.entries().iter().any(|e| e.id == id)
}

fn pick(rt: &mut Runtime<Phantom>, folder: Option<&str>) {
    rt.resolve_file_dialog(folder.map(proto::platform::native)).unwrap();
    settle(rt);
}

/// Move to… is the second button of a partial Move's notice.
const MOVE_TO: usize = 1;

#[test]
fn move_to_keeps_its_notice_when_the_folder_picker_is_cancelled() {
    let (mut rt, id) = partial_move();
    press(&mut rt, id, MOVE_TO);
    settle(&mut rt);
    assert!(rt.file_dialog().is_some(), "the picker is open");
    assert!(notice_is_there(&rt, id), "kept while the folder is asked for");
    pick(&mut rt, None);
    assert!(notice_is_there(&rt, id));
    assert_eq!(list_of(&mut rt, id).last().map(String::as_str), Some("Move to…"));
    // And again: it asks again.
    press(&mut rt, id, MOVE_TO);
    settle(&mut rt);
    assert!(rt.file_dialog().is_some());
}

#[test]
fn move_to_keeps_its_notice_when_its_clash_is_cancelled_and_drops_it_once_sent() {
    let (mut rt, id) = partial_move();
    press(&mut rt, id, MOVE_TO);
    settle(&mut rt);
    pick(&mut rt, Some("/Films"));
    tap(&mut rt, "clash-cancel");
    wait(&mut rt, 1.0);
    assert!(notice_is_there(&rt, id), "nothing was sent");
    press(&mut rt, id, MOVE_TO);
    settle(&mut rt);
    pick(&mut rt, Some("/Films"));
    super::moving::answer(&mut rt, proto::Clash::UseExisting);
    wait(&mut rt, 1.0);
    assert!(!notice_is_there(&rt, id), "one was sent: the notice goes");
}

#[test]
fn move_to_pressed_twice_opens_one_picker_and_only_its_notice_goes() {
    let (mut rt, id) = partial_move();
    let other = told(&mut rt, Notice::error("Couldn't pause").with_actions(vec![]));
    let _ = other;
    press(&mut rt, id, MOVE_TO);
    press(&mut rt, id, MOVE_TO);
    settle(&mut rt);
    pick(&mut rt, Some("/Elsewhere"));
    assert!(rt.file_dialog().is_none(), "one picker only");
    wait(&mut rt, 1.0);
    assert!(!notice_is_there(&rt, id));
    assert!(notice_is_there(&rt, other), "another notice stays");
}

#[test]
fn move_to_whose_notice_was_dismissed_meanwhile_still_moves() {
    let (mut rt, id) = partial_move();
    press(&mut rt, id, MOVE_TO);
    settle(&mut rt);
    rt.update(|s, _| s.bar.dismiss(id));
    settle(&mut rt);
    pick(&mut rt, Some("/Elsewhere"));
    wait(&mut rt, 1.0);
    assert!(!notice_is_there(&rt, id));
}

/// A Rename to the name another torrent keeps its files at: refused, told in a notice.
fn a_rename_clash() -> (Runtime<Phantom>, NoticeId) {
    let service = MemoryService::new().with_torrents(vec![torrent(0, "a"), torrent(1, "Album")]);
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::rename(s, 1, proto::FileName::new("a".to_owned()).unwrap()));
    wait(&mut rt, 1.0);
    let id = newest(&rt);
    (rt, id)
}

fn escape(rt: &mut Runtime<Phantom>) {
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: Default::default() });
    settle(rt);
}

#[test]
fn rename_keeps_its_notice_until_the_rename_is_sent() {
    let (mut rt, id) = a_rename_clash();
    press(&mut rt, id, 0);
    settle(&mut rt);
    assert_eq!(rt.state.rename.id, Some(1));
    assert!(!rt.state.bar.is_open(), "the popover closes");
    assert!(notice_is_there(&rt, id), "kept while the field is open");
    // Cancelled.
    escape(&mut rt);
    assert!(notice_is_there(&rt, id));
    assert_eq!(list_of(&mut rt, id).first().map(String::as_str), Some("Couldn't rename “Album”"));
    // Left with the same name: not sent.
    press(&mut rt, id, 0);
    settle(&mut rt);
    rt.key(rune::KeyEvent { key: rune::Key::Enter, mods: Default::default() });
    settle(&mut rt);
    assert!(rt.state.rename.id.is_none() && notice_is_there(&rt, id), "same name: nothing sent, notice kept");
    // A new name: sent, the notice goes.
    press(&mut rt, id, 0);
    settle(&mut rt);
    rt.update(|s, _| s.rename.field.text = "Fresh".into());
    rt.key(rune::KeyEvent { key: rune::Key::Enter, mods: Default::default() });
    wait(&mut rt, 1.0);
    assert!(!notice_is_there(&rt, id));
}

/// Every line Phantom writes for the status bar, each worst case: counts of three digits, the longest
/// setting and style names.
fn every_notice_line() -> Vec<String> {
    use client::display as d;
    let mut lines: Vec<String> = Vec::new();
    let actions = [
        Action::Pause,
        Action::Resume,
        Action::Check,
        Action::CancelCheck,
        Action::SetPriority,
        Action::TrashFiles,
        Action::Remove,
        Action::Delete,
        Action::Move,
        Action::Rename,
        Action::CancelMove,
        Action::Open,
        Action::Reveal,
    ];
    lines.extend(actions.into_iter().flat_map(|a| [d::commands_failed(a, 1, 1), d::commands_failed(a, 999, 999)]));
    lines.extend([
        d::torrents::adds_failed(1, 1),
        d::torrents::adds_failed(999, 999),
        d::moving::moved_of(999, 999),
        d::app::copied_magnets(1),
        d::app::copied_magnets(999),
    ]);
    let paths = |n: usize| (0..n).map(|i| (std::path::PathBuf::from(i.to_string()), std::path::PathBuf::new())).collect::<Vec<_>>();
    for (named, big) in [(1, 0), (999, 0), (0, 1), (0, 999)] {
        let saved = proto::SavedAs { torrent: String::new(), files: paths(named), too_big: paths(big).into_iter().map(|p| p.0).collect() };
        lines.push(d::torrents::saved_as(&saved));
    }
    lines.extend([d::undo::several_undone(999), d::partly_undone(999, 999), d::undo::already_in_list().into()]);
    for added in [false, true] {
        let added = proto::Added { id: 0, name: None, already_existed: added };
        lines.push(d::torrents::added_line(&added).into());
    }
    let named = |n: u64| (0..n).map(|id| proto::Named { id, name: String::new() }).collect::<Vec<_>>();
    for action in [
        proto::UndoAction::Remove,
        proto::UndoAction::Delete,
        proto::UndoAction::TrashFiles { count: 1 },
        proto::UndoAction::TrashFiles { count: 999 },
        proto::UndoAction::Rename,
    ] {
        for torrents in [1u64, 999] {
            lines.push(d::undo::happened(action, torrents as usize));
            let undo = proto::Undoable { seq: 1, action, torrents: named(torrents) };
            let taken = proto::InTrash { path: proto::platform::test_path("/d/a"), why: proto::Stayed::Taken };
            // None stayed, one did, and every one did (#1705).
            for stayed in [0, 1, 999] {
                lines.push(d::undo::undone_line(&undo, &vec![taken.clone(); stayed]));
            }
            let why = proto::CantUndo::Failed { detail: "x".into() };
            lines.push(d::undo::cant_undo_line(&undo, &why).0);
        }
    }
    lines.extend([
        d::app::cant_show(Action::Open).into(),
        d::app::cant_show(Action::Reveal).into(),
        d::app::cant_start_finder().into(),
        d::settings::settings_reset_line().into(),
        d::settings::theme_undone().into(),
        d::settings::setting_not_changed().into(),
        d::settings::cant_ask_for_file().into(),
        d::settings::cant_read_gui_json().into(),
        d::settings::records_set_aside().into(),
        d::settings::records_unreadable().into(),
        d::undo::undo_failed().into(),
        d::connection::cant_restart().into(),
    ]);
    let keys = ["listen_port", "default_destination", "upnp", "keep_awake", "download_limit", "upload_limit", "seed_ratio", "seed_time"];
    let mut shorts: Vec<String> =
        keys.into_iter().chain(["app_icon", "app_icon_settings"]).map(|k| d::settings::setting_short(k).to_owned()).collect();
    shorts.extend(
        crate::style::phantom::colors::settings()
            .flat_map(|s| [s.label.to_owned(), format!("{} (Light)", s.label), format!("{} (Dark)", s.label)]),
    );
    shorts.push("Edit of the current theme".into());
    for short in shorts {
        lines.push(d::settings::setting_undone_short(&short));
        lines.push(d::settings::setting_undone_short(&d::settings::of_a_saved_theme(&short)));
    }
    lines
}

/// A notice's line is short and known in advance: every one fits whole in the status bar at the
/// 640 pt minimum width, with the pill, beside the connection (or "Peers can't connect") and the totals
/// (a worst case of them), and no text in the bar is cut. The bar has no Undo (#1244): the longest line is
/// a receipt, and the test fails if one is ever cut.
#[test]
fn every_notice_line_fits_whole_in_the_status_bar_at_the_minimum_width() {
    for service in [MemoryService::new(), MemoryService::new().hard_to_reach(proto::HardToReach::NoRouter)] {
        every_notice_line_fits_whole(service);
    }
}

fn every_notice_line_fits_whole(service: MemoryService) {
    let mut rt = app(service.with_torrents((0..99).map(|i| torrent(i, "a")).collect()));
    rt.set_viewport((640.0, 320.0), 2.0);
    rt.update(|s, _| {
        for t in &mut s.torrents {
            t.download_bytes_per_sec = 10 << 20;
            t.upload_bytes_per_sec = 10 << 20;
        }
    });
    wait(&mut rt, 0.5);
    rt.update(|s, _| {
        for t in &mut s.torrents {
            t.download_bytes_per_sec = 10 << 20;
            t.upload_bytes_per_sec = 10 << 20;
        }
        s.bar.tell(Notice::warning("Another"));
    });
    let hard = rt.state.hard_to_reach().is_some();
    // Whatever fits for the widest fits for the rest, so only the widest are drawn.
    let ui = crate::style::Look::phantom(true).ui;
    let mut lines = every_notice_line();
    let width = |line: &str| ui.text(crate::ui::Role::Detail, line).width();
    lines.sort_by(|a, b| width(b).total_cmp(&width(a)));
    lines.dedup();
    lines.truncate(6);
    assert!(lines.iter().any(|l| l.contains("undone") || l.contains(" back")), "the longest are receipts: {lines:?}");
    for line in lines {
        rt.update(|s, _| s.bar.tell(Notice::error(line.clone())));
        for _ in 0..3 {
            settle(&mut rt);
        }
        let bar =
            [texts_under(&rt, "notice"), texts_under(&rt, "totals"), texts_under(&rt, "connection"), texts_under(&rt, "reach")].concat();
        assert!(bar.contains(&line), "{line:?} whole in {bar:?}");
        assert_eq!(bar.iter().any(|t| t == client::display::reach::hard_to_reach()), hard, "the warning too: {bar:?}");
        assert!(bar.iter().all(|t| !t.contains('…')), "{line:?}: no ellipsis: {bar:?}");
        let (text, totals) = (super::generated::rect_of(&rt, "notice-text").unwrap(), super::generated::rect_of(&rt, "totals").unwrap());
        assert!(text[0] + text[2] <= totals[0], "{line:?}: {text:?} runs into the totals {totals:?}");
        let need = width(&line);
        assert!(text[2] + 0.5 >= need, "{line:?} needs {need} pt, the bar gives it {}", text[2]);
        let notice = super::generated::rect_of(&rt, "notice").unwrap();
        assert!(notice[0] + notice[2] <= totals[0] && totals[0] + totals[2] <= 640.0, "{line:?}: {notice:?} {totals:?}");
    }
    // A short line leaves the speeds in the totals; a long one takes their room.
    rt.update(|s, _| s.bar.tell(Notice::new("Added the torrent")));
    settle(&mut rt);
    assert!(texts_under(&rt, "totals").iter().any(|t| t.contains('↓')), "short line: speeds stay");
}

/// Row: Couldn't delete, the drive has no Trash. Remove follows Try again and keeps the files; a Delete
/// that failed otherwise (a locked file) has Try again only.
#[test]
fn a_delete_for_want_of_a_trash_offers_remove_which_removes_the_torrent() {
    let service = MemoryService::new().with_torrents(vec![torrent(0, "A"), torrent(1, "B")]).no_trash("A").trash_refusing("B");
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::remove_ids(s, vec![1], true));
    wait(&mut rt, 1.0);
    let locked = newest(&rt);
    assert!(!list_of(&mut rt, locked).contains(&"Remove".to_owned()), "a locked file isn't a missing Trash");
    rt.update(|s, _| crate::model::remove_ids(s, vec![0], true));
    wait(&mut rt, 1.0);
    let id = newest(&rt);
    let list = list_of(&mut rt, id);
    assert_eq!(&list[list.len() - 2..], ["Try again", "Remove"]);
    press(&mut rt, id, 1);
    wait(&mut rt, 1.0);
    assert!(rt.state.torrents.iter().all(|t| t.id != 0), "A left the list");
    assert!(rt.state.torrents.iter().any(|t| t.id == 1));
    assert!(!notice_is_there(&rt, id), "pressing it takes its notice away");
}

/// Row: larger than the Recycle Bin's limit. Recycle Bin Properties is the only button, for a Delete and for a Move whose
/// Replace was refused so, and opens that window; the notice stays. Beside a failure of another kind it follows Try again.
#[test]
fn what_is_over_the_recycle_bins_limit_offers_its_properties() {
    let over = proto::KeptWhy::OverLimit;
    let to = proto::platform::test_path("/full");
    let service = MemoryService::new()
        .with_torrents(vec![torrent(0, "A"), torrent(1, "B")])
        .kept_for("A", over)
        .trash_refusing("B")
        .move_failing(to.to_path_buf(), proto::NotMoved::OverLimit);
    let mut rt = app(service);
    let shown = crate::platform::Shown::default();
    rt.state.desktop = Box::new(shown.clone());
    wait(&mut rt, 0.5);
    let button = client::display::app::bin_properties();
    let limit = format!("larger than the {}'s limit. You can raise the limit in the bin's properties", client::display::TRASH);

    rt.update(|s, _| crate::model::remove_ids(s, vec![0], true));
    wait(&mut rt, 1.0);
    let id = newest(&rt);
    let list = list_of(&mut rt, id);
    assert_eq!(&list[list.len() - 2..], [format!("It's {limit}"), button.to_owned()]);
    press(&mut rt, id, 0);
    assert_eq!(shown.all(), [("Recycle Bin".into(), crate::platform::Show::Open)]);
    assert!(notice_is_there(&rt, id));

    rt.update(|s, _| crate::model::remove_ids(s, vec![0, 1], true));
    wait(&mut rt, 1.0);
    let id = newest(&rt);
    let list = list_of(&mut rt, id);
    assert_eq!(&list[list.len() - 2..], ["Try again", button]);

    for ids in [vec![0], vec![0, 1]] {
        rt.update(|s, _| crate::model::moving::start(s, ids, to.clone()));
        wait(&mut rt, 3.0);
        let id = newest(&rt);
        let list = list_of(&mut rt, id);
        assert_eq!(&list[list.len() - 2..], [format!("What it would replace is {limit}"), button.to_owned()]);
    }
}

/// Row: Couldn't undo, outside error. Try again takes the same entry again; the notice goes, and the
/// torrent is back.
#[test]
fn a_failed_undo_offers_try_again_which_undoes_the_same_step() {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "A")]).losing_undos(1));
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::remove_ids(s, vec![0], false));
    wait(&mut rt, 1.0);
    rt.update(|s, _| crate::changes::press(s));
    wait(&mut rt, 1.0);
    assert!(rt.state.torrents.is_empty(), "the undo didn't reach the service");
    let id = newest(&rt);
    assert_eq!(super::notice(&rt), Some("Couldn't undo the change"));
    assert_eq!(list_of(&mut rt, id).last().map(String::as_str), Some("Try again"));
    press(&mut rt, id, 0);
    wait(&mut rt, 1.0);
    assert_eq!(rt.state.torrents.len(), 1, "undone the second time");
    assert!(!notice_is_there(&rt, id));
}

/// Row: Couldn't change the setting. Try again sends the same setting; the notice it was pressed on
/// is gone, and the retry tells its own failure.
#[test]
fn a_failed_setting_offers_try_again_which_sends_it_again_once() {
    let mut rt = app(MemoryService::new().failing_restarts());
    wait(&mut rt, 0.5);
    let port = proto::Setting::ListenPort(std::num::NonZeroU16::new(40001));
    rt.update(|s, _| crate::model::send_setting(s, port, |_| {}));
    wait(&mut rt, 1.0);
    let first = newest(&rt);
    let list = list_of(&mut rt, first);
    assert_eq!(&list[list.len() - 2..], ["Try again", "Open settings"]);
    press(&mut rt, first, 0);
    wait(&mut rt, 1.0);
    let ids: Vec<_> = rt.state.bar.entries().iter().map(|e| e.id).collect();
    assert_eq!(ids.len(), 1);
    assert_ne!(ids[0], first, "the retry failed again, and told it");
}

/// Phantom Thieves' ‹ › draw a slab larger than Phantom's box: hovered, it stays off the place
/// ("1 of 2") beside it.
#[test]
fn phantom_thieves_slab_under_a_pointer_stays_off_the_words_beside_it() {
    let thieves = crate::style::begun().iter().copied().find(|s| s.id() == "phantom-thieves").expect("Phantom Thieves is begun");
    let mut rt = super::wired::in_style_with(thieves, MemoryService::new());
    told(&mut rt, Notice::new("one"));
    told(&mut rt, Notice::new("two"));
    let last = newest(&rt);
    show_notice(&mut rt, last);
    // The popover pops out of its tail first.
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let (x, y) = rt.find("notice-older").expect("›");
    rt.pointer_move(x, y);
    settle(&mut rt);
    let elements = rt.elements();
    let [px, _, pw, _] = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some("notice-place")).expect("the place").rect;
    // The slab's face: the small one's 24 × 20, a little swollen under the pointer.
    let face =
        elements.iter().find(|e| !e.exiting && e.path.contains("/notice-older/") && (23.0..27.0).contains(&e.rect[2])).expect("the slab");
    // Its rim is 1.5 points out from the face.
    assert!(face.rect[0] - 1.5 >= px + pw, "the slab at {:?} covers the place, which ends at {}", face.rect, px + pw);
}

// A setting's undo that fails for an outside reason (#1710). Its change stays the service's: here
// Keep awake, turned on, and the speed limit beside it for a change that must not be touched.

/// A service setting's change, as the service lists it: its `seq`.
fn listed_seq(change: &crate::changes::machine::Change) -> Option<u64> {
    match change {
        crate::changes::machine::Change::Listed { seq, .. } => Some(*seq),
        _ => None,
    }
}

fn awake(rt: &Runtime<Phantom>) -> bool {
    rt.state.service_settings.as_ref().expect("settings").keep_awake
}

fn upnp(rt: &Runtime<Phantom>) -> bool {
    rt.state.service_settings.as_ref().expect("settings").upnp
}

/// Frames until the fake has answered everything asked, and what it streams of it has arrived.
fn quiet(rt: &mut Runtime<Phantom>) {
    for _ in 0..4 {
        settle(rt);
    }
}

fn set(rt: &mut Runtime<Phantom>, setting: proto::Setting) {
    rt.update(move |s, _| crate::model::send_setting(s, setting.clone(), |_| {}));
    quiet(rt);
}

fn undo(rt: &mut Runtime<Phantom>) {
    rt.update(|s, _| crate::changes::press(s));
    quiet(rt);
}

fn press_again(rt: &mut Runtime<Phantom>, id: NoticeId) {
    press(rt, id, 0);
    quiet(rt);
}

fn offers_again(rt: &mut Runtime<Phantom>, id: NoticeId) -> bool {
    list_of(rt, id).contains(&"Try again".to_owned())
}

/// An app whose first `lost` settings undos don't reach the service, with UPnP turned off and then
/// Keep awake turned on.
fn losing(lost: usize) -> Runtime<Phantom> {
    let mut rt = app(MemoryService::new().losing_setting_undos(lost));
    quiet(&mut rt);
    set(&mut rt, proto::Setting::Upnp(Some(false)));
    set(&mut rt, proto::Setting::KeepAwake(Some(true)));
    rt
}

/// The failed ⌘Z's notice, newest: an error with Try again.
fn failed_undo(rt: &mut Runtime<Phantom>) -> NoticeId {
    undo(rt);
    assert_eq!(super::notice(rt), Some("Couldn't undo the change"));
    let id = newest(rt);
    assert_eq!(list_of(rt, id).last().map(String::as_str), Some("Try again"));
    id
}

#[test]
fn a_failed_setting_undo_offers_try_again_which_undoes_the_same_change() {
    let mut rt = losing(1);
    let id = failed_undo(&mut rt);
    assert!(awake(&rt), "not undone");
    press_again(&mut rt, id);
    assert!(!awake(&rt) && !upnp(&rt), "Keep awake back, UPnP as set");
    assert!(!notice_is_there(&rt, id));
}

#[test]
fn undo_after_a_failed_setting_undo_does_what_try_again_does() {
    let mut rt = losing(1);
    let id = failed_undo(&mut rt);
    undo(&mut rt);
    assert!(!awake(&rt) && !upnp(&rt), "the same change");
    assert!(notice_is_there(&rt, id) && !offers_again(&mut rt, id), "told still, with nothing left to try");
}

/// The service undoes its newest change alone, so behind a newer one (of this setting or another)
/// Try again isn't offered: ⌘Z takes the newer, and then it's offered again.
#[test]
fn a_newer_setting_change_is_never_undone_by_try_again() {
    for newer in [proto::Setting::KeepAwake(Some(false)), proto::Setting::Upnp(Some(true))] {
        let mut rt = losing(1);
        let id = failed_undo(&mut rt);
        set(&mut rt, newer.clone());
        let held = (awake(&rt), upnp(&rt));
        assert!(!offers_again(&mut rt, id), "{newer:?}");
        rt.update(move |s, _| {
            let seq = s.changes.state.list.iter().rev().filter_map(listed_seq).nth(1);
            crate::changes::press_setting(s, seq.expect("listed"));
        });
        quiet(&mut rt);
        assert_eq!((awake(&rt), upnp(&rt)), held, "a press that came late does nothing");
        undo(&mut rt);
        assert_eq!((awake(&rt), upnp(&rt)), (true, false), "⌘Z took the newer back");
        assert!(offers_again(&mut rt, id));
        press_again(&mut rt, id);
        assert_eq!((awake(&rt), upnp(&rt)), (false, false));
    }
}

#[test]
fn a_second_failure_offers_try_again_again() {
    let mut rt = losing(2);
    let first = failed_undo(&mut rt);
    press_again(&mut rt, first);
    assert!(!notice_is_there(&rt, first));
    let second = newest(&rt);
    assert_eq!(super::notice(&rt), Some("Couldn't undo the change"));
    press_again(&mut rt, second);
    assert!(!awake(&rt) && !upnp(&rt));
    assert!(rt.state.bar.entries().iter().all(|e| e.id != second));
}

#[test]
fn a_failed_setting_undos_notice_closed_leaves_the_change_to_undo() {
    let mut rt = losing(1);
    let id = failed_undo(&mut rt);
    rt.update(|s, _| {
        s.bar.take(id);
    });
    assert!(awake(&rt));
    undo(&mut rt);
    assert!(!awake(&rt) && !upnp(&rt));
}

/// Try again pressed twice before the next frame asks once, and while the answer is on its way ⌘Z
/// takes the change before it, not the one asked for.
#[test]
fn try_again_pressed_twice_undoes_once() {
    let mut rt = losing(1);
    let id = failed_undo(&mut rt);
    show_notice(&mut rt, id);
    let (x, y) = rt.find("notice-action/0").expect("the button");
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }
    quiet(&mut rt);
    assert_eq!((awake(&rt), upnp(&rt)), (false, false), "Keep awake alone was undone");
    undo(&mut rt);
    assert!(upnp(&rt), "the one change left");
}

/// The torrents didn't start again once the setting was back: the service keeps no change of it, so
/// no Try again, and ⌘Z goes on to the one before.
#[test]
fn a_setting_undo_that_can_never_be_done_is_dropped() {
    let service = MemoryService::new();
    let disk = service.disk();
    let mut rt = app(service);
    quiet(&mut rt);
    set(&mut rt, proto::Setting::KeepAwake(Some(true)));
    set(&mut rt, proto::Setting::Upnp(Some(false)));
    disk.change(DiskChange::RestartsFailing(true));
    quiet(&mut rt);
    undo(&mut rt);
    assert_eq!(super::notice(&rt), Some("Couldn't undo the change"));
    let id = newest(&rt);
    assert!(!offers_again(&mut rt, id));
    undo(&mut rt);
    assert!(!awake(&rt), "the change before it");
}
