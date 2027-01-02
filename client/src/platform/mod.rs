//! What the client asks of the system, which differs between macOS, Linux and Windows: a module each, with what the first two
//! share in `unix`. Each offers the same items; what's done with them stays in `lib.rs`.
//!
//! | What | macOS | Linux | Windows |
//! |---|---|---|---|
//! | [`Stream`]: the connection to the service | a Unix socket | a Unix socket | a named pipe, only if it's this user's |
//! | [`Target::of`]: who's at the other end | `LOCAL_PEERPID`, `getpeereid` | `SO_PEERCRED` | `GetNamedPipeServerProcessId` |
//! | [`Target::holding`]: who has the data folder, where the connection can't say | not needed | not needed | Restart Manager |
//! | [`Target::signal`]: telling it to quit, once its executable is `phantom-service` | `SIGTERM` by `kill(pid)` | the same by a pidfd, `kill(pid)` without | `WM_CLOSE` to its hidden window |
//! | the same by force | `SIGKILL` | `SIGKILL` | `TerminateProcess` |
//! | what keeps the process told from another that got its pid since | its start time, looked at again | its pidfd | its handle |
//! | [`service`]: starting the service | own process group; an installed app's service is its own responsible process (Local Network, #818) | own process group | no console, and none of the client's handles |

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;
pub mod words;

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(target_os = "macos")]
use macos as system;

#[cfg(unix)]
pub use system::service;
#[cfg(unix)]
pub use unix::{Stream, Target};
#[cfg(windows)]
pub use windows::{Stream, Target, service};

use crate::connection::TellRefusal;

/// Why a process can't be told to quit, or ended.
#[derive(Debug)]
pub enum Error {
    /// It's gone: there's nothing to tell.
    Gone,
    /// It can't or mustn't be told, for the reason given.
    Refused(TellRefusal),
}

impl From<TellRefusal> for Error {
    fn from(refusal: TellRefusal) -> Self {
        Self::Refused(refusal)
    }
}
