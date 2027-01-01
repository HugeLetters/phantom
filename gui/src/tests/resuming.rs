//! Resume at Files don't match asks first (ADR 0015, rule 4), driven as a person would against the
//! fake: "Replace your One with the torrent's? Yours goes to the Trash." with Keep yours, Cancel and
//! Replace; each of the person's files gets a dialog in turn, "· 1 of 3", and "Apply to the remaining N";
//! torrents that aren't there resume at once.

use client::display::TRASH;
use proto::{File, Priority, Status, TorrentCommand, TorrentId};
use rune::{Key, KeyEvent, Mods};

use super::*;
use crate::service::DiskChange;

/// What the refusal says, of the torrent as a whole.
const QUESTION: &str = concat!("Replace your files with the torrent's? Yours go to the ", client::trash!(), ".");

/// Torrent 0 paused, and 1 to 3, each of one file, the person's own at its path.
fn mismatched() -> MemoryService {
    let file = |name: &str| File {
        original: None,
        index: 0,
        path: name.into(),
        size_bytes: 100 * MIB,
        progress_bytes: Some(0),
        priority: Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    };
    let mut service =
        MemoryService::new().with_torrents(vec![torrent(0, "Zero"), torrent(1, "One"), torrent(2, "Two"), torrent(3, "Three")]);
    for (id, name) in [(1, "One"), (2, "Two"), (3, "Three")] {
        service = service.with_files(id, vec![file(name)]).with_not_its_own(id, &[0]);
    }
    service
}

fn resume_sent(probe: &crate::service::Probe) -> Vec<Vec<TorrentId>> {
    probe.commands().into_iter().filter(|(_, c)| *c == TorrentCommand::Resume).map(|(ids, _)| ids).collect()
}

fn replace_sent(probe: &crate::service::Probe) -> Vec<Vec<TorrentId>> {
    probe
        .commands()
        .into_iter()
        .filter(|(_, c)| matches!(c, TorrentCommand::Replace { keep, .. } if keep.is_empty()))
        .map(|(ids, _)| ids)
        .collect()
}

/// Every Replace sent, with the files it keeps.
fn replaces_with_keep(probe: &crate::service::Probe) -> Vec<(Vec<TorrentId>, Vec<usize>)> {
    probe
        .commands()
        .into_iter()
        .filter_map(|(ids, c)| match c {
            TorrentCommand::Replace { keep, .. } => Some((ids, keep.into_iter().collect())),
            _ => None,
        })
        .collect()
}

/// The dialog's question about `file`.
fn question(file: &str) -> String {
    format!("Replace your {file} with the torrent's? Yours goes to the {TRASH}.")
}

/// Says yes to the file asked about.
fn say_replace(rt: &mut Runtime<Phantom>) {
    tap(rt, "replace-replace");
}

/// Selects torrents `ids` by their rows: a click, then ⌘-clicks are not needed, they are in a run.
fn select_rows(rt: &mut Runtime<Phantom>, first: TorrentId, last: TorrentId) {
    tap(rt, &format!("rows/{first}"));
    for _ in first..last {
        rt.key(KeyEvent { key: Key::Down, mods: Mods { shift: true, ..Default::default() } });
        settle(rt);
    }
}

/// What the dialog's title says.
fn title(rt: &Runtime<Phantom>) -> Option<String> {
    texts(rt, "replace-dialog").into_iter().find(|t| t.starts_with("Replace your "))
}

/// One torrent: Resume asks, the service is told nothing yet, Replace sends Replace, which runs it
/// though it was paused; Cancel sends nothing.
#[test]
fn resume_at_files_dont_match_asks_and_replace_answers_yes() {
    let service = mismatched();
    let probe = service.probe();
    let mut rt = app(service);
    crate::model::command(&mut *rt.state.service, &[1], TorrentCommand::Pause);
    settle(&mut rt);
    assert_eq!(find_torrent(&rt, 1).status, Status::FilesDontMatch);
    tap(&mut rt, "rows/1");
    row_pick(&mut rt, 1, "Resume");
    assert_eq!(title(&rt), Some(question("One")), "it asks, with no counter for one");
    assert!(rt.find("replace-apply-to-rest").is_none(), "nothing more to ask");
    assert_eq!(resume_sent(&probe), [vec![1]], "the service was asked, and refused");
    assert!(replace_sent(&probe).is_empty(), "nothing is replaced before the answer");
    say_replace(&mut rt);
    assert!(rt.find("replace-dialog").is_none(), "answered");
    assert_eq!(replace_sent(&probe), [vec![1]]);
    assert_eq!(resume_sent(&probe).len(), 1, "Replace, not another Resume");
    wait(&mut rt, 1.5);
    assert_eq!(find_torrent(&rt, 1).status, Status::Downloading, "Replace runs it");
}

#[test]
fn cancel_sends_nothing_and_the_torrent_stays() {
    let service = mismatched();
    let probe = service.probe();
    let mut rt = app(service);
    tap(&mut rt, "rows/1");
    row_pick(&mut rt, 1, "Resume");
    assert!(rt.find("replace-dialog").is_some());
    tap(&mut rt, "replace-cancel");
    assert!(rt.find("replace-dialog").is_none(), "closed");
    assert!(replace_sent(&probe).is_empty(), "{:?}", probe.commands());
    assert_eq!(find_torrent(&rt, 1).status, Status::FilesDontMatch);
    // Escape is Cancel too.
    row_pick(&mut rt, 1, "Resume");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert!(rt.find("replace-dialog").is_none() && replace_sent(&probe).is_empty());
}

/// Three at Files don't match: one dialog each, in the list's order, "· 1 of 3"; Replace for the
/// first, Cancel for the second, Replace for the third: one Replace goes to the first and the third.
#[test]
fn several_are_asked_in_turn_with_a_counter() {
    let service = mismatched();
    let probe = service.probe();
    let mut rt = app(service);
    select_rows(&mut rt, 1, 3);
    row_pick(&mut rt, 1, "Resume");
    assert_eq!(title(&rt), Some(client::display::moving::clash_title(&question("One"), 1, 3)));
    assert_eq!(texts(&rt, "replace-body")[0], "One", "which torrent it is");
    assert!(texts(&rt, "replace-apply-to-rest").iter().any(|t| t == "Apply to the remaining 2"));
    say_replace(&mut rt);
    assert_eq!(title(&rt), Some(client::display::moving::clash_title(&question("Two"), 2, 3)));
    assert!(replace_sent(&probe).is_empty(), "nothing sent until the last is answered");
    tap(&mut rt, "replace-cancel");
    assert_eq!(title(&rt), Some(client::display::moving::clash_title(&question("Three"), 3, 3)));
    assert!(rt.find("replace-apply-to-rest").is_none(), "none remain");
    say_replace(&mut rt);
    assert!(rt.find("replace-dialog").is_none());
    assert_eq!(replace_sent(&probe), [vec![1], vec![3]], "one Replace each");
    assert_eq!(find_torrent(&rt, 2).status, Status::FilesDontMatch, "the one that was cancelled");
}

/// "Apply to the remaining 2" gives the rest this answer: Cancel for all.
#[test]
fn apply_to_the_remaining_answers_the_rest() {
    let service = mismatched();
    let probe = service.probe();
    let mut rt = app(service);
    select_rows(&mut rt, 1, 3);
    row_pick(&mut rt, 1, "Resume");
    tap(&mut rt, "replace-apply-to-rest");
    say_replace(&mut rt);
    assert!(rt.find("replace-dialog").is_none(), "all answered");
    assert_eq!(replace_sent(&probe), [vec![1], vec![2], vec![3]], "one Replace each");
    let mut rt = app(mismatched());
    select_rows(&mut rt, 1, 3);
    row_pick(&mut rt, 1, "Resume");
    tap(&mut rt, "replace-apply-to-rest");
    tap(&mut rt, "replace-cancel");
    assert!(rt.find("replace-dialog").is_none());
    assert!((1..=3).all(|id| find_torrent(&rt, id).status == Status::FilesDontMatch));
}

/// At Files don't match with a file changed since it was last read, now the torrent's full size, Resume
/// checks and asks nothing (rule 2).
#[test]
fn resume_checks_a_file_changed_since_read_and_asks_nothing() {
    let service = mismatched();
    let disk = service.disk();
    let mut rt = app(service);
    disk.change(DiskChange::FilesReplaced { id: 1, files: vec![0] });
    wait(&mut rt, 1.5);
    assert_eq!(find_torrent(&rt, 1).status, Status::FilesDontMatch, "nothing by itself");
    tap(&mut rt, "rows/1");
    row_pick(&mut rt, 1, "Resume");
    assert!(rt.find("replace-dialog").is_none(), "no question");
    assert_eq!(find_torrent(&rt, 1).status, Status::Checking);
    wait(&mut rt, 3.0);
    assert_eq!(find_torrent(&rt, 1).status, Status::FilesDontMatch, "the Check decides: still theirs");
    row_pick(&mut rt, 1, "Resume");
    assert!(rt.find("replace-dialog").is_some(), "that Check read it: Resume asks");
}

/// A selection with torrents that aren't at Files don't match: those resume at once, the others are asked.
#[test]
fn the_others_resume_at_once() {
    let service = mismatched();
    let probe = service.probe();
    let mut rt = app(service);
    crate::model::command(&mut *rt.state.service, &[0], TorrentCommand::Pause);
    settle(&mut rt);
    assert_eq!(find_torrent(&rt, 0).status, Status::Paused);
    select_rows(&mut rt, 0, 1);
    row_pick(&mut rt, 0, "Resume");
    assert_eq!(resume_sent(&probe), [vec![0, 1]], "one Resume for both");
    assert_eq!(find_torrent(&rt, 0).status, Status::Downloading);
    assert_eq!(title(&rt), Some(question("One")), "one asked about: no counter");
}

/// A row's toggle asks too; so does Space in the list; so does the palette's Resume.
#[test]
fn the_rows_toggle_asks_too() {
    let mut rt = app(mismatched());
    tap(&mut rt, "rows/1/toggle");
    assert!(rt.find("replace-dialog").is_some(), "the toggle asks");
}

/// A bare Resume sent to the service where files don't match is refused with the question.
#[test]
fn a_resume_sent_without_asking_is_refused_with_the_question() {
    let mut rt = app(mismatched());
    crate::model::command(&mut *rt.state.service, &[1], TorrentCommand::Resume);
    settle(&mut rt);
    let notice = rt.state.bar.newest().cloned().expect("told");
    let told = format!("{} {:?}", notice.short, notice.more);
    assert!(told.contains(QUESTION), "{told}");
    assert_eq!(find_torrent(&rt, 1).status, Status::FilesDontMatch);
}

/// `n` files of a torrent, all the person's own at their paths, asked about by its Resume.
fn asked_files(n: usize) -> (Runtime<Phantom>, crate::service::Probe) {
    asked_files_after(n, 0.0)
}

/// The same, the torrent's details coming `secs` after they're asked for.
fn asked_files_after(n: usize, secs: f64) -> (Runtime<Phantom>, crate::service::Probe) {
    let file = |index: usize| File {
        original: None,
        index,
        path: format!("disc/{index}.flac").into(),
        size_bytes: 10 * MIB,
        progress_bytes: Some(0),
        priority: Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    };
    let theirs: Vec<usize> = (0..n).collect();
    // One more, not the person's.
    let service = MemoryService::new()
        .with_torrents(vec![torrent(1, "Album")])
        .with_files(1, (0..=n).map(file).collect())
        .with_not_its_own(1, &theirs)
        .details_after(secs);
    let probe = service.probe();
    let mut rt = app(service);
    tap(&mut rt, "rows/1");
    row_pick(&mut rt, 1, "Resume");
    (rt, probe)
}

/// Each of the person's files has its own dialog, below the folder the torrent was added into, a Reveal icon at its end; one
/// that isn't theirs isn't asked about. Nothing is sent before the last answer; then the files kept
/// go by index.
#[test]
fn each_of_the_persons_files_is_asked_about_and_those_kept_are_sent_by_index() {
    let (mut rt, probe) = asked_files(4);
    for (i, key) in ["replace-replace", "replace-keep", "replace-replace", "replace-keep"].into_iter().enumerate() {
        let asked = format!("Replace your {i}.flac with the torrent's? Yours goes to the {TRASH} · {} of 4", i + 1);
        assert_eq!(title(&rt).map(|t| t.replace('\u{a0}', " ")), Some(asked));
        assert_eq!(texts(&rt, "replace-body").iter().map(|t| super::slashed(t)).collect::<Vec<_>>(), [format!("Album/disc/{i}.flac")]);
        assert!(rt.find("replace-reveal").is_some());
        assert!(replaces_with_keep(&probe).is_empty(), "nothing before the last answer");
        tap(&mut rt, key);
    }
    assert!(rt.find("replace-dialog").is_none());
    assert_eq!(replaces_with_keep(&probe), [(vec![1], vec![1, 3])]);
    wait(&mut rt, 1.0);
    let files = &rt.state.pane.details.as_ref().expect("its details").files;
    let off: Vec<usize> = files.iter().filter(|f| f.priority == Priority::Off).map(|f| f.index).collect();
    assert_eq!(off, [1, 3], "those kept are set Off, the rest replaced and got");
}

/// As the clash dialog's does: hovered at once, though its tooltip waits.
#[test]
fn the_replace_dialogs_reveal_button_hears_the_pointer_at_once() {
    let (mut rt, _) = asked_files(4);
    super::progress::in_style(&mut rt, &crate::style::thieves::THIEVES);
    wait(&mut rt, 1.0);
    super::hears_the_pointer_at_once(&mut rt, "replace-reveal");
}

/// "Apply to the remaining N" gives every file left the answer; Cancel after some answers sends nothing.
#[test]
fn keep_yours_applies_to_the_files_left_and_cancel_drops_the_answers() {
    let (mut rt, probe) = asked_files(4);
    tap(&mut rt, "replace-replace");
    assert_eq!(texts(&rt, "replace-apply-to-rest"), ["Apply to the remaining 2"]);
    tap(&mut rt, "replace-apply-to-rest");
    tap(&mut rt, "replace-keep");
    assert_eq!(replaces_with_keep(&probe), [(vec![1], vec![1, 2, 3])]);

    let (mut rt, probe) = asked_files(4);
    tap(&mut rt, "replace-replace");
    tap(&mut rt, "replace-cancel");
    assert!(rt.find("replace-dialog").is_none(), "the whole torrent");
    assert!(replaces_with_keep(&probe).is_empty());
}

/// Keep yours pressed before the torrent's details came, which say which of its files are kept: the
/// answer waits for them, then goes with every file kept, once.
#[test]
fn keep_yours_before_the_details_come_is_sent_once_they_do() {
    let (mut rt, probe) = asked_files_after(3, 3.0);
    tap(&mut rt, "replace-keep");
    tap(&mut rt, "replace-replace");
    tap(&mut rt, "replace-keep");
    assert!(rt.find("replace-dialog").is_none(), "answered");
    assert!(rt.state.pane.details.is_none() && replaces_with_keep(&probe).is_empty(), "its details are on their way");
    wait(&mut rt, 4.0);
    assert_eq!(replaces_with_keep(&probe), [(vec![1], vec![0, 2])]);
    assert!(rt.state.pane.also.is_empty(), "nothing is watched for the dialog any more");
}

/// The same with several torrents selected, none of which the pane shows: Keep yours reaches each, and
/// the list behind the dialog goes on following the service.
#[test]
fn keep_yours_reaches_every_torrent_of_a_selection() {
    let service = mismatched();
    let probe = service.probe();
    let mut rt = app(service);
    select_rows(&mut rt, 1, 3);
    row_pick(&mut rt, 1, "Resume");
    let had = find_torrent(&rt, 0).content.and_then(|c| c.progress_bytes);
    tap(&mut rt, "replace-keep");
    wait(&mut rt, 2.0);
    assert_ne!(find_torrent(&rt, 0).content.and_then(|c| c.progress_bytes), had, "Zero goes on downloading in the list");
    tap(&mut rt, "replace-apply-to-rest");
    tap(&mut rt, "replace-keep");
    wait(&mut rt, 1.0);
    assert_eq!(replaces_with_keep(&probe), [(vec![1], vec![0]), (vec![2], vec![0]), (vec![3], vec![0])]);
}

/// An answer waiting for the details goes with its torrent, and one asked about again is the newer
/// question's.
#[test]
fn an_answer_that_waits_goes_with_its_torrent_or_a_newer_question() {
    let (mut rt, probe) = asked_files_after(1, 3.0);
    tap(&mut rt, "replace-keep");
    crate::model::command(&mut *rt.state.service, &[1], TorrentCommand::Remove);
    wait(&mut rt, 4.0);
    assert!(replaces_with_keep(&probe).is_empty() && rt.state.pane.also.is_empty(), "removed");

    let (mut rt, probe) = asked_files_after(1, 3.0);
    tap(&mut rt, "replace-keep");
    row_pick(&mut rt, 1, "Resume");
    assert!(rt.find("replace-dialog").is_some(), "asked again");
    wait(&mut rt, 4.0);
    assert!(replaces_with_keep(&probe).is_empty(), "the older answer isn't sent under the open question");
    tap(&mut rt, "replace-cancel");
    assert!(replaces_with_keep(&probe).is_empty());
}

/// A file that stopped matching while the dialog asked brings it back about that file alone: the answers
/// given stay, shown in the list, and nothing changed meanwhile.
#[test]
fn a_file_that_stopped_matching_is_asked_about_alone_the_answers_kept() {
    let (mut rt, probe) = asked_files(3);
    tap(&mut rt, "replace-cancel");
    // Asked while only these two didn't match: 1.flac came since.
    rt.state.replacing = crate::model::replacing::showing_yours(&["Album"], &["Album/disc/0.flac", "Album/disc/2.flac"]);
    settle(&mut rt);
    tap(&mut rt, "replace-replace");
    tap(&mut rt, "replace-keep");
    let ask = rt.state.replacing.dialog().expect("asked again");
    assert_eq!(ask.yours(), Some(std::path::Path::new("Album/disc/1.flac")));
    assert_eq!((ask.at(), ask.of(), ask.remaining()), (3, 3, 0));
    let said: Vec<_> = ask.listed().iter().map(|l| (l.current, l.answer)).collect();
    assert_eq!(said, [(false, Some("Replace")), (true, None), (false, Some("Keep yours"))]);
    assert_eq!(find_torrent(&rt, 1).status, Status::FilesDontMatch, "nothing changed");
    tap(&mut rt, "replace-replace");
    assert!(rt.find("replace-dialog").is_none());
    assert_eq!(replaces_with_keep(&probe).last(), Some(&(vec![1], vec![2])));
}

/// "Show all N" lists the files with the answers so far, as the clash dialog's does, and the dialog fits the smallest window.
#[test]
fn show_all_lists_the_persons_files_with_the_answers_so_far() {
    let (mut rt, _) = asked_files(12);
    rt.set_viewport((640.0, 320.0), 2.0);
    settle(&mut rt);
    tap(&mut rt, "replace-replace");
    tap(&mut rt, "replace-keep");
    assert_eq!(texts(&rt, "replace-show-all"), ["Show all 12"]);
    tap(&mut rt, "replace-show-all");
    let listed = rt.state.replacing.dialog().map(|a| a.listed()).unwrap();
    let said: Vec<_> = listed.iter().take(4).map(|l| (l.current, l.answer)).collect();
    assert_eq!(said, [(false, Some("Replace")), (false, Some("Keep yours")), (true, None), (false, None)]);
    let dialog = super::generated::rect_of(&rt, "replace-dialog").expect("the dialog");
    assert!(dialog[1] >= 0.0 && dialog[1] + dialog[3] <= 320.0, "{dialog:?}");
    assert!(rt.find("replace-all").is_some());
}

/// A path longer than the dialog's line is cut by `paths::path`, and only by it,
/// at the smallest window too (#1250).
#[test]
fn a_long_path_in_the_dialog_is_cut_once() {
    let long = "disc one of the collector's edition with a very long folder name indeed/Bonus/Track.flac";
    let file = |index: usize, path: &str| File {
        original: None,
        index,
        path: path.into(),
        size_bytes: 10 * MIB,
        progress_bytes: Some(0),
        priority: Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    };
    let service = || {
        MemoryService::new()
            .with_torrents(vec![torrent(1, "Album")])
            .with_files(1, vec![file(0, long), file(1, "Cover.jpg")])
            .with_not_its_own(1, &[0])
    };
    let font = crate::style::Look::build(crate::style::theme::Theme::fresh().get(crate::style::theme::Appearance::Light))
        .ui
        .tokens()
        .ty
        .text_small;
    for (w, h) in [(960.0, 600.0), (640.0, 320.0)] {
        let mut rt = app(service());
        rt.set_viewport((w, h), 2.0);
        settle(&mut rt);
        tap(&mut rt, "rows/1");
        row_pick(&mut rt, 1, "Resume");
        let path = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("replace-path")).expect("the path, by paths::path");
        let text = path.text.clone().unwrap_or_default();
        assert!(
            text.contains('…') && super::slashed(&text).starts_with("Album/") && text.ends_with("/Track.flac"),
            "{w}x{h}: cut, its name kept: {text:?}"
        );
        // Cut once, by paths::path: what it shows fits the line it's drawn in, so the text cuts no more.
        let (needs, _) = rune::text::measure(&text, &[], font, None);
        assert!(needs <= path.rect[2] + 0.5, "{w}x{h}: {text:?} needs {needs} but is drawn {} wide", path.rect[2]);
        let whole = path.help.unwrap_or_default();
        assert!(
            super::slashed(&whole).ends_with(&format!("Album/{long}")) && std::path::Path::new(&whole).is_absolute(),
            "{w}x{h}: whole on hover: {whole:?}"
        );
    }
}

/// Each torrent asked about lists its own files, not the selected one's.
#[test]
fn each_torrent_asked_lists_its_own_files() {
    let mut rt = app(mismatched());
    select_rows(&mut rt, 1, 3);
    row_pick(&mut rt, 1, "Resume");
    assert!(texts(&rt, "replace-body").contains(&"One".to_owned()));
    tap(&mut rt, "replace-cancel");
    assert!(texts(&rt, "replace-body").contains(&"Two".to_owned()), "{:?}", texts(&rt, "replace-body"));
}

/// A dialog's buttons stay together at the right: the verb (Replace) rightmost, Cancel just left of it,
/// with no gap of a split between them; Cancel is the default (the bright one, with the focus), though
/// it isn't rightmost. At the minimum size too.
#[test]
fn replace_and_cancel_stay_together_at_the_right() {
    let mut rt = app(mismatched());
    tap(&mut rt, "rows/1");
    row_pick(&mut rt, 1, "Resume");
    for size in [None, Some((640.0, 320.0))] {
        if let Some(size) = size {
            rt.set_viewport(size, 2.0);
            settle(&mut rt);
        }
        let at = |key| super::generated::rect_of(&rt, key).unwrap_or_else(|| panic!("{key}"));
        let (dialog, cancel, replace) = (at("replace-dialog"), at("replace-cancel"), at("replace-replace"));
        assert!(cancel[0] + cancel[2] <= replace[0], "{size:?}: Cancel left of Replace: {cancel:?} {replace:?}");
        assert!(replace[0] - (cancel[0] + cancel[2]) <= 20.0, "{size:?}: together, not split: {cancel:?} {replace:?}");
        assert!(dialog[0] + dialog[2] - (replace[0] + replace[2]) <= 20.0, "{size:?}: Replace at the right: {replace:?} in {dialog:?}");
        assert!((cancel[1] - replace[1]).abs() <= 2.0, "{size:?}: one line");
    }
    // Return with the focus on nothing is still Cancel, the safe choice.
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(&mut rt);
    assert!(rt.find("replace-dialog").is_none());
}
