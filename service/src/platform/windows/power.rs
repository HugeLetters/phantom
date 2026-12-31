//! Keeping the computer awake: a power request, which `powercfg /requests` lists with its reason. The computer doesn't go to
//! sleep on its own while it's set; the display still may.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use anyhow::Result;
use proto::platform::own::wide;
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::System::Power::{PowerClearRequest, PowerCreateRequest, PowerRequestSystemRequired, PowerSetRequest};
use windows_sys::Win32::System::Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0};

use super::super::Hold;

/// A power request, set. The system lets go of one whose process ended.
pub struct Assertion(OwnedHandle);

pub const HOLDS: &[Hold] = &[Hold::Sleep];

pub fn prevent_idle_sleep(name: &str, _hold: Hold) -> Result<Assertion> {
    let mut reason = wide(name);
    let context = REASON_CONTEXT {
        Version: 0,
        Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
        Reason: REASON_CONTEXT_0 { SimpleReasonString: reason.as_mut_ptr() },
    };
    // SAFETY: the context and its text outlive the call, which copies them.
    let request = unsafe { PowerCreateRequest(&context) };
    if request.is_null() || request == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error().into());
    }
    // SAFETY: just made, and nobody else's.
    let request = unsafe { OwnedHandle::from_raw_handle(request) };
    // SAFETY: an open power request.
    match unsafe { PowerSetRequest(request.as_raw_handle(), PowerRequestSystemRequired) } {
        0 => Err(io::Error::last_os_error().into()),
        _ => Ok(Assertion(request)),
    }
}

pub fn release(assertion: Assertion) -> Result<()> {
    // SAFETY: an open power request, set as this.
    match unsafe { PowerClearRequest(assertion.0.as_raw_handle(), PowerRequestSystemRequired) } {
        0 => Err(io::Error::last_os_error().into()),
        _ => Ok(()),
    }
}
