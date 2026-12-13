//! A line in the unified log (subsystem `io.github.hugeletters.phantom`, category `docktile`), public:
//! the plugin runs in a Dock helper with no other place to report to, and the app logs its side of
//! the hand-over there too, so one `log stream` shows both (#71).
use std::ffi::{CString, c_void};
use std::sync::OnceLock;

/// The subsystem and category the lines go under.
pub const SUBSYSTEM: &str = "io.github.hugeletters.phantom";
pub const CATEGORY: &str = "docktile";

#[link(name = "System", kind = "dylib")]
unsafe extern "C" {
    static __dso_handle: c_void;
    fn os_log_create(subsystem: *const i8, category: *const i8) -> *mut c_void;
    fn _os_log_impl(dso: *const c_void, log: *mut c_void, kind: u8, format: *const i8, buf: *const u8, size: u32);
}

struct Log(*mut c_void);
// SAFETY: an `os_log_t` is usable from any thread and lives for the process.
unsafe impl Send for Log {}
unsafe impl Sync for Log {}

/// Logs `message` at the default level, public (`%{public}s`).
pub fn log(message: &str) {
    static LOG: OnceLock<Log> = OnceLock::new();
    let log = LOG.get_or_init(|| {
        let (subsystem, category) = (CString::new(SUBSYSTEM).unwrap(), CString::new(CATEGORY).unwrap());
        // SAFETY: two C strings; the handle is never freed.
        Log(unsafe { os_log_create(subsystem.as_ptr(), category.as_ptr()) })
    });
    let Ok(message) = CString::new(message.replace('\0', " ")) else { return };
    // The format must sit in this image, which `__dso_handle` names: a literal does.
    const FORMAT: &[u8] = b"%{public}s\0";
    // The arguments as `os_log` packs them: has-non-scalar, one argument; a public string, a pointer.
    let mut buf = [0u8; 12];
    buf[0] = 0x02;
    buf[1] = 1;
    buf[2] = 0x22;
    buf[3] = 8;
    buf[4..12].copy_from_slice(&(message.as_ptr() as u64).to_ne_bytes());
    // SAFETY: the format and buffer agree; `message` outlives the call.
    unsafe { _os_log_impl(&raw const __dso_handle, log.0, 0, FORMAT.as_ptr().cast(), buf.as_ptr(), buf.len() as u32) };
}
