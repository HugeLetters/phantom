//! Streaming a file to a player while it downloads (#126): which files Open streams, and which the
//! service serves the bytes of. The engine's and the GUI's fake's.

use std::path::Path;

use proto::Priority;

use super::{Phase, State};

/// What the rules read of a file.
#[derive(Debug, Clone, Copy)]
pub struct File<'a> {
    pub path: &'a Path,
    pub priority: Priority,
    /// The torrent has all of it.
    pub whole: bool,
}

/// The kinds of file that can be streamed, by extension, with the media type a player is told: the one
/// place that says which. Video only, for now.
const KINDS: [(&str, &str); 13] = [
    ("mp4", "video/mp4"),
    ("m4v", "video/mp4"),
    ("mov", "video/quicktime"),
    ("mkv", "video/x-matroska"),
    ("webm", "video/webm"),
    ("avi", "video/x-msvideo"),
    ("mpg", "video/mpeg"),
    ("mpeg", "video/mpeg"),
    ("ts", "video/mp2t"),
    ("mts", "video/mp2t"),
    ("m2ts", "video/mp2t"),
    ("wmv", "video/x-ms-wmv"),
    ("ogv", "video/ogg"),
];

/// The media type of the file at `path`; none: it's of no kind that can be streamed.
pub fn media_type(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?;
    KINDS.iter().find(|(kind, _)| extension.eq_ignore_ascii_case(kind)).map(|(_, media_type)| *media_type)
}

/// Whether Open streams `file` of torrent `s`, rather than open it from the disk: one that can be, and
/// isn't whole.
pub fn opens(s: &State, file: &File) -> bool {
    serves(s, file) && !file.whole
}

/// Whether `file` of torrent `s` is streamed: from the moment it's asked for, and for as long as it goes
/// on. Only of a torrent that's Ready, running or stopped (what it has plays, and the rest waits), so a
/// check, a Move or an error ends it; and never one set Off, which librqbit would download (rule 6).
pub fn serves(s: &State, file: &File) -> bool {
    s.phase == Phase::Ready && file.priority.gets() && media_type(file.path).is_some()
}

#[cfg(test)]
mod tests {
    use machine::Every;

    use super::*;

    #[test]
    fn only_a_video_a_ready_torrent_gets_is_streamed_and_open_streams_it_until_its_whole() {
        for s in State::every() {
            for priority in Priority::ALL {
                for (path, video) in [("a/Film.MKV", true), ("b.mp4", true), ("a.mkv/notes.txt", false), ("mkv", false), (".mp4", false)] {
                    for whole in [false, true] {
                        let file = File { path: Path::new(path), priority, whole };
                        let streamed = s.phase == Phase::Ready && priority != Priority::Off && video;
                        assert_eq!(serves(&s, &file), streamed, "{s:?} {file:?}");
                        assert_eq!(opens(&s, &file), streamed && !whole, "{s:?} {file:?}");
                    }
                }
            }
        }
    }
}
