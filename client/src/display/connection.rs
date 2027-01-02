//! The connection to the service: the status bar's words for it, why it was lost or is stuck, and what it couldn't do.

use super::*;
use crate::platform::words::COMPUTER;

/// The connection to the service, as a status bar shows it: short fixed words (#87). Why it was
/// lost is [`connection_why`]'s.
pub fn connection(state: &State) -> &'static str {
    match state {
        State::Connecting => "Connecting…",
        State::Replacing { .. } | State::Terminating { .. } | State::Ending { .. } => "Restarting the service…",
        State::Spawning { .. } => "Starting the service…",
        State::Connected { .. } => "Connected",
        State::Lost { .. } => "Disconnected",
        State::Stuck { .. } => "An older Phantom service won't stop",
        State::Silent { .. } => "The Phantom service isn't answering",
        State::Outdated => "Phantom was updated",
    }
}

/// Why the connection is wrong, or what a person can do about it, for the hover over the status bar's words and the list;
/// `None` where those words say it all.
pub fn connection_why(state: &State) -> Option<Sentence> {
    match state {
        State::Lost { why, .. } => Some(lost(why).capital()),
        State::Stuck { cant_end: Some(why), .. } | State::Silent { cant_end: Some(why), .. } => Some(cant_end(why)),
        State::Outdated => Some(lost(&Lost::Outdated).capital()),
        State::Stuck { cant_end: None, .. }
        | State::Silent { cant_end: None, .. }
        | State::Connecting
        | State::Replacing { .. }
        | State::Terminating { .. }
        | State::Ending { .. }
        | State::Spawning { .. }
        | State::Connected { .. } => None,
    }
}

/// Restart service was pressed, and the service didn't end, or couldn't be ended.
fn cant_end(why: &Cant) -> Sentence {
    match why {
        Cant::End => cant(why).capital(),
        why => said!["Couldn't stop it: ", cant(why)],
    }
}

/// The button that ends a service that doesn't answer or won't stop by force, and starts a new one.
pub fn restart_service() -> &'static str {
    "Restart service"
}

/// Why a connection is stuck, as one sentence: the service didn't stop when asked, nor when told to quit,
/// or (`refused`, why) couldn't be told.
pub(crate) fn stuck(refused: Option<&Cant>) -> Sentence {
    match refused {
        Some(refused) => said![
            "A Phantom service of another build is still running: it didn't stop when asked, and couldn't be told to quit (",
            cant(refused),
            "). End phantom-service, then try again"
        ],
        None => lost(&Lost::StillRunning).capital(),
    }
}

/// What the list says under the state while the service hasn't answered yet and nothing is wrong.
pub fn waiting() -> &'static str {
    "Your torrents show here once the service answers"
}

/// What the list says under "Phantom was updated", which the bar's hover words as "Phantom was updated: restart the app".
pub fn outdated_hint() -> &'static str {
    "Restart the app to use the new version"
}

/// The button after "Disconnected" that reveals the service's log in Finder.
pub fn show_log() -> &'static str {
    "Show log"
}

/// The button after "Phantom was updated" that restarts the app.
pub fn restart_app() -> &'static str {
    "Restart"
}

/// Restart couldn't start the app again.
pub fn cant_restart() -> &'static str {
    "Can't restart Phantom"
}

/// Why a client lost the service, or never reached it.
pub(crate) fn lost(why: &Lost) -> Sentence {
    match why {
        Lost::OldDidNotStop => "the old service didn't stop".into(),
        Lost::StillRunning => {
            "a Phantom service of another build is still running: it didn't stop when asked, nor when told to quit. End phantom-service, then try again".into()
        }
        Lost::NotAnswering => "the Phantom service isn't answering".into(),
        Lost::DidNotStart => "the service didn't start; see service.log in the data dir".into(),
        Lost::StoppedEarly => "the service stopped right after it started; see service.log in the data dir".into(),
        Lost::Taken => "a service of another build started instead".into(),
        Lost::Outdated => "Phantom was updated: restart the app".into(),
        Lost::Failed(cant) => self::cant(cant),
    }
}

/// What the connection couldn't do, as a sentence's tail: "can't read /…/phantom-service: No such
/// file or directory (os error 2)".
pub(crate) fn cant(cant: &Cant) -> Sentence {
    match cant {
        Cant::Read { path, error } => said!["can't read ", path, ": ", os_error(error)],
        Cant::Changing(path) => said![path, " is changing"],
        Cant::Spawn { exe, error } => said!["failed to start ", exe, ": ", os_error(error)],
        Cant::DataDir(error) => os_error(error).into(),
        Cant::Tell(refusal) => tell_refusal(refusal),
        Cant::End => format!("couldn't stop it. Restart your {COMPUTER}, then press Try again").into(),
    }
}

/// Why the process on the service's socket wasn't told to quit.
pub(super) fn tell_refusal(refusal: &TellRefusal) -> Sentence {
    match refusal {
        TellRefusal::CantName(error) => format!("can't tell which process the service is: {}", os_error(error)).into(),
        TellRefusal::NoPid { pid } => format!("can't tell which process the service is (pid {pid})").into(),
        TellRefusal::AnotherUser { pid } => format!("the service's socket belongs to another user's process ({pid})").into(),
        TellRefusal::CantHold { pid, error } => format!("can't hold process {pid}: {}", os_error(error)).into(),
        TellRefusal::CantSee { pid, error } => format!("can't tell what process {pid} runs: {}", os_error(error)).into(),
        TellRefusal::NotPhantomService { pid, exe } => {
            said!["the process on the service's socket (", pid.to_string(), ") is ", exe, ", not phantom-service"]
        }
        TellRefusal::CantSignal { pid, error } => format!("can't tell phantom-service ({pid}) to quit: {}", os_error(error)).into(),
        TellRefusal::UnsupportedHere => "unsupported here: telling which process the service is".into(),
    }
}

/// An OS error as the OS words it: "No such file or directory (os error 2)".
pub(super) fn os_error(error: &OsError) -> String {
    match error.code {
        Some(code) => std::io::Error::from_raw_os_error(code).to_string(),
        None => std::io::Error::from(error.kind).to_string(),
    }
}

/// The service that answered isn't the build this client starts (`phantom stop` says only that
/// none is running).
pub(crate) fn other_build(build_id: &str, ours: &str) -> String {
    format!("the running service is build {build_id}; this Phantom starts build {ours}")
}
