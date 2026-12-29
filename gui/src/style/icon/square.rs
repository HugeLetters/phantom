//! An App icon's drawing without the system's form. Every drawing (`design/icons/picks/`) is a full square of 1024; the
//! round corners and the margin round them are macOS's form of an icon, which one clip and, on Phantom's, a hem along it
//! add. [`square`] leaves those off: the same drawing, its colors to every edge, for a style that frames it itself.

/// The drawing of every icon that ships, by its id.
pub const DRAWINGS: [(&str, &str); 14] = [
    ("phantom", include_str!("../../../../design/icons/picks/phantom.svg")),
    ("dark-hour", include_str!("../../../../design/icons/picks/dark-hour.svg")),
    ("full-moon", include_str!("../../../../design/icons/picks/full-moon.svg")),
    ("memento-mori-dark-hour", include_str!("../../../../design/icons/picks/memento-mori-dark-hour.svg")),
    ("memento-mori", include_str!("../../../../design/icons/picks/memento-mori.svg")),
    ("sea-of-souls-dark-hour", include_str!("../../../../design/icons/picks/sea-of-souls-dark-hour.svg")),
    ("sea-of-souls", include_str!("../../../../design/icons/picks/sea-of-souls.svg")),
    ("phantom-thief", include_str!("../../../../design/icons/picks/phantom-thief.svg")),
    ("phantom-thief-alt", include_str!("../../../../design/icons/picks/phantom-thief-alt.svg")),
    ("phantom-thief-alt-2", include_str!("../../../../design/icons/picks/phantom-thief-alt-2.svg")),
    ("calling-card", include_str!("../../../../design/icons/picks/calling-card.svg")),
    ("calling-card-alt", include_str!("../../../../design/icons/picks/calling-card-alt.svg")),
    ("calling-card-alt-2", include_str!("../../../../design/icons/picks/calling-card-alt-2.svg")),
    ("black-mask", include_str!("../../../../design/icons/picks/black-mask.svg")),
];

/// The drawing of the shipped icon `id`, as the system shows it.
pub fn picture(id: &str) -> Option<&'static str> {
    DRAWINGS.iter().find(|(i, _)| *i == id).map(|(_, svg)| *svg)
}

/// The form, as every drawing writes it: the canvas with its margin, the round clip, and the hem only Phantom's has.
const CANVAS: &str = r#"width="1024" height="1024" viewBox="0 0 1024 1024""#;
const ROUNDED: &str = r##" clip-path="url(#sq)""##;
const HEM: &str =
    r##"<rect x="101" y="101" width="822" height="822" rx="184" fill="none" stroke="#ffffff" stroke-opacity="0.10" stroke-width="2"/>"##;

/// `svg`, an icon as the system shows it, as a full square: what the round corners were cut from.
pub fn square(svg: &str) -> String {
    svg.replacen(CANVAS, r#"width="824" height="824" viewBox="100 100 824 824""#, 1).replacen(ROUNDED, "", 1).replacen(HEM, "", 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::app_icon::{Manifest, manifest_dir};

    /// Every icon that ships has its drawing here, and each has its colors in every pixel to the edges: no corner cut,
    /// no hem, nothing see-through.
    #[test]
    fn every_icon_has_a_square_drawing_that_fills_its_corners() {
        let manifest = Manifest::load(&manifest_dir()).expect("the icons");
        let mut ids: Vec<_> = manifest.icons().iter().map(|icon| icon.id.as_str()).collect();
        let mut drawn = DRAWINGS.map(|(id, _)| id);
        ids.sort_unstable();
        drawn.sort_unstable();
        assert_eq!(ids, drawn);
        for (id, svg) in DRAWINGS {
            assert_eq!((svg.matches(CANVAS).count(), svg.matches(ROUNDED).count()), (1, 1), "{id}'s form");
            assert_eq!(svg.matches(HEM).count(), usize::from(id == "phantom"), "{id}'s hem");
            let (w, h, rgba) = rune::image::svg_rgba(square(svg).as_bytes(), 128).expect("renders");
            assert_eq!((w, h), (128, 128), "{id}");
            assert!(rgba.as_chunks::<4>().0.iter().all(|px| px[3] == 255), "{id} is see-through somewhere");
        }
    }

    /// The square is the shipped picture where that isn't cut: the tile's middle is the same in both.
    #[test]
    fn the_square_shows_what_the_icon_shows() {
        for (id, svg) in DRAWINGS {
            let px = |svg: &str, side: u32| rune::image::svg_rgba(svg.as_bytes(), side).expect("renders").2;
            let (icon, square) = (px(svg, 1024), px(&square(svg), 824));
            // A column down the middle, inside the hem.
            for y in 4..820 {
                let at = |rgba: &[u8], x: usize, y: usize, w: usize| -> [u8; 4] { rgba[(y * w + x) * 4..][..4].try_into().unwrap() };
                let (a, b) = (at(&icon, 512, y + 100, 1024), at(&square, 412, y, 824));
                assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2), "{id} at {y}: {a:?} and {b:?}");
            }
        }
    }
}
