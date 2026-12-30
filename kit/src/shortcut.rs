//! A shortcut as it's written, and its keys one by one: "⇧⌘Z" on macOS, "Ctrl+Shift+Z" elsewhere.

/// The modifiers macOS writes as signs, with nothing between them and the key.
const SIGNS: [char; 4] = ['⌃', '⌥', '⇧', '⌘'];

/// The keys of a `shortcut`, in order.
pub fn keys_of(shortcut: &str) -> Vec<&str> {
    let mut rest = shortcut;
    let mut keys = Vec::new();
    while let Some(sign) = rest.chars().next().filter(|c| SIGNS.contains(c)) {
        let (key, after) = rest.split_at(sign.len_utf8());
        keys.push(key);
        rest = after;
    }
    // A "+" that starts what's left is the key itself (Zoom In).
    while let Some((at, _)) = rest.char_indices().skip(1).find(|(_, c)| *c == '+') {
        keys.push(&rest[..at]);
        rest = &rest[at + 1..];
    }
    keys.extend((!rest.is_empty()).then_some(rest));
    keys
}

/// `keys` written as one shortcut, which [`keys_of`] takes apart again.
pub(super) fn shortcut(keys: &[String]) -> String {
    let mut written = String::new();
    for (i, key) in keys.iter().enumerate() {
        written.push_str(key);
        if i + 1 < keys.len() && !key.starts_with(SIGNS) {
            written.push('+');
        }
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_is_taken_apart_and_put_together() {
        for (written, keys) in [
            ("⇧⌘Z", &["⇧", "⌘", "Z"][..]),
            ("⌘⌫", &["⌘", "⌫"]),
            ("⌘,", &["⌘", ","]),
            ("⌘+", &["⌘", "+"]),
            ("⇧Return", &["⇧", "Return"]),
            ("Space", &["Space"]),
            ("Ctrl+Shift+Z", &["Ctrl", "Shift", "Z"]),
            ("Ctrl++", &["Ctrl", "+"]),
            ("Delete", &["Delete"]),
        ] {
            assert_eq!(keys_of(written), keys);
            assert_eq!(shortcut(&keys.iter().map(|k| k.to_string()).collect::<Vec<_>>()), written);
        }
    }
}
