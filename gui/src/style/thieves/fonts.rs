//! Phantom Thieves' faces, bundled ([fonts/README.md](fonts/README.md)): Besley Black, Jost* Heavy
//! and Nunito Bold, built into Phantom and handed to Rune's text engine at startup, never installed
//! on the system. Each name list asks for the bundled face first, then the system's, so a face
//! that fails to load falls back to what's installed.

/// The serif: Besley Black, then macOS's Clarendon, then DejaVu.
pub const SERIF: &str = "Besley, Besley Black, Superclarendon, DejaVu Serif";
/// The rounded sans most letters are set in: Nunito Bold, then macOS's Arial Rounded, then DejaVu.
pub const ROUNDED: &str = "Nunito, Arial Rounded MT Bold, DejaVu Sans";
/// The geometric sans a few letters take: Jost* Heavy, then Futura, then DejaVu. In quotes: Rune reads
/// a list of names as CSS does, where a bare name can't hold an asterisk and is passed over.
pub const GEOMETRIC: &str = "'Jost*', Jost, Futura, DejaVu Sans";

/// The font files.
const FILES: [&[u8]; 3] =
    [include_bytes!("fonts/Besley-Black.ttf"), include_bytes!("fonts/Jost-800-Heavy.ttf"), include_bytes!("fonts/Nunito-Bold.ttf")];

/// Hands the faces to Rune's text engine, for every window, once: Rune keeps them for the
/// process. A file Rune can't read is left out, and its names fall back to the system's.
pub fn register(tx: &mut rune::Tx) {
    thread_local! {
        static DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if !DONE.with(|d| d.replace(true)) {
        for file in FILES {
            tx.add_font(file);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_bundled_face_loads_under_the_first_name_its_letters_ask_for() {
        fn view(_: &(), _: &mut rune::Cx<()>) -> rune::El {
            rune::el()
        }
        let mut rt = rune::Runtime::new((), view, (100.0, 100.0), rune::Env { system_dark: true, scale: 1.0 });
        for (file, names) in FILES.iter().zip([SERIF, GEOMETRIC, ROUNDED]) {
            let first = names.split(',').next().expect("a name").trim().trim_matches('\'');
            let families = rt.add_font(*file);
            assert!(families.iter().any(|f| f == first), "{first}: Rune names the file {families:?}");
            // The list sets letters in that face, not in one after it.
            let width = |names: &'static str| {
                rune::text::advance("Phantom 1023.9", rune::TextStyle::new(14.0, 800.0).family(rune::Family::Named(names)))
            };
            assert_eq!(width(names), width(first), "{names}: set in {first}");
        }
    }
}
