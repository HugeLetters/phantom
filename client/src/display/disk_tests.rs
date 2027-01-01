use proptest::prelude::*;
use proto::Needs;
use proto::platform::test_path;

use super::*;

/// A disk with `free` GiB and torrents 0, 1, … needing `needs` GiB each.
fn volume(mount: &str, name: &str, free: u64, needs: &[u64]) -> Volume {
    Volume {
        mount: test_path(mount),
        name: name.into(),
        free_bytes: Some(free << 30),
        needs: needs.iter().enumerate().map(|(id, gib)| Needs { id: id as u64, bytes: gib << 30 }).collect(),
    }
}

proptest! {
    /// A disk is called by the name it has, wherever it's mounted, and the hover names it.
    #[test]
    fn a_disk_is_called_by_its_own_name(name in "[A-Za-z0-9 ]{1,12}", mount in "/[a-z]{1,6}(/[a-z]{1,6})?") {
        let v = volume(&mount, &name, 3, &[12]);
        prop_assert_eq!(disk(&v), name.clone());
        let said = short_on_space(&v, 0).unwrap();
        prop_assert!(said.starts_with(&format!("{name} is short on space: ")), "{}", said);
    }
}

#[test]
fn a_disk_with_no_name_is_called_by_its_mount() {
    assert_eq!(disk(&volume("/Volumes/MyDisk", "", 3, &[12])), test_path("/Volumes/MyDisk").display().to_string().as_str());
}

#[test]
fn a_disk_that_isnt_short_has_nothing_to_say() {
    let mut v = volume("/Volumes/MyDisk", "MyDisk", 20, &[6, 6]);
    assert_eq!(short_on_space(&v, 0), None);
    v.free_bytes = None;
    assert_eq!(short_on_space(&v, 0), None, "free space not known: not short");
}

/// Two sizes that would both read "1.0 GiB" (#1479).
#[test]
fn a_disk_only_just_short_says_by_how_much() {
    let mut v = volume("/Volumes/MyDisk", "MyDisk", 1, &[1]);
    v.free_bytes = Some(1001 << 20);
    assert_eq!(short_on_space(&v, 0).as_deref(), Some("MyDisk is short on space: 1,001 MiB free; this torrent still needs 1,024 MiB."));
}

/// The three cases: one that can't fit even alone says so of itself, whatever the others need;
/// the others say the disk's whole picture; one alone on its disk says "this torrent".
#[test]
fn the_hover_says_the_disk_s_picture_or_a_torrents_own() {
    // 5 GiB free; torrents needing 6, 4 and 2: the first can't fit alone.
    let v = volume("/Volumes/MyDisk", "MyDisk", 5, &[6, 4, 2]);
    assert_eq!(short_on_space(&v, 0).as_deref(), Some("MyDisk is short on space: 5.0 GiB free; this torrent still needs 6.0 GiB."));
    for id in [1, 2] {
        assert_eq!(
            short_on_space(&v, id).as_deref(),
            Some("MyDisk is short on space: 5.0 GiB free; this and 2 other torrents still need 12.0 GiB."),
            "torrent {id}, which fits alone"
        );
    }
    // Two torrents, neither too big alone.
    let two = volume("/Volumes/MyDisk", "MyDisk", 5, &[3, 3]);
    assert_eq!(
        short_on_space(&two, 1).as_deref(),
        Some("MyDisk is short on space: 5.0 GiB free; this and 1 other torrent still need 6.0 GiB.")
    );
    // Alone on its disk, and too big: "this torrent".
    let alone = volume("/Volumes/MyDisk", "MyDisk", 3, &[12]);
    assert_eq!(short_on_space(&alone, 0).as_deref(), Some("MyDisk is short on space: 3.0 GiB free; this torrent still needs 12.0 GiB."));
    // One that isn't among those that need space has nothing to say of its own: it's never asked.
}
