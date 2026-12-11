//! The fake gives a URL to stream from for the files the engine would (`lifecycle::streaming`), for every
//! state a torrent can be in.

use ::machine::Every;
use lifecycle::{State, streaming};
use proto::{Priority, TorrentRefusal};

use super::{Failure, MemoryService, Refusal, Service};
use crate::tests::torrent;

#[test]
fn the_fake_streams_what_the_engine_does() {
    for state in State::every() {
        for priority in Priority::ALL {
            for whole in [false, true] {
                let mut fake = MemoryService::new().with_torrents(vec![torrent(0, "Film.mkv")]);
                fake.machines.get_mut(&0).expect("listed").state = state.clone();
                let file = &mut fake.files.get_mut(&0).expect("it has info")[0];
                file.priority = priority;
                file.progress_bytes = Some(if whole { file.size_bytes } else { file.size_bytes / 2 });
                let expected = streaming::opens(&state, &streaming::File { path: &file.path, priority, whole });
                // Refused, being deleted: it isn't listed then.
                assert_eq!(matches!(fake.stream_url(0, 0), Ok(Some(_))), expected, "{state:?} {priority:?} whole: {whole}");
            }
        }
    }
}

#[test]
fn the_fake_refuses_a_file_there_isnt() {
    let mut fake = MemoryService::new().with_torrents(vec![torrent(0, "Film.mkv")]);
    assert_eq!(fake.stream_url(0, 1), Err(TorrentRefusal::NoFile { index: 1 }));
    assert_eq!(fake.stream_url(7, 0), Err(TorrentRefusal::NotInList));
    // Answered as any request is.
    let before = fake.incoming.len();
    fake.stream(
        7,
        0,
        Box::new(|_, url, _| assert!(matches!(url, Err(Failure::Refused(Refusal::Torrent { why: TorrentRefusal::NotInList, .. }))))),
    );
    assert_eq!(fake.incoming.len(), before + 1);
}
