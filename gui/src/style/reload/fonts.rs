//! Persona 3 Reload's faces, bundled ([fonts/README.md](fonts/README.md)): built into Phantom and handed to
//! Rune's text engine at startup, never installed on the system. Each list of names asks for the bundled face first,
//! then what the system has; a letter none of them has (a Japanese name) is the system's.

use rune::{Family, TextStyle};

/// Titles: Inter Tight Black Italic.
const TITLE: &str = "Inter Tight, Helvetica Neue, DejaVu Sans";
/// The status words: the same letters, leaning as far as the bars beside them.
const LEAN: &str = "Inter Tight Lean, Inter Tight, Helvetica Neue, DejaVu Sans";
/// Names, and every other text that's read.
const TEXT: &str = "Alegreya Sans, Gill Sans, DejaVu Sans";
/// Numbers.
const NUMBERS: &str = "Jost, Futura, DejaVu Sans";
/// Units, tags and buttons.
const SMALL: &str = "Sofia Sans Condensed, Avenir Next Condensed, DejaVu Sans Condensed";
/// Figures as tall as capitals and of equal width: Alegreya's own hang below the line.
const FIGURES: &str = "'lnum' 1, 'tnum' 1";
/// How much larger Alegreya is set than the system's face, whose letters are larger at the same size, and Sofia than
/// Alegreya.
const LARGER: f32 = 2.5;
const LARGER_SMALL: f32 = 1.0;

/// The font files, the variable ones as their makers ship them.
pub static FILES: [&[u8]; 5] = [
    include_bytes!("fonts/InterTight-BlackItalic.ttf"),
    include_bytes!("fonts/InterTight-Lean.ttf"),
    include_bytes!("fonts/AlegreyaSans-Bold.ttf"),
    include_bytes!("fonts/Jost-Italic.ttf"),
    include_bytes!("fonts/SofiaSansCondensed-Italic.ttf"),
];

fn face(names: &'static str, size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).family(Family::Named(names))
}

/// A title's face, its letters `tracking` of their size closer together.
pub fn title(size: f32, tracking: f32) -> TextStyle {
    face(TITLE, size, 900.0).italic().tracking(-tracking * size)
}

/// A status word's face.
pub fn status(size: f32) -> TextStyle {
    face(LEAN, size, 900.0).italic().tracking(-0.1)
}

/// A name's face.
pub fn name(size: f32) -> TextStyle {
    face(TEXT, size, 700.0).tracking(0.1).features(FIGURES)
}

/// A number's.
pub fn number(size: f32, weight: f32) -> TextStyle {
    face(NUMBERS, size, weight).italic().features("'tnum' 1")
}

/// A unit's, after its number.
pub fn unit(size: f32) -> TextStyle {
    face(SMALL, size, 600.0).italic()
}

/// `style`, one of the parent's, in the face of what's read.
pub fn text(style: TextStyle) -> TextStyle {
    TextStyle { size: style.size + LARGER, weight: 700.0, ..style }.family(Family::Named(TEXT)).features(FIGURES)
}

/// `style`, one [`text`] made, in a button's face.
pub fn button(style: TextStyle) -> TextStyle {
    TextStyle { size: style.size + LARGER_SMALL, weight: 700.0, ..style }.family(Family::Named(SMALL)).italic()
}

/// A control's letters.
pub fn control(size: f32) -> TextStyle {
    face(SMALL, size, 700.0).italic()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_bundled_face_loads_under_the_first_name_asked_for() {
        fn view(_: &(), _: &mut rune::Cx<()>) -> rune::El {
            rune::el()
        }
        let mut rt = rune::Runtime::new((), view, (100.0, 100.0), rune::Env { system_dark: true, scale: 1.0 });
        for (file, names) in FILES.iter().zip([TITLE, LEAN, TEXT, NUMBERS, SMALL]) {
            let first = names.split(',').next().expect("a name");
            let families = rt.add_font(*file);
            assert!(families.iter().any(|f| f == first), "{first}: Rune names the file {families:?}");
        }
        // The variable file gives the weights asked for.
        let width = |style: TextStyle| rune::text::advance("Phantom 1023.9", style);
        assert_ne!(width(number(20.0, 350.0)), width(number(20.0, 900.0)));
        // Leaning further makes no word wider; only the space between two is.
        let word = |style: TextStyle| rune::text::advance("Downloading", style);
        assert_eq!(word(status(20.0)), word(TextStyle { tracking: status(20.0).tracking, ..title(20.0, 0.0) }));
    }
}
