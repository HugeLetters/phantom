//! UPnP (#818): asks the router to forward the listening port to Phantom, as librqbit's own
//! forwarder did (now off), and says why it can't, while it can't.
//!
//! [`forward`] runs for as long as the engine does, with UPnP on: every [`MAP_EVERY`] it asks each
//! router it knows to forward the port (TCP, for [`LEASE`]: the lease is renewed halfway), and every
//! [`SEARCH_EVERY`] rounds, the first too, it searches for routers first ([`SEARCH_WINDOW`] for their
//! answers). Each round's outcome is [`outcome`]'s, a pure rule; a change is reported to the actor,
//! which puts it in every snapshot (`cant_forward`), and logged once. A new port or UPnP setting
//! starts the engine again, and so a new forwarder, which maps at once. Nothing is unmapped at a
//! stop (librqbit didn't): the lease runs out.
//!
//! The router is reached through a [`Gateway`]: [`real`] searches with `librqbit-upnp`'s functions
//! (SSDP, then the router's description) and sends the forward itself; tests give their own.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use proto::CantForward;
use tracing::{debug, info, warn};

/// How long a forward lasts: the router drops it unless it's asked again.
pub const LEASE: Duration = Duration::from_secs(60);
/// How often each known router is asked again: halfway through the lease.
pub const MAP_EVERY: Duration = Duration::from_secs(30);
/// Every how many rounds the routers are searched for again: each minute.
pub const SEARCH_EVERY: u64 = 2;
/// How long a search waits for routers to answer.
pub const SEARCH_WINDOW: Duration = Duration::from_secs(10);

/// A router that offers port forwarding (an IGD's `WANIPConnection`): where it's asked, and this
/// computer's address as it reaches it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Router {
    pub control: reqwest::Url,
    pub local_ip: IpAddr,
}

/// What a search found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Searched {
    /// It went out, and these routers answered: none, when no router offering port forwarding did.
    Answered(Vec<Router>),
    /// It couldn't be sent: `EHOSTUNREACH`, which on macOS is Local Network privacy blocking the
    /// service.
    Blocked,
    /// It couldn't be sent for another reason, which is logged.
    Failed(String),
}

/// Why a router didn't forward the port: its HTTP status, if it answered, and what it said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub status: Option<u16>,
    pub detail: String,
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The way to the routers: [`real`], or a test's.
pub trait Gateway: Send + Sync {
    /// Searches for routers offering port forwarding, waiting [`SEARCH_WINDOW`] for answers.
    fn search(&self) -> BoxFuture<'_, Searched>;
    /// Asks `router` to forward `port` (TCP) to this computer for `lease`.
    fn map<'a>(&'a self, router: &'a Router, port: u16, lease: Duration) -> BoxFuture<'a, Result<(), Refused>>;
}

/// The rule of one round: what its search found (`None` in a round that didn't search), what
/// asking each known router did, and what was said before (`was`).
///
/// - a router forwarded the port: nothing to say;
/// - the search was blocked: [`CantForward::LocalNetworkBlocked`];
/// - every router asked refused: [`CantForward::Refused`], with the first status one gave;
/// - the search failed otherwise: `was`, kept (the failure is logged);
/// - it went out and no router answered: [`CantForward::NoRouter`];
/// - no search this round, and no router known: `was`.
pub fn outcome(searched: Option<&Searched>, mapped: &[Result<(), Refused>], was: Option<CantForward>) -> Option<CantForward> {
    if mapped.iter().any(Result::is_ok) {
        return None;
    }
    if searched == Some(&Searched::Blocked) {
        return Some(CantForward::LocalNetworkBlocked);
    }
    if !mapped.is_empty() {
        let status = mapped.iter().find_map(|m| m.as_ref().err().and_then(|r| r.status));
        return Some(CantForward::Refused { status });
    }
    match searched {
        Some(Searched::Answered(_)) => Some(CantForward::NoRouter),
        Some(Searched::Failed(_) | Searched::Blocked) | None => was,
    }
}

/// Forwards `port` through `gateway` until the task is dropped, or `report` says no one listens
/// (`false`): each change of the outcome goes to `report`, the first too unless it's "forwarded"
/// (clients start with nothing to say).
pub async fn forward<R, F>(gateway: Arc<dyn Gateway>, port: u16, report: R)
where
    R: Fn(Option<CantForward>) -> F,
    F: Future<Output = bool>,
{
    let mut every = tokio::time::interval(MAP_EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut routers: Vec<Router> = Vec::new();
    // What was reported (`None`: nothing yet, as clients start), and the last failed search logged.
    let mut said: Option<CantForward> = None;
    let mut logged: Option<Option<CantForward>> = None;
    let mut failed: Option<String> = None;
    for round in 0u64.. {
        every.tick().await;
        let searched = if round % SEARCH_EVERY == 0 { Some(gateway.search().await) } else { None };
        match &searched {
            Some(Searched::Answered(found)) => {
                if *found != routers {
                    debug!(port, routers = ?found, "UPnP: routers found");
                }
                routers = found.clone();
                failed = None;
            }
            Some(Searched::Failed(why)) => {
                if failed.as_ref() != Some(why) {
                    warn!(error = %why, "UPnP: the search for the router failed");
                }
                failed = Some(why.clone());
            }
            Some(Searched::Blocked) => failed = None,
            None => {}
        }
        let mut mapped = Vec::with_capacity(routers.len());
        for router in &routers {
            mapped.push(gateway.map(router, port, LEASE).await);
        }
        let now = outcome(searched.as_ref(), &mapped, said);
        if logged != Some(now) {
            log(port, now, &mapped);
            logged = Some(now);
        }
        if now != said {
            said = now;
            if !report(now).await {
                return;
            }
        }
    }
}

/// The outcome of a round that changed it, once.
fn log(port: u16, now: Option<CantForward>, mapped: &[Result<(), Refused>]) {
    match now {
        None => info!(port, "UPnP: the router forwards the port"),
        Some(CantForward::Refused { status }) => {
            let said: Vec<&str> = mapped.iter().filter_map(|m| m.as_ref().err()).map(|r| r.detail.as_str()).collect();
            warn!(port, ?status, ?said, "UPnP: the router refused to forward the port");
        }
        Some(why) => warn!(port, ?why, "UPnP: the router isn't forwarding the port"),
    }
}

/// The routers on the local network: searched for over SSDP with `librqbit-upnp`, asked with
/// `AddPortMapping` as librqbit asked them.
pub fn real() -> Arc<dyn Gateway> {
    let http = reqwest::Client::builder().timeout(SEARCH_WINDOW).build().unwrap_or_default();
    Arc::new(Real { http })
}

struct Real {
    http: reqwest::Client,
}

const WAN_IP_CONNECTION: &str = "urn:schemas-upnp-org:service:WANIPConnection:1";

impl Gateway for Real {
    fn search(&self) -> BoxFuture<'_, Searched> {
        Box::pin(async move {
            let (tx, mut answers) = tokio::sync::mpsc::unbounded_channel();
            let sent = librqbit_upnp::discover_once(&tx, librqbit_upnp::SSDP_SEARCH_WAN_IPCONNECTION_ST, SEARCH_WINDOW, None).await;
            drop(tx);
            if let Err(e) = sent {
                return if unreachable(&e) { Searched::Blocked } else { Searched::Failed(format!("{e:#}")) };
            }
            let mut routers = Vec::new();
            let mut asked = std::collections::BTreeSet::new();
            while let Some(answer) = answers.recv().await {
                if asked.insert(answer.location.to_string()) {
                    routers.extend(self.described(answer.location, answer.received_from).await);
                }
            }
            Searched::Answered(routers)
        })
    }

    fn map<'a>(&'a self, router: &'a Router, port: u16, lease: Duration) -> BoxFuture<'a, Result<(), Refused>> {
        Box::pin(async move {
            let body = format!(
                r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/">
<s:Body>
<u:AddPortMapping xmlns:u="{WAN_IP_CONNECTION}">
<NewRemoteHost></NewRemoteHost>
<NewExternalPort>{port}</NewExternalPort>
<NewProtocol>TCP</NewProtocol>
<NewInternalPort>{port}</NewInternalPort>
<NewInternalClient>{ip}</NewInternalClient>
<NewEnabled>1</NewEnabled>
<NewPortMappingDescription>Phantom</NewPortMappingDescription>
<NewLeaseDuration>{lease}</NewLeaseDuration>
</u:AddPortMapping>
</s:Body>
</s:Envelope>"#,
                ip = router.local_ip,
                lease = lease.as_secs(),
            );
            let response = self
                .http
                .post(router.control.clone())
                .header("Content-Type", "text/xml")
                .header("SOAPAction", format!("\"{WAN_IP_CONNECTION}#AddPortMapping\""))
                .body(body)
                .send()
                .await
                .map_err(|e| Refused { status: None, detail: format!("{e:#}") })?;
            let status = response.status();
            if status.is_success() {
                return Ok(());
            }
            let said = response.text().await.unwrap_or_default();
            Err(Refused { status: Some(status.as_u16()), detail: said.chars().take(500).collect() })
        })
    }
}

impl Real {
    /// The routers offering port forwarding that the device at `location` describes, reached from
    /// this computer's address toward `from`, where it answered from.
    async fn described(&self, location: reqwest::Url, from: SocketAddr) -> Vec<Router> {
        let described = tokio::time::timeout(SEARCH_WINDOW, librqbit_upnp::discover_services(location.clone())).await;
        let description = match described {
            Ok(Ok(description)) => description,
            Ok(Err(e)) => {
                debug!(%location, error = %format!("{e:#}"), "UPnP: couldn't read the router's description");
                return Vec::new();
            }
            Err(_) => {
                debug!(%location, "UPnP: the router's description didn't come");
                return Vec::new();
            }
        };
        let local_ip = match local_ip(from) {
            Ok(ip) => ip,
            Err(e) => {
                debug!(%from, error = %e, "UPnP: no address of ours toward the router");
                return Vec::new();
            }
        };
        description
            .devices
            .iter()
            .flat_map(|d| d.iter_services(tracing::Span::none()))
            .filter(|(_, s)| s.service_type == WAN_IP_CONNECTION)
            .filter_map(|(_, s)| location.join(&s.control_url).ok())
            .map(|control| Router { control, local_ip })
            .collect()
    }
}

/// This computer's address toward `peer`: the one the system would send from (a UDP socket
/// connected sends nothing).
fn local_ip(peer: SocketAddr) -> std::io::Result<IpAddr> {
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.connect(peer)?;
    Ok(socket.local_addr()?.ip())
}

/// Whether `error` is `EHOSTUNREACH` somewhere in its chain: on macOS, Local Network privacy
/// refusing the send.
fn unreachable(error: &anyhow::Error) -> bool {
    error.chain().any(|e| e.downcast_ref::<std::io::Error>().and_then(std::io::Error::raw_os_error) == Some(libc::EHOSTUNREACH))
}

#[cfg(test)]
mod tests;
