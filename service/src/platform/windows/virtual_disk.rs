//! A real drive for a test that needs one to go and come back: an image file `diskpart` makes and attaches, which takes an
//! administrator, as CI's runner is.

use std::path::{Path, PathBuf};
use std::process::Command;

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
        self.on("detach vdisk").unwrap();
    }

    /// Plugs it in again, under its letter.
    pub fn back(&self) {
        self.on("attach vdisk").unwrap();
    }

    fn on(&self, does: &str) -> Result<(), String> {
        diskpart(&[&format!("select vdisk file=\"{}\"", self.image.display()), does])
    }
}

impl Drop for VirtualDisk {
    fn drop(&mut self) {
        // Fails on one that's detached already.
        let _ = self.on("detach vdisk");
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
