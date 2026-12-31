//! The service built for Linux and Windows carries a linker's id, which `proto::files::exe_id` reads from its
//! headers instead of hashing a file of hundreds of MB (#746): a start on a busy machine within
//! the time a client waits for it.
#![cfg(any(target_os = "linux", windows))]

#[test]
fn the_service_has_its_linkers_id_and_its_id_is_that() {
    let exe = std::path::Path::new(env!("CARGO_BIN_EXE_phantom-service"));
    let id = proto::files::exe_id(exe).unwrap();
    // SHA-1, as service/build.rs asks, or Windows' GUID and age: 20 bytes. A hash of the bytes is 16 hex digits.
    assert!(id.len() == 40 && id.chars().all(|c| c.is_ascii_hexdigit()), "the id is {id}");
    let start = std::time::Instant::now();
    proto::files::exe_id(exe).unwrap();
    assert!(start.elapsed() < std::time::Duration::from_millis(500), "read the headers, not the file");
}
