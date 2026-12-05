//! Cancel Check, Cancel Move and Download Over Them are left out of the menu bar, the main menu (☰)
//! and the row menu while they don't apply, and listed, enabled, while they do (#711); every other
//! command that can't be done stays greyed in the menu bar, so its menus keep their shape.

use super::*;
use crate::commands::{Command, Context, Focus};
use crate::menu::Open;
use crate::menu_bar::{Around, Menu, build};
use crate::ui::Entry;

const MAIN: Around = Around { front: Some(Which::Main), panel: false };

/// The three that hide, with the action that makes each apply.
const HIDING: [(OnTorrents, Action); 3] = [
    (OnTorrents::CancelCheck, Action::CancelCheck),
    (OnTorrents::CancelMove, Action::CancelMove),
    (OnTorrents::DownloadOver, Action::DownloadOver),
];

/// Torrent 1 selected, doing exactly `does`.
fn selected_doing(does: &[Action]) -> Runtime<Phantom> {
    let t = |id, name: &str| crate::scenes::t(id, name, Status::Downloading, 10, 100, 0, 0, 0);
    let mut rt = app(MemoryService::new().with_torrents(vec![t(1, "Album"), t(2, "Beta")]));
    settle(&mut rt);
    tap(&mut rt, "rows/1");
    settle(&mut rt);
    set_actions(&mut rt, does);
    rt
}

/// What the service lists as torrent 1's actions, set directly: the menus read the listing as it is.
fn set_actions(rt: &mut Runtime<Phantom>, does: &[Action]) {
    let does = does.to_vec();
    let answer =
        |a: Action| if does.contains(&a) { proto::Answer::Does } else { proto::Answer::DoesNothing { why: proto::Why::AlreadyStopped } };
    let torrent = rt.state.torrents.iter_mut().find(|t| t.id == 1).expect("listed");
    torrent.actions = proto::Actions::new(answer);
}

/// The menu bar's Torrent menu: each item's id, and whether it's enabled.
fn bar(s: &Phantom) -> Vec<(String, bool)> {
    let menus = build(s, MAIN);
    menus.iter().find(|m| m.name == "Torrent").map(Menu::own).expect("a menu").map(|o| (o.id.clone(), o.enabled)).collect()
}

/// The main menu's Torrent submenu: each item's id, and whether it's enabled.
fn main_menu(s: &Phantom) -> Vec<(String, bool)> {
    fn leaves(entries: &[Entry], out: &mut Vec<(String, bool)>) {
        for entry in entries {
            match entry {
                Entry::Choice { id, .. } => out.push((id.to_string(), true)),
                Entry::Disabled { id, .. } => out.push((id.to_string(), false)),
                Entry::Sub { id, entries, .. } if id.starts_with("menu:Torrent") => leaves(entries, out),
                Entry::Sub { .. } | Entry::Title(_) | Entry::Separator => {}
            }
        }
    }
    let mut out = Vec::new();
    leaves(&crate::views::main_menu::drawn(s), &mut out);
    out
}

/// The row menu of torrent 1: each item's id, and whether it's enabled.
fn row(s: &Phantom) -> Vec<(String, bool)> {
    let entries = crate::views::row_menu::drawn(s, Open::Row { id: 1, at: (0.0, 0.0) });
    entries
        .iter()
        .filter_map(|e| match e {
            Entry::Choice { id, .. } | Entry::Sub { id, .. } => Some((id.to_string(), true)),
            Entry::Disabled { id, .. } => Some((id.to_string(), false)),
            Entry::Title(_) | Entry::Separator => None,
        })
        .collect()
}

fn state(menu: &[(String, bool)], id: &str) -> Option<bool> {
    menu.iter().find(|(i, _)| i == id).map(|(_, on)| *on)
}

#[test]
fn each_is_left_out_when_it_does_not_apply_and_listed_enabled_when_it_does() {
    for (command, action) in HIDING {
        let id = command.spec().id;
        let rt = selected_doing(&[Action::Pause, Action::Check, Action::Remove]);
        for (place, menu) in [("menu bar", bar(&rt.state)), ("main menu", main_menu(&rt.state)), ("row menu", row(&rt.state))] {
            assert_eq!(state(&menu, id), None, "{id} is absent from the {place} when it doesn't apply: {menu:?}");
        }
        let rt = selected_doing(&[Action::Pause, Action::Check, Action::Remove, action]);
        for (place, menu) in [("menu bar", bar(&rt.state)), ("main menu", main_menu(&rt.state)), ("row menu", row(&rt.state))] {
            assert_eq!(state(&menu, id), Some(true), "{id} is enabled in the {place} when it applies: {menu:?}");
        }
    }
}

#[test]
fn what_cannot_be_done_otherwise_stays_greyed_in_the_menu_bar() {
    let rt = selected_doing(&[Action::Resume, Action::Remove]);
    let (bar, main) = (bar(&rt.state), main_menu(&rt.state));
    for id in ["check", "rename", "delete", "move"] {
        assert_eq!((state(&bar, id), state(&main, id)), (Some(false), Some(false)), "{id} is greyed, not left out");
    }
    assert_eq!(state(&bar, "resume"), Some(true));
}

/// Behind a dialog nothing applies, but a command that hides is judged as if the window were in
/// front: the menu keeps its shape while something modal is up.
#[test]
fn a_modal_greys_what_applies_and_does_not_make_it_vanish() {
    let mut rt = selected_doing(&[Action::Pause, Action::CancelCheck]);
    assert_eq!(state(&bar(&rt.state), "cancel-check"), Some(true));
    rt.state.moving = crate::model::moving::Moving::showing(crate::model::moving::Clash {
        id: 1,
        name: "Album".into(),
        to: proto::AbsolutePath::new("/Films").unwrap(),
        files: vec![proto::AbsolutePath::new("/Films/Album/a").unwrap()],
        remaining: 0,
        at: 1,
        of: 1,
        apply_to_rest: false,
        renames: None,
        other: None,
        renaming: None,
        explained: None,
    });
    assert_eq!(state(&bar(&rt.state), "cancel-check"), Some(false), "greyed behind the dialog");
}

#[test]
fn a_separator_left_with_nothing_on_a_side_goes() {
    let rt = selected_doing(&[Action::Pause]);
    let menus = build(&rt.state, MAIN);
    let items = &menus.iter().find(|m| m.name == "Torrent").expect("a menu").items;
    let seps = |i: usize| matches!(items[i], crate::menu_bar::Item::Separator);
    assert!(!seps(0) && !seps(items.len() - 1));
    assert!((1..items.len()).all(|i| !(seps(i) && seps(i - 1))));
    let ctx = Context::main(&rt.state, Focus::List);
    assert!(!Command::from(OnTorrents::CancelCheck).listed_in_bar(&ctx));
}
