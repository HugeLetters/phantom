use std::collections::VecDeque;
use std::sync::Mutex;

use proto::CantForward::{LocalNetworkBlocked, NoRouter, Refused as Refuses};
use tokio::time::Instant;

use super::*;

fn router(n: u8) -> Router {
    Router { control: format!("http://192.168.1.{n}:5000/ctl").parse().unwrap(), local_ip: IpAddr::V4(Ipv4Addr::new(192, 168, 1, 9)) }
}

fn refused(status: Option<u16>) -> Result<(), super::Refused> {
    Err(super::Refused { status, detail: String::new() })
}

/// Each row of the rule: what the round's search found, what each router did, what was said
/// before, and what's said now.
#[test]
fn a_rounds_outcome_follows_the_rule() {
    let answered = |n| Searched::Answered((0..n).map(router).collect());
    let failed = Searched::Failed("bind".into());
    let was = Some(NoRouter);
    #[rustfmt::skip]
    let rows: Vec<(Option<Searched>, Vec<Result<(), super::Refused>>, Option<proto::CantForward>, Option<proto::CantForward>, &str)> = vec![
        (Some(answered(1)), vec![Ok(())], was, None, "a router forwards"),
        (Some(answered(2)), vec![refused(Some(500)), Ok(())], was, None, "one of two forwards"),
        (None, vec![Ok(())], was, None, "a renewal forwards"),
        (Some(Searched::Blocked), vec![Ok(())], was, None, "blocked, but a known router still forwards"),
        (Some(Searched::Blocked), vec![], None, Some(LocalNetworkBlocked), "blocked"),
        (Some(Searched::Blocked), vec![refused(None)], None, Some(LocalNetworkBlocked), "blocked, and the known router can't be reached"),
        (Some(answered(2)), vec![refused(None), refused(Some(718))], None, Some(Refuses { status: Some(718) }), "every router refuses: the first status"),
        (None, vec![refused(None)], None, Some(Refuses { status: None }), "no answer to the request"),
        (Some(failed.clone()), vec![refused(Some(500))], None, Some(Refuses { status: Some(500) }), "the known router refuses"),
        (Some(answered(0)), vec![], None, Some(NoRouter), "no router answered"),
        (Some(failed.clone()), vec![], Some(LocalNetworkBlocked), Some(LocalNetworkBlocked), "failed otherwise: kept"),
        (Some(failed), vec![], None, None, "failed otherwise, nothing said: kept"),
        (None, vec![], Some(NoRouter), Some(NoRouter), "no search, no router: kept"),
    ];
    for (searched, mapped, was, now, says) in rows {
        assert_eq!(outcome(searched.as_ref(), &mapped, was), now, "{says}");
    }
}

/// A gateway that answers each search and each map from a script, in order (the last answer
/// repeating), and keeps when each was asked.
#[derive(Default)]
struct Scripted {
    searches: Mutex<VecDeque<Searched>>,
    maps: Mutex<VecDeque<Result<(), super::Refused>>>,
    asked: Mutex<Vec<(Duration, &'static str, Option<(u16, Duration)>)>>,
    start: Mutex<Option<Instant>>,
}

impl Scripted {
    fn new(searches: impl IntoIterator<Item = Searched>, maps: impl IntoIterator<Item = Result<(), super::Refused>>) -> Arc<Self> {
        Arc::new(Self {
            searches: Mutex::new(searches.into_iter().collect()),
            maps: Mutex::new(maps.into_iter().collect()),
            start: Mutex::new(Some(Instant::now())),
            ..Default::default()
        })
    }

    fn at(&self) -> Duration {
        Instant::now() - self.start.lock().unwrap().unwrap()
    }

    fn next<T: Clone>(script: &Mutex<VecDeque<T>>) -> T {
        let mut script = script.lock().unwrap();
        if script.len() > 1 { script.pop_front().unwrap() } else { script.front().cloned().expect("a script") }
    }
}

impl Gateway for Scripted {
    fn search(&self) -> BoxFuture<'_, Searched> {
        Box::pin(async move {
            self.asked.lock().unwrap().push((self.at(), "search", None));
            tokio::time::sleep(SEARCH_WINDOW).await;
            Self::next(&self.searches)
        })
    }

    fn map<'a>(&'a self, _: &'a Router, port: u16, lease: Duration) -> BoxFuture<'a, Result<(), super::Refused>> {
        Box::pin(async move {
            self.asked.lock().unwrap().push((self.at(), "map", Some((port, lease))));
            Self::next(&self.maps)
        })
    }
}

/// Runs [`forward`] on port 54499 for `rounds` rounds of paused time; what it reported.
async fn reports(gateway: Arc<Scripted>, rounds: u32) -> Vec<Option<proto::CantForward>> {
    let said = Arc::new(Mutex::new(Vec::new()));
    let reported = said.clone();
    let task = tokio::spawn(forward(gateway, 54499, move |now| {
        reported.lock().unwrap().push(now);
        async { true }
    }));
    tokio::time::sleep(MAP_EVERY * rounds - Duration::from_secs(1)).await;
    task.abort();
    let said = said.lock().unwrap().clone();
    said
}

/// The router is searched for at once and each minute, and each router found asked at once and
/// every half minute for a minute's lease, TCP on the listening port, as librqbit's forwarder did.
#[tokio::test(start_paused = true)]
async fn it_searches_each_minute_and_renews_the_lease_halfway() {
    let gateway = Scripted::new([Searched::Answered(vec![router(1)])], [Ok(())]);
    reports(gateway.clone(), 4).await;
    let s = Duration::from_secs;
    let map = |at| (s(at), "map", Some((54499, s(60))));
    assert_eq!(*gateway.asked.lock().unwrap(), [(s(0), "search", None), map(10), map(30), (s(60), "search", None), map(70), map(90)]);
}

/// Each reason is reported as it comes, and only when it changes: blocked, then no router, then a
/// router that refuses, then forwards; a search that fails otherwise keeps what was said.
#[tokio::test(start_paused = true)]
async fn each_change_of_the_outcome_is_reported_once() {
    let searches = [
        Searched::Blocked,
        Searched::Blocked,
        Searched::Answered(vec![]),
        Searched::Failed("bind".into()),
        Searched::Answered(vec![router(1)]),
    ];
    // The router is first asked in round 8 (the fifth search): it refuses twice, then forwards.
    let gateway = Scripted::new(searches, [refused(Some(500)), refused(Some(500)), Ok(())]);
    let said = reports(gateway, 12).await;
    assert_eq!(said, [Some(LocalNetworkBlocked), Some(NoRouter), Some(Refuses { status: Some(500) }), None]);
}

/// Forwarding from the first round has nothing to report: clients start with nothing to say.
#[tokio::test(start_paused = true)]
async fn forwarding_at_once_reports_nothing() {
    let gateway = Scripted::new([Searched::Answered(vec![router(1)])], [Ok(())]);
    assert_eq!(reports(gateway, 4).await, []);
}
