//! Windows: puts the icon and the name in `windows/phantom.rc` into phantom-gui.exe, with the Windows SDK's resource compiler,
//! which every MSVC toolchain has. Only on Windows: `scripts/windows-check.sh` links nothing.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    windows::resources();
}

#[cfg(windows)]
mod windows {
    use std::path::PathBuf;
    use std::process::Command;

    pub fn resources() {
        println!("cargo:rerun-if-changed=windows");
        let compiled = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets it")).join("phantom.res");
        let (sdk, version) = sdk();
        let include = |part: &str| sdk.join("Include").join(&version).join(part);
        let numbers = ["MAJOR", "MINOR", "PATCH"].map(|n| std::env::var(format!("CARGO_PKG_VERSION_{n}")).expect("cargo sets it"));
        let ran = Command::new(sdk.join("bin").join(&version).join("x64").join("rc.exe"))
            .args(["/nologo", "/d", &format!("PHANTOM_VERSION={},0", numbers.join(","))])
            .arg("/i")
            .arg(include("um"))
            .arg("/i")
            .arg(include("shared"))
            .arg("/fo")
            .arg(&compiled)
            .arg("windows/phantom.rc")
            .status();
        assert!(ran.as_ref().is_ok_and(|status| status.success()), "rc.exe: {ran:?}");
        println!("cargo:rustc-link-arg-bins={}", compiled.display());
    }

    /// The newest Windows 10 or 11 SDK with a resource compiler: its folder and version.
    fn sdk() -> (PathBuf, String) {
        let programs = std::env::var_os("ProgramFiles(x86)").expect("Windows sets it");
        let sdk = PathBuf::from(programs).join(r"Windows Kits\10");
        let versions = std::fs::read_dir(sdk.join("bin")).unwrap_or_else(|e| panic!("no Windows SDK in {}: {e}", sdk.display()));
        let versions = versions.filter_map(|entry| entry.ok()?.file_name().into_string().ok());
        let newest = versions.filter(|v| sdk.join("bin").join(v).join(r"x64\rc.exe").is_file() && v.starts_with("10.")).max();
        (sdk.clone(), newest.unwrap_or_else(|| panic!("no rc.exe in {}", sdk.display())))
    }
}
