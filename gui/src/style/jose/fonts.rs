//! The shop's face, bundled ([fonts/README.md](fonts/README.md)): built into Phantom and handed to Rune's text engine at
//! startup, never installed on the system. The design is drawn in SF Compact Rounded, which Apple's licence keeps to the
//! Mac's own files; this is the nearest face that may be bundled. Another one takes its place here alone: every width is
//! measured with it.

use rune::{Family, TextStyle};

/// Asks for the bundled face first, then what the system has; a letter none of them has (a Japanese name) is the system's.
const FACE: &str = "Open Runde, Arial Rounded MT Bold, DejaVu Sans";
/// The one weight it comes in.
const WEIGHT: f32 = 700.0;

/// The font files ([`kit::style::Style::fonts`]).
pub static FILES: [&[u8]; 1] = [include_bytes!("fonts/OpenRunde-Bold.otf")];

/// Its letters are this much wider than the design's. Set so much smaller, as many of a name's fit its column.
const FITS: f32 = 0.93;

/// The shop's face, `size` points in the design's.
pub fn face(size: f32) -> TextStyle {
    TextStyle::new(size * FITS, WEIGHT).family(Family::Named(FACE))
}

/// A figure's: every digit is as wide, so a number that changes keeps its place.
pub fn figures(size: f32) -> TextStyle {
    face(size).features("'tnum' 1")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What's set in the face is set in the bundled one, not in one after it.
    #[test]
    fn the_bundled_face_loads_under_the_name_its_letters_ask_for() {
        fn view(_: &(), _: &mut rune::Cx<()>) -> rune::El {
            rune::el()
        }
        let mut rt = rune::Runtime::new((), view, (100.0, 100.0), rune::Env { system_dark: true, scale: 1.0 });
        let first = FACE.split(',').next().expect("a name");
        let families = rt.add_font(FILES[0]);
        assert!(families.iter().any(|family| family == first), "{first}: Rune names the file {families:?}");
        let width = |names: &'static str| rune::text::advance("Phantom 1023.9", face(14.0).family(Family::Named(names)));
        assert_eq!(width(FACE), width(first));
    }
}
