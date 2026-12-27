//! How a drive takes names, as the service compares them (its `platform::Names`): Unicode's forms of a
//! name as one where the service's system does, then `proto::layout`'s rule.

use proto::layout::{Spelling, folded};

/// How a torrent's drive takes names.
#[derive(Debug, Clone, Copy)]
pub struct Names {
    /// Whether `a.txt` and `A.txt` are two names (`Details::tells_cases`).
    pub tells_cases: bool,
}

impl Spelling for Names {
    fn key(&self, name: &str) -> String {
        folded(&self.composed(name), self.tells_cases)
    }

    /// In Unicode's composed form (NFC), as Foundation has it: the Mac's drives keep one name for `é` as one
    /// character and as `e` and an accent.
    #[cfg(target_os = "macos")]
    fn composed(&self, name: &str) -> String {
        objc2_foundation::NSString::from_str(name).precomposedStringWithCanonicalMapping().to_string()
    }
}
