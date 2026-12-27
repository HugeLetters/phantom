//! Phantom Thieves' icons (#1012): solid shapes cut from paper, each sign cut through, so the ground
//! behind shows in it; the error's alone is painted on. The outlines are the design sketch's first drawing (`design/persona5/tools/icons.py`
//! on branch `1012-p5-icons-r1`), in a 24 x 24 box; the sun, moon and half disc are the approved chips'.

use rune::Icon as Drawing;

use super::palette::{red_hex, white_hex};
use crate::ui::Icon;

/// One filled path, even-odd: a ring inside another is a hole.
macro_rules! cut_out {
    ($static:ident, $name:literal, $d:literal) => {
        static $static: Drawing =
            Drawing { name: $name, view: 24.0, body: concat!(r#"<path fill="currentColor" fill-rule="evenodd" d=""#, $d, r#""/>"#) };
    };
}

cut_out!(COPY, "thieves-copy", "M6.05 16.21L7.31 5.92L15.9 5.29L16.36 1.2L2.49 2.2L1.89 16.4ZM7.04 22.8L20.5 22L22.58 6.6L8.91 7.6Z");
cut_out!(
    WARNING,
    "thieves-warning",
    "M18.53 11.02L21.61 5.46L15.3 6.29L12.81 1.33L9.59 5.85L4.12 4.68L5.69 10.05L1 13.65L6.54 15.71L6.54 21.43L11.5 18.58L16 22.21L16.83 16.49L22.4 15.22ZM10.3 6.4L13.9 6.1L13 13.4L11.1 13.5ZM10.9 15L13.2 14.8L13.1 17.2L11 17.3Z"
);
/// The pieces `drawing` is made of, as points on its box, for what draws them itself.
fn parts<const N: usize>(drawing: &Drawing) -> [Vec<[f32; 2]>; N] {
    let paths = drawing.body.split(" d=\"").skip(1).map(|path| path.split_once('"').expect("a path's end").0);
    let mut parts = paths.flat_map(|d| d.split_terminator('Z')).map(|part| {
        let n: Vec<f32> = part.split(['M', 'L', ' ']).filter_map(|n| n.parse().ok()).collect();
        n.chunks(2).map(|p| [p[0], p[1]]).collect()
    });
    std::array::from_fn(|_| parts.next().expect("a piece"))
}

/// [`WARNING`]'s star, and the two pieces of its "!", as points on its 24 x 24 box.
pub(super) fn warning_parts() -> [Vec<[f32; 2]>; 3] {
    parts(&WARNING)
}

/// The chevron torn in two, turned by `$turn`, 11 x 8 points in the 14 of its box.
macro_rules! chevron {
    ($static:ident, $name:literal, $turn:literal) => {
        static $static: Drawing = Drawing {
            name: $name,
            view: 14.0,
            body: concat!(
                r#"<g transform=""#,
                $turn,
                r#""><path fill="currentColor" d="M1.5 3L7.1 5.6L7.3 10.6Z"/><path fill="currentColor" d="M7.1 5.6L12.5 3.6L7.3 10.6Z"/></g>"#
            ),
        };
    };
}

chevron!(CHEVRON_DOWN, "thieves-chevron-down", "translate(0 0)");
chevron!(CHEVRON_UP, "thieves-chevron-up", "matrix(1 0 0 -1 0 14)");
chevron!(CHEVRON_RIGHT, "thieves-chevron-right", "rotate(-90 7 7)");

/// [`CHEVRON_DOWN`]'s two halves, as points on its 14 x 14 box.
pub(super) fn chevron_parts() -> [Vec<[f32; 2]>; 2] {
    parts(&CHEVRON_DOWN)
}

cut_out!(CHECK, "thieves-check", "M1.48 13.62L8.91 21.17L23.77 7.1L20.18 3.02L9.08 14.44L5.41 9.95Z");
cut_out!(
    LIGHT,
    "thieves-light",
    "M11.73 5.31L14.85 5.94L14.32 0.57ZM7.08 7.46L9.73 5.7L5.56 2.28ZM16.54 7.08L18.3 9.73L21.72 5.56ZM5.31 12.27L5.94 9.15L0.57 9.68ZM14.59 7.51L12.9 6.89L11.1 6.89L9.41 7.51L8.03 8.67L7.13 10.23L6.82 12L7.13 13.77L8.03 15.33L9.41 16.49L11.1 17.11L12.9 17.11L14.59 16.49L15.97 15.33L16.87 13.77L17.18 12L16.87 10.23L15.97 8.67ZM18.69 11.73L18.06 14.85L23.43 14.32ZM7.46 16.92L5.7 14.27L2.28 18.44ZM14.27 18.3L18.44 21.72L16.92 16.54ZM9.15 18.06L9.68 23.43L12.27 18.69Z"
);
cut_out!(
    DARK,
    "thieves-dark",
    "M15.15 3L12.3 3.24L9.84 3.92L7.77 4.97L6.09 6.32L4.82 7.9L3.95 9.64L3.49 11.48L3.45 13.35L3.84 15.27L4.63 16.95L5.76 18.38L7.16 19.54L8.78 20.4L10.54 20.94L12.38 21.15L14.25 21L15.54 20.7L16.7 20.26L17.73 19.7L18.64 19.02L19.42 18.22L20.07 17.3L20.6 16.28L21 15.15L19.15 15.81L17.34 16.11L15.62 16.07L14.03 15.71L12.6 15.06L11.38 14.14L10.42 12.96L9.75 11.55L9.48 10.2L9.53 8.89L9.88 7.62L10.49 6.43L11.35 5.35L12.43 4.4L13.71 3.61Z"
);
cut_out!(
    BOTH,
    "thieves-both",
    "M21.13 9.03L20.55 7.64L19.77 6.36L18.79 5.21L17.64 4.23L16.36 3.45L14.97 2.87L13.5 2.52L12 2.4L10.5 2.52L9.03 2.87L7.64 3.45L6.36 4.23L5.21 5.21L4.23 6.36L3.45 7.64L2.87 9.03L2.52 10.5L2.4 12L2.52 13.5L2.87 14.97L3.45 16.36L4.23 17.64L5.21 18.79L6.36 19.77L7.64 20.55L9.03 21.13L10.5 21.48L12 21.6L13.5 21.48L14.97 21.13L16.36 20.55L17.64 19.77L18.79 18.79L19.77 17.64L20.55 16.36L21.13 14.97L21.48 13.5L21.6 12L21.48 10.5ZM12 4.94L13.1 5.03L14.18 5.29L15.2 5.71L16.15 6.29L16.99 7.01L17.71 7.85L18.29 8.8L18.71 9.82L18.97 10.9L19.06 12L18.97 13.1L18.71 14.18L18.29 15.2L17.71 16.15L16.99 16.99L16.15 17.71L15.2 18.29L14.18 18.71L13.1 18.97L12 19.06Z"
);
cut_out!(RESUME, "thieves-resume", "M5.33 1.6L3.26 22.6L21.63 11.6Z");
cut_out!(PAUSE, "thieves-pause", "M12.91 21.8L19.29 22.2L21.56 1.2L14.91 1.8ZM2.47 22.4L8.7 22L10.91 1.8L4.47 2.4Z");
cut_out!(
    VERIFY,
    "thieves-verify",
    "M2.64 22.8L18.89 22.2L20.74 7.2L14.96 1.2L4.71 1.8ZM7.86 12.21L9.94 14.76L16.25 8.26L18.3 10.58L9.85 18.59L5.62 14.3Z"
);
cut_out!(
    CANCEL_CHECK,
    "thieves-cancel-check",
    "M2.64 22.8L18.89 22.2L20.74 7.2L14.96 1.2L4.71 1.8ZM14.96 8.69L16.68 10.51L13.57 13.64L16.9 16.76L14.4 19.24L11.32 15.9L8.22 19.03L5.97 16.64L9.29 13.7L6.69 10.88L8.6 8.99L11.52 11.72Z"
);
cut_out!(
    CANCEL_MOVE,
    "thieves-cancel-move",
    "M1.96 21.2L21.01 20.4L23.08 5.2L12.19 6.4L10.22 3.2L2.12 4.6ZM15.08 8.49L16.8 10.31L13.9 13.24L17.03 16.16L14.53 18.64L11.66 15.51L8.76 18.44L6.51 16.04L9.62 13.3L7.2 10.67L9.12 8.77L11.86 11.33Z"
);
cut_out!(
    OPEN,
    "thieves-open",
    "M17.94 21.4L18.02 11.34L10 18.56L5.68 14.02L13.9 5.72L2.58 6.6L2.27 22.4ZM8.19 13.95L10.19 16.05L18.85 8.25L22.01 11.8L23.36 1.2L13.11 1.8L16.48 5.58Z"
);
cut_out!(
    FOLDER,
    "thieves-folder",
    "M2.07 9.99L22.59 8.79L23.08 5.2L12.19 6.4L10.22 3.2L2.12 4.6ZM1.96 21.2L21.01 20.4L22.34 10.6L2.05 11.78Z"
);
cut_out!(
    DRIVE,
    "thieves-drive",
    "M5.53 4.4L1.17 12.44L22.67 11.37L19.99 3.6ZM1.14 21.4L21.58 20.8L22.63 13.17L1.17 14.24ZM10.02 18.8L10.11 16.2L13.32 16L12.93 18.7ZM4.61 19L4.69 16.4L7.91 16.2L7.52 18.9Z"
);
cut_out!(
    REVEAL,
    "thieves-reveal",
    "M8.72 18.9L7.58 17.4L7.6 12.72L10.39 8.76L14.86 7.03L19.33 8.2L22.67 8.2L23.08 5.2L12.19 6.4L10.22 3.2L2.12 4.6L1.96 21.2L8.58 20.92ZM14.85 8.71L11.37 10.06L9.2 13.14L9.18 16.78L11.31 19.59L14.78 20.49L17.12 19.58L20.67 24L23.85 21.12L19.6 17.24L20.43 16.06L20.45 12.42L18.32 9.61ZM12.86 17.39L11.67 15.82L11.68 13.78L12.89 12.06L14.84 11.31L16.78 11.81L17.97 13.38L17.96 15.42L16.75 17.14L14.8 17.89Z"
);
cut_out!(
    MOVE_TO,
    "thieves-move-to",
    "M2.04 12.15L9.82 11.76L9.85 8.4L17.33 13L9.75 18.4L9.78 15.12L2.01 15.25L1.96 21.2L21.01 20.4L23.08 5.2L12.19 6.4L10.22 3.2L2.12 4.6Z"
);
cut_out!(RENAME, "thieves-rename", "M9.61 20.4L17.69 12.73L11.47 6.43L3.65 14.2L0.87 22.4ZM22.68 8L16.33 1.6L12.79 5.11L19.04 11.45Z");
cut_out!(
    REMOVE,
    "thieves-remove",
    "M22.82 1.5L2.34 2.9L2.26 6.7L22.73 6.1ZM11.48 9.6L1.84 10.2L1.73 14.2L11.35 14ZM22.52 12.61L13.68 13.91L13.76 18.09L22.63 17.79ZM10.98 17.4L1.35 17.8L1.16 21.8L10.76 21.8Z"
);
cut_out!(
    TRASH,
    "thieves-trash",
    "M22.91 7.6L22.97 3.8L16.95 4.2L16.16 1.2L9.73 1.6L8.5 4.8L2.06 5.4L2.02 8.8ZM17.87 22.4L20.77 9.6L3.5 10.6L5.04 22.8ZM13.79 12.15L15.78 12.25L14.85 19.85L12.86 19.75ZM8.16 12.68L10.16 12.52L10.24 19.92L8.24 20.08Z"
);
cut_out!(
    ADD_FILE,
    "thieves-add-file",
    "M2.64 22.8L18.89 22.2L20.74 7.2L14.96 1.2L4.71 1.8ZM6.97 15.59L6.92 12.81L10.25 12.41L10.81 9.11L13.59 9.29L13.3 12.05L16.17 11.71L16.23 15.09L12.97 15.27L12.64 18.51L9.26 18.29L9.74 15.44Z"
);
cut_out!(
    UNDO,
    "thieves-undo",
    "M1.42 8.8L8.88 16.6L9.86 11.2L14.07 11L16.81 11.8L17.87 13.8L17.12 16L13.99 17.8L6.57 18.2L6.84 22.8L15.07 22.4L20.28 19.4L22.65 14.2L21.58 9.4L16.79 6.4L10.21 6.2L10.17 1Z"
);
cut_out!(
    SEARCH,
    "thieves-search",
    "M15.67 2.59L10.38 1.22L5.06 3.27L1.76 7.97L1.73 13.52L4.98 17.81L10.27 19.18L14.3 17.63L19.07 23.71L23.16 19.89L17.35 14.62L18.89 12.43L18.92 6.88ZM8.43 14.84L5.96 12.75L5.53 9.46L7.35 6.52L10.55 5.3L13.65 6.37L15.2 9.24L14.46 12.55L11.79 14.76Z"
);
cut_out!(
    ZOOM_IN,
    "thieves-zoom-in",
    "M10.38 1.22L5.06 3.27L1.76 7.97L1.73 13.52L4.98 17.81L10.27 19.18L14.3 17.63L12.98 15.94L19.07 23.71L23.16 19.89L15.86 13.26L17.35 14.62L18.89 12.43L18.92 6.88L15.67 2.59ZM8.99 8.79L9.6 4.92L12.38 5.08L12.05 8.47L15.54 8.11L15.57 11.49L11.73 11.68L11.35 15.5L7.97 15.3L8.52 11.83L5.11 12L5.09 9.2Z"
);
cut_out!(
    ZOOM_OUT,
    "thieves-zoom-out",
    "M10.38 1.22L5.06 3.27L1.76 7.97L1.73 13.52L4.98 17.81L10.27 19.18L14.3 17.63L12.98 15.94L19.07 23.71L23.16 19.89L15.86 13.26L17.35 14.62L18.89 12.43L18.92 6.88L15.67 2.59ZM15.55 11.55L5.1 11.95L5.11 9.15L15.56 8.15Z"
);
cut_out!(
    ACTUAL_SIZE,
    "thieves-actual-size",
    "M14.86 5.4L18.63 5.8L18.78 9.4L22.57 9.6L22.33 1.6L14.91 1.9ZM5.57 9.6L6.23 5.8L9.86 5.4L10.33 1.6L2.27 2.4L2.05 9.8ZM18.43 14.4L17.77 18.2L14.14 18.6L13.67 22.4L21.73 21.6L21.95 14.2ZM9.14 18.6L5.37 18.2L5.22 14.6L1.43 14.4L1.67 22.4L9.09 22.1Z"
);
cut_out!(DONE, "thieves-done", "M0.24 21.4L20.3 22L23.16 1.2L2.62 3.2ZM6.84 10.22L9.5 13.48L17.55 5.19L20.16 8.15L9.38 18.36L3.99 12.89Z");
cut_out!(
    INFO,
    "thieves-info",
    "M0.24 21.4L20.3 22L23.16 1.2L2.62 3.2ZM10.42 4.6L14.14 4.3L13.71 7.6L10.29 7.8ZM9.95 9.8L13.98 9.4L12.74 18.6L9.72 18.8Z"
);
/// The one sign that keeps its own colors, on every ground: the red star, its "!" white.
static ERROR: Drawing = Drawing {
    name: "thieves-error",
    view: 24.0,
    body: concat!(
        r#"<path fill=""#,
        red_hex!(),
        r#"" d="M18.53 11.02L21.61 5.46L15.3 6.29L12.81 1.33L9.59 5.85L4.12 4.68L5.69 10.05L1 13.65L6.54 15.71L6.54 21.43L11.5 18.58L16 22.21L16.83 16.49L22.4 15.22Z"/>"#,
        r#"<path fill=""#,
        white_hex!(),
        r#"" d="M10.3 6.4L13.9 6.1L13 13.4L11.1 13.5ZM10.9 15L13.2 14.8L13.1 17.2L11 17.3Z"/>"#
    ),
};
cut_out!(
    CLOSE,
    "thieves-close",
    "M11.85 8.76L5.61 2.82L2.67 5.73L8.42 11.85L1.32 18.23L4.76 21.89L11.54 15.17L18.23 22.29L22.06 18.51L14.99 11.76L21.81 5.01L19.16 2.19Z"
);
cut_out!(MINUS, "thieves-minus", "M2.3 14.55L21.53 14.45L21.72 8.85L2.45 10.15Z");
cut_out!(
    PLUS,
    "thieves-plus",
    "M9.16 14.53L8.24 21.51L13.82 21.69L14.33 14.47L21.55 14.4L21.71 8.8L14.69 9.31L15.17 2.47L10.78 2.33L9.81 9.67L2.43 10.2L2.31 14.6Z"
);
cut_out!(PREVIOUS, "thieves-previous", "M16.13 1.6L18.89 5L12.6 12L18.71 19L15.26 22.6L5.42 11.7Z");
cut_out!(NEXT, "thieves-next", "M9.33 1.6L6.09 5L11.4 12L4.31 19L7.26 22.6L18.62 11.7Z");
cut_out!(RESUME_SOLID, "thieves-resume-solid", "M5.33 1.6L3.26 22.6L21.63 11.6Z");
cut_out!(PAUSE_SOLID, "thieves-pause-solid", "M12.91 21.8L19.29 22.2L21.56 1.2L14.91 1.8ZM2.47 22.4L8.7 22L10.91 1.8L4.47 2.4Z");
cut_out!(
    MENU,
    "thieves-menu",
    "M23.15 6L23.2 1.6L2.11 3.2L2.07 6.8ZM21.68 9.8L2.43 10.2L2.31 14.6L21.58 13.4ZM21.57 17L0.7 18.2L0.58 21.8L21.43 21.4Z"
);

// In a line of text, drawn at the text's size: the arrows as heavy as its figures, the wedge as tall as a
// small letter.
cut_out!(DOWN, "thieves-down", "M9.3 2.6L15 2L14.5 11.2L21 10.4L12.5 22L3.2 12.7L9.7 11.9Z");
cut_out!(UP, "thieves-up", "M12.2 2L20.9 12L14.4 12.5L15.1 21.4L9.2 22L9.6 13L3.1 13.7Z");
cut_out!(BECOMES, "thieves-becomes", "M1.2 10L13 10.7L12.4 4.8L23 12.2L13.4 19.2L13.9 13.8L1.5 13.6Z");
cut_out!(INTO, "thieves-into", "M9.9 4.6L7.4 7L10.9 12.2L6.8 17.2L8.9 19.9L17.2 11.9Z");

/// Phantom Thieves draws every icon.
pub fn icon(icon: Icon) -> &'static Drawing {
    match icon {
        Icon::Copy => &COPY,
        Icon::Warning => &WARNING,
        Icon::Check => &CHECK,
        Icon::Light => &LIGHT,
        Icon::Dark => &DARK,
        Icon::Both => &BOTH,
        Icon::Resume => &RESUME,
        Icon::Pause => &PAUSE,
        Icon::Verify => &VERIFY,
        Icon::CancelCheck => &CANCEL_CHECK,
        Icon::CancelMove => &CANCEL_MOVE,
        Icon::Open => &OPEN,
        Icon::Folder => &FOLDER,
        Icon::Drive => &DRIVE,
        Icon::Reveal => &REVEAL,
        Icon::MoveTo => &MOVE_TO,
        Icon::Rename => &RENAME,
        Icon::Remove => &REMOVE,
        Icon::Trash => &TRASH,
        Icon::AddFile => &ADD_FILE,
        Icon::Undo => &UNDO,
        Icon::Search => &SEARCH,
        Icon::ZoomIn => &ZOOM_IN,
        Icon::ZoomOut => &ZOOM_OUT,
        Icon::ActualSize => &ACTUAL_SIZE,
        Icon::Done => &DONE,
        Icon::Info => &INFO,
        Icon::Error => &ERROR,
        Icon::Close => &CLOSE,
        Icon::Minus => &MINUS,
        Icon::Plus => &PLUS,
        Icon::Previous => &PREVIOUS,
        Icon::Next => &NEXT,
        Icon::ResumeSolid => &RESUME_SOLID,
        Icon::PauseSolid => &PAUSE_SOLID,
        Icon::Menu => &MENU,
        Icon::Down => &DOWN,
        Icon::Up => &UP,
        Icon::Becomes => &BECOMES,
        Icon::Into => &INTO,
        Icon::SortAscending => &CHEVRON_UP,
        Icon::SortDescending | Icon::Unfolded => &CHEVRON_DOWN,
        Icon::Submenu | Icon::Folded => &CHEVRON_RIGHT,
    }
}

#[cfg(test)]
mod tests {
    use machine::Every;

    use super::*;
    use crate::style::setting::Values;
    use crate::style::thieves::THIEVES;
    use crate::style::{Style, phantom};

    /// The paths' numbers, x and y in turn.
    fn numbers(drawing: &Drawing) -> Vec<f32> {
        let paths = drawing.body.split(r#" d=""#).skip(1);
        let d: String = paths.map(|path| path.split_once('"').expect("a path's end").0).collect();
        d.split(['M', 'L', 'Z', ' ']).filter(|n| !n.is_empty()).map(|n| n.parse().expect("a number")).collect()
    }

    #[test]
    fn every_icon_is_cut_out_inside_its_box() {
        let drawn = THIEVES.build(&Values::defaults(THIEVES.settings())).blocks.icons.expect("the style draws icons");
        for i in Icon::every() {
            let drawing = drawn(i).unwrap_or_else(|| panic!("{i:?} has no drawing"));
            assert!(!std::ptr::eq(drawing, phantom::icon(i)), "{i:?} is Phantom's");
            let at = numbers(drawing);
            assert!(!at.is_empty() && at.len().is_multiple_of(2), "{i:?}");
            assert!(at.iter().all(|v| (0.0..=drawing.view).contains(v)), "{i:?} leaves its box: {at:?}");
        }
    }
}
