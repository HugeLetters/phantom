//! Triggered entries in the command palette (#1669): each torrent's commands under its own
//! name, once a word typed is in that name, by the keys a person presses. How a trigger word matches is
//! `model::palette`'s own test.

use proto::{TorrentCommand, TorrentId};
use rune::{Key, KeyEvent, Mods};

use super::palette::{drawn_groups, headings, place_in_list, select};
use super::*;
use crate::commands::{InApp, OnTorrents};
use crate::model::palette::{Group, Kind, MATCHED, highlighted, listed};
use crate::model::{opening, selected_torrents};
use crate::platform::{Show, Shown};
use crate::scenes::{library, t, triggers_example};

fn window(torrents: Vec<TorrentInfo>, select: Option<TorrentId>) -> Runtime<Phantom> {
    window_of(MemoryService::new().with_torrents(torrents), select)
}

fn window_of(service: MemoryService, select: Option<TorrentId>) -> Runtime<Phantom> {
    let mut rt = app(service);
    rt.set_viewport((960.0, 600.0), 2.0);
    settle(&mut rt);
    rt.update(|s, _| select.into_iter().for_each(|id| s.table.select(id.to_string())));
    settle(&mut rt);
    rt
}

/// Presses `keys`: ⏎, ⎋ and ↓ themselves, ⌘ for ⌘P, the rest as text.
fn keys(rt: &mut Runtime<Phantom>, keys: &str) {
    for c in keys.chars() {
        let key = match c {
            '⌘' => {
                rt.key(shortcuts::keys(InApp::Palette)[0].event());
                settle(rt);
                continue;
            }
            '⏎' => Key::Enter,
            '⎋' => Key::Escape,
            '↓' => Key::Down,
            c => Key::Text(c.to_string()),
        };
        rt.key(KeyEvent { key, mods: Mods::default() });
        settle(rt);
    }
}

/// The torrents' own groups listed, in order: each torrent's id and its commands.
fn triggered(rt: &Runtime<Phantom>) -> Vec<(TorrentId, Vec<OnTorrents>)> {
    let mut groups: Vec<(TorrentId, Vec<OnTorrents>)> = Vec::new();
    for e in listed(&rt.state) {
        let Kind::On(c, id) = e.kind else {
            assert!(groups.is_empty(), "{} comes after a torrent's own group", e.label);
            continue;
        };
        match groups.last_mut().filter(|(last, _)| *last == id) {
            Some((_, commands)) => commands.push(c),
            None => groups.push((id, vec![c])),
        }
    }
    groups
}

/// How many entries the palette lists that aren't of a torrent's own group.
fn ordinary(rt: &Runtime<Phantom>) -> usize {
    listed(&rt.state).iter().filter(|e| !matches!(e.group, Group::Of(_))).count()
}

fn status(rt: &Runtime<Phantom>, id: TorrentId) -> Option<Status> {
    rt.state.torrents.iter().find(|t| t.id == id).map(|t| t.status.clone())
}

/// The user's own examples, with Ubuntu selected beside A, BA and Debian.
#[test]
fn a_torrents_commands_are_listed_once_a_word_is_in_its_name() {
    use OnTorrents::Pause;
    let mut rt = window(triggers_example(), Some(1));
    keys(&mut rt, "⌘p");
    let (p, all) = (ordinary(&rt), headings(&rt));
    assert_eq!((triggered(&rt), all[0].as_str()), (vec![], "Ubuntu"), "a command alone reaches no other torrent");
    keys(&mut rt, " a");
    let groups = triggered(&rt);
    assert_eq!(groups.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [2, 3, 4], "the whole name first, then in the list's order");
    assert!(groups.iter().all(|(_, commands)| commands[0] == Pause), "{groups:?}");
    assert!(ordinary(&rt) <= p && headings(&rt).ends_with(&["A".into(), "BA".into(), "Debian".into()]), "{:?}", headings(&rt));
    keys(&mut rt, "⎋⌘pause deb");
    assert_eq!((triggered(&rt), ordinary(&rt)), (vec![(4, vec![Pause])], 0));
    assert_eq!(drawn_groups(&rt), [("Debian".to_owned(), vec!["Pause, Debian".to_owned()])], "read with its torrent");
    assert!(listed(&rt.state)[0].hint.is_none(), "a key would act on the selection");
    keys(&mut rt, "⎋⌘debian");
    let [(4, commands)] = &triggered(&rt)[..] else { panic!("{:?}", triggered(&rt)) };
    let menu: Vec<OnTorrents> = {
        let mut rt = window(triggers_example(), Some(4));
        rt.update(|s, _| s.looked = crate::model::Looked::found([4], [4]));
        crate::commands::on_torrents(&rt.state)
    };
    assert_eq!(*commands, menu, "all of them, as the row menu has them once Debian is selected");
}

/// With nothing typed the palette is what it is with no other torrent, however many there are.
#[test]
fn an_empty_field_lists_no_other_torrent() {
    let rows = |n: u64, select: Option<TorrentId>| {
        let mut rt = window(many(n), select);
        keys(&mut rt, "⌘");
        (drawn_groups(&rt), listed(&rt.state).len())
    };
    for select in [None, Some(1)] {
        let alone = rows(1, select);
        assert!(alone.1 > 0);
        for n in [2, 300, 1000] {
            assert_eq!(rows(n, select), alone, "{n} torrents, {select:?} selected");
        }
    }
}

/// `n` torrents, every fourth a Movie.
fn many(n: u64) -> Vec<TorrentInfo> {
    let names = ["Ubuntu", "Movie", "Lecture", "Album"];
    (1..=n).map(|i| t(i, &format!("{} {i}", names[i as usize % 4]), Status::Downloading, 10, 1 << 30, 0, 0, 0)).collect()
}

/// A thousand torrents cost their names' look alone: the commands are matched as often as with one, and
/// entries made for no more than what's listed, which says how much that is.
#[test]
fn a_thousand_torrents_are_matched_by_name_and_listed_in_part() {
    let count = |n: u64, typed: &str| {
        let mut rt = window(many(n), Some(4));
        keys(&mut rt, "⌘");
        rt.paste(typed);
        settle(&mut rt);
        MATCHED.set(0);
        let rows = triggered(&rt);
        let cut = rt.elements().into_iter().filter(|e| e.path.contains("/cut/") && !e.path.contains("/scroll/")).find_map(|e| e.text);
        (MATCHED.get(), rows.len(), rows.iter().map(|(_, c)| c.len()).sum::<usize>(), cut)
    };
    let (one, ..) = count(5, "pause mov");
    let (matched, groups, rows, cut) = count(1000, "pause mov");
    assert_eq!((matched, groups, rows), (one, 50, 50));
    assert_eq!(cut.as_deref(), Some("50 of 250 torrents"), "under the list, in sight wherever it's scrolled");
    let (matched, groups, rows, _) = count(1000, "mov");
    assert!(matched <= one && rows < 50 + OnTorrents::ALL.len() && groups < 10, "{matched} matched, {rows} rows, {groups} torrents");
    let (matched, _, rows, cut) = count(1000, "qwerty mov");
    assert!(matched <= one && rows == 0 && cut.is_none(), "{matched} matched");
}

/// A command there acts on its torrent; the selection, one or several, stays, and the torrent it leaves
/// out is only the one that went.
#[test]
fn a_command_of_another_torrent_leaves_the_selection_alone() {
    let mut rt = window(triggers_example(), Some(1));
    keys(&mut rt, "⌘pause deb⏎");
    assert!(!rt.state.palette.is_open());
    assert_eq!((status(&rt, 4), selected_torrents(&rt.state.table)), (Some(Status::Paused), vec![1]));
    assert_ne!(status(&rt, 1), Some(Status::Paused));
    // Not "deb", which "Delete (files to the Recycle Bin)" has the letters of.
    keys(&mut rt, "⌘del debian⏎");
    assert_eq!((status(&rt, 4), selected_torrents(&rt.state.table)), (None, vec![1]));
    assert!(super::notice(&rt).is_some_and(|n| n.starts_with("Deleted")), "{:?}", super::notice(&rt));

    let mut rt = window(triggers_example(), None);
    select(&mut rt, 1);
    rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Default::default() } });
    settle(&mut rt);
    assert_eq!(selected_torrents(&rt.state.table).len(), 4);
    keys(&mut rt, "⌘remove deb");
    assert_eq!(triggered(&rt).iter().map(|(id, _)| *id).collect::<Vec<_>>(), [4], "each of several selected has its group");
    let at = listed(&rt.state).iter().position(|e| e.kind == Kind::On(OnTorrents::Remove, 4)).expect("Remove of Debian");
    let down = at - highlighted(&rt.state);
    keys(&mut rt, &"↓".repeat(down));
    keys(&mut rt, "⏎");
    let left = crate::model::selection(&rt.state);
    assert_eq!((status(&rt, 4), left), (None, vec![1, 2, 3]));
    for id in [3, 2] {
        rt.update(|s, tx| crate::commands::run_on_torrents(s, OnTorrents::Remove, &[id], tx));
        settle(&mut rt);
    }
    assert_eq!(rt.state.pane.details.as_ref().map(|d| d.id), Some(1), "the pane shows the one left selected");
}

/// Move to… opens its folders for that torrent, named over them; the folder picked is where it goes.
#[test]
fn move_to_of_another_torrent_names_it_over_its_folders() {
    let mut rt = window(triggers_example(), Some(1));
    rt.state.recent.record(proto::platform::test_path("/Volumes/Archive"));
    keys(&mut rt, "⌘move to deb⏎");
    assert_eq!(headings(&rt), ["Move Debian to"]);
    keys(&mut rt, "arch⏎");
    wait(&mut rt, 1.0);
    let place = |id| find_torrent(&rt, id).location.as_ref().map(|l| l.display().to_string());
    assert_eq!(place(4).as_deref(), Some(&*super::written("/Volumes/Archive/Debian")));
    assert!(place(1).is_none_or(|p| !p.starts_with(&super::written("/Volumes"))), "{:?}", place(1));
    assert_eq!(selected_torrents(&rt.state.table), [1]);
}

/// Rename… of a torrent that isn't selected selects it, as the field is in the details pane, and the field
/// stays open while the pane goes over to it (#1676): by the palette, and by a failed Rename's notice.
#[test]
fn rename_of_another_torrent_selects_it_and_keeps_its_field_open() {
    let by_palette = |rt: &mut Runtime<Phantom>| keys(rt, "⌘rename deb⏎");
    let by_notice = |rt: &mut Runtime<Phantom>| {
        rt.update(|s, tx| (crate::model::retry::rename(s, 4).run)(s, tx, Default::default()));
        settle(rt);
    };
    for (select, rename) in [(Some(1), &by_palette as &dyn Fn(&mut Runtime<Phantom>)), (None, &by_palette), (Some(1), &by_notice)] {
        let mut rt = window(triggers_example(), select);
        rename(&mut rt);
        assert_eq!((rt.state.rename.id, selected_torrents(&rt.state.table)), (Some(4), vec![4]), "{select:?}");
        assert!(rt.elements().iter().any(|e| e.focused && e.path.contains("rename-field")), "{select:?}: the field has the focus");
        keys(&mut rt, "Bookworm⏎");
        assert_eq!(find_torrent(&rt, 4).display_name(), "Bookworm", "the name was selected, and typed over");
    }
}

/// Open and Reveal of a torrent that isn't selected: where it is, or that it's gone.
#[test]
fn open_and_reveal_of_another_torrent_show_it_or_say_it_is_gone() {
    let mut rt = window_of(library(), Some(1));
    let shown = Shown::default();
    rt.state.desktop = Box::new(shown.clone());
    let of = |rt: &Runtime<Phantom>, id| find_torrent(rt, id).location.as_ref().expect("a location").to_path_buf();
    keys(&mut rt, "⌘open fedora⏎");
    assert_eq!(shown.all(), [(of(&rt, 11), Show::Open)]);
    rt.update(|s, _| opening::ask_torrents(s, &[11], Show::Reveal));
    assert_eq!(shown.all().last(), Some(&(of(&rt, 11), Show::Reveal)));
    assert_eq!(selected_torrents(&rt.state.table), [1]);
}

/// Two torrents of one name also say their folder, over their commands and read out.
#[test]
fn two_torrents_of_one_name_say_their_folders() {
    let mut rt = window_of(library(), Some(1));
    keys(&mut rt, "⌘check spring");
    let groups = drawn_groups(&rt);
    let of = |folder: &str| (format!("Spring (2019) — {folder}"), vec![format!("Check, Spring (2019) — {folder}")]);
    assert_eq!(groups, [of("Downloads"), of("Movies")]);
}

/// A typo is forgiven only where nothing matches as typed, in a torrent's group or out of one.
#[test]
fn a_typo_beside_a_torrents_name_is_forgiven_where_nothing_matches_as_typed() {
    let mut rt = window(triggers_example(), Some(1));
    keys(&mut rt, "⌘puase deb");
    assert_eq!(triggered(&rt), [(4, vec![OnTorrents::Pause])]);
    keys(&mut rt, "⎋⌘debain");
    assert_eq!(triggered(&rt), [], "a name has to be as typed");
}

/// Every command but those of the pane a torrent's group runs goes to the service for it alone.
#[test]
fn each_command_of_a_group_is_sent_for_its_torrent_alone() {
    let service = MemoryService::new().with_torrents(triggers_example());
    let probe = service.probe();
    let mut rt = app(service);
    settle(&mut rt);
    rt.update(|s, _| s.table.select("1"));
    settle(&mut rt);
    for (typed, sent) in
        [("check deb", TorrentCommand::Check), ("pause deb", TorrentCommand::Pause), ("resume deb", TorrentCommand::Resume)]
    {
        keys(&mut rt, &format!("⌘{typed}⏎"));
        assert_eq!(probe.commands().last(), Some(&(vec![4], sent)), "{typed}");
    }
}

/// `(is a heading, key, rect)` of a drawn heading or row.
type Drawn = (bool, String, [f32; 4]);

/// The open palette's list box, and its headings and rows as drawn, top to bottom.
fn drawn_list(rt: &Runtime<Phantom>) -> ([f32; 4], Vec<Drawn>) {
    let elements = rt.elements();
    let list = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some("scroll")).expect("the list");
    let inside = format!("{}/", list.path);
    let mut shown: Vec<_> =
        elements.iter().filter(|e| !e.exiting && e.path.starts_with(&inside) && (e.role == "heading" || e.role == "option")).collect();
    shown.sort_by_key(|e| place_in_list(e));
    (list.rect, shown.into_iter().map(|e| (e.role == "heading", e.key.clone().expect("keyed"), e.rect)).collect())
}

/// The highlighted row shows whole, and so does its section's heading, over it.
fn assert_selected_in_sight(rt: &Runtime<Phantom>, at: &str) {
    let (list, shown) = drawn_list(rt);
    let row = format!("palette-row-{}", highlighted(&rt.state));
    let i = shown.iter().position(|(_, key, _)| *key == row).expect("the highlighted row is drawn");
    let [_, y, _, h] = shown[i].2;
    let heading = shown[..i].iter().rev().find(|(heading, ..)| *heading).expect("a heading over it").2;
    assert!(y + h <= list[1] + list[3] + 0.5, "{at}: {row} ends under the list: {y} in {list:?}");
    assert!(heading[1] + heading[3] <= y + 0.5, "{at}: {row} is under its heading: {heading:?}, the row at {y}");
    assert!(heading[1] >= list[1] - 0.5, "{at}: the heading of {row} is cut: {heading:?}, list {list:?}");
}

/// Three torrents of one word, so two sections can reach the list's top.
fn three_movies(style: &'static dyn crate::style::AppStyle) -> Runtime<Phantom> {
    let mut rt = window(many(12), None);
    super::progress::in_style(&mut rt, style);
    settle(&mut rt);
    keys(&mut rt, "⌘movie");
    assert_eq!(triggered(&rt).len(), 3);
    rt
}

fn looks() -> [&'static dyn crate::style::AppStyle; 4] {
    use crate::style::{phantom::PHANTOM, reload, thieves::THIEVES};
    [&PHANTOM, &THIEVES, &reload::FULL_MOON, &reload::DARK_HOUR]
}

/// ↓ and ↑ through every row and round both ends: the highlighted row never goes under the heading that stays at
/// the list's top, and that heading is its own section's. In the smallest window too.
#[test]
fn the_highlighted_row_and_its_heading_stay_in_sight() {
    for style in looks() {
        for (width, height) in [(960.0, 600.0), (640.0, 320.0)] {
            let mut rt = three_movies(style);
            rt.set_viewport((width, height), 2.0);
            settle(&mut rt);
            let rows = listed(&rt.state).len();
            assert!(rows > 15, "longer than the list: {rows}");
            for (key, name) in [(Key::Down, "down"), (Key::Up, "up")] {
                for step in 0..rows + 3 {
                    rt.key(KeyEvent { key: key.clone(), mods: Mods::default() });
                    settle(&mut rt);
                    assert_selected_in_sight(&rt, &format!("{height} high, {name} {step}"));
                }
            }
        }
    }
}

/// Scrolled, a section's heading stays at the list's top while its rows go under it, and the next heading pushes it
/// out. A row under it takes no hover and no press.
#[test]
fn a_heading_stays_until_the_next_pushes_it_out_and_covers_its_rows() {
    for style in looks() {
        let mut rt = three_movies(style);
        let (list, shown) = drawn_list(&rt);
        let first = shown[0].2;
        let next = shown.iter().filter(|(heading, ..)| *heading).nth(1).expect("a second section").2;
        let [x, y, w, h] = list;
        let scroll = |rt: &mut Runtime<Phantom>, by: f32| {
            rt.wheel(x + w / 2.0, y + h / 2.0, -by);
            settle(rt);
            let (_, shown) = drawn_list(rt);
            let headings: Vec<[f32; 4]> = shown.iter().filter(|(heading, ..)| *heading).map(|(.., r)| *r).collect();
            (headings[0], headings[1])
        };
        // Well into the first section: its heading is at the top, over rows.
        let (stuck, _) = scroll(&mut rt, 100.0);
        assert!((stuck[1] - y).abs() < 0.5, "stuck at {y}: {stuck:?} (was {first:?})");
        let (_, shown) = drawn_list(&rt);
        // A point of the heading with a row under it.
        let (px, py) = (x + w / 2.0, y + 6.0);
        let under = shown.iter().any(|(heading, _, r)| !heading && r[1] <= py && r[1] + r[3] > py);
        assert!(under, "a row lies under it: {shown:?}");
        let before = (highlighted(&rt.state), status(&rt, 1), status(&rt, 5));
        rt.pointer_move(px, py);
        settle(&mut rt);
        rt.pointer_down(px, py);
        rt.frame(FRAME);
        rt.pointer_up(px, py);
        settle(&mut rt);
        assert!(rt.state.palette.is_open(), "the press reached no row");
        assert_eq!((highlighted(&rt.state), status(&rt, 1), status(&rt, 5)), before);
        // The second heading reaches the first and pushes it, edge to edge.
        let (pushed, pushing) = scroll(&mut rt, next[1] - y - stuck[3] / 2.0 - 100.0);
        assert!(pushed[1] < y - 1.0, "pushed up: {pushed:?}");
        assert!((pushed[1] + pushed[3] - pushing[1]).abs() < 0.5, "edge to edge: {pushed:?}, {pushing:?}");
    }
}
