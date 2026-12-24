//! The listening port (#65): a port picked once and kept, or one the user pinned, the service's
//! and the GUI's fake's, decided at every start of the engine ([`start`]).
//!
//! | Saved | At start | Becomes | Listens on |
//! |---|---|---|---|
//! | none yet | | Picked(fresh) | fresh |
//! | Picked(p) | p free | unchanged | p |
//! | Picked(p) | p taken | Picked(fresh) | fresh |
//! | Pinned(p) | p free | unchanged | p |
//! | Pinned(p) | p taken | unchanged | fresh, a temporary port |

use std::num::NonZeroU16;

use proto::ListenPort;

/// What a start listens on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Listening {
    /// The port setting after the start, to save if it's new.
    pub port: ListenPort,
    /// The port the engine listens on: `port`'s, or a temporary one while another program has a
    /// pinned one.
    pub on: NonZeroU16,
}

/// Where an engine starting with the port `saved` listens (`None`: a fresh data dir, none picked
/// yet), given whether that port is `free` and a port that's free now, `fresh`, from the OS.
pub fn start(saved: Option<ListenPort>, free: bool, fresh: NonZeroU16) -> Listening {
    match saved {
        Some(port) if free => Listening { port, on: port.port() },
        Some(port @ ListenPort::Pinned(_)) => Listening { port, on: fresh },
        Some(ListenPort::Picked(_)) | None => Listening { port: ListenPort::Picked(fresh), on: fresh },
    }
}

#[cfg(test)]
mod tests {
    use ListenPort::{Picked, Pinned};

    use super::*;

    /// Every row of the table in the module's docs.
    #[test]
    fn a_start_follows_the_table() {
        let [p, fresh] = [6881, 50000].map(|n| NonZeroU16::new(n).unwrap());
        let rows = [
            (None, true, Picked(fresh), fresh),
            (None, false, Picked(fresh), fresh),
            (Some(Picked(p)), true, Picked(p), p),
            (Some(Picked(p)), false, Picked(fresh), fresh),
            (Some(Pinned(p)), true, Pinned(p), p),
            (Some(Pinned(p)), false, Pinned(p), fresh),
        ];
        for (saved, free, port, on) in rows {
            assert_eq!(start(saved, free, fresh), Listening { port, on }, "{saved:?}, free: {free}");
        }
    }
}
