//! .torrents with odd names, for the tests: those Phantom refuses, and those it keeps in a folder of their own
//! (#1426). The engine model, the oracle and `tests/folder_of_one.rs` draw from them.

/// A piece's length.
pub const PIECE: usize = 16384;

/// A file of one: its path, its length, and whether it's padding.
pub type File = (&'static str, usize, bool);

/// The bytes of a torrent's file `n`.
pub fn bytes(n: usize) -> Vec<u8> {
    (0..2 * PIECE).map(|at| (at * 7 + n * 31 + 1) as u8).collect()
}

/// A .torrent named `name`, if it has one, of a folder of `files`: each starts with [`bytes`], a padding one is zeros.
pub fn torrent(name: Option<&str>, files: &[(&str, usize, bool)]) -> Vec<u8> {
    use sha1w::ISha1;
    let (mut list, mut all, mut pieces) = (String::new(), Vec::new(), Vec::new());
    for (n, (path, len, padding)) in files.iter().enumerate() {
        let parts: String = path.split('/').map(|p| format!("{}:{p}", p.len())).collect();
        list += &format!("d{}6:lengthi{len}e4:pathl{parts}ee", if *padding { "4:attr1:p" } else { "" });
        if *padding { all.resize(all.len() + len, 0) } else { all.extend(&bytes(n)[..*len]) }
    }
    for piece in all.chunks(PIECE) {
        let mut sha = sha1w::Sha1::new();
        sha.update(piece);
        pieces.extend(sha.finish());
    }
    let name = name.map(|name| format!("4:name{}:{name}", name.len())).unwrap_or_default();
    let mut file = format!("d4:infod5:filesl{list}e{name}12:piece lengthi{PIECE}e6:pieces{}:", pieces.len()).into_bytes();
    file.extend(pieces);
    file.extend(b"ee");
    file
}

const ONE: &[File] = &[("ep.mkv", PIECE, false)];
const TWO: &[File] = &[("ep.mkv", PIECE, false), ("b.mkv", PIECE, false)];
const PADDING: &[File] = &[(".pad/16384", PIECE, true)];
const PADDINGS: &[File] = &[(".pad/16384", PIECE, true), (".pad/16384", PIECE, true)];

/// Folders with no place of their own in a destination: with no name, or one leading out.
pub const REFUSED: [(Option<&str>, &[File]); 14] = [
    (None, PADDING),
    (Some(""), PADDING),
    (None, PADDINGS),
    (None, &[(".", PIECE, false)]),
    (None, &[("...", PIECE, false)]),
    (Some("."), ONE),
    (Some("."), TWO),
    (Some("./."), PADDING),
    (Some(".."), ONE),
    (Some(".."), TWO),
    (Some("../out"), ONE),
    (Some("a/.."), ONE),
    (Some("/"), ONE),
    (Some("/out"), PADDING),
];

/// Folders named oddly, or by their longest file, with where they are in their destination.
pub const KEPT: [(Option<&str>, &[File], &str); 10] = [
    (Some("./odd"), ONE, "odd"),
    (Some("./odd"), TWO, "odd"),
    (Some("odd/."), ONE, "odd"),
    (Some("odd/."), TWO, "odd"),
    (Some("odd//in/"), ONE, "odd/in"),
    (Some("odd"), PADDING, "odd"),
    (None, &[("odd.mkv", PIECE, false)], "odd"),
    (Some(""), &[("odd.mkv", PIECE, false), ("b.mkv", 9, false)], "odd"),
    (None, &[("in/odd.mkv", PIECE, false), (".pad/32768", 2 * PIECE, true)], "odd"),
    (None, &[("odd.mkv", PIECE, false), ("...", 2 * PIECE, false)], "odd"),
];
