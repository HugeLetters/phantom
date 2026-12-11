//! Whether peers on the internet can connect to this machine (#9), from what's seen without asking
//! anyone: a connection that came in proves they can; that they can't is only ever likely.
//!
//! | State | Event | Becomes |
//! |---|---|---|
//! | any | Incoming(at) | Reached, last at `at` |
//! | any | Moved | Unknown |
//! | Reached | Minute | as it is |
//! | Unknown, Suspected | Minute, no cause | Unknown |
//! | Unknown, Suspected | Minute, a cause | Suspected of it, a minute longer if a torrent had peers |
//!
//! Suspected for [`HOUR`] minutes, it's hard to reach ([`State::reach`]).

use std::convert::Infallible;
use std::time::SystemTime;

/// How many minutes with peers, a cause known in every one and no connection in, before this
/// machine is called hard to reach.
pub const HOUR: u8 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Nothing says either.
    Unknown,
    /// No connection yet, and a likely cause known for `minutes` minutes with peers.
    Suspected { cause: Cause, minutes: u8 },
    /// A connection came in, the last one at `last`: it stays so on this network.
    Reached { last: SystemTime },
}

/// Why this machine can't be reached, likely.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// macOS's Local Network privacy keeps Phantom from the router.
    LocalNetwork,
    /// No router answered.
    NoRouter,
    /// The router refused to forward the port.
    Refused,
    /// The router forwards the port, and has no public address itself: there's another in front.
    NoPublicAddress,
    /// The UPnP setting is off.
    UpnpOff,
}

/// What [`State::reach`] makes of a state: what people are told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    Unknown,
    Reachable { last: SystemTime },
    Hard { cause: Cause },
}

impl State {
    pub fn reach(&self) -> Reach {
        match *self {
            State::Reached { last } => Reach::Reachable { last },
            State::Suspected { cause, minutes } if minutes >= HOUR => Reach::Hard { cause },
            State::Unknown | State::Suspected { .. } => Reach::Unknown,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Observed(Observed),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Observed {
    /// A connection came in from the internet.
    Incoming(SystemTime),
    /// A minute online: whether some torrent has peers, and the likely cause known now.
    Minute { peers: bool, cause: Option<Cause> },
    /// This machine's address changed: another network, or a VPN turned on or off.
    Moved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Do {
    Publish(Reach),
}

/// Nothing is refused: it's all observed.
pub type Refusal = Infallible;

pub fn decide(state: &State, event: &Event) -> Result<State, Refusal> {
    use Observed::{Incoming, Minute, Moved};
    let Event::Observed(observed) = *event;
    Ok(match (*state, observed) {
        (State::Unknown | State::Suspected { .. } | State::Reached { .. }, Incoming(last)) => State::Reached { last },
        (State::Unknown | State::Suspected { .. } | State::Reached { .. }, Moved) => State::Unknown,
        (State::Reached { last }, Minute { .. }) => State::Reached { last },
        (State::Unknown | State::Suspected { .. }, Minute { cause: None, .. }) => State::Unknown,
        (State::Unknown, Minute { cause: Some(cause), peers }) => State::Suspected { cause, minutes: u8::from(peers) },
        (State::Suspected { minutes, .. }, Minute { cause: Some(cause), peers }) => {
            State::Suspected { cause, minutes: HOUR.min(minutes + u8::from(peers)) }
        }
    })
}

/// What makes what's `published` match the state.
pub fn next(state: &State, published: &Reach) -> Option<Do> {
    let reach = state.reach();
    (reach != *published).then_some(Do::Publish(reach))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ::machine::{DecideRow, Every, Row, decide_table, every, sequences};

    use super::*;

    struct Reaching;

    impl ::machine::Machine for Reaching {
        type State = State;
        type Event = Event;
        type Refusal = Refusal;
        type World = Reach;
        type Do = Do;

        fn decide(state: &State, event: &Event) -> Result<State, Refusal> {
            decide(state, event)
        }

        fn next(state: &State, published: &Reach) -> Option<Do> {
            next(state, published)
        }
    }

    const CAUSES: [Cause; 5] = [Cause::LocalNetwork, Cause::NoRouter, Cause::Refused, Cause::NoPublicAddress, Cause::UpnpOff];

    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
    }

    every!(State {
        State::Unknown => [State::Unknown],
        State::Suspected { .. } => CAUSES.into_iter().flat_map(|cause| [0, 1, HOUR - 1, HOUR].map(|minutes| State::Suspected { cause, minutes })),
        State::Reached { .. } => [State::Reached { last: at(1) }],
    });

    every!(Event {
        Event::Observed(Observed::Incoming(_)) => [Event::Observed(Observed::Incoming(at(2)))],
        Event::Observed(Observed::Minute { .. }) => [false, true].into_iter().flat_map(|peers| {
            let causes = CAUSES.into_iter().map(Some).chain([None]);
            causes.map(move |cause| Event::Observed(Observed::Minute { peers, cause }))
        }),
        Event::Observed(Observed::Moved) => [Event::Observed(Observed::Moved)],
    });

    fn minute(event: &Event) -> Option<(bool, Option<Cause>)> {
        match event {
            Event::Observed(Observed::Minute { peers, cause }) => Some((*peers, *cause)),
            Event::Observed(Observed::Incoming(_) | Observed::Moved) => None,
        }
    }

    fn decide_rows() -> Vec<DecideRow<Reaching>> {
        vec![
            Row {
                says: "a connection in settles it",
                when: |_, e| matches!(e, Event::Observed(Observed::Incoming(_))),
                then: |_, e, out| {
                    let Event::Observed(Observed::Incoming(last)) = e else { return false };
                    *out == Ok(State::Reached { last: *last })
                },
            },
            Row {
                says: "another network starts over",
                when: |_, e| *e == Event::Observed(Observed::Moved),
                then: |_, _, out| *out == Ok(State::Unknown),
            },
            Row {
                says: "once reached, no minute changes it",
                when: |s, e| matches!(s, State::Reached { .. }) && minute(e).is_some(),
                then: |s, _, out| *out == Ok(*s),
            },
            Row {
                says: "a minute with no cause clears the suspicion",
                when: |s, e| !matches!(s, State::Reached { .. }) && minute(e).is_some_and(|(_, cause)| cause.is_none()),
                then: |_, _, out| *out == Ok(State::Unknown),
            },
            Row {
                says: "a minute with a cause counts if there were peers, up to the hour",
                when: |s, e| !matches!(s, State::Reached { .. }) && minute(e).is_some_and(|(_, cause)| cause.is_some()),
                then: |s, e, out| {
                    let Some((peers, Some(cause))) = minute(e) else { return false };
                    let before = match s {
                        State::Suspected { minutes, .. } => *minutes,
                        State::Unknown | State::Reached { .. } => 0,
                    };
                    *out == Ok(State::Suspected { cause, minutes: HOUR.min(before + u8::from(peers)) })
                },
            },
        ]
    }

    fn decide_always() -> Vec<DecideRow<Reaching>> {
        vec![Row::always("only a whole hour of a cause is hard to reach", |_, _, out| {
            let state = out.unwrap();
            let whole = matches!(state, State::Suspected { minutes: HOUR, .. });
            matches!(state.reach(), Reach::Hard { .. }) == whole
        })]
    }

    #[test]
    fn decide_follows_the_table() {
        decide_table::<Reaching>(&decide_rows(), &decide_always());
    }

    #[test]
    fn every_sequence_follows_the_table() {
        sequences::<Reaching>(State::every(), 12, &decide_rows(), &decide_always());
    }

    #[test]
    fn next_publishes_once_what_the_state_says() {
        for state in State::every() {
            assert_eq!(next(&state, &state.reach()), None);
            for other in State::every().iter().map(State::reach).filter(|r| *r != state.reach()) {
                assert_eq!(next(&state, &other), Some(Do::Publish(state.reach())));
            }
        }
    }
}
