//! Whether peers on the internet can connect (#9): that it's hard to reach, why, and what to do.

use std::num::NonZeroU16;

use proto::HardToReach;

/// That it's hard to reach, in the status bar (beside an amber dot, with [`hover`] over it) and as
/// the title of Settings ▸ Network's card.
pub fn hard_to_reach() -> &'static str {
    "Peers can't connect"
}

/// What that means.
pub fn meaning() -> &'static str {
    "Peers on the internet likely can't connect to Phantom"
}

/// Why peers on the internet likely can't connect.
pub fn cause(cause: HardToReach) -> &'static str {
    match cause {
        HardToReach::LocalNetwork => "macOS blocks Phantom from your local network",
        HardToReach::NoRouter => "Your router didn't answer Phantom's UPnP request",
        HardToReach::Refused => "Your router refused to forward Phantom's port",
        HardToReach::NoPublicAddress => "Your provider or another router in front of yours blocks incoming connections",
        HardToReach::UpnpOff => "UPnP is off, so Phantom doesn't ask your router to forward its port",
    }
}

/// The bar's hover over [`hard_to_reach`]: the cause, what to do (once the port is known), and where
/// the whole is.
pub fn hover(cause: HardToReach, port: Option<NonZeroU16>) -> String {
    match port {
        Some(port) => format!("{}. {}. More in Settings ▸ Network", self::cause(cause), fix(cause, port)),
        None => format!("{}. More in Settings ▸ Network", self::cause(cause)),
    }
}

/// The button that opens System Settings at Local Network.
pub fn open_system_settings() -> &'static str {
    "Open System Settings"
}

/// What to do about it; `port` is the one Phantom listens on.
pub fn fix(cause: HardToReach, port: NonZeroU16) -> String {
    match cause {
        HardToReach::LocalNetwork => "In System Settings, turn on phantom-service under Local Network".into(),
        HardToReach::NoRouter => {
            format!("Turn on UPnP on your router, or forward port {port} there")
        }
        // It speaks UPnP: it's the port it won't forward, as when another device has it.
        HardToReach::Refused => {
            format!("Pick another port in settings, or forward port {port} to this computer on your router")
        }
        HardToReach::NoPublicAddress => {
            format!("Forward port {port} on the other router too, or ask your provider for a public address")
        }
        HardToReach::UpnpOff => format!("Turn on UPnP in settings, or forward port {port} on your router"),
    }
}
