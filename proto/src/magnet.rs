//! The magnet link of a torrent, built in one place: Copy magnet link (`client`) and the link an
//! Undo offers for a torrent without info (`service`) are the same text for the same torrent.

/// `magnet:?xt=urn:btih:<info_hash>`, then `&dn=` the name and a `&tr=` per tracker, all
/// percent-encoded. A blank tracker (`str::trim` leaves nothing: #510, #519) is no tracker.
pub fn magnet(info_hash: &str, name: Option<&str>, trackers: &[String]) -> String {
    let mut link = format!("magnet:?xt=urn:btih:{info_hash}");
    if let Some(name) = name {
        link.push_str("&dn=");
        percent_encode(name, &mut link);
    }
    for tracker in trackers.iter().filter(|t| !t.trim().is_empty()) {
        link.push_str("&tr=");
        percent_encode(tracker, &mut link);
    }
    link
}

fn percent_encode(text: &str, out: &mut String) {
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_names_the_hash_name_and_trackers_and_skips_blank_ones() {
        let hash = "ab".repeat(20);
        let trackers = ["".into(), "\u{2000}".into(), "http://t/a b".into()];
        assert_eq!(
            magnet(&hash, Some("Big Buck"), &trackers),
            format!("magnet:?xt=urn:btih:{hash}&dn=Big%20Buck&tr=http%3A%2F%2Ft%2Fa%20b")
        );
        assert_eq!(magnet(&hash, None, &[]), format!("magnet:?xt=urn:btih:{hash}"));
    }
}
