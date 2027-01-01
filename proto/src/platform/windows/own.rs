//! What's this user's alone: a security descriptor made for them, and whether something open is theirs. The user is told by
//! their SID, the same whether a program runs elevated or not; what an elevated one makes would otherwise belong to all
//! administrators.

use std::fs::OpenOptions;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::path::Path;

use windows_sys::Win32::Foundation::{HANDLE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT,
    SE_KERNEL_OBJECT, SE_OBJECT_TYPE,
};
use windows_sys::Win32::Security::{
    ACL, GetSecurityDescriptorDacl, GetSecurityDescriptorOwner, GetTokenInformation, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
    PSID, SECURITY_ATTRIBUTES, SetTokenInformation, TOKEN_ADJUST_DEFAULT, TOKEN_ELEVATION, TOKEN_OWNER, TOKEN_QUERY, TOKEN_USER,
    TokenElevation, TokenOwner, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, READ_CONTROL};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use crate::platform::{succeeded, wide};

/// A block Windows allocated for us.
struct Local(*mut core::ffi::c_void);

impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: allocated by a call that says to free it so, once.
        unsafe { LocalFree(self.0) };
    }
}

/// What says who this program runs as.
fn token() -> io::Result<OwnedHandle> {
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: the process's own pseudo handle, and a place for the token's.
    succeeded(unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_ADJUST_DEFAULT, &mut token) })?;
    // SAFETY: just opened, and nobody else's.
    Ok(unsafe { OwnedHandle::from_raw_handle(token) })
}

/// What this program makes from now on belongs to this user. Otherwise what an elevated one makes is all administrators'.
pub fn make_as_user() -> io::Result<()> {
    let (token, mine) = (token()?, Descriptor::private_folder()?);
    let owner = TOKEN_OWNER { Owner: mine.owner()? };
    // SAFETY: an open token, and the class's own struct, whose SID lives through the call.
    succeeded(unsafe { SetTokenInformation(token.as_raw_handle(), TokenOwner, (&raw const owner).cast(), size_of::<TOKEN_OWNER>() as u32) })
}

/// Whether this program runs elevated, with an administrator's rights.
pub fn elevated() -> io::Result<bool> {
    let token = token()?;
    let mut told = TOKEN_ELEVATION::default();
    let mut len = 0;
    // SAFETY: a buffer of the length told, for the class's own struct.
    succeeded(unsafe {
        GetTokenInformation(token.as_raw_handle(), TokenElevation, (&raw mut told).cast(), size_of_val(&told) as u32, &mut len)
    })?;
    Ok(told.TokenIsElevated != 0)
}

/// Who runs this program, as `S-1-5-21-…`.
pub fn user() -> io::Result<String> {
    let token = token()?;
    // As aligned as a TOKEN_USER is, with room for the longest SID (68 bytes) after it.
    let mut told = [0u64; 16];
    let mut len = 0;
    // SAFETY: a buffer of the length told, for the class's own struct.
    succeeded(unsafe {
        GetTokenInformation(token.as_raw_handle(), TokenUser, told.as_mut_ptr().cast(), size_of_val(&told) as u32, &mut len)
    })?;
    // SAFETY: filled with a TOKEN_USER, whose SID is in the same buffer.
    unsafe { text_of((*told.as_ptr().cast::<TOKEN_USER>()).User.Sid) }
}

/// # Safety
/// `sid` must be a valid SID.
unsafe fn text_of(sid: PSID) -> io::Result<String> {
    let mut text = std::ptr::null_mut();
    // SAFETY: a valid SID, by this function's own terms.
    succeeded(unsafe { ConvertSidToStringSidW(sid, &mut text) })?;
    let _freed = Local(text.cast());
    // SAFETY: text that ends in a zero, ours until it's freed.
    Ok(unsafe {
        let len = (0..).take_while(|&n| *text.add(n) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(text, len))
    })
}

/// Who may do what with something, for the calls that make it.
pub struct Descriptor(Local);

// SAFETY: never changed once made, and freed once.
unsafe impl Send for Descriptor {}
// SAFETY: as above.
unsafe impl Sync for Descriptor {}

impl Descriptor {
    /// Belongs to this user, who alone may do anything with it.
    pub fn private() -> io::Result<Self> {
        let user = user()?;
        Self::written(&format!("O:{user}D:P(A;;FA;;;{user})"))
    }

    /// A folder of this user's, and all that's in it: nobody else's but the system's and its administrators', whom nothing keeps
    /// out anyway, as Windows has the profile folder. It takes nothing over from the folder above.
    pub fn private_folder() -> io::Result<Self> {
        let user = user()?;
        Self::written(&format!("O:{user}D:P(A;OICI;FA;;;{user})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)"))
    }

    /// As `text` says, in the security descriptor definition language.
    fn written(text: &str) -> io::Result<Self> {
        let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        let text = wide(text);
        // SAFETY: text that ends in a zero, and a place for what's made.
        succeeded(unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(), SDDL_REVISION_1, &mut descriptor, std::ptr::null_mut())
        })?;
        Ok(Self(Local(descriptor)))
    }

    /// For a call that makes something: valid while this is.
    pub fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: self.0.0, bInheritHandle: 0 }
    }

    /// Whose what it's for is: valid while this is.
    pub fn owner(&self) -> io::Result<PSID> {
        let (mut owner, mut defaulted) = (std::ptr::null_mut(), 0);
        // SAFETY: a valid descriptor, and places for the answers.
        succeeded(unsafe { GetSecurityDescriptorOwner(self.0.0, &mut owner, &mut defaulted) })?;
        Ok(owner)
    }

    /// Its list of who may do what: valid while this is.
    pub fn list(&self) -> io::Result<*const ACL> {
        let (mut there, mut defaulted, mut list) = (0, 0, std::ptr::null_mut());
        // SAFETY: a valid descriptor, and places for the answers.
        succeeded(unsafe { GetSecurityDescriptorDacl(self.0.0, &mut there, &mut list, &mut defaulted) })?;
        Ok(list)
    }
}

/// Whether what's open as `handle`, a pipe say, belongs to this user: only they, or an administrator, can have made it so.
pub fn owns(handle: RawHandle) -> io::Result<bool> {
    Ok(owner(handle, SE_KERNEL_OBJECT)? == Some(user()?))
}

/// Who the file or folder at `path` belongs to, as [`user`] tells them; none where nothing says.
pub fn owner_of(path: &Path) -> io::Result<Option<String>> {
    // A folder opens only with this flag, and its owner is read with this right alone.
    let open = OpenOptions::new().access_mode(READ_CONTROL).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(path)?;
    owner(open.as_raw_handle(), SE_FILE_OBJECT)
}

fn owner(handle: RawHandle, kind: SE_OBJECT_TYPE) -> io::Result<Option<String>> {
    let (mut owner, mut descriptor) = (std::ptr::null_mut(), std::ptr::null_mut());
    let none = std::ptr::null_mut();
    // SAFETY: an open handle, and places for the answers asked for.
    let told =
        unsafe { GetSecurityInfo(handle, kind, OWNER_SECURITY_INFORMATION, &mut owner, none, none.cast(), none.cast(), &mut descriptor) };
    if told != 0 {
        return Err(io::Error::from_raw_os_error(told as i32));
    }
    let _freed = Local(descriptor);
    if owner.is_null() {
        return Ok(None);
    }
    // SAFETY: the owner's SID, in the descriptor held here.
    unsafe { text_of(owner) }.map(Some)
}
