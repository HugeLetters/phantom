//! A real drive for a test that needs one to go and come back: an image file `diskpart` makes, which takes an
//! administrator, as CI's runner is.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use windows_sys::Win32::Storage::Vhd::{
    ATTACH_VIRTUAL_DISK_FLAG_PERMANENT_LIFETIME, AttachVirtualDisk, DETACH_VIRTUAL_DISK_FLAG_NONE, DetachVirtualDisk,
    OPEN_VIRTUAL_DISK_FLAG_NONE, OpenVirtualDisk, VIRTUAL_DISK_ACCESS_ALL, VIRTUAL_STORAGE_TYPE, VIRTUAL_STORAGE_TYPE_DEVICE_VHD,
    VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
};

/// An NTFS drive with a letter, detached when dropped.
pub struct VirtualDisk {
    /// What's on the drive, byte for byte, then 512 bytes that say what it is.
    pub image: PathBuf,
    pub mount: PathBuf,
}

impl VirtualDisk {
    /// 32 MB, kept in `dir`, as `letter`, which no other test may use.
    pub fn new(dir: &Path, letter: char) -> Self {
        // `diskpart` detaches none whose path is a short one (`RUNNER~1`).
        let dir = super::volume::plain(dir.canonicalize().unwrap().into());
        let disk = Self { image: dir.join(format!("{letter}.vhd")), mount: format!(r"{letter}:\").into() };
        assert!(!disk.mount.exists(), "{letter}: is taken");
        diskpart(&[
            &format!("create vdisk file=\"{}\" maximum=32 type=fixed", disk.image.display()),
            "attach vdisk",
            "create partition primary",
            "format fs=ntfs quick",
            &format!("assign letter={letter}"),
        ])
        .unwrap();
        disk
    }

    /// Takes it away as one pulled out goes, whatever is open on it.
    pub fn eject(&self) {
        assert_eq!(self.detach(), 0);
    }

    /// Plugs it in again, under its letter, and waits for that.
    pub fn back(&self) {
        let (disk, none) = (self.open(), std::ptr::null_mut());
        // SAFETY: an open virtual disk, and none of what may be left out.
        let told = unsafe {
            AttachVirtualDisk(
                disk.as_raw_handle(),
                none,
                ATTACH_VIRTUAL_DISK_FLAG_PERMANENT_LIFETIME,
                0,
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        assert_eq!(told, 0);
        let asked = Instant::now();
        while !self.mount.exists() {
            assert!(asked.elapsed() < Duration::from_secs(20), "{} never came back", self.mount.display());
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn detach(&self) -> u32 {
        // SAFETY: an open virtual disk.
        unsafe { DetachVirtualDisk(self.open().as_raw_handle(), DETACH_VIRTUAL_DISK_FLAG_NONE, 0) }
    }

    fn open(&self) -> OwnedHandle {
        let kind = VIRTUAL_STORAGE_TYPE { DeviceId: VIRTUAL_STORAGE_TYPE_DEVICE_VHD, VendorId: VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT };
        let (path, mut disk) = (super::moves::zero_ended(&self.image), std::ptr::null_mut());
        // SAFETY: a path that ends in a zero, and a place for the handle, owned here once it's given.
        unsafe {
            let told =
                OpenVirtualDisk(&kind, path.as_ptr(), VIRTUAL_DISK_ACCESS_ALL, OPEN_VIRTUAL_DISK_FLAG_NONE, std::ptr::null(), &mut disk);
            assert_eq!(told, 0, "{}", self.image.display());
            OwnedHandle::from_raw_handle(disk)
        }
    }
}

impl Drop for VirtualDisk {
    fn drop(&mut self) {
        // Fails on one that's detached already.
        let _ = self.detach();
    }
}

/// Runs `lines` in `diskpart`, which ends at the first that fails.
fn diskpart(lines: &[&str]) -> Result<(), String> {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("script");
    std::fs::write(&script, lines.join("\r\n")).unwrap();
    let out = Command::new("diskpart").arg("/s").arg(&script).output().unwrap();
    if out.status.success() { Ok(()) } else { Err(format!("{lines:?}: {}", String::from_utf8_lossy(&out.stdout))) }
}
