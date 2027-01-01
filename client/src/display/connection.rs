//! The connection to the service: the status bar's words for it, why it was lost or is stuck, and what it couldn't do.

use super::*;

/// The connection to the service, as a status bar shows it: short fixed words (#87). Why it was
/// lost is [`connection_why`]'s.
pub fn connection(state: &State) -> &'static str {
    match state {
        State::Connecting => "Connecting…",
        State::Replacing { .. } | State::Terminating { .. } => "Restarting the service…",
        State::Spawning { .. } => "Starting the service…",
        State::Connected { .. } => "Connected",
        State::Lost { .. } => "Disconnected",
        State::Stuck { .. } => "An older Phantom service won't stop",
        State::Outdated => "Phantom was updated",
    }
}

/// Why the connection is wrong, for the hover over the status bar's words; `None` while it's fine.
pub fn connection_why(state: &State) -> Option<Sentence> {
    match state {
        State::Lost { why, .. } => Some(lost(why).capital()),
        State::Stuck { .. } => Some(stuck_hint().into()),
        State::Outdated => Some(lost(&Lost::Outdated).capital()),
        State::Connecting | State::Replacing { .. } | State::Terminating { .. } | State::Spawning { .. } | State::Connected { .. } => None,
    }
}

/// What to do about an older service that won't stop, for the list and the hover: the app can't end
/// it (it never forces one), so the person does. Why it can't ([`stuck`]) is for the CLI and the log.
pub fn stuck_hint() -> &'static str {
    match System::HERE {
        System::Mac | System::Linux => "Quit phantom-service in Activity Monitor or restart your Mac, then press Try again",
        System::Windows => "End phantom-service in Task Manager or restart your computer, then press Try again",
    }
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
