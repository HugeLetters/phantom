//! What the client asks of the system, which differs between macOS, Linux and a system the service
//! doesn't run on: a module each, `macos`, `linux` and `unsupported` (Windows for now), with what
//! the first two share in `unix`. Each offers the same items; what's done with them stays in
//! `lib.rs`.
//!
//! | What | macOS | Linux | Unsupported |
//! |---|---|---|---|
//! | [`Stream`]: the connection to the service | a Unix socket | a Unix socket | a stand-in whose `connect` fails |
//! | [`Target::of`]: who's at the other end | `LOCAL_PEERPID`, `getpeereid` | `SO_PEERCRED` | refused |
//! | [`Target::terminate`]: ending it, once its executable is `phantom-service` | `kill(pid)` | a pidfd, `kill(pid)` without | refused |
//! | [`service`]: starting the service | own process group; an installed app's service is its own responsible process (Local Network, #818) | own process group | a plain child |

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix;
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod unsupported;

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(target_os = "macos")]
use macos as system;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use system::service;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use unix::{Error, Stream, Target};
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub use unsupported::{Error, Stream, Target, service};
