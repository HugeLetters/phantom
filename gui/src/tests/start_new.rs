//! *Start new torrents* off (#1962): an added torrent waits as Paused, its files listed and not on disk, until it's
//! resumed, whatever it was added from.

use proto::{Priority, Setting, Status, TorrentCommand};
use rune::Runtime;

use super::{app, settle, wait};
use crate::model::{self, Phantom};
use crate::service::{AddRequest, MemoryService};

const MAGNET: &str = "magnet:?xt=urn:btih:00000000000000000000000000000000000000aa&dn=Big+Buck+Bunny";

fn start_new(rt: &mut Runtime<Phantom>, on: bool) {
    rt.update(move |s, _| model::send_setting(s, Setting::StartNewTorrents(Some(on)), |_| {}));
    wait(rt, 0.5);
}

fn add(rt: &mut Runtime<Phantom>, requests: Vec<AddRequest>) {
    rt.update(move |s, _| model::add(s, requests.clone(), Vec::new()));
    settle(rt);
}

fn command(rt: &mut Runtime<Phantom>, id: u64, command: TorrentCommand) {
    rt.update(move |s, _| model::command(&mut *s.service, &[id], command.clone()));
    wait(rt, 0.5);
}

fn status(rt: &Runtime<Phantom>, name: &str) -> (u64, Status) {
    let torrent = rt.state.torrents.iter().find(|t| t.display_name() == name).expect("listed");
    (torrent.id, torrent.status.clone())
}

#[test]
fn added_torrents_wait_paused_with_their_files_listed_until_resumed() {
    let mut rt = app(MemoryService::new());
    wait(&mut rt, 0.5);
    start_new(&mut rt, false);
    add(&mut rt, vec![AddRequest::File("/tmp/one.torrent".into()), AddRequest::File("/tmp/two.torrent".into())]);
    add(&mut rt, vec![AddRequest::link(MAGNET).expect("a link")]);
    assert_eq!(super::notice(&rt), Some("Added the torrent"));
    assert_eq!(status(&rt, "Big Buck Bunny").1, Status::FetchingInfo, "its files are still to come");
    wait(&mut rt, 10.0);
    let ids = ["one", "two", "Big Buck Bunny"].map(|name| {
        let (id, status) = status(&rt, name);
        assert_eq!(status, Status::Paused, "{name}");
        id
    });
    rt.update(move |s, _| s.table.select(ids[0].to_string()));
    wait(&mut rt, 0.5);
    let file = |rt: &Runtime<Phantom>| rt.state.pane.details.as_ref().expect("its details").files[0].clone();
    assert!(!file(&rt).on_disk && !file(&rt).missing, "listed, nothing made: {:?}", file(&rt));

    // Off and back while it waits: still nothing.
    for priority in [Priority::Off, Priority::Normal] {
        command(&mut rt, ids[0], TorrentCommand::SetPriority { files: vec![0], priority });
        assert_eq!((file(&rt).priority, file(&rt).on_disk, file(&rt).missing), (priority, false, false));
    }
    command(&mut rt, ids[0], TorrentCommand::Resume);
    assert_eq!(status(&rt, "one").1, Status::Downloading);
    assert!(file(&rt).on_disk, "made as it starts");
    command(&mut rt, ids[1], TorrentCommand::SetPriority { files: vec![0], priority: Priority::Off });
    command(&mut rt, ids[1], TorrentCommand::Resume);
    rt.update(move |s, _| s.table.select(ids[1].to_string()));
    wait(&mut rt, 0.5);
    assert!(!file(&rt).on_disk, "set Off before it started");

    // On again: new ones start, those waiting wait.
    start_new(&mut rt, true);
    add(&mut rt, vec![AddRequest::File("/tmp/three.torrent".into())]);
    wait(&mut rt, 0.5);
    assert_eq!(status(&rt, "three").1, Status::Downloading);
    assert_eq!(status(&rt, "Big Buck Bunny").1, Status::Paused);
}
