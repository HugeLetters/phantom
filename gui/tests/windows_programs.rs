//! Windows: the three programs as a person's PC meets them: nothing they need is missing from a clean Windows, and each says
//! what it is.
#![cfg(windows)]

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::null_mut;

use windows_sys::Win32::UI::Shell::ExtractIconExW;

/// With the name each has in Task Manager.
const PROGRAMS: [(&str, &str); 3] =
    [("phantom-gui.exe", "Phantom"), ("phantom-service.exe", "Phantom service"), ("phantom.exe", "Phantom command line")];

fn built(program: &str) -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_phantom-gui")).with_file_name(program)
}

fn output(command: &mut Command) -> String {
    let out = command.output().unwrap();
    assert!(out.status.success(), "{command:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap()
}

/// The newest of Microsoft's own tools that list what a program loads.
fn dumpbin() -> PathBuf {
    let programs = PathBuf::from(std::env::var_os("ProgramFiles(x86)").unwrap());
    let vswhere = programs.join(r"Microsoft Visual Studio\Installer\vswhere.exe");
    let found = output(Command::new(vswhere).args(["-latest", "-products", "*", "-find", r"VC\Tools\MSVC\**\Hostx64\x64\dumpbin.exe"]));
    found.lines().last().expect("dumpbin, which comes with the linker").into()
}

/// The Visual C++ runtime is a download of its own, and a runner has it: that the programs start there shows nothing.
#[test]
fn no_program_needs_the_c_runtime_installed() {
    let dumpbin = dumpbin();
    for (program, _) in PROGRAMS {
        // Those loaded at the start, and those on first use.
        let listed = output(Command::new(&dumpbin).args(["/nologo", "/dependents"]).arg(built(program))).to_lowercase();
        let loaded: Vec<&str> = listed.lines().map(str::trim).filter(|line| line.ends_with(".dll")).collect();
        assert!(loaded.contains(&"kernel32.dll"), "{program}: {listed}");
        println!("{program} loads {}", loaded.join(", "));
        let runtime = |dll: &&&str| {
            ["vcruntime", "msvcp", "msvcr", "ucrtbase", "api-ms-win-crt", "concrt", "vcomp"].iter().any(|r| dll.starts_with(r))
        };
        assert_eq!(loaded.iter().filter(runtime).collect::<Vec<_>>(), [&""; 0], "{program}");
    }
}

#[test]
fn each_program_has_its_icon_name_and_version() {
    for (program, name) in PROGRAMS {
        let exe = built(program);
        let script = "$v = (Get-Item -LiteralPath $env:PROGRAM).VersionInfo; \
                      $v.FileDescription, $v.ProductName, $v.FileVersion, $v.ProductVersion, [string]$v.FileVersionRaw";
        let said = output(Command::new("powershell").args(["-NoProfile", "-Command", script]).env("PROGRAM", &exe));
        let version = env!("CARGO_PKG_VERSION");
        assert_eq!(said.lines().collect::<Vec<_>>(), [name, "Phantom", version, version, &format!("{version}.0")], "{program}");
        let path: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: a name that ends in a zero; asked for no icon, it only counts them.
        assert_eq!(unsafe { ExtractIconExW(path.as_ptr(), -1, null_mut(), null_mut(), 0) }, 1, "{program}'s icon");
    }
}
