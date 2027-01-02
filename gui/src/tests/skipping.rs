//! Remove and Delete of several torrents do what they can: they act on the selected torrents they
//! apply to and skip the rest, as Pause, Resume and Check do (GUIDELINES: An action applies to every
//! selected item). A torrent fetching its info has no files to delete, so Delete skips it and Remove
//! doesn't. What the menus, the notice and Undo say counts only the torrents that go; one Delete of
//! several is one ⌘Z.

use proto::{Action, Answer, TorrentCommand, TorrentRefusal};
use rune::{Key, KeyEvent, Mods};

use super::*;
use crate::commands::{InApp, OnTorrents};
use crate::model::selected_torrents;

/// An album (0, 1: two torrents downloading) and a magnet fetching its info, all three selected.
fn three_selected() -> (Runtime<Phantom>, crate::service::Probe, proto::TorrentId) {
    let service = with_an_album().info_after(f64::INFINITY);
    let probe = service.probe();
    let mut rt = app(service);
    rt.paste(MAGNET);
    settle(&mut rt);
    let fetching = rt.state.torrents.iter().find(|t| t.status == Status::FetchingInfo).expect("a torrent fetching info").id;
    tap(&mut rt, "rows/0");
    rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Default::default() } });
    settle(&mut rt);
    assert_eq!(selected_torrents(&rt.state.table).len(), 3, "all three selected");
    (rt, probe, fetching)
}

fn ids(rt: &Runtime<Phantom>) -> Vec<proto::TorrentId> {
    let mut ids: Vec<_> = rt.state.torrents.iter().map(|t| t.id).collect();
    ids.sort();
    ids
}

fn sent(probe: &crate::service::Probe, what: &TorrentCommand) -> Vec<Vec<proto::TorrentId>> {
    probe
        .commands()
        .into_iter()
        .filter(|(_, c)| c == what)
        .map(|(mut ids, _)| {
            ids.sort();
            ids
        })
        .collect()
}

/// ⌘⌫ deletes the two that have files and leaves the one fetching its info listed; the notice names
/// the two, and one ⌘Z brings both back.
#[test]
fn delete_of_several_deletes_those_it_applies_to_and_skips_the_rest() {
    let (mut rt, probe, fetching) = three_selected();
    shortcut(&mut rt, OnTorrents::Delete);
    assert_eq!(sent(&probe, &TorrentCommand::Delete), [vec![0, 1]], "never the one it was refused for");
    assert_eq!(ids(&rt), [fetching], "the skipped one stays in the list");
    assert_eq!(notice(&rt), Some("Deleted 2 torrents"));
    let named = rt.state.bar.newest().and_then(|n| n.more.as_ref()).map(|m| m.plain()).unwrap_or_default();
    assert!(named.contains('a') && named.contains("Album") && !named.contains("Big Buck Bunny"), "only those that went: {named}");

    shortcut(&mut rt, InApp::Undo);
    settle(&mut rt);
    assert_eq!(ids(&rt), [0, 1, fetching], "one ⌘Z brings both back");
}

/// Remove applies to all three (a torrent fetching its info is removed), so it takes all three.
#[test]
fn remove_of_several_removes_every_one_it_applies_to() {
    let (mut rt, probe, _) = three_selected();
    shortcut(&mut rt, OnTorrents::Remove);
    assert_eq!(sent(&probe, &TorrentCommand::Remove).len(), 1, "one request");
    assert!(rt.state.torrents.is_empty());
}

/// A Remove skips one the service refuses it for, and takes the others in one step.
#[test]
fn remove_of_several_skips_one_the_service_refuses() {
    let (mut rt, probe, fetching) = three_selected();
    rt.update(|s, _| {
        let refused =
            proto::Actions::new(|a| if a == Action::Remove { Answer::Refused { why: TorrentRefusal::Deleting } } else { Answer::Does });
        s.torrents.iter_mut().filter(|t| t.id == 1).for_each(|t| t.actions = refused.clone());
    });
    shortcut(&mut rt, OnTorrents::Remove);
    assert_eq!(sent(&probe, &TorrentCommand::Remove), [vec![0, fetching]], "not the one refused");
    assert!(ids(&rt).contains(&1));
}

/// The menus word Delete and Remove for the torrents that go: "Delete 2 torrents", "Remove 3 torrents".
#[test]
fn the_row_menu_and_the_palette_count_the_torrents_that_go() {
    let (mut rt, _, _) = three_selected();
    let menu = super::row_menu(&mut rt, 0);
    assert!(menu.iter().any(|l| l == concat!("Delete 2 torrents (files to the ", client::trash!(), ")")), "{menu:?}");
    assert!(menu.iter().any(|l| l == "Remove 3 torrents (keep files)"), "{menu:?}");
    let palette: Vec<String> = crate::model::palette::offered(&rt.state).into_iter().map(|e| e.label).collect();
    assert!(palette.iter().any(|l| l == concat!("Delete 2 torrents (files to the ", client::trash!(), ")")), "{palette:?}");
    assert!(palette.iter().any(|l| l == "Remove 3 torrents (keep files)"), "{palette:?}");
}
