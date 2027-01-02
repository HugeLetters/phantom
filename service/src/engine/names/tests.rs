use proptest::prelude::*;

use super::super::store::{FileOf, Info};
use super::*;
use lifecycle::Wants;

/// A drive that says what it's told to.
#[derive(Debug, Clone)]
struct Fake {
    tells_cases: bool,
    /// The longest name, and path, in bytes.
    longest: usize,
    longest_path: usize,
    refused: Option<char>,
}

impl Drive for Fake {
    fn key(&self, name: &str) -> String {
        proto::layout::folded(name, self.tells_cases)
    }

    fn takes(&self, path: &Path) -> bool {
        let each = path.iter().map(|part| part.to_string_lossy()).all(|part| {
            part.len() <= self.longest
                && !self.refused.is_some_and(|c| part.contains(c))
                && !(self.refused.is_some() && part.ends_with('.'))
                // As every drive there, which reads another drive in it.
                && !(cfg!(windows) && part.contains(':'))
        });
        each && path.as_os_str().len() <= self.longest_path
    }
}

fn drive() -> impl Strategy<Value = Fake> {
    let refused = proptest::option::of(prop::sample::select(vec!['?', 'я', 'b']));
    (any::<bool>(), 16usize..40, 90usize..140, refused).prop_map(|(tells_cases, longest, longest_path, refused)| Fake {
        tells_cases,
        longest,
        longest_path,
        refused,
    })
}

/// Names that meet each other often, and what a numbered or a cut one may be.
fn name() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => "[aAbB]{1,2}(\\.txt)?",
        1 => "[aA] \\([23]\\)(\\.txt)?",
        1 => "[aя?:]{1,4}\\.",
        2 => "[aAяЯ]{12,30}(\\.txt)?",
    ]
}

/// The names `path` is written of: paths here are written with `/`.
fn names(path: &Path) -> Vec<String> {
    path.to_str().unwrap().split(std::path::is_separator).map(str::to_owned).collect()
}

/// A torrent called `name`: the file itself, or the folder its files are in.
fn record(name: &str, is_file: bool, files: Vec<PathBuf>) -> Record {
    let files = files.iter().map(|path| FileOf { names: names(path), len: 1, padding: false, pieces: 0..1 }).collect();
    let mut record = Record::new("00".repeat(20), 1, None, proto::platform::test_path("/d"), Vec::new(), Wants::Stop);
    record.info = Some(Info { bytes: [].into(), is_file, files, piece_length: 1, name: Some(name.to_owned()) });
    record
}

/// A torrent as one is: no two of its files at one path, nor one on another's way.
fn torrent() -> impl Strategy<Value = Record> {
    let path = proptest::collection::vec(name(), 1..4).prop_map(|parts| PathBuf::from(parts.join("/")));
    (name(), any::<bool>(), proptest::collection::vec(path, 1..8)).prop_map(|(name, is_file, paths)| {
        let mut files: Vec<PathBuf> = Vec::new();
        for path in paths {
            if !files.iter().any(|f| f.starts_with(&path) || path.starts_with(f)) {
                files.push(path);
            }
        }
        let is_file = is_file && files.len() == 1;
        if is_file {
            files = vec![name.clone().into()];
        }
        record(&name, is_file, files)
    })
}

/// Each file's path, in the torrent's own folder.
fn paths(record: &Record) -> Vec<PathBuf> {
    record.info.as_ref().unwrap().files.iter().enumerate().map(|(i, f)| record.file_path(i, f)).collect()
}

/// Each file's path as the torrent has it.
fn called(record: &Record) -> Vec<PathBuf> {
    record.info.as_ref().unwrap().files.iter().map(|f| f.names.join("/").into()).collect()
}

fn meet(a: &Path, b: &Path, drive: &Fake) -> bool {
    let (a, b) = (key(a, drive), key(b, drive));
    a.starts_with(&b) || b.starts_with(&a)
}

proptest! {
    /// Wherever a torrent's files are: once fitted each is where the drive takes it, and no two meet; what fitted
    /// didn't move; fitted again nothing does; and only what moved is told.
    #[test]
    fn every_file_fits_and_what_fits_never_moves(before in torrent(), drive in drive()) {
        let mut after = before.clone();
        let told = fit(&mut after, &BTreeSet::new(), &drive).unwrap();
        let own = after.own_folder().map(|f| f.strip_prefix(&*proto::platform::test_path("/d")).unwrap().to_owned()).unwrap_or_default();
        let (was, now) = (called(&before), paths(&after));
        for (i, path) in now.iter().enumerate() {
            prop_assert!(drive.takes(&own.join(path)), "{path:?}");
            prop_assert!(now.iter().skip(i + 1).all(|other| !meet(path, other, &drive)), "{path:?} of {now:?}");
            let fitted = drive.takes(&own.join(&was[i])) && was.iter().take(i).all(|other| !meet(other, &was[i], &drive));
            prop_assert!(!fitted || *path == was[i], "{:?} went to {path:?}", was[i]);
        }
        let inside = before.info.as_ref().is_some_and(|info| !info.is_file);
        let moved = was.iter().zip(&now).filter(|(a, b)| inside && a != b).count();
        let named = usize::from(before.on_disk != after.on_disk);
        prop_assert_eq!(told.len(), moved + named);
        let mut again = after.clone();
        prop_assert_eq!(fit(&mut again, &BTreeSet::new(), &drive).unwrap(), vec![]);
        prop_assert!(again == after);
        let mut same = before.clone();
        prop_assert_eq!(fit(&mut same, &BTreeSet::new(), &drive).unwrap(), told);
    }

    /// A file that stays is where it was, whatever it meets; the rest keep out of its way.
    #[test]
    fn a_file_that_stays_never_moves(before in torrent(), drive in drive(), stays in any::<prop::sample::Index>()) {
        prop_assume!(drive.takes(before.disk_name().unwrap().as_ref()));
        let mut after = before.clone();
        let stays = stays.index(paths(&before).len());
        fit(&mut after, &BTreeSet::from([stays]), &drive).unwrap();
        let now = paths(&after);
        prop_assert_eq!(&now[stays], &paths(&before)[stays]);
        prop_assert!(after.on_disk.is_none());
        prop_assert!((0..now.len()).all(|i| i == stays || !meet(&now[i], &now[stays], &drive)), "{now:?}");
    }
}

#[test]
fn a_file_goes_to_the_nearest_name_that_fits() {
    let drive = Fake { tells_cases: false, longest: 16, longest_path: 50, refused: Some('?') };
    for (files, want) in [
        (vec!["README.txt", "Readme.txt", "readme.txt"], vec!["README.txt", "Readme (2).txt", "readme (3).txt"]),
        // The number another file has is its.
        (vec!["a.txt", "A.txt", "A (2).txt"], vec!["a.txt", "A (3).txt", "A (2).txt"]),
        // Folders alike are one folder; a file's name isn't a folder's.
        (vec!["s/a", "S/b"], vec!["s/a", "S/b"]),
        (vec!["s", "S/b", "S/c"], vec!["s", "S (2)/b", "S (2)/c"]),
        (vec!["S/b", "s"], vec!["S/b", "s (2)"]),
        (vec!["a long long long name.txt", "b"], vec!["a long long.txt", "b"]),
        (vec!["what?.txt", "what..", "b"], vec!["what_.txt", "what", "b"]),
        (vec!["0123456789/0123456789/0123456789/0123456789/0123456789/a", "a"], vec!["a (2)", "a"]),
    ] {
        let mut fitted = record("t", false, files.iter().map(PathBuf::from).collect());
        fit(&mut fitted, &BTreeSet::new(), &drive).unwrap();
        assert_eq!(paths(&fitted), want.iter().map(PathBuf::from).collect::<Vec<_>>());
    }
    // The torrent's own name: its folder's, of one file too, or the file's it is.
    for (is_file, files) in [(false, vec!["a", "b"]), (false, vec!["a"]), (true, vec!["a long long long name.txt"])] {
        let mut fitted = record("a long long long name.txt", is_file, files.iter().map(PathBuf::from).collect());
        fit(&mut fitted, &BTreeSet::new(), &drive).unwrap();
        assert_eq!(fitted.on_disk.as_deref(), Some("a long long.txt"), "{files:?}");
    }
}

/// Windows' drives, and FAT and exFAT on Linux.
impl Drive for Names {
    fn key(&self, name: &str) -> String {
        Names::key(self, name.as_ref())
    }

    fn takes(&self, path: &Path) -> bool {
        path.iter().all(|part| self.has_characters_for(&part.to_string_lossy()))
    }
}

/// #1924: a name Windows forbids keeps its letters, and a colon leaves it one name; two that come to one stay two files.
#[test]
fn a_name_windows_forbids_is_changed_as_little_as_it_takes() {
    let (long, cut) = (format!("CON.{}", "a".repeat(300)), format!("CON_.{}", "a".repeat(250)));
    for (files, want) in [
        (vec!["CON.txt", "aux", "nul.tar.gz", "Prn. x"], vec!["CON_.txt", "aux_", "nul_.tar.gz", "Prn_. x"]),
        (vec!["COM1.log", "com¹", "LPT9", "conin$.a"], vec!["COM1_.log", "com¹_", "LPT9_", "conin$_.a"]),
        (vec!["aux ", "s/CON .txt", "con.", &long], vec!["aux_", "s/CON_ .txt", "con_", &cut]),
        (vec!["x. . ", "s/a.txt ", ".. . "], vec!["x", "s/a.txt", ".. .  (2)"]),
        (vec!["CON/a", "CON/b", "s/NUL/c"], vec!["CON_/a", "CON_/b", "s/NUL_/c"]),
        (vec!["./dot"], vec!["./dot"]),
        (vec!["CONSOLE.txt", "COM10", "x.con", "CON_"], vec!["CONSOLE.txt", "COM10", "x.con", "CON_"]),
        (vec!["a:b.txt", "s/a:b.txt", "Part 1: x.txt", "s/C:"], vec!["a_b.txt", "s/a_b.txt", "Part 1_ x.txt", "s/C_"]),
        (vec!["con.txt", "CON.txt", "con_.txt"], vec!["con_ (2).txt", "CON_ (3).txt", "con_.txt"]),
        (vec!["a:b.txt", "a?b.txt", "A_b.txt"], vec!["a_b (2).txt", "a_b (3).txt", "A_b.txt"]),
    ] {
        let mut fitted = record("t", false, files.iter().map(PathBuf::from).collect());
        fit(&mut fitted, &BTreeSet::new(), &Names::windows()).unwrap();
        assert_eq!(paths(&fitted), want.iter().map(PathBuf::from).collect::<Vec<_>>());
    }
    // The torrent's own, a file's or its folder's.
    for (name, want) in [("aux.mkv", "aux_.mkv"), ("M: a film.mkv", "M_ a film.mkv"), ("x. . ", "x")] {
        for is_file in [true, false] {
            let mut fitted = record(name, is_file, vec![if is_file { name } else { "a" }.into()]);
            let told = fit(&mut fitted, &BTreeSet::new(), &Names::windows()).unwrap();
            assert_eq!(told, [(name.into(), want.into())]);
            assert_eq!(fitted.location().unwrap(), proto::platform::test_path("/d").join(want));
        }
    }
}

/// With every name near it taken, a file has none, and it's told: it never stays where another is.
#[test]
fn a_file_no_name_is_left_for_is_an_error() {
    let mut files: Vec<PathBuf> = vec!["s/a?.txt".into(), "s/a_.txt".into(), "a_.txt".into()];
    for n in 2..=FileName::MAX_NUMBER {
        files.extend([format!("s/a_ ({n}).txt").into(), format!("a_ ({n}).txt").into()]);
    }
    let mut all = record("t", false, files.clone());
    let why = fit(&mut all, &BTreeSet::new(), &Names::windows()).unwrap_err().to_string();
    assert!(why.contains("no name left near its file") && why.contains("a?.txt"), "{why}");
    files.pop();
    fit(&mut record("t", false, files), &BTreeSet::new(), &Names::windows()).unwrap();
}
