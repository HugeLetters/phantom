//! A torrent's and a file's progress bar ([`Ui::progress_bar`]): which of the kit's few states each status is.

use proto::{Status, TorrentInfo};
use rune::El;

use crate::ui::{Bar, Doing, ProgressData, Ui};

/// Torrent `t`'s: moving, what's copied of what it copies (#24), else how much of it is there.
pub fn torrent_bar(ui: &Ui, t: &TorrentInfo) -> El {
    let bar = match (&t.status, t.content) {
        (_, None) => Bar::NotYet,
        (Status::Moving { done, total, .. }, _) if *total > 0 => Bar::Fraction((*done as f64 / *total as f64) as f32),
        (_, Some(content)) => known(content.progress()),
    };
    draw(ui, &t.id.to_string(), &t.status, doing(&t.status, bar), bar)
}

/// A file's, its torrent's status being `status`. A halted torrent's files show no number, as it does (ADR 0015, rule 3).
pub fn file_bar(ui: &Ui, key: &str, status: &Status, progress: Option<f32>) -> El {
    let bar = known(progress);
    draw(ui, key, status, file_doing(status, bar), bar)
}

fn draw(ui: &Ui, key: &str, status: &Status, doing: Doing, bar: Bar) -> El {
    ui.progress_bar(&ProgressData { key, doing, words: client::display::status(status), bar })
}

fn known(progress: Option<f32>) -> Bar {
    progress.map_or(Bar::Unknown, Bar::Fraction)
}

fn doing(status: &Status, bar: Bar) -> Doing {
    match status {
        // A Move or Delete from Unchecked has no number and no halted status: nothing known.
        _ if bar == Bar::Unknown && status.halted().is_none() => Doing::Unknown,
        // All there while others still come (a file of it): others get it already.
        Status::Downloading if bar == Bar::Fraction(1.0) => Doing::Sharing,
        Status::Downloading => Doing::Running,
        Status::Seeding => Doing::Sharing,
        Status::Moving { .. } => Doing::Moving,
        Status::WaitingToMove { .. } => Doing::Queued,
        Status::Checking => Doing::Checking,
        Status::FetchingInfo | Status::WaitingForDrive => Doing::Waiting,
        Status::Paused => Doing::Paused,
        Status::Done { .. } => Doing::Done,
        Status::Unchecked => Doing::Unknown,
        Status::MissingFiles | Status::FilesDontMatch | Status::DestinationUnavailable { .. } | Status::Error { .. } => Doing::Failed,
    }
}

/// Under Files don't match and Missing files only the files at fault are red, and they say so in their own cell, so
/// the others show an empty bar, as Unchecked does.
fn file_doing(status: &Status, bar: Bar) -> Doing {
    match status {
        Status::FilesDontMatch | Status::MissingFiles if bar == Bar::Unknown => Doing::Unknown,
        _ => doing(status, bar),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every status as the kit has it: with a number where it has one, and with none.
    #[test]
    fn each_status_is_one_of_the_kits() {
        let error = Status::Error { failure: proto::TorrentFailure::DiskFull };
        let away = Status::DestinationUnavailable { reason: proto::Unavailable::DriveNotConnected { name: "MyDisk".into() } };
        for (status, known) in [
            (Status::Downloading, Doing::Running),
            (Status::Moving { done: 1, total: 2, reached: None }, Doing::Moving),
            (Status::Done { reached: None }, Doing::Done),
            (Status::WaitingToMove { reached: None }, Doing::Queued),
            (Status::Seeding, Doing::Sharing),
            (Status::Checking, Doing::Checking),
            (Status::Paused, Doing::Paused),
            (Status::FetchingInfo, Doing::Waiting),
            (Status::WaitingForDrive, Doing::Waiting),
            (Status::Unchecked, Doing::Unknown),
            (error, Doing::Failed),
            (Status::MissingFiles, Doing::Failed),
            (Status::FilesDontMatch, Doing::Failed),
            (away, Doing::Failed),
        ] {
            let halted = status.halted().is_some();
            for bar in [Bar::NotYet, Bar::Fraction(0.4)] {
                assert_eq!(doing(&status, bar), known, "{status:?}, {bar:?}");
            }
            assert_eq!(doing(&status, Bar::Unknown), if halted { known } else { Doing::Unknown }, "{status:?}, no number");
            // Only the files at fault are red (Destination unavailable: the whole folder is).
            let beside = matches!(status, Status::MissingFiles | Status::FilesDontMatch);
            let file = if halted && !beside { known } else { Doing::Unknown };
            assert_eq!(file_doing(&status, Bar::Unknown), file, "a file of {status:?}");
        }
    }

    /// While its torrent downloads, a file all there is given out already; a hair short of it is still coming. Every
    /// other status stays its own, full or not.
    #[test]
    fn whats_all_there_while_the_rest_comes_is_shared() {
        assert_eq!(doing(&Status::Downloading, Bar::Fraction(1.0)), Doing::Sharing);
        assert_eq!(doing(&Status::Downloading, Bar::Fraction(1.0 - f32::EPSILON)), Doing::Running);
        assert_eq!(doing(&Status::Paused, Bar::Fraction(1.0)), Doing::Paused);
        assert_eq!(doing(&Status::Checking, Bar::Fraction(1.0)), Doing::Checking);
        assert_eq!(doing(&Status::Moving { done: 1, total: 1, reached: None }, Bar::Fraction(1.0)), Doing::Moving);
        assert_eq!(doing(&Status::Error { failure: proto::TorrentFailure::DiskFull }, Bar::Fraction(1.0)), Doing::Failed);
    }
}
