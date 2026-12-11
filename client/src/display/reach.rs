//! Whether peers on the internet can connect (#9): that it's hard to reach, why, and what to do.

use std::num::NonZeroU16;

use proto::HardToReach;

/// That it's hard to reach, in the status bar and over why.
pub fn hard_to_reach() -> &'static str {
    "Hard to reach"
}

/// What that means.
pub fn meaning() -> &'static str {
    "Peers on the internet likely can't connect to Phantom"
}

/// Why peers on the internet likely can't connect.
pub fn cause(cause: HardToReach) -> &'static str {
    match cause {
        HardToReach::LocalNetwork => "macOS keeps Phantom from your router",
        HardToReach::NoRouter => "No router answered Phantom",
        HardToReach::Refused => "Your router refused to let peers in",
        HardToReach::NoPublicAddress => "Your router is behind another one, or your provider's",
        HardToReach::UpnpOff => "UPnP is off, so your router isn't asked to let peers in",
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
            format!("Turn on UPnP on your router, or forward port {port} to this computer there")
        }
        // It speaks UPnP: it's the port it won't forward, as when another device has it.
        HardToReach::Refused => {
            format!("Pick another port in Phantom's settings, or forward port {port} to this computer on your router")
        }
        HardToReach::NoPublicAddress => {
            format!("Forward port {port} on the other router too, or ask your provider for a public address")
        }
        HardToReach::UpnpOff => format!("Turn on UPnP in Phantom's settings, or forward port {port} on your router"),
    }
}
