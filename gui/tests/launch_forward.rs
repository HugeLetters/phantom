//! Linux: `phantom-gui 'magnet:?…'` and `phantom-gui x.torrent`, run while Phantom already runs,
//! hand the running one a magnet as `magnet://?…` and the file as an absolute `file://…` URI,
//! the forms Rune's single instance routes to `on_open_url` and `on_open_files`
//! (`gui/src/platform/launch_args.rs`). The running Phantom is a socket this test listens on, in a
//! temporary runtime folder, speaking Rune's hand-off protocol (`open_url/instance/frame.rs` and
//! `instance/linux.rs`, rev 0e48b55): the message is MAGIC, the body's length (u32, little-endian)
//! and the body (records: a tag byte, a u32 little-endian length, the bytes; tag 4 is an
//! argument), and the answer is one byte, `A`. That covers the
//! re-execution, its environment and argv0, and the hand-off. What the running GUI does with the
//! URI is `platform::open_url` and `platform::open_files`, tried in `gui/src/tests.rs`.
//! Nothing here opens a window: a launch that is handed on exits before it makes one.
#![cfg(target_os = "linux")]

use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

const APP_ID: &str = "io.github.hugeletters.phantom";
/// Rune's `frame::MAGIC_V3`, what a launch sends.
const MAGIC: &[u8] = b"rune-instance 3\0";
/// Rune's `frame::TAG_ARG`: a record holding one argument.
const TAG_ARG: u8 = 4;
const MAGNET: &str = "magnet:?xt=urn:btih:00000000000000000000000000000000000000aa&dn=Big+Buck+Bunny";

/// `instance_id` of a GUI on `data_dir` (`gui/src/platform/instance.rs`): FNV-1a of its bytes.
fn instance_id(data_dir: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let hash =
        data_dir.as_os_str().as_bytes().iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3));
    format!("{APP_ID}.data_{hash:016x}")
}

/// Launches `phantom-gui args` from `cwd` against a listener standing in for the running Phantom;
/// returns the arguments it was handed (Rune's launch id and activation token come in records of
/// their own).
fn handed_over(cwd: &Path, args: &[&str]) -> Vec<String> {
    let runtime = tempfile::Builder::new().prefix("pr").tempdir_in("/tmp").unwrap();
    let (home, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let socket = runtime.path().join(format!("rune-instance-{}.sock", instance_id(data.path())));
    let listener = UnixListener::bind(&socket).unwrap();
    listener.set_nonblocking(true).unwrap();

    let mut gui = Command::new(env!("CARGO_BIN_EXE_phantom-gui"))
        .args(args)
        .current_dir(cwd)
        .env("XDG_RUNTIME_DIR", runtime.path())
        .env("XDG_DATA_HOME", home.path())
        .env("HOME", home.path())
        .env("PHANTOM_DATA_DIR", data.path())
        .env("PHANTOM_DOWNLOAD_DIR", home.path())
        .env_remove("XDG_ACTIVATION_TOKEN")
        .env_remove("DESKTOP_STARTUP_ID")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("DISPLAY")
        .spawn()
        .unwrap();

    let deadline = Instant::now() + Duration::from_secs(15);
    let mut stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            Err(e) => {
                gui.kill().ok();
                panic!("the launch handed nothing on: {e}");
            }
        }
    };
    stream.set_nonblocking(false).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut head = [0u8; MAGIC.len() + 4];
    stream.read_exact(&mut head).unwrap();
    let len = u32::from_le_bytes(head.strip_prefix(MAGIC).expect("Rune's magic").try_into().unwrap()) as usize;
    let mut body = vec![0u8; len];
    stream.read_exact(&mut body).unwrap();
    stream.write_all(b"A").unwrap();
    assert!(gui.wait().unwrap().success(), "a launch that was handed on exits at once");

    let mut args = Vec::new();
    let mut rest = body.as_slice();
    while let [tag, a, b, c, d, tail @ ..] = rest {
        let (record, tail) = tail.split_at(u32::from_le_bytes([*a, *b, *c, *d]) as usize);
        if *tag == TAG_ARG {
            args.push(String::from_utf8(record.to_vec()).unwrap());
        }
        rest = tail;
    }
    assert!(rest.is_empty(), "the body ends on a whole record");
    args
}

#[test]
fn a_magnet_launched_beside_a_running_phantom_is_handed_on_as_rune_takes_it() {
    let cwd = tempfile::tempdir().unwrap();
    assert_eq!(handed_over(cwd.path(), &[MAGNET]), ["magnet://?xt=urn:btih:00000000000000000000000000000000000000aa&dn=Big+Buck+Bunny"]);
}

#[test]
fn a_relative_torrent_launched_beside_a_running_phantom_is_handed_on_as_an_absolute_file_uri() {
    let cwd = tempfile::Builder::new().prefix("my torrents ").tempdir().unwrap();
    let cwd_path = cwd.path().canonicalize().unwrap();
    let encoded = cwd_path.to_str().unwrap().replace(' ', "%20");
    assert_eq!(handed_over(&cwd_path, &["x.torrent"]), [format!("file://{encoded}/x.torrent")]);
}
