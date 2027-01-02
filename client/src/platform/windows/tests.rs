//! The pipe from the client's side, against a server in this process.

use std::cell::Cell;
use std::io::{Read, Write};
use std::net::Shutdown;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use proto::platform::testing::{Connection, Listener};

use super::*;

thread_local! {
    /// Where this thread says that Windows has its read or write.
    static UNDER_WAY: Cell<Option<mpsc::Sender<()>>> = const { Cell::new(None) };
}

/// Called once a read or a write is started, before it's waited for.
pub(super) fn under_way() {
    if let Some(tell) = UNDER_WAY.take() {
        let _ = tell.send(());
    }
}

/// `read` on a thread of its own, once Windows has its read.
fn reading<T: Send + 'static>(read: impl FnOnce() -> T + Send + 'static) -> JoinHandle<T> {
    let (tell, told) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        UNDER_WAY.set(Some(tell));
        read()
    });
    told.recv_timeout(Duration::from_secs(20)).expect("a read under way");
    thread
}

/// A pipe's name of this test's own.
fn name(of: &str) -> PathBuf {
    format!(r"\\.\pipe\phantom-test-{of}-{}", std::process::id()).into()
}

fn pair(of: &str) -> (Stream, Connection) {
    let listener = Listener::bind(&name(of)).unwrap();
    let ours = Stream::connect(name(of)).unwrap();
    (ours, listener.accept().unwrap())
}

/// The app reads on one thread and writes on another: a write isn't held up by the read before it.
#[test]
fn it_writes_while_it_waits_to_read() {
    let (mut ours, mut theirs) = pair("both");
    let mut writer = ours.try_clone().unwrap();
    let reading = reading(move || {
        let mut got = [0; 6];
        ours.read_exact(&mut got).map(|()| got)
    });
    writer.write_all(b"ask").unwrap();
    let mut asked = [0; 3];
    theirs.read_exact(&mut asked).unwrap();
    assert_eq!(&asked, b"ask");
    theirs.write_all(b"answer").unwrap();
    assert_eq!(&reading.join().unwrap().unwrap(), b"answer");
}

#[test]
fn a_clone_ends_a_read_under_way() {
    let (mut ours, _theirs) = pair("end");
    let ender = ours.try_clone().unwrap();
    let reading = reading(move || ours.read(&mut [0; 8]));
    ender.shutdown(Shutdown::Both).unwrap();
    assert_eq!(reading.join().unwrap().unwrap(), 0, "as when the service closes it");
}

#[test]
fn a_read_waits_no_longer_than_told_and_loses_nothing() {
    let (mut ours, mut theirs) = pair("within");
    ours.set_read_timeout(Some(Duration::from_millis(30))).unwrap();
    let started = Instant::now();
    assert_eq!(ours.read(&mut [0; 8]).unwrap_err().kind(), io::ErrorKind::TimedOut);
    assert!(started.elapsed() >= Duration::from_millis(20));
    theirs.write_all(b"late").unwrap();
    ours.set_read_timeout(None).unwrap();
    let mut got = [0; 4];
    ours.read_exact(&mut got).unwrap();
    assert_eq!(&got, b"late");
}

/// What the service said before it went is still read, then the end.
#[test]
fn a_service_that_went_reads_as_the_end() {
    let (mut ours, mut theirs) = pair("gone");
    theirs.write_all(b"bye").unwrap();
    drop(theirs);
    let mut all = Vec::new();
    ours.read_to_end(&mut all).unwrap();
    assert_eq!(all, b"bye");
    assert!(ours.write_all(b"anyone").is_err());
}

/// A pipe of the service's name that another program made is told nothing.
#[test]
fn a_pipe_that_isnt_this_users_is_refused() {
    // Elevated, as CI's runner is, what a program makes belongs to all administrators unless it says otherwise.
    let listener = Listener::bind_as_any_program(&name("foreign")).unwrap();
    let refused = Stream::connect(name("foreign")).err().expect("refused");
    assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied, "{refused}");
    let mut heard = Vec::new();
    let _ = listener.accept().unwrap().read_to_end(&mut heard);
    assert_eq!(heard, b"");
}

#[test]
fn nobody_there_is_told_at_once() {
    let started = Instant::now();
    assert_eq!(Stream::connect(name("nobody")).err().unwrap().kind(), io::ErrorKind::NotFound);
    assert!(started.elapsed() < Duration::from_secs(1));
}

/// This test isn't `phantom-service.exe`, so it isn't told to quit, nor ended.
#[test]
fn only_a_phantom_service_is_told_to_quit_or_ended() {
    let (ours, theirs) = pair("target");
    let target = || Target::of(&ours);
    assert_eq!(target().unwrap().pid, std::process::id());
    assert!(matches!(target().unwrap().terminate(), Err(Error::Refused(TellRefusal::NotPhantomService { .. }))));
    assert!(matches!(target().unwrap().end(), Err(Error::Refused(TellRefusal::NotPhantomService { .. }))));
    // Its end closed: whoever has that pid now isn't known to be it.
    drop(theirs);
    assert!(matches!(target(), Err(Error::Gone)));
}
