//! The keys while a menu is open (#612): a key the open menu shows beside an item runs that item on
//! the menu's selection and closes the menu, as AppKit's menus do; any other shortcut does nothing
//! and leaves it open. A dialog (the clash dialog) takes none. The main menu (☰): `band`.

use proto::AbsolutePath;

use super::files::{album, selected};
use super::*;
use crate::commands::{Command, OnFiles};
use crate::menu::Open;
use crate::menu_bar::{self, Around, Pick};
use crate::model::palette;
use crate::platform::{Show, Shown};
use crate::ui::Entry;

fn menu_closed(rt: &Runtime<Phantom>, menu: &str) -> bool {
    drawn_menu(rt, menu).is_none() && !rt.state.menu.is_open()
}

/// ⌘C with the row menu open copies the magnet link of the menu's selection, the key it shows
/// beside Copy magnet link, and closes the menu.
#[test]
fn a_key_the_row_menu_shows_runs_its_item_and_closes_the_menu() {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "A"), torrent(1, "B")]));
    tap(&mut rt, "rows/0");
    right_click_row(&mut rt, 1);
    assert!(drawn_menu(&rt, "row-menu").is_some(), "the row menu is open");
    shortcut(&mut rt, OnTorrents::CopyMagnet);
    assert_eq!(rt.copy_request.take().as_deref(), Some(format!("magnet:?xt=urn:btih:{:040x}&dn=B", 1).as_str()), "the menu's torrent, B");
    assert!(menu_closed(&rt, "row-menu"), "the menu closes");
}

/// A shortcut the open menu doesn't show does nothing, and the menu stays open: ⌘P in the row menu,
/// ⌘C in the columns menu.
#[test]
fn a_key_the_open_menu_does_not_show_does_nothing() {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "A")]));
    tap(&mut rt, "rows/0");
    right_click_row(&mut rt, 0);
    shortcut(&mut rt, InApp::Palette);
    assert!(!rt.state.palette.is_open(), "no palette");
    assert!(drawn_menu(&rt, "row-menu").is_some(), "the row menu stays open");

    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    let (x, y) = rt.find("table/header/name/inner/title/place").expect("the header");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    assert!(drawn_menu(&rt, "columns-menu").is_some(), "the columns menu is open");
    shortcut(&mut rt, OnTorrents::CopyMagnet);
    assert!(rt.copy_request.take().is_none(), "nothing copied");
    assert!(drawn_menu(&rt, "columns-menu").is_some(), "the columns menu stays open");
}

/// ⌘O with the file menu open opens the menu's file, not the torrent, and closes the menu.
#[test]
fn a_key_the_file_menu_shows_runs_its_item_on_its_file() {
    let mut rt = selected(album([false; 3], [false; 3], None), 1, 1);
    let shown = Shown::default();
    rt.state.desktop = Box::new(shown.clone());
    let folder = rt.state.pane.details.as_ref().unwrap().location.to_path_buf();
    let (x, y) = rt.find("files/viewport/rows/1/path").expect("file row 1");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    assert!(drawn_menu(&rt, "file-menu").is_some(), "the file menu is open");
    shortcut(&mut rt, OnFiles::Open);
    assert_eq!(shown.all(), [(folder.join("02 Song.flac"), Show::Open)]);
    assert!(menu_closed(&rt, "file-menu"), "the menu closes");
}

/// A torrent another client removed while it was selected: the selection still names it, but no
/// command is offered for it (`Command::offer`), so ⌫, ⌘⌫ and ⌘C send and copy nothing, as the row
/// menu and the palette offer nothing.
#[test]
fn the_keys_offer_nothing_for_a_selected_torrent_gone_from_the_list() {
    let service = MemoryService::new().with_torrents(vec![torrent(0, "A"), torrent(1, "B")]);
    let probe = service.probe();
    let mut rt = app(service);
    tap(&mut rt, "rows/1");
    rt.update(|s, _| crate::model::command(&mut *s.service, &[1], proto::TorrentCommand::Remove));
    settle(&mut rt);
    assert!(rt.state.torrents.iter().all(|t| t.id != 1), "gone from the list");
    assert_eq!(crate::model::selected_torrents(&rt.state.table), [1], "and still selected");
    let sent = probe.commands().len();
    for command in [OnTorrents::Remove, OnTorrents::Delete, OnTorrents::CopyMagnet] {
        shortcut(&mut rt, command);
    }
    assert_eq!(probe.commands()[sent..], [], "no key sent a command");
    assert!(rt.copy_request.take().is_none(), "nothing copied");
}

/// With the clash dialog up, no shortcut runs: ⌘C copies nothing.
#[test]
fn with_the_clash_dialog_open_no_shortcut_runs() {
    let service = MemoryService::new().with_torrents(vec![torrent(0, "Album")]).holding_all("/Films");
    let mut rt = app(service);
    tap(&mut rt, "rows/0");
    wait(&mut rt, 0.5);
    rt.update(|s, _| crate::model::moving::start(s, vec![0], AbsolutePath::new("/Films").unwrap()));
    settle(&mut rt);
    assert!(rt.state.moving.dialog().is_some(), "the clash dialog is up");
    shortcut(&mut rt, OnTorrents::CopyMagnet);
    assert!(rt.copy_request.take().is_none(), "nothing copied");
    assert!(rt.state.moving.dialog().is_some(), "the dialog stays");
}

/// Where a key is pressed: what's selected, and what has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq)]
enum At {
    Running,
    Paused,
    /// Every torrent selected, the keyboard on a running one or on a paused one.
    MixedOnRunning,
    MixedOnPaused,
    /// The running torrent selected, the file list or the link field focused.
    Files,
    Field,
}

const EVERYWHERE: [At; 6] = [At::Running, At::Paused, At::MixedOnRunning, At::MixedOnPaused, At::Files, At::Field];

/// Album, running, with three files, and Beta, paused; as `at` says.
fn window(at: At) -> (Runtime<Phantom>, Probe) {
    let mut beta = torrent(2, "Beta");
    beta.status = Status::Paused;
    let files = |index: usize| File {
        original: None,
        index,
        path: format!("0{index}.flac").into(),
        size_bytes: MIB,
        progress_bytes: Some(0),
        priority: Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: true,
        too_big: None,
    };
    let service = MemoryService::new().with_torrents(vec![torrent(1, "Album"), beta]).with_files(1, (0..3).map(files).collect());
    let probe = service.probe();
    let mut rt = app(service);
    let (first, both) = match at {
        At::Running | At::Files | At::Field => (1, false),
        At::Paused => (2, false),
        At::MixedOnRunning => (1, true),
        At::MixedOnPaused => (2, true),
    };
    tap(&mut rt, &format!("rows/{first}"));
    if both {
        rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Mods::default() } });
    }
    settle(&mut rt);
    match at {
        At::Files => tap(&mut rt, "files/viewport/rows/0"),
        At::Field => tap(&mut rt, "magnet-field"),
        At::Running | At::Paused | At::MixedOnRunning | At::MixedOnPaused => {}
    }
    settle(&mut rt);
    (rt, probe)
}

/// The commands sent, the text copied, what's shown in Finder, whether the palette opens, and the zoom.
type Done = (Vec<(Vec<TorrentId>, TorrentCommand)>, Option<String>, Vec<(std::path::PathBuf, Show)>, bool, f32);

/// What `act` does `at` there.
fn done(at: At, act: impl FnOnce(&mut Runtime<Phantom>)) -> Done {
    let (mut rt, probe) = window(at);
    let shown = finder(&mut rt);
    act(&mut rt);
    settle(&mut rt);
    let copied = rt.copy_request.take().as_deref().map(str::to_owned);
    (probe.commands(), copied, shown.all(), rt.state.palette.is_open(), rt.zoom())
}

/// The commands the entries of a menu are, whether each can be picked, and the key it shows.
fn commands_in(entries: &[Entry], out: &mut Vec<(Command, bool, Option<String>)>) {
    for entry in entries {
        match entry {
            Entry::Choice { id, hint, .. } | Entry::Disabled { id, hint, .. } => {
                let of_a_kind = |c: &Command| matches!(c, Command::Torrents(_) | Command::App(_)) && c.spec().id == id;
                let on = matches!(entry, Entry::Choice { .. });
                out.extend(Command::all().find(of_a_kind).map(|c| (c, on, hint.clone())));
            }
            Entry::Sub { entries, .. } => commands_in(entries, out),
            Entry::Separator => {}
        }
    }
}

/// Wherever a command is listed, it shows its key exactly where pressing that key does what picking it
/// does: whatever is selected, and whatever has the keyboard. So a key can't be left out of a menu, nor
/// shown where it does something else.
#[test]
fn a_command_shows_its_key_exactly_where_the_key_does_it() {
    let main = Around { front: Some(Which::Main), panel: false };
    for at in EVERYWHERE {
        let (rt, _) = window(at);
        let s = &rt.state;
        let mut listed: Vec<(&str, Command, bool, Option<String>)> = Vec::new();
        for own in menu_bar::build(s, main).iter().flat_map(menu_bar::Menu::own) {
            let hint = match own.keys {
                menu_bar::Keys::None => None,
                menu_bar::Keys::Matched(k) | menu_bar::Keys::Shown(k) => Some(k.hint()),
            };
            match own.pick {
                Pick::Torrents(c, _) => listed.push(("the menu bar", c.into(), own.enabled, hint)),
                Pick::App(c) => listed.push(("the menu bar", c.into(), own.enabled, hint)),
                _ => {}
            }
        }
        // These take the keyboard as they open, and give it back to the torrent list.
        if !matches!(at, At::Files | At::Field) {
            let mut menus = [("the row menu", Vec::new()), ("the main menu", Vec::new())];
            commands_in(&crate::views::row_menu::drawn(s, Open::Row { id: 1, at: (0.0, 0.0) }), &mut menus[0].1);
            commands_in(&crate::views::main_menu::drawn(s), &mut menus[1].1);
            listed.extend(menus.into_iter().flat_map(|(menu, items)| items.into_iter().map(move |(c, on, hint)| (menu, c, on, hint))));
            listed.extend(palette::entries(s).into_iter().filter_map(|e| match e.kind {
                palette::Kind::Action(c) => Some(("the palette", c, true, e.hint)),
                _ => None,
            }));
        }
        let mut right: Vec<(Command, Option<String>)> = Vec::new();
        for (surface, command, on, hint) in listed {
            if !right.iter().any(|(c, _)| *c == command) {
                let key = command.spec().keys.first();
                let does = key.filter(|key| {
                    let picked = done(at, |rt| {
                        rt.update(move |s, tx| match command {
                            Command::Torrents(c) if on => {
                                crate::model::look_at_disk(s);
                                crate::commands::run_on_torrents(s, c, &crate::model::selection(s), tx)
                            }
                            Command::App(c) if on => crate::commands::run_in_app(s, c, tx),
                            _ => {}
                        })
                    });
                    picked == done(at, |rt| rt.key(key.event()))
                });
                right.push((command, does.map(|k| k.hint())));
            }
            let want = &right.iter().find(|(c, _)| *c == command).expect("just found out").1;
            assert_eq!(&hint, want, "{command:?} in {surface}, {at:?}");
        }
    }
}

/// Every key the main window or its torrent list answers to is a command's, declared with it, or one of
/// the four that aren't, each with its reason in `shortcuts`' doc.
#[test]
fn every_key_the_window_answers_to_is_a_commands() {
    let letters = ('a'..='z').chain('0'..='9').chain([',', '.', '/', '+', '-', '=']);
    let with_cmd =
        letters.flat_map(|c| [false, true].map(|shift| crate::shortcuts::chord(crate::shortcuts::Named::Letter(c), true, shift).event()));
    let plain = [
        Key::Enter,
        Key::Backspace,
        Key::Delete,
        Key::Escape,
        Key::Tab,
        Key::Up,
        Key::Down,
        Key::Left,
        Key::Right,
        Key::Home,
        Key::End,
        Key::PageUp,
        Key::PageDown,
    ]
    .into_iter()
    .chain(('a'..='z').chain([' ']).map(|c| Key::Text(c.to_string())));
    let mut others = std::collections::BTreeSet::new();
    let (mut rt, _) = window(At::Running);
    for ev in with_cmd.chain(plain.map(|key| KeyEvent { key, mods: Mods::default() })) {
        let answered = Rc::new(std::cell::Cell::new(false));
        let (told, pressed) = (answered.clone(), ev.clone());
        rt.update(move |s, tx| told.set(shortcuts::on_list_key(s, &pressed, tx) || on_key(s, &pressed, tx)));
        if !answered.get() {
            continue;
        }
        (rt, _) = window(At::Running);
        if !Command::all().any(|c| c.spec().keys.iter().any(|k| k.matches(&ev))) {
            // These answer with ⇧ too.
            others.insert(format!("{:?}", ev.key));
        }
    }
    assert_eq!(others.into_iter().collect::<Vec<_>>(), ["Command(',')", "Command('q')", "Command('w')", "Escape"]);
}

/// Space with the row menu open: on an item the keyboard is on, that item, as in macOS's menus, not the
/// one that shows Space; on none, the one that shows it, as any key the menu shows.
#[test]
fn space_in_the_row_menu_picks_the_item_the_keyboard_is_on_else_the_one_that_shows_it() {
    let picks = |at: At, down: usize| {
        let (mut rt, probe) = window(at);
        right_click_row(&mut rt, if at == At::MixedOnPaused { 2 } else { 1 });
        for _ in 0..down {
            rt.key(KeyEvent { key: Key::Down, mods: Mods::default() });
            settle(&mut rt);
        }
        shortcut(&mut rt, OnTorrents::Pause);
        assert!(menu_closed(&rt, "row-menu"), "{at:?}, {down} down: the menu closes");
        probe.commands().into_iter().map(|(_, sent)| sent).collect::<Vec<_>>()
    };
    use TorrentCommand::{Check, Pause, Resume};
    // Pause, Check, … with one running; Resume, Pause, Check, … with every torrent selected.
    assert_eq!([0, 1, 2].map(|down| picks(At::Running, down)), [[Pause], [Pause], [Check]]);
    assert_eq!([0, 1, 2, 3].map(|down| picks(At::MixedOnRunning, down)), [[Pause], [Resume], [Pause], [Check]]);
    assert_eq!([0, 1, 2, 3].map(|down| picks(At::MixedOnPaused, down)), [[Resume], [Resume], [Pause], [Check]]);
}
