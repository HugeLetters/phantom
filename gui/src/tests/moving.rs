//! Move to… for a selection (#270): offered when any selected torrent can move; one folder for all;
//! the clash dialog asks about each torrent that clashes, one after another in the list's order,
//! with "Apply to the remaining N"; the moves run one after another, each saying Waiting to move
//! until its turn, and Cancel move takes a waiting one out of the queue.

use proto::{AbsolutePath, Action, Clash, Status, TorrentCommand};
use rune::{Key, Runtime};

use super::{REVEAL, app, find_torrent, row_menu, settle, shift, tap, torrent, wait};
use crate::model::Phantom;
use crate::service::MemoryService;

fn to(folder: &str) -> AbsolutePath {
    AbsolutePath::new(folder).unwrap()
}

/// Three torrents, A, B and C, in the list's order, whose moves take 2 s each.
fn three() -> MemoryService {
    MemoryService::new().with_torrents(vec![torrent(0, "A"), torrent(1, "B"), torrent(2, "C")]).moves_take(2.0)
}

/// Selects rows 0 to 2, as a person does: a click and Shift+↓ twice.
fn select_all_three(rt: &mut Runtime<Phantom>) {
    tap(rt, "rows/0");
    for _ in 0..2 {
        rt.key(shift(Key::Down));
        settle(rt);
    }
    assert_eq!(rt.state.table.selected_len(), 3);
}

fn start(rt: &mut Runtime<Phantom>, folder: &str) {
    rt.update(|s, _| crate::model::moving::start(s, vec![0, 1, 2], to(folder)));
    settle(rt);
}

/// The torrent the clash dialog asks about, and how many more it'll ask about.
fn asked(rt: &Runtime<Phantom>) -> Option<(u64, usize)> {
    rt.state.moving.dialog().map(|c| (c.id, c.remaining))
}

pub(super) fn press(rt: &mut Runtime<Phantom>, key: &str) {
    tap(rt, key);
    settle(rt);
}

/// The key of the choice segment `pick` of the top row (or of the one row, with a single file).
pub(super) fn segment(rt: &Runtime<Phantom>, pick: Clash) -> String {
    let at = match pick {
        Clash::UseExisting => 0,
        Clash::Replace => 1,
        Clash::Rename => 2,
    };
    let row = if rt.find("clash-top").is_some() { "clash-top" } else { "clash-pick-0" };
    format!("{row}/#0/segment{at}")
}

/// Picks `pick` for every file of the dialog, as a person does: a click on the top row.
pub(super) fn choose(rt: &mut Runtime<Phantom>, pick: Clash) {
    let key = segment(rt, pick);
    press(rt, &key);
}

/// Picks `pick` for every file, then the dialog's verb: the quick path.
pub(super) fn answer(rt: &mut Runtime<Phantom>, pick: Clash) {
    choose(rt, pick);
    press(rt, "clash-move");
}

fn moves_sent(service: &crate::service::Probe) -> Vec<(u64, Option<Clash>)> {
    answers_sent(service).into_iter().map(|(id, answer)| (id, answer.map(|a| a.rest))).collect()
}

/// Each Move sent, with its clash's answer as sent: the choice and the files it holds for.
fn answers_sent(service: &crate::service::Probe) -> Vec<(u64, Option<proto::Answered>)> {
    service
        .commands()
        .into_iter()
        .filter_map(|(ids, c)| match c {
            TorrentCommand::Move { clash, .. } => Some((ids[0], clash)),
            _ => None,
        })
        .collect()
}

/// Offered when at least one selected torrent can move: those that can't are skipped (here, one
/// still fetching its info).
#[test]
fn move_to_is_offered_when_any_selected_torrent_can_move() {
    let fetching = || torrent(2, "C");
    let mut c = fetching();
    c.status = Status::FetchingInfo;
    let mut d = torrent(3, "D");
    d.status = Status::FetchingInfo;
    let service = MemoryService::new().with_torrents(vec![torrent(0, "A"), torrent(1, "B"), c, d]);
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    let offers = |rt: &mut Runtime<Phantom>, id| row_menu(rt, id).iter().any(|l| l.starts_with("Move to"));

    tap(&mut rt, "rows/2");
    assert!(!offers(&mut rt, 2), "one that can't move: not offered");
    rt.key(shift(Key::Down));
    settle(&mut rt);
    assert_eq!(rt.state.table.selected_len(), 2);
    assert!(!offers(&mut rt, 3), "two that can't move: not offered");

    tap(&mut rt, "rows/1");
    rt.key(shift(Key::Down));
    settle(&mut rt);
    assert_eq!(rt.state.table.selected_len(), 2);
    assert!(offers(&mut rt, 1), "one that can and one that can't: offered");
    tap(&mut rt, "rows/0");
    rt.key(shift(Key::Down));
    settle(&mut rt);
    assert!(offers(&mut rt, 0), "two that can: offered");
}

/// One dialog per clashing torrent, in the list's order; each Move takes the choice made for its
/// torrent; "Apply to the remaining N" gives the one after it to those still to be asked, and the
/// dialog counts them.
#[test]
fn each_clashing_torrent_is_asked_in_turn_and_apply_to_the_remaining_answers_the_rest() {
    let service = three().holding("/Films");
    let probe = service.probe();
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    select_all_three(&mut rt);
    start(&mut rt, "/Films");

    assert_eq!(asked(&rt), Some((0, 2)), "A first, two more to ask");
    assert!(rt.find("clash-apply-to-rest").is_some(), "the checkbox, with the others waiting");
    assert!(moves_sent(&probe).is_empty(), "nothing moves before every clash is answered");
    answer(&mut rt, Clash::Replace);
    assert_eq!(asked(&rt), Some((1, 1)), "then B, one more");
    tap(&mut rt, "clash-apply-to-rest");
    assert!(rt.state.moving.dialog().is_some_and(|c| c.apply_to_rest), "ticked");
    answer(&mut rt, Clash::UseExisting);
    assert_eq!(asked(&rt), None, "C was answered with B's");
    assert!(rt.state.moving.idle() && rt.state.moving.dialog().is_none());
    wait(&mut rt, 0.2);
    assert_eq!(
        moves_sent(&probe),
        [(0, Some(Clash::Replace)), (1, Some(Clash::UseExisting)), (2, Some(Clash::UseExisting))],
        "one Move each, in the list's order, each with its choice"
    );
}

/// Two Moves whose clash answers cross, the second started before the first's answer came: the
/// first's dialog is asked and answered, then the second's, in turn; neither is lost (#788).
#[test]
fn a_second_move_waits_for_the_first_ones_dialogs() {
    let service = three().holding("/Films").holding("/Isos");
    let probe = service.probe();
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    rt.update(|s, _| {
        crate::model::moving::start(s, vec![0], to("/Films"));
        crate::model::moving::start(s, vec![1], to("/Isos"));
    });
    settle(&mut rt);
    let dialog = |rt: &Runtime<Phantom>| rt.state.moving.dialog().map(|c| (c.id, c.to.to_path_buf()));

    assert_eq!(dialog(&rt), Some((0, "/Films".into())), "the first Move's dialog first");
    answer(&mut rt, Clash::Replace);
    assert_eq!(dialog(&rt), Some((1, "/Isos".into())), "then the second's");
    answer(&mut rt, Clash::UseExisting);
    assert_eq!(dialog(&rt), None);
    wait(&mut rt, 0.2);
    assert_eq!(moves_sent(&probe), [(0, Some(Clash::Replace)), (1, Some(Clash::UseExisting))], "each Move with its own answer");
}

/// The same through the row menu's Move to ▸, the second picked while the first's clash answer is
/// still on its way: each dialog in turn, the first Move's first.
#[test]
fn a_move_to_a_recent_folder_picked_while_another_is_checked_waits_its_turn() {
    let service = three().holding("/Films").holding("/Isos").clashes_take(1.0);
    let probe = service.probe();
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    rt.update(|s, _| ["/Isos", "/Films"].into_iter().for_each(|f| s.recent.record(to(f))));
    for (row, folder) in [(0, "Films"), (1, "Isos")] {
        tap(&mut rt, &format!("rows/{row}"));
        super::right_click_row(&mut rt, row);
        super::pick_choice(&mut rt, "row-menu", "Move to");
        super::pick_choice(&mut rt, "row-menu", folder);
    }
    let dialog = |rt: &Runtime<Phantom>| rt.state.moving.dialog().map(|c| (c.id, c.to.to_path_buf()));
    assert_eq!(dialog(&rt), None, "both checked, no answer yet");

    wait(&mut rt, 1.2);
    assert_eq!(dialog(&rt), Some((0, "/Films".into())), "the first Move's dialog first");
    press(&mut rt, "clash-cancel");
    wait(&mut rt, 1.2);
    assert_eq!(dialog(&rt), Some((1, "/Isos".into())), "then the second's");
    answer(&mut rt, Clash::Replace);
    wait(&mut rt, 0.2);
    assert_eq!(moves_sent(&probe), [(1, Some(Clash::Replace))], "the first cancelled, the second sent");
}

/// A Move cancelled in its clash dialog sends nothing, so its folder doesn't become a recent one:
/// a folder is recorded once a Move is sent into it, after the dialogs (#788).
#[test]
fn a_move_cancelled_in_its_dialog_leaves_the_recent_folders_as_they_were() {
    let mut rt = app(three().holding("/Films"));
    wait(&mut rt, 0.5);
    rt.update(|s, _| s.recent.record(to("/Isos")));
    rt.update(|s, _| crate::model::moving::start(s, vec![0], to("/Films")));
    settle(&mut rt);
    assert!(rt.find("clash-dialog").is_some(), "the dialog asks");
    press(&mut rt, "clash-cancel");
    assert_eq!(rt.state.recent.list(), [to("/Isos")], "nothing sent, nothing recorded");
}

/// A menu opened over the clash dialog only hides it: the Move waits, and once the menu closes the
/// dialog is back where it was, the answers given before it kept (#788).
#[test]
fn a_menu_opened_over_the_dialog_hides_it_and_the_dialog_comes_back_with_its_answers() {
    let probe_service = three().holding("/Films");
    let probe = probe_service.probe();
    let mut rt = app(probe_service);
    wait(&mut rt, 0.5);
    start(&mut rt, "/Films");
    answer(&mut rt, Clash::Replace);
    assert_eq!(asked(&rt), Some((1, 1)), "B asked, A answered");

    // The columns menu: drawn everywhere (the main menu is the band's, off the Mac only).
    rt.update(|s, _| crate::overlay::open_menu(s, crate::menu::Open::Columns { at: (400.0, 60.0) }));
    settle(&mut rt);
    assert!(rt.state.menu.is_open() && rt.find("clash-dialog").is_none(), "the menu up, the dialog hidden");
    rt.key(rune::KeyEvent { key: Key::Escape, mods: rune::Mods::default() });
    settle(&mut rt);
    assert!(!rt.state.menu.is_open(), "Escape closes the menu");
    assert!(rt.find("clash-dialog").is_some(), "the dialog is back");
    assert_eq!(asked(&rt), Some((1, 1)), "still asking about B");

    answer(&mut rt, Clash::UseExisting);
    answer(&mut rt, Clash::Replace);
    wait(&mut rt, 0.2);
    assert_eq!(
        moves_sent(&probe),
        [(0, Some(Clash::Replace)), (1, Some(Clash::UseExisting)), (2, Some(Clash::Replace))],
        "A's answer from before the menu kept"
    );
}

/// A Move whose clash check takes 1 s, with `open` opened while it's out: the app once the answer
/// came.
fn answer_comes_over(open: fn(&mut Phantom, &mut rune::Tx)) -> Runtime<Phantom> {
    let mut rt = app(three().holding("/Films").clashes_take(1.0));
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::moving::start(s, vec![0], to("/Films")));
    settle(&mut rt);
    rt.update(open);
    settle(&mut rt);
    assert!(crate::overlay::up(&rt.state).is_some() && rt.find("clash-dialog").is_none(), "it's up, no answer yet");
    wait(&mut rt, 1.2);
    rt
}

/// The palette opened while the service checks a Move's clashes closes when the answer comes: the
/// Move's question beats what the person opened to look at (#788).
#[test]
fn a_dialog_whose_answer_comes_while_the_palette_is_open_closes_the_palette_and_shows_its_dialog() {
    let rt = answer_comes_over(|s, _| crate::model::palette::open(s));
    assert!(!rt.state.palette.is_open(), "the answer closes the palette");
    assert!(rt.find("clash-dialog").is_some(), "and its dialog asks");
    assert_eq!(asked(&rt), Some((0, 0)));
}

/// The same with a menu open: the answer closes it and the dialog asks (#788).
#[test]
fn a_dialog_whose_answer_comes_while_a_menu_is_open_closes_the_menu_and_shows_its_dialog() {
    let rt = answer_comes_over(|s, _| crate::overlay::open_menu(s, crate::menu::Open::Columns { at: (400.0, 60.0) }));
    assert!(!rt.state.menu.is_open(), "the answer closes the menu");
    assert!(rt.find("clash-dialog").is_some(), "and its dialog asks");
    assert_eq!(asked(&rt), Some((0, 0)));
}

/// The last torrent to ask about has no "Apply to the remaining": there are none.
#[test]
fn the_last_dialog_has_no_checkbox() {
    let service = three().holding("/Films");
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    select_all_three(&mut rt);
    start(&mut rt, "/Films");
    answer(&mut rt, Clash::Replace);
    answer(&mut rt, Clash::Replace);
    assert_eq!(asked(&rt), Some((2, 0)));
    assert!(rt.find("clash-apply-to-rest").is_none());
}

/// Cancel skips only that torrent: the others are asked about, and move. With the box ticked it
/// skips the rest. What didn't move is told, with why, in the list.
#[test]
fn cancel_skips_only_its_torrent_and_the_notice_lists_what_didnt_move() {
    let service = three().holding("/Films");
    let probe = service.probe();
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    select_all_three(&mut rt);
    start(&mut rt, "/Films");
    press(&mut rt, "clash-cancel");
    assert_eq!(asked(&rt), Some((1, 1)));
    answer(&mut rt, Clash::Replace);
    answer(&mut rt, Clash::UseExisting);
    wait(&mut rt, 7.0);
    assert_eq!(moves_sent(&probe), [(1, Some(Clash::Replace)), (2, Some(Clash::UseExisting))], "A isn't moved");
    assert_eq!(super::notice(&rt), Some("Moved 2 of 3"));

    let mut rt = app(three().holding("/Films"));
    wait(&mut rt, 0.5);
    select_all_three(&mut rt);
    start(&mut rt, "/Films");
    tap(&mut rt, "clash-apply-to-rest");
    press(&mut rt, "clash-cancel");
    assert_eq!(asked(&rt), None, "the rest are skipped too");
    assert_eq!(super::notice(&rt), Some("Moved 0 of 3"));
}

/// The Moves of a selection run one after another, in the list's order, each saying Waiting to move
/// until its turn; Cancel move takes a waiting one out, and what's cancelled is told with why.
#[test]
fn moves_run_in_the_lists_order_each_waiting_to_move_and_cancel_move_takes_one_out() {
    let mut rt = app(three());
    wait(&mut rt, 0.5);
    select_all_three(&mut rt);
    start(&mut rt, "/Films");
    wait(&mut rt, 0.5);
    let status = |rt: &Runtime<Phantom>, id| find_torrent(rt, id).status.clone();
    assert!(matches!(status(&rt, 0), Status::Moving { .. }), "{:?}", status(&rt, 0));
    assert_eq!((status(&rt, 1), status(&rt, 2)), (Status::WaitingToMove { reached: None }, Status::WaitingToMove { reached: None }));
    assert_eq!(client::display::status(&status(&rt, 1)), "Waiting to move");
    assert!(find_torrent(&rt, 2).actions.does(Action::CancelMove));
    let b = find_torrent(&rt, 1);
    assert_eq!((b.download_bytes_per_sec, b.live_peers), (1 << 20, 3), "it downloads meanwhile, and says so");

    tap(&mut rt, "rows/2");
    assert!(row_menu(&mut rt, 2).iter().any(|l| l == "Cancel move"), "offered for a waiting one");
    super::row_pick(&mut rt, 2, "Cancel move");
    wait(&mut rt, 0.2);
    assert_eq!(status(&rt, 2), Status::Downloading, "out of the queue, as it was");

    wait(&mut rt, 1.6);
    assert!(matches!(status(&rt, 1), Status::Moving { .. }), "B's turn: {:?}", status(&rt, 1));
    wait(&mut rt, 2.5);
    assert_eq!(find_torrent(&rt, 0).location.as_ref().map(|l| l.starts_with("/Films")), Some(true), "A moved");
    assert_eq!(find_torrent(&rt, 1).location.as_ref().map(|l| l.starts_with("/Films")), Some(true), "B moved");
    assert!(find_torrent(&rt, 2).location.as_ref().is_none_or(|l| !l.starts_with("/Films")), "C stayed");
    assert_eq!(super::notice(&rt), Some("Moved 2 of 3"));
}

use proptest::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Answer {
    choice: Pick,
    rest: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Pick {
    Use(Clash),
    Cancel,
}

fn answer_strategy() -> impl Strategy<Value = Answer> {
    let pick = prop_oneof![
        Just(Pick::Use(Clash::UseExisting)),
        Just(Pick::Use(Clash::Replace)),
        Just(Pick::Use(Clash::Rename)),
        Just(Pick::Cancel)
    ];
    (pick, any::<bool>()).prop_map(|(choice, rest)| Answer { choice, rest })
}

/// 32 cases, or `PROPTEST_CASES`.
fn config() -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES").ok().and_then(|c| c.parse().ok()).unwrap_or(32);
    ProptestConfig { cases, ..ProptestConfig::default() }
}

proptest! {
    #![proptest_config(config())]

    /// Over any number of torrents that all clash, some with another listed torrent's files, and
    /// any answers to their dialogs: each dialog asks about the next torrent in the list's order,
    /// counting those still to ask, and has rows only for files that aren't another torrent's. An
    /// answer with the box ticked is every one's after it that it's offered to (Cancel's every
    /// one's, the others' those with no other torrent's files). The Moves sent are each torrent's,
    /// in the list's order, but for those Cancel skipped, each with its own choice.
    #[test]
    fn every_clash_is_answered_by_its_own_choice_or_the_one_applied_to_the_rest(
        theirs in prop::collection::vec(any::<bool>(), 2..=5),
        answers in prop::collection::vec(answer_strategy(), 5),
    ) {
        let n = theirs.len();
        // Torrent i, and for each that clashes with another's, a torrent of the same name in /Films.
        let mut torrents: Vec<_> = (0..n as u64).map(|i| torrent(i, &format!("T{i}"))).collect();
        let mut service = MemoryService::new();
        for (i, _) in theirs.iter().enumerate().filter(|(_, t)| **t) {
            torrents.push(torrent(10 + i as u64, &format!("T{i}")));
        }
        service = service.with_torrents(torrents).holding("/Films");
        for (i, _) in theirs.iter().enumerate().filter(|(_, t)| **t) {
            service = service.kept_in(10 + i as u64, "/Films");
        }
        let probe = service.probe();
        let mut rt = app(service);
        wait(&mut rt, 0.5);
        let ids: Vec<u64> = (0..n as u64).collect();
        rt.update(move |s, _| crate::model::moving::start(s, ids, to("/Films")));
        settle(&mut rt);

        // The reference: a fold over the dialogs, the torrents still to be asked about in order.
        let mut expected: Vec<(u64, Clash)> = Vec::new();
        let mut left: Vec<usize> = (0..n).collect();
        let mut given = answers.into_iter().cycle();
        while let Some(&next) = left.first() {
            let a = given.next().expect("an answer for each dialog");
            let remaining = left.len() - 1;
            prop_assert_eq!(asked(&rt), Some((next as u64, remaining)), "the dialog asks about the next, counting the rest");
            let others = theirs[next];
            prop_assert_eq!(rt.find("clash-pick-0").is_some(), !others, "choices only for files no other torrent has");
            // Another torrent's files have nothing to choose: only Cancel answers (or Show in list).
            let pick = match a.choice {
                Pick::Use(_) if others => Pick::Cancel,
                pick => pick,
            };
            if remaining > 0 && a.rest {
                tap(&mut rt, "clash-apply-to-rest");
            }
            match pick {
                Pick::Use(c) => answer(&mut rt, c),
                Pick::Cancel => press(&mut rt, "clash-cancel"),
            }
            let applied: Vec<usize> = match (pick, remaining > 0 && a.rest) {
                (_, false) => vec![next],
                (Pick::Cancel, true) => left.clone(),
                (Pick::Use(_), true) => left.iter().copied().filter(|&i| i == next || !theirs[i]).collect(),
            };
            for &i in &applied {
                if let Pick::Use(c) = pick {
                    expected.push((i as u64, c));
                }
            }
            left.retain(|i| !applied.contains(i));
        }
        wait(&mut rt, 0.2);
        prop_assert_eq!(asked(&rt), None);
        expected.sort_by_key(|(id, _)| *id);
        let sent: Vec<_> = moves_sent(&probe).into_iter().map(|(id, c)| (id, c.expect("each clashed"))).collect();
        prop_assert_eq!(sent, expected);
        // Each answer holds for the files its own torrent's dialog was told of (the fake's, found
        // with the torrent's id), and only those (#270).
        for (id, answer) in answers_sent(&probe) {
            let Some(answer) = answer else { continue };
            prop_assert!(!answer.found.is_empty() && answer.found.iter().all(|f| f.ino == id), "torrent {}: {:?}", id, answer.found);
        }
    }
}

// Rename… in the clash dialog (#270, after #331): a torrent moves in under a new name. For a clash
// with any file, the dialog offers it with Replace, Use existing and Cancel; for one with another
// listed torrent's files, only Rename… and Cancel, naming that torrent.

/// The dialog's choices, by key, as drawn (Reveal in Finder, by the files, is no choice).
pub(super) fn buttons(rt: &Runtime<Phantom>) -> Vec<&'static str> {
    ["clash-show-in-list", "clash-cancel", "clash-move"].into_iter().filter(|k| rt.find(k).is_some()).collect()
}

/// The torrents whose Move was sent, in the order sent.
fn moved_ids(service: &crate::service::Probe) -> Vec<u64> {
    moves_sent(service).into_iter().map(|(id, _)| id).collect()
}

fn enter(rt: &mut Runtime<Phantom>) {
    rt.key(rune::KeyEvent { key: Key::Enter, mods: rune::Mods::default() });
    settle(rt);
}

/// A clash with another listed torrent's files (B is called A too, and is in /Films): only Show in
/// list at the far left and Cancel, the default, at the right; its title says A can't go there, and
/// its body that another torrent in the list keeps its files there, and the path, with no word of
/// why, and no choice to make. Cancel moves nothing.
#[test]
fn a_clash_with_another_torrents_files_offers_only_show_in_list_and_cancel_and_shows_its_place() {
    let torrents = vec![torrent(0, "A"), torrent(1, "A")];
    let service = MemoryService::new().with_torrents(torrents).kept_in(1, "/Films").moves_take(2.0);
    let probe = service.probe();
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::moving::start(s, vec![0], to("/Films")));
    settle(&mut rt);
    assert_eq!(buttons(&rt), ["clash-show-in-list", "clash-cancel"]);
    assert!(rt.find("clash-pick-0").is_none() && rt.find("clash-top").is_none(), "no choice to make");
    let x = |key: &str| super::generated::rect_of(&rt, key).expect(key)[0];
    assert!(x("clash-show-in-list") < x("clash-cancel"), "Cancel, the default, rightmost");
    assert_eq!(rt.state.moving.dialog().and_then(|c| c.other), Some(1));
    assert_eq!(super::texts(&rt, "clash-title"), ["A can't go into Films"]);
    let body = super::texts(&rt, "clash-body");
    assert_eq!(body[..2], ["Another torrent in the list keeps its files there:", "/Films/A"], "{body:?}");
    press(&mut rt, "clash-cancel");
    wait(&mut rt, 0.2);
    assert!(moved_ids(&probe).is_empty(), "Cancel: nothing moves");
}

/// Two torrents of one selection with the same paths (both called A), moved into an empty folder:
/// the first moves; the second is asked about up front, as clashing with the first's files-to-be,
/// so only Show in list and Cancel, its Show in list showing the first (#270).
#[test]
fn two_torrents_of_one_selection_with_the_same_paths_are_asked_about_up_front() {
    let service = MemoryService::new().with_torrents(vec![torrent(0, "A"), torrent(1, "A")]).moves_take(2.0);
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::moving::start(s, vec![0, 1], to("/Films")));
    settle(&mut rt);
    assert_eq!(buttons(&rt), ["clash-show-in-list", "clash-cancel"]);
    let clash = rt.state.moving.dialog().expect("the dialog");
    assert_eq!((clash.id, clash.other, clash.remaining), (1, Some(0), 0), "only the second is asked about, the first's files");
    assert_eq!(super::texts(&rt, "clash-body")[..2], ["Another torrent in the list keeps its files there:", "/Films/A"]);
}

/// Show in list, in a clash with another listed torrent's files: this torrent's question ends as
/// Cancel's would (it isn't moved; the rest of the Move goes on), and the list selects that other
/// torrent alone, scrolled into view, its details in the pane.
#[test]
fn show_in_list_skips_this_torrent_and_selects_the_other() {
    // A (0) to move, then 30 others, then B (31), called A too and kept in /Films, out of sight.
    let mut torrents = vec![torrent(0, "A")];
    torrents.extend((1..31).map(|i| torrent(i, &format!("filler {i:02}"))));
    torrents.push(torrent(31, "A"));
    let service = MemoryService::new().with_torrents(torrents).kept_in(31, "/Films").moves_take(2.0);
    let probe = service.probe();
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    tap(&mut rt, "rows/0");
    rt.update(|s, _| crate::model::moving::start(s, vec![0, 2], to("/Films")));
    settle(&mut rt);
    assert_eq!(rt.state.moving.dialog().and_then(|c| c.other), Some(31));
    press(&mut rt, "clash-show-in-list");
    wait(&mut rt, 3.0);
    assert!(rt.state.moving.dialog().is_none(), "the dialog closes");
    assert_eq!(moved_ids(&probe), [2], "A is skipped, the rest of the Move goes on");
    assert_eq!(crate::model::selected_torrents(&rt.state.table), [31], "the other torrent, alone");
    let row = rt.elements().into_iter().find(|e| !e.exiting && e.path.ends_with("rows/31/name")).expect("its row").rect;
    let list = super::generated::rect_of(&rt, "list").expect("the list");
    assert!(row[1] >= list[1] && row[1] + row[3] <= list[1] + list[3] + 0.5, "in view: {row:?} in {list:?}");
    assert_eq!(super::texts(&rt, "details-name"), ["A"], "its details");
    assert_eq!(rt.state.pane.details.as_ref().map(|d| d.id), Some(31));
}

/// Show in list skips only this torrent even with "Apply to the remaining N" ticked (Cancel
/// would skip the rest too): the next torrent's clash is asked about at once.
#[test]
fn show_in_list_with_apply_to_the_rest_ticked_skips_only_this_torrent() {
    let mut torrents = vec![torrent(0, "A")];
    torrents.extend((1..31).map(|i| torrent(i, &format!("filler {i:02}"))));
    torrents.push(torrent(31, "A"));
    let service = MemoryService::new().with_torrents(torrents).kept_in(31, "/Films").holding("/Films").moves_take(2.0);
    let probe = service.probe();
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    tap(&mut rt, "rows/0");
    rt.update(|s, _| crate::model::moving::start(s, vec![0, 2], to("/Films")));
    settle(&mut rt);
    assert_eq!(asked(&rt), Some((0, 1)));
    press(&mut rt, "clash-apply-to-rest");
    press(&mut rt, "clash-show-in-list");
    assert_eq!(rt.state.moving.dialog().map(|c| (c.id, c.other)), Some((2, None)), "the next is still asked");
    assert!(moved_ids(&probe).is_empty(), "nothing moved yet");
}

/// Return presses the button with the focus: Tab to Cancel and Return cancels, it doesn't Use
/// existing (which sends the torrent's own files to the Trash).
#[test]
fn return_presses_the_focused_button_not_use_existing() {
    let service = three().holding("/Films");
    let probe = service.probe();
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::moving::start(s, vec![0], to("/Films")));
    settle(&mut rt);
    // Tab from the start of the dialog until Cancel has the focus.
    let on_cancel = |rt: &Runtime<Phantom>| rt.elements().iter().any(|e| e.focused && !e.exiting && e.path.contains("/clash-cancel/"));
    for _ in 0..8 {
        if on_cancel(&rt) {
            break;
        }
        rt.key(rune::KeyEvent { key: Key::Tab, mods: rune::Mods::default() });
        settle(&mut rt);
    }
    assert!(on_cancel(&rt), "Cancel is focused");
    enter(&mut rt);
    wait(&mut rt, 0.2);
    assert!(rt.state.moving.dialog().is_none(), "the dialog closes");
    assert!(moves_sent(&probe).is_empty(), "Cancel: nothing is moved, nothing Trashed");
}

/// The dialog opens with Move focused; Tab round to the × and Return cancels: nothing is
/// answered, nothing Trashed.
#[test]
fn return_on_the_close_button_cancels() {
    let service = three().holding("/Films");
    let probe = service.probe();
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::moving::start(s, vec![0], to("/Films")));
    settle(&mut rt);
    let at =
        |rt: &Runtime<Phantom>, key: &str| rt.elements().iter().any(|e| e.focused && !e.exiting && e.path.contains(&format!("/{key}")));
    assert!(at(&rt, "clash-move/"), "opens on Move");
    for _ in 0..8 {
        if at(&rt, "header/close") {
            break;
        }
        rt.key(rune::KeyEvent { key: Key::Tab, mods: rune::Mods::default() });
        settle(&mut rt);
    }
    assert!(at(&rt, "header/close"), "× is focused");
    enter(&mut rt);
    wait(&mut rt, 0.2);
    assert!(rt.state.moving.dialog().is_none(), "the dialog closes");
    assert!(moves_sent(&probe).is_empty(), "nothing answered");
}

/// A folder of Move to ▸ is the one that was clicked, though the default folder changed since the
/// menu was drawn (a settings snapshot with the menu open): the torrents go there.
#[test]
fn a_move_to_folder_picked_after_the_default_changed_is_the_folder_clicked() {
    let mut rt = app(three());
    wait(&mut rt, 0.5);
    rt.update(|s, _| s.recent.record(to("/Volumes/Archive/Films")));
    tap(&mut rt, "rows/0");
    super::right_click_row(&mut rt, 0);
    super::pick_choice(&mut rt, "row-menu", "Move to");
    // The menu is up with the default Downloads, then Films; the default goes (so Films moves up a
    // place) and the click lands.
    let films = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.role == "menuitem" && e.label.as_deref().is_some_and(|l| l.starts_with("Films")))
        .expect("Films in the menu");
    let (x, y) = (films.rect[0] + films.rect[2] / 2.0, films.rect[1] + films.rect[3] / 2.0);
    // The default goes through the service, as a settings change from another window does.
    rt.update(|s, _| {
        s.service.set_setting(proto::Setting::DefaultDestination(None), None, Box::new(|_: &mut Phantom, _, _: &mut rune::Tx| {}))
    });
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    wait(&mut rt, 2.5);
    assert_eq!(find_torrent(&rt, 0).location, Some(to("/Volumes/Archive/Films/A")), "the folder clicked");
}

/// Two recent folders with one name show enough of their path to tell them apart; a name that's
/// alone shows as it is. The default folder doesn't use one of the five places.
#[test]
fn same_named_recent_folders_show_their_parents_and_the_default_is_besides_the_five() {
    let mut rt = app(three());
    wait(&mut rt, 0.5);
    rt.update(|s, _| {
        for f in ["/Volumes/Archive/Films", "/home/me/Films", "/a", "/b", "/c", "/d"] {
            s.recent.record(to(f));
        }
    });
    tap(&mut rt, "rows/0");
    super::right_click_row(&mut rt, 0);
    super::pick_choice(&mut rt, "row-menu", "Move to");
    let names: Vec<String> = move_to_menu(&rt).into_iter().flatten().collect();
    assert_eq!(names, ["Downloads", "d", "c", "b", "a", "Films", "Other…"], "{names:?}");
    let (a, b) = (to("/Volumes/Archive/Films"), to("/home/me/Films"));
    let offered = |f: &AbsolutePath| crate::model::recent::Offered { folder: f.clone(), default: false };
    assert_eq!(crate::model::recent::names(&[offered(&a), offered(&b)]), ["Films — Volumes/Archive", "Films — home/me"]);
}

/// What the tooltip says after the pointer rests on the element keyed `key` (nothing for a pass
/// shorter than the wait), checking it's Phantom's one shape: Rune draws no tooltip of its own,
/// and of the tooltip's elements only its surface is filled, so there's one outline.
fn tooltip_on(rt: &mut Runtime<Phantom>, key: &str) -> Vec<String> {
    // Not one fading out.
    let shown = |rt: &Runtime<Phantom>| -> Vec<String> {
        rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains("clash-tip-content")).filter_map(|e| e.text).collect()
    };
    let at = super::generated::rect_of(rt, key).unwrap_or_else(|| panic!("{key}"));
    rt.pointer_move(at[0] + at[2] / 2.0, at[1] + at[3] / 2.0);
    wait(rt, 0.1);
    assert!(shown(rt).is_empty(), "{key}: not at once");
    wait(rt, 0.6);
    assert!(rt.help_tooltip().is_none(), "{key}: no tooltip of Rune's own: {:?}", rt.help_tooltip());
    let elements = rt.elements();
    if let Some(tip) = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some("clash-tip-content")) {
        let inside = format!("{}/", tip.path);
        let filled = elements.iter().filter(|e| !e.exiting && (e.path == tip.path || e.path.starts_with(&inside)) && e.fill.a > 0.0);
        assert_eq!(filled.count(), 1, "{key}: one surface, one outline");
    }
    shown(rt)
}

/// What the tooltip says after the pointer rests on segment `i` of the three of the control keyed `key`.
fn tooltip_on_segment(rt: &mut Runtime<Phantom>, key: &str, i: usize) -> Vec<String> {
    let at = super::generated::rect_of(rt, key).unwrap_or_else(|| panic!("{key}"));
    rt.pointer_move(at[0] + at[2] * (2 * i + 1) as f32 / 6.0, at[1] + at[3] / 2.0);
    wait(rt, 0.7);
    rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains("clash-tip-content")).filter_map(|e| e.text).collect()
}

/// The title is the question, with where the dialog is among the selection's ("· 1 of 3"); each
/// choice says what it does only on hover, and no text explains them: the body is the paths.
#[test]
fn the_title_asks_with_a_counter_and_each_choice_says_what_it_does_on_hover() {
    let mut rt = app(three().holding("/Films"));
    wait(&mut rt, 0.5);
    select_all_three(&mut rt);
    start(&mut rt, "/Films");
    assert_eq!(super::texts(&rt, "clash-title"), ["A is already in Films\u{a0}·\u{a0}1\u{a0}of\u{a0}3"]);
    assert_eq!(tooltip_on_segment(&mut rt, "clash-pick-0", 0), ["Keep the file there; the torrent's own copy goes to the Trash"]);
    assert_eq!(tooltip_on_segment(&mut rt, "clash-pick-0", 1), ["The file there goes to the Trash, and the torrent's own takes its place"]);
    assert_eq!(tooltip_on_segment(&mut rt, "clash-pick-0", 2), ["Keep the file there, and put the torrent's beside it under another name"]);
    assert_eq!(tooltip_on(&mut rt, "clash-title"), Vec::<String>::new(), "gone once the pointer leaves");
    answer(&mut rt, Clash::Replace);
    assert_eq!(super::texts(&rt, "clash-title"), ["B is already in Films\u{a0}·\u{a0}2\u{a0}of\u{a0}3"]);

    // One torrent alone has no counter.
    let mut rt = app(three().holding("/Films"));
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::moving::start(s, vec![1], to("/Films")));
    settle(&mut rt);
    assert_eq!(super::texts(&rt, "clash-title"), ["B is already in Films"]);
}

/// The buttons are one row under the rows: the verb, Move, the default, last at the right, Cancel
/// just left of it, never split; "Apply to the remaining 2" on the line above them, at the left. So
/// at the smallest window too.
#[test]
fn the_verb_is_rightmost_and_cancel_just_left_of_it() {
    let mut rt = app(three().holding("/Films"));
    wait(&mut rt, 0.5);
    select_all_three(&mut rt);
    start(&mut rt, "/Films");
    for size in [None, Some((640.0, 320.0))] {
        if let Some(size) = size {
            rt.set_viewport(size, 2.0);
            settle(&mut rt);
        }
        let at = |key| super::generated::rect_of(&rt, key).unwrap_or_else(|| panic!("{key}"));
        let dialog = at("clash-dialog");
        let files = at("clash-files");
        let (cancel, verb) = (at("clash-cancel"), at("clash-move"));
        let mid = |r: &[f32; 4]| r[1] + r[3] / 2.0;
        assert!(cancel[0] + cancel[2] <= verb[0] && verb[0] - (cancel[0] + cancel[2]) <= 12.0, "{size:?}: together: {cancel:?} {verb:?}");
        assert!((mid(&cancel) - mid(&verb)).abs() <= 2.0, "{size:?}: on one line");
        assert!(dialog[0] + dialog[2] - (verb[0] + verb[2]) <= 20.0, "{size:?}: Move at the right: {verb:?} in {dialog:?}");
        let rest = at("clash-apply-to-rest");
        assert!(rest[1] >= files[1] + files[3] && rest[1] + rest[3] <= cancel[1], "{size:?}: the box between: {rest:?}");
        assert!(
            cancel[1] + cancel[3] <= dialog[1] + dialog[3] && verb[1] + verb[3] <= dialog[1] + dialog[3],
            "{size:?}: inside the dialog"
        );
    }
}

/// A torrent of several files with all of them there: "12 files of Album are already in Films" and
/// every path, in a list that scrolls past about four rows, not "and N more" (#87); the last is
/// reached by scrolling, and at the smallest window the list keeps its height and the buttons fit.
#[test]
fn every_clashing_file_is_listed_in_a_list_that_scrolls() {
    let mut rt = album_clash(12);
    assert_eq!(super::texts(&rt, "clash-title"), ["12 files of Album are already in Films"]);
    let listed =
        |rt: &Runtime<Phantom>| -> Vec<String> { super::texts(rt, "clash-files").into_iter().filter(|t| t.starts_with('/')).collect() };
    assert_eq!(listed(&rt).len(), 12, "every file");
    assert_eq!(listed(&rt)[11], "/Films/Album/011 Song.flac");
    assert!(!listed(&rt).iter().any(|t| t.starts_with("and ")), "no \"and N more\"");
    let list = super::generated::rect_of(&rt, "clash-files").expect("the list");
    // Each path is `Ui::path`: its line, the whole path on hover.
    assert!(super::generated::rect_of(&rt, "clash-path-11-line").is_some(), "a path line of Ui::path");
    let first = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("clash-path-0")).expect("the first path");
    assert_eq!(first.help.as_deref(), Some("/Films/Album/00 Song.flac"), "whole on hover");
    let last = super::generated::rect_of(&rt, "clash-reveal-11").expect("the last file's button");
    assert!(last[1] >= list[1] + list[3], "the last line is below the fold: {last:?} in {list:?}");
    assert!(list[3] <= 260.0, "the list stops growing and scrolls: {list:?}");
    // Scrolling brings it in.
    for _ in 0..6 {
        rt.wheel(list[0] + 40.0, list[1] + 40.0, -120.0);
        settle(&mut rt);
    }
    let last = super::generated::rect_of(&rt, "clash-reveal-11").expect("the last file's button");
    assert!(last[1] + last[3] <= list[1] + list[3] + 1.0, "the last line is in view once scrolled: {last:?} in {list:?}");

    rt.set_viewport((640.0, 320.0), 2.0);
    settle(&mut rt);
    let dialog = super::generated::rect_of(&rt, "clash-dialog").expect("the dialog");
    for choice in ["clash-move", "clash-cancel"] {
        let at = super::generated::rect_of(&rt, choice).expect(choice);
        assert!(
            at[1] >= dialog[1] && at[1] + at[3] <= dialog[1] + dialog[3] && at[1] + at[3] <= 320.0,
            "{choice} fits: {at:?} in {dialog:?}"
        );
    }
}

/// What Move to ▸'s submenu draws, in order, a separator as `None`.
fn move_to_menu(rt: &Runtime<Phantom>) -> Vec<Option<String>> {
    let elements = rt.elements();
    let Some(surface) = elements.iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.ends_with("-sub-menu"))) else {
        return Vec::new();
    };
    let inside = format!("{}/", surface.path);
    elements
        .iter()
        .filter(|e| !e.exiting && e.path.starts_with(&inside))
        .filter_map(|e| match (e.role, e.key.as_deref()) {
            ("menuitem", _) => Some(e.label.clone()),
            (_, Some(key)) if key.starts_with("sep") => Some(None),
            _ => None,
        })
        .collect()
}

/// Move to ▸ offers the default folder, then the folders torrents were moved to, newest first and
/// each once, then Other…; one picked moves the selection there, with no picker, and is the
/// newest from then. The palette's Move to… opens the same as a second step.
#[test]
fn move_to_offers_the_default_folder_then_the_recent_ones_in_the_menu_and_the_palette() {
    let mut rt = app(three());
    wait(&mut rt, 0.5);
    for folder in ["/Volumes/Archive/Films", "/Volumes/Archive/Isos", "/Volumes/Archive/Films"] {
        rt.update(|s, _| crate::model::moving::start(s, vec![2], to(folder)));
        wait(&mut rt, 2.5);
    }
    tap(&mut rt, "rows/0");
    super::right_click_row(&mut rt, 0);
    super::pick_choice(&mut rt, "row-menu", "Move to");
    assert!(rt.state.menu.is_open(), "Move to opens its folders, the menu staying");
    let some = |l: &str| Some(l.to_owned());
    assert_eq!(move_to_menu(&rt), [some("Downloads"), some("Films"), some("Isos"), None, some("Other…")]);
    super::pick_choice(&mut rt, "row-menu", "Isos");
    assert!(rt.file_dialog().is_none(), "no picker");
    wait(&mut rt, 2.5);
    assert_eq!(find_torrent(&rt, 0).location, Some(to("/Volumes/Archive/Isos/A")), "moved there");
    assert_eq!(rt.state.recent.list(), [to("/Volumes/Archive/Isos"), to("/Volumes/Archive/Films")], "the newest first");

    rt.key(super::shortcuts::keys(crate::commands::InApp::Palette)[0].event());
    settle(&mut rt);
    for c in "move".chars() {
        rt.key(rune::KeyEvent { key: Key::Text(c.to_string()), mods: rune::Mods::default() });
    }
    settle(&mut rt);
    let listed: Vec<String> = crate::model::palette::listed(&rt.state).into_iter().map(|e| e.label).collect();
    assert_eq!(listed, ["Move to…"], "one row, no folder");
    rt.update(|s, tx| crate::model::palette::pick(s, 0, tx));
    let listed: Vec<String> = crate::model::palette::listed(&rt.state).into_iter().map(|e| e.label).collect();
    assert_eq!(listed, ["Downloads", "Isos", "Films", "Choose folder…"], "the second step, newest first");
    let films = listed.iter().position(|l| l == "Films").unwrap();
    rt.update(move |s, tx| crate::model::palette::pick(s, films, tx));
    wait(&mut rt, 2.5);
    assert_eq!(find_torrent(&rt, 0).location, Some(to("/Volumes/Archive/Films/A")), "moved from the palette");
}

/// Move to ▸'s folders and Other… have no icon, so it has no gutter, while the row menu around it has
/// its icons' (#710).
#[test]
fn move_to_has_no_gutter() {
    let mut rt = app(three());
    wait(&mut rt, 0.5);
    rt.update(|s, _| s.recent.record(to("/Volumes/Archive/Films")));
    tap(&mut rt, "rows/0");
    super::right_click_row(&mut rt, 0);
    super::pick_choice(&mut rt, "row-menu", "Move to");
    let (row, gutter) = super::menu_lines(&rt, "row-menu");
    assert!(gutter, "the row menu has its icons: {row:?}");
    let sub = row_menu_sub(&rt);
    let (folders, gutter) = super::menu_lines(&rt, &sub);
    assert_eq!(folders.iter().map(|(l, _)| l.as_str()).collect::<Vec<_>>(), ["Downloads", "Films", "Other…"]);
    assert!(!gutter, "Move to ▸ has no gutter: {folders:?}");
}

/// The key of Move to ▸'s submenu, open, without its `-menu`.
fn row_menu_sub(rt: &Runtime<Phantom>) -> String {
    let elements = rt.elements();
    let sub = elements.iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.ends_with("-sub-menu"))).expect("Move to ▸ open");
    sub.key.as_deref().unwrap().trim_end_matches("-menu").to_owned()
}

/// Move to ▸ opens when the pointer rests on it a moment, as a macOS submenu does (not at once,
/// so a pass on the way down the menu opens nothing), and closes when the pointer goes to another
/// item. A click still opens it.
#[test]
fn move_to_opens_on_hover_after_a_pause_and_closes_on_another_item() {
    let mut rt = app(three());
    wait(&mut rt, 0.5);
    tap(&mut rt, "rows/0");
    super::right_click_row(&mut rt, 0);
    let item = |rt: &Runtime<Phantom>, label: &str| {
        let e = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.role == "menuitem" && e.label.as_deref().is_some_and(|l| l.starts_with(label)));
        e.map(|e| (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)).unwrap_or_else(|| panic!("no {label:?}"))
    };
    let (x, y) = item(&rt, "Move to");
    rt.pointer_move(x, y);
    wait(&mut rt, 0.1);
    assert!(move_to_menu(&rt).is_empty(), "not at once");
    wait(&mut rt, 0.2);
    assert_eq!(move_to_menu(&rt).last(), Some(&Some("Other…".to_owned())), "open after the pause");
    // Along Move to's own row, it stays.
    rt.pointer_move(x + 20.0, y);
    wait(&mut rt, 0.3);
    assert!(!move_to_menu(&rt).is_empty(), "stays while on Move to");
    let (x, y) = item(&rt, "Pause");
    rt.pointer_move(x, y);
    // The kit closes it after its own pause, as it does a file menu's submenu.
    wait(&mut rt, 0.4);
    assert!(move_to_menu(&rt).is_empty(), "closed on another item");
    assert!(rt.state.menu.is_open(), "the menu stays");
    // A pass over it, shorter than the pause, opens nothing.
    let (mx, my) = item(&rt, "Move to");
    rt.pointer_move(mx, my);
    wait(&mut rt, 0.05);
    rt.pointer_move(x, y);
    wait(&mut rt, 0.4);
    assert!(move_to_menu(&rt).is_empty(), "a pass opens nothing");
    super::pick_choice(&mut rt, "row-menu", "Move to");
    assert!(!move_to_menu(&rt).is_empty(), "a click opens it");
}

/// Move to ▸ keeps the newest five besides the default; Other… asks with the picker.
#[test]
fn move_to_lists_at_most_five_recent_folders_and_other_asks() {
    let mut rt = app(three());
    wait(&mut rt, 0.5);
    rt.update(|s, _| {
        for f in ["/a", "/b", "/c", "/d", "/e", "/f", "/g"] {
            s.recent.record(to(f));
        }
    });
    tap(&mut rt, "rows/0");
    super::right_click_row(&mut rt, 0);
    super::pick_choice(&mut rt, "row-menu", "Move to");
    let names: Vec<String> = move_to_menu(&rt).into_iter().flatten().collect();
    assert_eq!(names, ["Downloads", "g", "f", "e", "d", "c", "Other…"]);
    super::pick_choice(&mut rt, "row-menu", "Other…");
    assert!(rt.file_dialog().is_some(), "Other… asks where");
}

/// A clashing file's path takes one line, cut in the middle with its file name and folder kept, and the
/// whole path on hover (#87); the dialog stays within the window.
#[test]
fn a_clashing_path_too_long_for_a_line_is_cut_in_the_middle() {
    let folder = "/Volumes/Archive/Films and series/Documentaries about the history of the long and winding road/Season 01";
    let service = three().holding_all(folder);
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    tap(&mut rt, "rows/0");
    rt.update(|s, _| crate::model::moving::start(s, vec![0], to(folder)));
    settle(&mut rt);

    for size in [(960.0, 600.0), (640.0, 320.0)] {
        rt.set_viewport(size, 2.0);
        settle(&mut rt);
        let elements = rt.elements();
        let path = elements.iter().filter(|e| e.key.as_deref() == Some("clash-path-0")).find(|e| !e.exiting).expect("the path");
        let shown = path.text.as_deref().unwrap();
        assert!(
            shown.contains('…') && shown.starts_with(&super::reads(folder)[..7]) && shown.ends_with("/Season 01/A"),
            "{size:?}: cut, its end kept: {shown}"
        );
        assert!(path.help.as_deref().is_some_and(|h| h.starts_with(folder)), "{size:?}: the whole path on hover: {:?}", path.help);
        assert!(path.rect[3] < 20.0, "{size:?}: one line: {:?}", path.rect);
        let dialog = elements.iter().find(|e| e.key.as_deref() == Some("clash-dialog")).expect("the dialog");
        assert!(dialog.rect[0] >= 0.0 && dialog.rect[0] + dialog.rect[2] <= size.0, "{size:?}: within the window: {:?}", dialog.rect);
        assert!(dialog.rect[1] >= 0.0 && dialog.rect[1] + dialog.rect[3] <= size.1, "{size:?}: within the window: {:?}", dialog.rect);
        let button = elements.iter().find(|e| e.key.as_deref() == Some("clash-reveal-0")).expect("its Reveal button");
        assert!(button.rect[0] >= path.rect[0] + path.rect[2] - 1.0, "{size:?}: beside the path: {:?} {:?}", button.rect, path.rect);
        assert!(button.rect[0] + button.rect[2] <= dialog.rect[0] + dialog.rect[2], "{size:?}: inside the dialog: {:?}", button.rect);
    }
}

/// A clash dialog of an album with `n` files, open.
fn album_clash(n: usize) -> Runtime<Phantom> {
    let file = |index| proto::File {
        original: None,
        index,
        path: format!("0{index} Song.flac").into(),
        size_bytes: 1 << 20,
        progress_bytes: Some(0),
        priority: proto::Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    };
    let service =
        MemoryService::new().with_torrents(vec![torrent(0, "Album")]).with_files(0, (0..n).map(file).collect()).holding_all("/Films");
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::moving::start(s, vec![0], to("/Films")));
    settle(&mut rt);
    rt
}

/// Each shown path ends in its own Reveal in Finder icon button, named for its file to assistive
/// technology and saying "Reveal in Finder" on hover, past the third too. Pressing one shows
/// that file, and the dialog stays open.
#[test]
fn each_path_has_a_reveal_button_naming_its_file() {
    let mut rt = album_clash(5);
    // The button is inside the keyed element that anchors its tooltip.
    let label = |rt: &Runtime<Phantom>, key: &str| {
        let elements = rt.elements();
        let at = elements.iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)?.path.clone();
        let inside = format!("{at}/");
        elements.into_iter().find(|e| e.path.starts_with(&inside) && e.role == "button").map(|e| e.label.unwrap_or_default())
    };
    assert_eq!(label(&rt, "clash-reveal-0").as_deref(), Some(client::display::app::reveal_file("00 Song.flac").as_str()));
    assert_eq!(label(&rt, "clash-reveal-1").as_deref(), Some(client::display::app::reveal_file("01 Song.flac").as_str()));
    assert_eq!(label(&rt, "clash-reveal-2").as_deref(), Some(client::display::app::reveal_file("02 Song.flac").as_str()));
    assert_eq!(label(&rt, "clash-reveal-4").as_deref(), Some(client::display::app::reveal_file("04 Song.flac").as_str()));
    assert_eq!(tooltip_on(&mut rt, "clash-reveal-1"), [REVEAL]);

    let shown = super::finder(&mut rt);
    press(&mut rt, "clash-reveal-1");
    assert_eq!(shown.all(), [("/Films/Album/01 Song.flac".into(), crate::platform::Show::Reveal)]);
    assert!(rt.state.moving.dialog().is_some(), "the dialog stays open");
}

/// Tab reaches each Reveal in Finder button, in the paths' order, and Space and Return press the
/// one with the focus.
#[test]
fn the_reveal_buttons_take_tab_and_press_with_space_and_return() {
    let mut rt = album_clash(2);
    let shown = super::finder(&mut rt);
    let key = |rt: &mut Runtime<Phantom>, key| {
        rt.key(rune::KeyEvent { key, mods: rune::Mods::default() });
        settle(rt);
    };
    // Which Reveal button holds the focus: the focused element is inside its keyed wrapper.
    let focused = |rt: &Runtime<Phantom>| {
        let elements = rt.elements();
        let at = elements.iter().find(|e| e.focused && !e.exiting)?.path.clone();
        ["clash-reveal-0", "clash-reveal-1"].into_iter().find(|k| {
            elements.iter().any(|e| e.key.as_deref() == Some(k) && !e.exiting && (at == e.path || at.starts_with(&format!("{}/", e.path))))
        })
    };
    let mut reached = Vec::new();
    for _ in 0..8 {
        key(&mut rt, Key::Tab);
        reached.extend(focused(&rt));
    }
    assert_eq!(&reached[..2], ["clash-reveal-0", "clash-reveal-1"], "{reached:?}");
    while focused(&rt) != Some("clash-reveal-1") {
        key(&mut rt, Key::Tab);
    }
    key(&mut rt, Key::Enter);
    key(&mut rt, Key::Text(" ".into()));
    assert_eq!(
        shown.all(),
        [
            ("/Films/Album/01 Song.flac".into(), crate::platform::Show::Reveal),
            ("/Films/Album/01 Song.flac".into(), crate::platform::Show::Reveal)
        ],
        "Return and Space each reveal the focused button's file"
    );
}

/// A Move with a file missing goes (rule 7): the rest is carried, and the missing one stays missing
/// at the new place.
#[test]
fn a_move_with_a_file_missing_goes_and_it_stays_missing_there() {
    let service = MemoryService::new().with_torrents(vec![torrent(0, "A")]).with_missing(0, &[0]);
    let mut rt = app(service);
    settle(&mut rt);
    assert_eq!(find_torrent(&rt, 0).status, Status::MissingFiles);
    rt.update(|s, _| crate::model::moving::start(s, vec![0], to("/Volumes/Big")));
    wait(&mut rt, 1.0);
    let t = find_torrent(&rt, 0);
    assert_eq!((&t.status, &t.location), (&Status::MissingFiles, &Some(to("/Volumes/Big/A"))));
}

/// Move to… is off for an Unchecked torrent until a Check (rule 5), and says why; asked all the same,
/// nothing moves.
#[test]
fn a_move_of_an_unchecked_torrent_is_refused_check_first() {
    let mut a = torrent(0, "A");
    a.status = Status::Unchecked;
    let mut rt = app(MemoryService::new().with_torrents(vec![a]));
    settle(&mut rt);
    let t = find_torrent(&rt, 0);
    assert!(!t.actions.does(Action::Move), "Move to… off");
    let why = client::display::torrents::why_off(&[t.actions.get(Action::Move)]).unwrap_or_default();
    assert_eq!(why, "Its files haven't been checked: Check first");
    let was = t.location.clone();
    rt.update(|s, _| crate::model::moving::start(s, vec![0], to("/Volumes/Big")));
    wait(&mut rt, 1.0);
    let t = find_torrent(&rt, 0);
    assert_eq!((&t.status, &t.location), (&Status::Unchecked, &was), "nothing moved");
}

/// A Move of a torrent whose file doesn't match takes only its own (rule 7): the person's file stays
/// where it was, and the torrent is checked at the new place and downloads its own there.
#[test]
fn a_move_of_a_torrent_whose_file_doesnt_match_leaves_it_and_downloads_it_there() {
    let service = MemoryService::new().with_torrents(vec![torrent(0, "A")]).with_not_its_own(0, &[0]);
    let mut rt = app(service);
    settle(&mut rt);
    assert_eq!(find_torrent(&rt, 0).status, Status::FilesDontMatch);
    rt.update(|s, _| crate::model::moving::start(s, vec![0], to("/Volumes/Big")));
    wait(&mut rt, 1.0);
    assert_eq!(find_torrent(&rt, 0).status, Status::Checking, "checked at the new place");
    assert_eq!(find_torrent(&rt, 0).location, Some(to("/Volumes/Big/A")));
    wait(&mut rt, 1.5);
    assert_eq!(find_torrent(&rt, 0).status, Status::Downloading, "its own downloaded there");
}

/// Every enabled item of the row menu lights under the pointer, as it does for the keys (one
/// highlight for both), and Move to ▸ still opens when the pointer rests on it and closes when it
/// goes to another item (#1326: a zone over each item took the pointer from the kit's items).
#[test]
fn the_pointer_lights_every_enabled_row_menu_item_and_move_to_still_opens() {
    let mut rt = app(three());
    wait(&mut rt, 0.5);
    super::right_click_row(&mut rt, 1);
    let items: Vec<(String, f32, f32)> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role.starts_with("menuitem") && e.key.as_deref().is_some_and(|k| k.starts_with("row-menu-item")))
        .filter_map(|e| Some((e.label.clone()?, e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)))
        .collect();
    assert!(items.iter().any(|(l, ..)| l == "Check") && items.iter().any(|(l, ..)| l.starts_with("Move to")), "{items:?}");
    let lit = |rt: &Runtime<Phantom>| rt.elements().into_iter().find(|e| e.focused && e.role.starts_with("menuitem")).and_then(|e| e.label);
    for (label, x, y) in &items {
        rt.pointer_move(*x, *y);
        wait(&mut rt, 0.05);
        assert_eq!(lit(&rt).as_deref(), Some(label.as_str()), "the pointer on {label} lights it");
    }
    let (_, mx, my) = items.iter().find(|(l, ..)| l.starts_with("Move to")).unwrap().clone();
    let (_, cx, cy) = items.iter().find(|(l, ..)| l == "Check").unwrap().clone();
    rt.pointer_move(cx, cy);
    wait(&mut rt, 0.4);
    assert!(move_to_menu(&rt).is_empty(), "closed");
    rt.pointer_move(mx, my);
    wait(&mut rt, 0.4);
    assert!(!move_to_menu(&rt).is_empty(), "Move to ▸ opens when the pointer rests on it");
    rt.pointer_move(cx, cy);
    wait(&mut rt, 0.4);
    assert!(move_to_menu(&rt).is_empty(), "and closes on another item");
    assert!(rt.state.menu.is_open());
}

// The rows (#1332): a row for each clashing file with Use existing | Replace | Rename, a top row
// for them all, Rename opening a name field in its row.

/// The answer the last Move was sent with.
fn last_answer(service: &crate::service::Probe) -> proto::Answered {
    answers_sent(service).into_iter().last().and_then(|(_, a)| a).expect("a Move answered a clash")
}

/// The key of choice segment `at` of the row for file `i`.
fn row_segment(i: usize, at: usize) -> String {
    format!("clash-pick-{i}/#0/segment{at}")
}

/// Every row starts at Rename (nothing is trashed), so the top row shows Rename and Return, the
/// verb, answers every file with it: the rest, no file named.
#[test]
fn every_row_starts_at_rename_and_the_verb_answers_with_it() {
    let service = MemoryService::new().with_torrents(vec![torrent(0, "Album")]).holding_all("/Films");
    let probe = service.probe();
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::moving::start(s, vec![0], to("/Films")));
    settle(&mut rt);
    let clash = rt.state.moving.dialog().expect("asked");
    assert!(clash.rows.iter().all(|r| r.pick == Clash::Rename && r.name.is_none()));
    assert_eq!(clash.top(), Some(Clash::Rename));
    enter(&mut rt);
    wait(&mut rt, 3.0);
    let answer = last_answer(&probe);
    assert_eq!((answer.rest, answer.files.len()), (Clash::Rename, 0), "{answer:?}");
}

/// The quick path: one click on the top row, then the verb. The top row shows nothing picked while
/// the rows differ, and the answer is its choice for the rest with the rows that differ named.
#[test]
fn the_top_row_sets_every_file_and_a_mixed_answer_names_the_rows_that_differ() {
    let service = MemoryService::new().with_torrents(vec![torrent(0, "Album")]).with_files(0, files(3)).holding_all("/Films");
    let probe = service.probe();
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::moving::start(s, vec![0], to("/Films")));
    settle(&mut rt);
    assert_eq!(super::texts(&rt, "clash-all"), ["All 3 files"]);
    choose(&mut rt, Clash::UseExisting);
    assert!(rt.state.moving.dialog().is_some_and(|c| c.rows.iter().all(|r| r.pick == Clash::UseExisting)), "every row");
    let indicator = |rt: &Runtime<Phantom>, of: &str| {
        rt.elements().iter().any(|e| e.key.as_deref() == Some("indicator") && !e.exiting && e.path.contains(of))
    };
    assert!(indicator(&rt, "clash-top"), "the top row shows it");
    press(&mut rt, &row_segment(1, 1));
    assert_eq!(rt.state.moving.dialog().and_then(|c| c.top()), None, "the rows differ");
    assert!(!indicator(&rt, "clash-top"), "the top row shows nothing picked: mixed");
    assert!(indicator(&rt, "clash-pick-1"), "the row shows its own");
    press(&mut rt, "clash-move");
    wait(&mut rt, 3.0);
    let answer = last_answer(&probe);
    assert_eq!(answer.rest, Clash::UseExisting);
    assert_eq!(answer.files, [(1, proto::Choice::Replace)].into(), "only the row that differs");
}

/// One click on the top row's Replace, then the verb: every file answered with the rest alone.
#[test]
fn one_click_on_the_top_row_then_the_verb_is_the_whole_answer() {
    let service = MemoryService::new().with_torrents(vec![torrent(0, "Album")]).with_files(0, files(3)).holding_all("/Films");
    let probe = service.probe();
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::moving::start(s, vec![0], to("/Films")));
    settle(&mut rt);
    answer(&mut rt, Clash::Replace);
    wait(&mut rt, 3.0);
    let a = last_answer(&probe);
    assert_eq!((a.rest, a.files.len(), a.found.len()), (Clash::Replace, 0, 3));
}

/// Rename opens a name field in its row holding a free numbered name; nothing moves when it opens
/// (the path, the choices and every other row stay where they were); its name is sent for that file
/// alone.
#[test]
fn rename_opens_a_field_in_the_row_that_moves_nothing_and_names_only_its_file() {
    let service = MemoryService::new().with_torrents(vec![torrent(0, "Album")]).with_files(0, files(2)).holding_all("/Films");
    let probe = service.probe();
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::moving::start(s, vec![0], to("/Films")));
    settle(&mut rt);
    let keys = ["clash-path-0", "clash-pick-0", "clash-row-1", "clash-top-row", "buttons"];
    let before: Vec<_> = keys.iter().map(|k| super::generated::rect_of(&rt, k).expect(k)).collect();
    press(&mut rt, &row_segment(0, 2));
    let field = rt.state.moving.dialog().and_then(|c| c.rows[0].name.as_ref()).map(|n| n.field.clone()).expect("the name field");
    assert_eq!(
        (field.text.as_str(), field.anchor, field.focus, field.focused),
        ("00 Song (2).flac", 0, 11, true),
        "a free name, its stem selected"
    );
    let after: Vec<_> = keys.iter().map(|k| super::generated::rect_of(&rt, k).expect(k)).collect();
    assert_eq!(before, after, "nothing moved when the field opened");
    assert!(super::generated::rect_of(&rt, "clash-name-field-0").is_some(), "the field is in the row");
    rt.update(|s, _| {
        let n = s.moving.dialog_mut().and_then(|c| c.rows[0].name.as_mut()).expect("open");
        n.field = rune::TextEdit::new("first.flac");
        n.field.focused = true;
    });
    enter(&mut rt);
    wait(&mut rt, 3.0);
    let a = last_answer(&probe);
    assert_eq!(a.rest, Clash::Rename);
    assert_eq!(a.files.len(), 1, "{a:?}");
    assert!(matches!(a.files.get(&0), Some(proto::Choice::Rename { name }) if name.as_str() == "first.flac"), "{a:?}");
    assert_eq!(find_torrent(&rt, 0).location, Some(to("/Films/Album")));
}

/// A name a file can't have keeps the dialog open with the shared error-icon note under the field
/// (no red outline), until the text changes; Escape closes the field, back to a numbered name.
#[test]
fn a_name_that_is_not_one_is_noted_and_nothing_is_sent_and_escape_closes_the_field() {
    let service = MemoryService::new().with_torrents(vec![torrent(0, "Album")]).with_files(0, files(2)).holding_all("/Films");
    let probe = service.probe();
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::moving::start(s, vec![0], to("/Films")));
    settle(&mut rt);
    press(&mut rt, &row_segment(0, 2));
    rt.update(|s, _| {
        let n = s.moving.dialog_mut().and_then(|c| c.rows[0].name.as_mut()).expect("open");
        n.field = rune::TextEdit::new("a/b.flac");
        n.field.focused = true;
    });
    enter(&mut rt);
    assert!(rt.state.moving.dialog().is_some(), "still asking");
    assert!(rt.find("clash-name-note-0-icon").is_some(), "the shared error-icon note");
    wait(&mut rt, 0.2);
    assert!(moves_sent(&probe).is_empty(), "nothing sent");
    rt.key(rune::KeyEvent { key: Key::Escape, mods: rune::Mods::default() });
    settle(&mut rt);
    assert!(rt.state.moving.dialog().is_some_and(|c| c.rows[0].name.is_none() && c.rows[0].pick == Clash::Rename), "the field is closed");
}

/// A name taken by the time the Move runs asks again, about the fresh clash: nothing moves, and the
/// dialog is back with its rows at Rename.
#[test]
fn a_name_taken_by_then_asks_again() {
    let service = MemoryService::new()
        .with_torrents(vec![torrent(0, "Album")])
        .with_files(0, files(2))
        .holding_all("/Films")
        .taken_on_disk("/Films/Album/00 Song (2).flac");
    let mut rt = app(service);
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::moving::start(s, vec![0], to("/Films")));
    settle(&mut rt);
    press(&mut rt, &row_segment(0, 2));
    rt.update(|s, _| {
        let n = s.moving.dialog_mut().and_then(|c| c.rows[0].name.as_mut()).expect("open");
        n.field = rune::TextEdit::new("00 Song (2).flac");
        n.field.focused = true;
    });
    enter(&mut rt);
    wait(&mut rt, 1.0);
    let again = rt.state.moving.dialog().expect("asks again");
    assert!(again.rows.iter().all(|r| r.pick == Clash::Rename && r.name.is_none()), "{again:?}");
    assert!(find_torrent(&rt, 0).location.as_ref().is_none_or(|l| !l.starts_with("/Films")), "not moved");
}

/// The rows' hairline shows between them and the buttons only while they can scroll, the dialog's
/// width and right under them.
#[test]
fn the_rows_have_a_hairline_only_while_they_scroll() {
    let rule = |rt: &Runtime<Phantom>| {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some("clash-files-rule") && !e.exiting).map(|e| (e.rect, e.opacity))
    };
    let few = album_clash(2);
    assert!(rule(&few).is_some_and(|(_, o)| o < 0.5), "two rows fit: no hairline {:?}", rule(&few));
    let many = album_clash(12);
    let (line, opacity) = rule(&many).expect("the hairline");
    assert!(opacity > 0.5, "twelve scroll: {opacity}");
    let dialog = super::generated::rect_of(&many, "clash-dialog").expect("dialog");
    let list = super::generated::rect_of(&many, "clash-files").expect("list");
    assert!((line[0] - dialog[0]).abs() <= 1.5 && (line[2] - dialog[2]).abs() <= 3.0, "the card's width: {line:?} in {dialog:?}");
    assert!((line[1] - (list[1] + list[3])).abs() <= 1.0, "right under the rows: {line:?} {list:?}");
}

/// `n` files of an album, each there already.
fn files(n: usize) -> Vec<proto::File> {
    (0..n)
        .map(|index| proto::File {
            original: None,
            index,
            path: format!("0{index} Song.flac").into(),
            size_bytes: 1 << 20,
            progress_bytes: Some(0),
            priority: proto::Priority::Normal,
            missing: false,
            mismatched: false,
            on_disk: false,
            too_big: None,
        })
        .collect()
}
