//! A peer that resets before it's accepted holds up no other (#1475). On macOS, for a listener on
//! IPv6 as Phantom's is, accepting it fails, and librqbit paused accepting for 10 s after each.
//! Elsewhere such an accept succeeds, so this can only fail there.

use std::net::Ipv6Addr;

use librqbit::{ListenerOptions, ListenerSignal, Session, SessionOptions};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc::unbounded_channel;

use super::*;

#[tokio::test]
async fn a_peer_behind_reset_ones_is_served_at_once() {
    let dir = temp();
    let (signals, mut told) = unbounded_channel();
    let options = SessionOptions {
        dht: None,
        disable_trackers: true,
        disable_local_service_discovery: true,
        listen: Some(ListenerOptions {
            listen_addr: (Ipv6Addr::LOCALHOST, 0).into(),
            signals: Some(signals),
            max_pending_incoming_handshake_checks: 1,
            ..Default::default()
        }),
        ..Default::default()
    };
    let session = Session::new_with_opts(dir.path().join("downloads"), options).await.unwrap();
    let listener = session.listen_addr().unwrap();

    // It takes the only place, so the next ones wait in the queue until it goes.
    let first = TcpStream::connect(listener).await.unwrap();
    let from = first.local_addr().unwrap();
    assert_eq!(told.recv().await, Some(ListenerSignal::Accepted(from)));
    for _ in 0..3 {
        TcpStream::connect(listener).await.unwrap().set_zero_linger().unwrap();
    }
    let mut live = TcpStream::connect(listener).await.unwrap();
    let from = live.local_addr().unwrap();
    drop(first);

    let served = async {
        // The reset ones come with no address: told of one, this tests nothing.
        assert_eq!(told.recv().await, Some(ListenerSignal::Accepted(from)));
        // A handshake for a torrent the session doesn't have: it lets the peer go.
        let mut hello = b"\x13BitTorrent protocol".to_vec();
        hello.extend([7; 48]);
        live.write_all(&hello).await.unwrap();
        assert_eq!(live.read(&mut [0; 100]).await.unwrap(), 0);
    };
    // A pause after each reset one would take 30 s.
    tokio::time::timeout(Duration::from_secs(15), served).await.expect("the live peer waits behind the reset ones");
    session.stop().await;
}
