//! Whether peers on the internet can reach this engine's listener (#9). A task takes what librqbit
//! tells of it ([`ListenerSignal`]: each connection in, and what came of each ask of the router
//! for the port) and, each minute, whether a torrent has peers and how this machine is connected;
//! [`machine`] decides. Nothing is asked of anyone outside, and nothing is kept: it's as long as
//! the engine, which restarts with another port or UPnP setting.

mod machine;

use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, SystemTime};

use librqbit::{ListenerSignal, PortForwardingOutcome as Outcome};
use tokio::sync::{mpsc, watch};
use tracing::info;

use machine::{Cause, Do, Event, Observed, Reach, State};

use super::Published;
use crate::platform::{self, Interface};

const MINUTE: Duration = Duration::from_secs(60);

/// How this machine is connected to the internet now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Network {
    address: IpAddr,
    /// Through a VPN, whose address is the one peers see: the router says nothing of it.
    vpn: bool,
}

impl Network {
    /// `None`: offline.
    fn now() -> Option<Self> {
        let address = local_address().ok()?;
        let vpn = platform::interfaces().iter().any(|i| i.tunnel && i.ip == address);
        Some(Self { address, vpn })
    }
}

/// The address this machine reaches the internet from. Connecting a UDP socket sends nothing, and
/// the one it's connected to is nobody's (RFC 5737).
fn local_address() -> std::io::Result<IpAddr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9))?;
    Ok(socket.local_addr()?.ip())
}

/// Whether a connection from `from` came over the internet, given this machine's `interfaces`.
fn from_internet(from: SocketAddr, interfaces: impl FnOnce() -> Vec<Interface>) -> bool {
    match from.ip().to_canonical() {
        IpAddr::V4(ip) => public(ip),
        // Global unicast, of another network than this machine's own.
        IpAddr::V6(ip) => {
            let network = |ip: std::net::Ipv6Addr| ip.to_bits() >> 64;
            let ours = |i: &Interface| matches!(i.ip, IpAddr::V6(own) if network(own) == network(ip));
            ip.segments()[0] & 0xe000 == 0x2000 && !interfaces().iter().any(ours)
        }
    }
}

/// Whether `ip` is an address on the internet, not one of a private network (a provider's, NAT64's
/// and the like too).
fn public(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    let shared = a == 100 && b & 0xc0 == 64;
    let special = a == 0 || (a == 192 && b == 0) || (a == 198 && b & 0xfe == 18) || a >= 224;
    !(ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_documentation() || shared || special)
}

/// Why peers likely can't reach this machine, after what the router `said` last.
fn likely(upnp: bool, vpn: bool, said: Option<Outcome>) -> Option<Cause> {
    if vpn {
        return None;
    }
    if !upnp {
        return Some(Cause::UpnpOff);
    }
    match said? {
        Outcome::NotSent(ErrorKind::HostUnreachable) if cfg!(target_os = "macos") => Some(Cause::LocalNetwork),
        Outcome::NotSent(_) => None,
        Outcome::NoAnswer => Some(Cause::NoRouter),
        Outcome::Refused => Some(Cause::Refused),
        Outcome::Forwarded { external_ip: Some(IpAddr::V4(ip)) } if !ip.is_unspecified() && !public(ip) => Some(Cause::NoPublicAddress),
        Outcome::Forwarded { .. } => None,
    }
}

/// Watches whether peers can reach the listener that tells `signals`, until its session stops.
pub fn start(upnp: bool, signals: mpsc::UnboundedReceiver<ListenerSignal>, snapshots: watch::Receiver<Published>) {
    let peers = move || snapshots.borrow().snapshot.torrents.iter().any(|t| t.live_peers > 0);
    tokio::spawn(Watch::new(upnp, peers, Network::now).run(signals));
}

struct Watch<P, N> {
    state: State,
    published: watch::Sender<Reach>,
    upnp: bool,
    /// What came of the last ask of the router on this network.
    said: Option<Outcome>,
    /// The last address this machine had.
    address: Option<IpAddr>,
    /// Whether some torrent has peers now.
    peers: P,
    network: N,
}

impl<P: Fn() -> bool, N: Fn() -> Option<Network>> Watch<P, N> {
    fn new(upnp: bool, peers: P, network: N) -> Self {
        Self { state: State::Unknown, published: watch::Sender::new(Reach::Unknown), upnp, said: None, address: None, peers, network }
    }

    async fn run(mut self, mut signals: mpsc::UnboundedReceiver<ListenerSignal>) {
        let mut minutes = tokio::time::interval_at(tokio::time::Instant::now() + MINUTE, MINUTE);
        // A machine that slept through some minutes wasn't online in them.
        minutes.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        self.address = (self.network)().map(|n| n.address);
        loop {
            tokio::select! {
                signal = signals.recv() => match signal {
                    Some(signal) => self.told(signal),
                    None => return,
                },
                _ = minutes.tick() => self.minute(),
            }
        }
    }

    fn told(&mut self, signal: ListenerSignal) {
        match signal {
            ListenerSignal::Accepted(from) if from_internet(from, platform::interfaces) => {
                self.observe(Observed::Incoming(SystemTime::now()));
            }
            ListenerSignal::Accepted(_) => {}
            ListenerSignal::PortForwarding(outcome) => self.said = Some(outcome),
        }
    }

    fn minute(&mut self) {
        // Offline, nothing can be told.
        let Some(Network { address, vpn }) = (self.network)() else { return };
        if self.address.replace(address).is_some_and(|before| before != address) {
            self.said = None;
            self.observe(Observed::Moved);
        }
        let cause = likely(self.upnp, vpn, self.said);
        self.observe(Observed::Minute { peers: (self.peers)(), cause });
    }

    fn observe(&mut self, observed: Observed) {
        let Ok(state) = machine::decide(&self.state, &Event::Observed(observed));
        self.state = state;
        let published = *self.published.borrow();
        if let Some(Do::Publish(reach)) = machine::next(&self.state, &published) {
            // Not at each connection.
            if std::mem::discriminant(&reach) != std::mem::discriminant(&published) {
                info!(?reach, "reachable from the internet");
            }
            self.published.send_replace(reach);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    const HOME: Network = Network { address: IpAddr::V4(Ipv4Addr::new(192, 168, 1, 5)), vpn: false };
    const PEER: &str = "203.1.2.3:5000";
    const HARD: Reach = Reach::Hard { cause: Cause::NoRouter };

    /// The task over a pretend machine, on paused time: its network and whether its torrents have
    /// peers, for a test to change.
    struct Rig {
        signals: mpsc::UnboundedSender<ListenerSignal>,
        published: watch::Receiver<Reach>,
        network: Arc<Mutex<Option<Network>>>,
        peers: Arc<Mutex<bool>>,
        task: tokio::task::JoinHandle<()>,
    }

    impl Rig {
        async fn start(upnp: bool) -> Self {
            let (signals, told) = mpsc::unbounded_channel();
            let (network, peers) = (Arc::new(Mutex::new(Some(HOME))), Arc::new(Mutex::new(true)));
            let (now, any) = (network.clone(), peers.clone());
            let watch = Watch::new(upnp, move || *any.lock().unwrap(), move || *now.lock().unwrap());
            let published = watch.published.subscribe();
            let task = tokio::spawn(watch.run(told));
            let rig = Self { signals, published, network, peers, task };
            // Its clock starts with the test's.
            settle().await;
            rig
        }

        fn router(&self, said: Outcome) {
            self.signals.send(ListenerSignal::PortForwarding(said)).unwrap();
        }

        fn connection(&self, from: &str) {
            self.signals.send(ListenerSignal::Accepted(from.parse().unwrap())).unwrap();
        }

        fn connected(&self, network: Option<Network>) {
            *self.network.lock().unwrap() = network;
        }

        async fn after(&self, minutes: u32) -> Reach {
            for _ in 0..minutes {
                tokio::time::advance(MINUTE).await;
                settle().await;
            }
            settle().await;
            *self.published.borrow()
        }
    }

    /// Lets the task do all it can without time passing.
    async fn settle() {
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_hour_with_peers_a_cause_and_no_connection_is_hard_to_reach() {
        let rig = Rig::start(true).await;
        rig.router(Outcome::NoAnswer);
        assert_eq!(rig.after(59).await, Reach::Unknown);
        assert_eq!(rig.after(1).await, HARD);
        // Another cause takes its place, and none takes it away.
        rig.router(Outcome::Refused);
        assert_eq!(rig.after(1).await, Reach::Hard { cause: Cause::Refused });
        rig.router(Outcome::Forwarded { external_ip: None });
        assert_eq!(rig.after(1).await, Reach::Unknown);
    }

    #[tokio::test(start_paused = true)]
    async fn with_no_cause_it_stays_silent() {
        let rig = Rig::start(true).await;
        assert_eq!(rig.after(120).await, Reach::Unknown, "the router said nothing yet");
        rig.router(Outcome::Forwarded { external_ip: Some([203, 1, 2, 3].into()) });
        assert_eq!(rig.after(120).await, Reach::Unknown);
    }

    #[tokio::test(start_paused = true)]
    async fn only_minutes_with_peers_and_online_count() {
        let rig = Rig::start(false).await;
        *rig.peers.lock().unwrap() = false;
        assert_eq!(rig.after(120).await, Reach::Unknown);
        *rig.peers.lock().unwrap() = true;
        assert_eq!(rig.after(30).await, Reach::Unknown);
        rig.connected(None);
        assert_eq!(rig.after(120).await, Reach::Unknown);
        // Back on the same network, as after a sleep: the minutes before still count.
        rig.connected(Some(HOME));
        assert_eq!(rig.after(29).await, Reach::Unknown);
        assert_eq!(rig.after(1).await, Reach::Hard { cause: Cause::UpnpOff });
    }

    #[tokio::test(start_paused = true)]
    async fn a_connection_from_the_internet_makes_it_reachable_for_good() {
        let rig = Rig::start(true).await;
        rig.router(Outcome::NoAnswer);
        for local in ["192.168.1.9:5000", "[::ffff:10.0.0.1]:5000", "100.64.0.1:5000", "[fe80::1]:5000"] {
            rig.connection(local);
        }
        assert_eq!(rig.after(60).await, HARD, "a local one proves nothing");
        rig.connection(PEER);
        assert!(matches!(rig.after(0).await, Reach::Reachable { .. }));
        assert!(matches!(rig.after(120).await, Reach::Reachable { .. }));
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_address_starts_over() {
        let rig = Rig::start(true).await;
        rig.connection(PEER);
        assert!(matches!(rig.after(1).await, Reach::Reachable { .. }));
        let cafe = Network { address: [10, 0, 0, 7].into(), vpn: false };
        rig.connected(Some(cafe));
        assert_eq!(rig.after(1).await, Reach::Unknown);
        rig.router(Outcome::NoAnswer);
        assert_eq!(rig.after(60).await, HARD);
        // A VPN: the router's answers mean nothing.
        rig.connected(Some(Network { address: [10, 8, 0, 2].into(), vpn: true }));
        rig.router(Outcome::NoAnswer);
        assert_eq!(rig.after(120).await, Reach::Unknown);
        rig.connection(PEER);
        assert!(matches!(rig.after(0).await, Reach::Reachable { .. }));
    }

    #[tokio::test(start_paused = true)]
    async fn it_ends_with_the_session() {
        let Rig { signals, task, .. } = Rig::start(true).await;
        drop(signals);
        task.await.unwrap();
    }

    #[test]
    fn a_cause_is_what_the_router_said() {
        let said = |outcome| likely(true, false, Some(outcome));
        let forwarded = |ip: [u8; 4]| said(Outcome::Forwarded { external_ip: Some(ip.into()) });
        assert_eq!(said(Outcome::NotSent(ErrorKind::HostUnreachable)), cfg!(target_os = "macos").then_some(Cause::LocalNetwork));
        assert_eq!(said(Outcome::NotSent(ErrorKind::NetworkUnreachable)), None);
        assert_eq!(said(Outcome::NoAnswer), Some(Cause::NoRouter));
        assert_eq!(said(Outcome::Refused), Some(Cause::Refused));
        assert_eq!(forwarded([192, 168, 0, 2]), Some(Cause::NoPublicAddress));
        assert_eq!(forwarded([100, 72, 0, 2]), Some(Cause::NoPublicAddress));
        assert_eq!(forwarded([0, 0, 0, 0]), None, "it has none yet");
        assert_eq!(forwarded([203, 1, 2, 3]), None);
        assert_eq!(likely(false, false, Some(Outcome::NoAnswer)), Some(Cause::UpnpOff));
        assert_eq!(likely(false, true, None), None);
    }

    #[test]
    fn an_ipv6_peer_on_this_machines_own_network_is_local() {
        let own = || vec![Interface { ip: "2a02:1:2:3::5".parse().unwrap(), tunnel: false }];
        let from = |ip: &str| from_internet(SocketAddr::new(ip.parse().unwrap(), 5000), own);
        assert!(!from("2a02:1:2:3::9"));
        assert!(from("2a02:1:2:4::9"));
        assert!(!from("fd00::1"));
        assert!(!from("::1"));
    }

    /// The real machine's: loopback is among its interfaces, and isn't a tunnel.
    #[test]
    fn the_interfaces_list_loopback() {
        let loopback = Interface { ip: Ipv4Addr::LOCALHOST.into(), tunnel: false };
        assert!(platform::interfaces().contains(&loopback));
    }
}
