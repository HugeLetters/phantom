//! What Windows shows of a program of Phantom's: its icon, name and version (`phantom.rc`), put into it by the Windows SDK's
//! resource compiler, which every MSVC toolchain has. Part of the build scripts of `gui`, `service` and `cli`. Only on Windows:
//! `scripts/windows-check.sh` links nothing.

/// Gives the program being built its icon, the version of its crate and `name`: what Task Manager lists it by.
pub fn describe(name: &str) {
    #[cfg(windows)]
    windows::describe(name);
    #[cfg(not(windows))]
    let _ = name;
}

#[cfg(windows)]
mod windows {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    pub fn describe(name: &str) {
        let env = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("cargo sets {name}"));
        let ours = Path::new(&env("CARGO_MANIFEST_DIR")).join(r"..\windows");
        println!("cargo:rerun-if-changed={}", ours.display());
        let out = PathBuf::from(env("OUT_DIR"));
        let (script, compiled) = (out.join("program.rc"), out.join("program.res"));
        let (sdk, version) = sdk();
        let include = |part: &str| sdk.join("Include").join(&version).join(part);
        let numbers = ["MAJOR", "MINOR", "PATCH"].map(|n| env(&format!("CARGO_PKG_VERSION_{n}"))).join(",");
        // Defined in a file, not as arguments: a name has spaces.
        let defined = format!(
            "#define PROGRAM_NAME \"{name}\"\r\n#define PROGRAM_VERSION {numbers},0\r\n#define PROGRAM_VERSION_TEXT \"{}\"\r\n#include \"phantom.rc\"\r\n",
            env("CARGO_PKG_VERSION")
        );
        std::fs::write(&script, defined).expect("cargo's own folder");
        let ran = Command::new(sdk.join("bin").join(&version).join("x64").join("rc.exe"))
            .arg("/nologo")
            .args([&ours, &include("um"), &include("shared")].into_iter().flat_map(|folder| ["/i".as_ref(), folder.as_os_str()]))
            .arg("/fo")
            .args([&compiled, &script])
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
