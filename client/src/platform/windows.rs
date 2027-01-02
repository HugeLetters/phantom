//! Windows: the connection is the client's end of the service's named pipe, the service starts with no console, and a process is
//! told to quit through its hidden window, or ended, once it's certain that's a `phantom-service`.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use proto::platform::own::owns;
use proto::platform::{QUIT_WINDOW, SERVICE_EXE, succeeded, users_of, window_of};
use windows_sys::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_INVALID_PARAMETER, ERROR_INVALID_WINDOW_HANDLE, ERROR_IO_PENDING, ERROR_PIPE_BUSY, ERROR_PIPE_NOT_CONNECTED,
    FILETIME, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OVERLAPPED, ReadFile, SECURITY_IDENTIFICATION, WriteFile};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Pipes::{GetNamedPipeServerProcessId, PeekNamedPipe, WaitNamedPipeW};
use windows_sys::Win32::System::Threading::{
    CREATE_NEW_PROCESS_GROUP, CreateEventW, CreateProcessW, DETACHED_PROCESS, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
    GetProcessTimes, INFINITE, InitializeProcThreadAttributeList, OpenProcess, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, QueryFullProcessImageNameW, STARTF_USESTDHANDLES,
    STARTUPINFOEXW, SetEvent, TerminateProcess, UpdateProcThreadAttribute, WaitForMultipleObjects, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};

use super::Error;
use crate::connection::TellRefusal;

fn is(e: &io::Error, code: u32) -> bool {
    e.raw_os_error() == Some(code as i32)
}

/// How long a connection waits for the service to take it while others are being taken.
const TAKEN_WITHIN: Duration = Duration::from_secs(2);

/// The connection to the service, as a Unix socket's `UnixStream` is one: read by one thread while another writes, and ended
/// by either. Every clone is the same connection.
pub struct Stream(Arc<Pipe>);

struct Pipe {
    /// Opened to read and write at once (overlapped): otherwise Windows holds a write until the read before it is over.
    handle: OwnedHandle,
    /// Set once the connection was ended here.
    ended: OwnedHandle,
    read_within: Mutex<Option<Duration>>,
}

impl Stream {
    /// Fails unless this user's service has the pipe: another program that took its name is told nothing. Timed out: somebody has
    /// the pipe, but nobody took the clients before this one.
    pub fn connect(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref();
        let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let until = Instant::now() + TAKEN_WITHIN;
        let handle: OwnedHandle = loop {
            // Whoever has the pipe may learn who connects, never act as them.
            let options = OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags(FILE_FLAG_OVERLAPPED)
                .security_qos_flags(SECURITY_IDENTIFICATION)
                .open(path);
            match options {
                Ok(pipe) => break pipe.into(),
                // Another client was just taken. (Or only clients of a service that died hold the pipe.)
                Err(e) if is(&e, ERROR_PIPE_BUSY) => {
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                    // SAFETY: a name that ends in a zero. Whatever comes of it, opening tells.
                    unsafe { WaitNamedPipeW(name.as_ptr(), left.as_millis().max(1) as u32) };
                }
                Err(e) => return Err(e),
            }
        };
        if !owns(handle.as_raw_handle())? {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the service's pipe is another user's"));
        }
        Ok(Self(Arc::new(Pipe { handle, ended: event()?, read_within: Mutex::new(None) })))
    }

    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self(self.0.clone()))
    }

    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        *self.0.read_within.lock().unwrap() = timeout;
        Ok(())
    }

    /// Ends the connection for every clone, a read or write under way too. The service sees it close once the last is dropped.
    pub fn shutdown(&self, _: std::net::Shutdown) -> io::Result<()> {
        // SAFETY: an open event.
        succeeded(unsafe { SetEvent(self.0.ended.as_raw_handle()) })
    }
}

/// An event that stays set, not set yet.
fn event() -> io::Result<OwnedHandle> {
    // SAFETY: no rights and no name of its own.
    let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
    // SAFETY: just made, and nobody else's.
    if event.is_null() { Err(io::Error::last_os_error()) } else { Ok(unsafe { OwnedHandle::from_raw_handle(event) }) }
}

impl Pipe {
    /// Has `start` begin a read or a write, and waits for it: how many bytes went. `within` over fails it as timed out, the
    /// connection ended here as a broken pipe. `start` is given the pipe and what Windows notes its progress in, and its
    /// buffer must outlive this call.
    fn wait_for(
        &self,
        within: Option<Duration>,
        start: impl FnOnce(RawHandle, *mut OVERLAPPED) -> windows_sys::core::BOOL,
    ) -> io::Result<usize> {
        let done = event()?;
        let mut progress = OVERLAPPED { hEvent: done.as_raw_handle(), ..Default::default() };
        let pipe = self.handle.as_raw_handle();
        // The connection first: one ended here is over, whatever there still is to read.
        let either = [self.ended.as_raw_handle(), done.as_raw_handle()];
        // SAFETY: an open event.
        if unsafe { WaitForSingleObject(either[0], 0) } == WAIT_OBJECT_0 {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        if let Err(e) = succeeded(start(pipe, &mut progress))
            && !is(&e, ERROR_IO_PENDING)
        {
            return Err(e);
        }
        #[cfg(test)]
        tests::under_way();
        let within = within.map_or(INFINITE, |d| u32::try_from(d.as_millis()).unwrap_or(INFINITE - 1));
        // SAFETY: two open events.
        let woke = unsafe { WaitForMultipleObjects(2, either.as_ptr(), 0, within) };
        if woke != WAIT_OBJECT_0 + 1 {
            // SAFETY: what was started above, or is over already.
            unsafe { CancelIoEx(pipe, &progress) };
        }
        let mut bytes = 0;
        // SAFETY: what was started above. This returns only once Windows is done with it and its buffer, cancelled or not.
        match succeeded(unsafe { GetOverlappedResult(pipe, &progress, &mut bytes, 1) }) {
            // Done after all, though the wait was over: what was read or written counts.
            Ok(()) => Ok(bytes as usize),
            Err(_) if woke == WAIT_TIMEOUT => Err(io::ErrorKind::TimedOut.into()),
            Err(_) if woke == WAIT_OBJECT_0 => Err(io::ErrorKind::BrokenPipe.into()),
            Err(e) => Err(e),
        }
    }
}

impl io::Read for Stream {
    /// Nothing more to read (`Ok(0)`) once either end closed, as on a socket.
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let (within, len) = (*self.0.read_within.lock().unwrap(), u32::try_from(buf.len()).unwrap_or(u32::MAX));
        // SAFETY: a buffer of the length told, which outlives the wait.
        let read =
            self.0.wait_for(within, |pipe, progress| unsafe { ReadFile(pipe, buf.as_mut_ptr(), len, std::ptr::null_mut(), progress) });
        match read {
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe || is(&e, ERROR_BROKEN_PIPE) || is(&e, ERROR_PIPE_NOT_CONNECTED) => Ok(0),
            read => read,
        }
    }
}

impl io::Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        // SAFETY: as for a read.
        self.0.wait_for(None, |pipe, progress| unsafe { WriteFile(pipe, buf.as_ptr(), len, std::ptr::null_mut(), progress) })
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Starts `exe` with no input and `log` as its output. It has no console, so none shows and Ctrl+C in the client's doesn't reach
/// it, and of the client's handles only those two: with any other (std passes all that can be) a program that reads what the
/// client prints would wait until the service exits.
pub fn service(exe: &Path, log: File) -> io::Result<()> {
    let nothing = File::open("NUL")?;
    let given = [nothing.as_raw_handle(), log.as_raw_handle()];
    for handle in given {
        // SAFETY: an open handle of this function's own.
        succeeded(unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) })?;
    }
    let exe: Vec<u16> = std::path::absolute(exe)?.as_os_str().encode_wide().collect();
    let quote = u16::from(b'"');
    let mut command: Vec<u16> = [quote].into_iter().chain(exe.iter().copied()).chain([quote, 0]).collect();
    let exe: Vec<u16> = exe.into_iter().chain([0]).collect();
    let (none, mut size) = (std::ptr::null_mut(), 0);
    // SAFETY: asks only for the size, which it tells by failing.
    unsafe { InitializeProcThreadAttributeList(none, 1, 0, &mut size) };
    let mut attributes = vec![0usize; size.div_ceil(size_of::<usize>())];
    let list = attributes.as_mut_ptr().cast();
    // SAFETY: a buffer of the size asked for.
    succeeded(unsafe { InitializeProcThreadAttributeList(list, 1, 0, &mut size) })?;
    let mut startup = STARTUPINFOEXW { lpAttributeList: list, ..Default::default() };
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    [startup.StartupInfo.hStdInput, startup.StartupInfo.hStdOutput, startup.StartupInfo.hStdError] = [given[0], given[1], given[1]];
    let mut started = PROCESS_INFORMATION::default();
    let flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | EXTENDED_STARTUPINFO_PRESENT;
    // SAFETY: the list made above and the handles in it live until it's deleted; the names end in a zero, and the command is
    // this function's to be written in; the size told says the startup's longer form is there.
    let spawned = unsafe {
        let kind = PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize;
        let spawned = succeeded(UpdateProcThreadAttribute(list, 0, kind, given.as_ptr().cast(), size_of_val(&given), none, none.cast()))
            .and_then(|()| {
                let startup = (&raw const startup).cast();
                succeeded(CreateProcessW(
                    exe.as_ptr(),
                    command.as_mut_ptr(),
                    none.cast(),
                    none.cast(),
                    1,
                    flags,
                    none,
                    none.cast(),
                    startup,
                    &mut started,
                ))
            });
        DeleteProcThreadAttributeList(list);
        spawned
    };
    spawned?;
    // SAFETY: both just opened, and nobody else's.
    drop(unsafe { [OwnedHandle::from_raw_handle(started.hProcess), OwnedHandle::from_raw_handle(started.hThread)] });
    Ok(())
}

/// Whom a Signal tells to quit, or ends: the service's process, held so that its pid can't become another's. It's this user's, as
/// the pipe ([`Stream::connect`]) and the data folder are.
pub struct Target {
    pid: u32,
    process: OwnedHandle,
}

impl Target {
    /// The process at the other end of `stream`.
    pub fn of(stream: &Stream) -> Result<Self, Error> {
        let mut pid = 0;
        // SAFETY: an open pipe, and a place for the answer.
        succeeded(unsafe { GetNamedPipeServerProcessId(stream.0.handle.as_raw_handle(), &mut pid) })
            .map_err(|e| TellRefusal::CantName(e.into()))?;
        let target = Self::hold(pid)?;
        let (pipe, none) = (stream.0.handle.as_raw_handle(), std::ptr::null_mut());
        // Its end still open now that it's held: what's held is that process, not one that got its pid in between.
        // SAFETY: an open pipe, and nothing asked to be written.
        if unsafe { PeekNamedPipe(pipe, none, 0, none.cast(), none.cast(), none.cast()) } == 0 {
            return Err(Error::Gone);
        }
        Ok(target)
    }

    /// The service that has `lock` open, for one whose pipe is full, so that it can't be asked who it is.
    pub fn holding(lock: &Path) -> Result<Self, Error> {
        let time = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
        let mut users = users_of(&[lock.to_owned()]).map_err(|e| TellRefusal::CantName(e.into()))?;
        users.sort_by_key(|user| time(user.Process.ProcessStartTime));
        let mut targets: Vec<_> = users
            .iter()
            .map(|user| {
                let target = Self::hold(user.Process.dwProcessId)?;
                // Another that got its pid in between started later.
                if target.started().map(time).ok() == Some(time(user.Process.ProcessStartTime)) { Ok(target) } else { Err(Error::Gone) }
            })
            .collect();
        // The service that started first: one that finds the lock taken has the file open for a moment too, as a scanner may.
        targets.sort_by_key(|target| !matches!(target, Ok(target) if target.sure().is_ok()));
        targets.into_iter().next().unwrap_or(Err(Error::Gone))
    }

    fn hold(pid: u32) -> Result<Self, Error> {
        let rights = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE;
        // SAFETY: takes no pointer.
        let process = unsafe { OpenProcess(rights, 0, pid) };
        if process.is_null() {
            let e = io::Error::last_os_error();
            // What Windows says of a pid nobody has.
            return Err(if is(&e, ERROR_INVALID_PARAMETER) {
                Error::Gone
            } else {
                TellRefusal::CantHold { pid: pid as i32, error: e.into() }.into()
            });
        }
        // SAFETY: just opened, and nobody else's.
        Ok(Self { pid, process: unsafe { OwnedHandle::from_raw_handle(process) } })
    }

    fn started(&self) -> io::Result<FILETIME> {
        let (mut started, mut other) = (FILETIME::default(), [FILETIME::default(); 3]);
        let [exit, kernel, user] = &mut other;
        // SAFETY: an open process, and a place for each time.
        succeeded(unsafe { GetProcessTimes(self.process.as_raw_handle(), &mut started, exit, kernel, user) })?;
        Ok(started)
    }

    /// Tells it to quit, or ends it by `force`, one that's suspended too, once its executable is `phantom-service.exe`.
    pub fn signal(self, force: bool) -> Result<(), Error> {
        self.sure()?;
        // SAFETY: an open process.
        let done = if force { succeeded(unsafe { TerminateProcess(self.process.as_raw_handle(), 1) }) } else { self.close() };
        done.map_err(|e| self.gone_or(TellRefusal::CantSignal { pid: self.pid as i32, error: e.into() }))
    }

    /// Fails unless its executable is `phantom-service.exe`.
    fn sure(&self) -> Result<(), Error> {
        let pid = self.pid as i32;
        let exe = self.exe().map_err(|e| self.gone_or(TellRefusal::CantSee { pid, error: e.into() }))?;
        if !exe.file_name().is_some_and(|name| name.eq_ignore_ascii_case(SERVICE_EXE)) {
            return Err(TellRefusal::NotPhantomService { pid, exe }.into());
        }
        Ok(())
    }

    /// That it's gone, if it is by now, else `refusal`.
    fn gone_or(&self, refusal: TellRefusal) -> Error {
        // SAFETY: an open process.
        if unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) } == WAIT_OBJECT_0 { Error::Gone } else { refusal.into() }
    }

    /// The executable it runs.
    fn exe(&self) -> io::Result<PathBuf> {
        let mut path = vec![0u16; 1 << 15];
        let mut len = path.len() as u32;
        // SAFETY: a buffer of the length told.
        succeeded(unsafe { QueryFullProcessImageNameW(self.process.as_raw_handle(), 0, path.as_mut_ptr(), &mut len) })?;
        Ok(std::ffi::OsString::from_wide(&path[..len as usize]).into())
    }

    /// Asks through its window. It has one from before it's on the pipe; none is found where it runs in another session (one
    /// started over ssh, say).
    fn close(&self) -> io::Result<()> {
        let window = window_of(self.pid, QUIT_WINDOW).ok_or_else(|| io::Error::from_raw_os_error(ERROR_INVALID_WINDOW_HANDLE as i32))?;
        // SAFETY: a message that carries no pointer.
        succeeded(unsafe { PostMessageW(window, WM_CLOSE, 0, 0) })
    }
}

#[cfg(test)]
mod tests;
