//! Full Moon's and Dark Hour's icons: solid shapes that lean 12°, each one filled path in a 24 x 24
//! box, even-odd, so what's cut out of it shows the ground behind.

use rune::Icon as Drawing;

use kit::Icon;

/// One filled path, even-odd.
macro_rules! cut_out {
    ($static:ident, $name:literal, $d:literal) => {
        static $static: Drawing =
            Drawing { name: $name, view: 24.0, body: concat!(r#"<path fill="currentColor" fill-rule="evenodd" d=""#, $d, r#""/>"#) };
    };
}

cut_out!(COPY, "reload-copy", "M9.45 8L20.85 8L17.96 21.6L6.56 21.6ZM6.04 2.4L17.44 2.4L16.65 6.1L7.95 6.1L5.85 16L3.15 16Z");
cut_out!(
    WARNING,
    "reload-warning",
    "M0.37 22.2L13.86 1.8L16.77 1.8L23.63 22.2ZM11.16 8.02L10.96 16.12L13.8 16.12L16.22 8.02ZM10.51 17.63L10.02 20.67L13.26 20.67L13.75 17.63Z"
);
cut_out!(CHECK, "reload-check", "M2.61 12.96L6.47 10.4L8.35 13.92L19.26 4.64L21.39 6.88L6.92 19.36Z");
cut_out!(
    LIGHT,
    "reload-light",
    "M17 12C17 14.76 14.76 17 12 17C9.24 17 7 14.76 7 12C7 9.24 9.24 7 12 7C14.76 7 17 9.24 17 12ZM5.1 13.8L0.7 13.1L0.7 10.9L5.1 10.2ZM8.39 18.15L4.79 20.77L3.23 19.21L5.85 15.61ZM5.85 8.39L3.23 4.79L4.79 3.23L8.39 5.85ZM10.2 5.1L10.9 0.7L13.1 0.7L13.8 5.1ZM18.9 10.2L23.3 10.9L23.3 13.1L18.9 13.8ZM18.15 15.61L20.77 19.21L19.21 20.77L15.61 18.15ZM15.61 5.85L19.21 3.23L20.77 4.79L18.15 8.39ZM13.8 18.9L13.1 23.3L10.9 23.3L10.2 18.9Z"
);
cut_out!(
    DARK,
    "reload-dark",
    "M21.09 15.35C19.77 19.33 16.02 22.2 11.6 22.2C6.08 22.2 1.6 17.72 1.6 12.2C1.6 6.68 6.08 2.2 11.6 2.2C11.73 2.2 11.86 2.2 11.99 2.21C10.05 3.67 8.8 5.99 8.8 8.6C8.8 13.02 12.38 16.6 16.8 16.6C18.38 16.6 19.85 16.14 21.09 15.35Z"
);
cut_out!(
    BOTH,
    "reload-both",
    "M22 12C22 17.52 17.52 22 12 22C6.48 22 2 17.52 2 12C2 6.48 6.48 2 12 2C17.52 2 22 6.48 22 12ZM19.3 12C19.3 7.97 16.03 4.7 12 4.7L12 19.3C16.03 19.3 19.3 16.03 19.3 12Z"
);
cut_out!(RESUME, "reload-resume", "M5.6 2.8L21 12L5.6 21.2Z");
cut_out!(PAUSE, "reload-pause", "M6.91 3L11.91 3L8.09 21L3.09 21ZM15.91 3L20.91 3L17.09 21L12.09 21Z");
cut_out!(
    VERIFY,
    "reload-verify",
    "M7.3 2L16.7 2L20.95 7.4L17.85 22L3.05 22ZM6.17 14.18L8.75 18.02L17.43 10.53L16.16 9.18L9.61 14.75L8.48 12.64Z"
);
cut_out!(
    CANCEL_CHECK,
    "reload-cancel-check",
    "M7.3 2L16.7 2L20.95 7.4L17.85 22L3.05 22ZM8.98 8.3L6.5 10.78L9.13 13.4L6.5 16.02L8.98 18.5L11.6 15.87L14.22 18.5L16.7 16.02L14.07 13.4L16.7 10.78L14.22 8.3L11.6 10.93Z"
);
cut_out!(
    CANCEL_MOVE,
    "reload-cancel-move",
    "M1.18 20L4.58 4L11.58 4L13.42 6.6L22.82 6.6L19.98 20ZM9.2 8.4L6.8 10.8L9.3 13.3L6.8 15.8L9.2 18.2L11.7 15.7L14.2 18.2L16.6 15.8L14.1 13.3L16.6 10.8L14.2 8.4L11.7 10.9Z"
);
cut_out!(
    OPEN,
    "reload-open",
    "M4.64 5L9.69 5L7.31 16.2L17.66 16.2L16.56 21.4L1.16 21.4ZM13 2L22 2L22 11L18.77 7.77L11.87 14.67L9.33 12.13L16.23 5.23Z"
);
cut_out!(FOLDER, "reload-folder", "M1.18 20L3.09 11L21.89 11L19.98 20ZM3.54 8.9L4.58 4L11.58 4L13.42 6.6L22.82 6.6L22.34 8.9L3.54 8.9Z");
cut_out!(
    DRIVE,
    "reload-drive",
    "M2.4 12.9L21.6 12.9L21.6 20.2L2.4 20.2ZM6.2 4.4L17.8 4.4L21 11L3 11ZM11.4 15.3L11.4 17.8L14.2 17.8L14.2 15.3ZM16 15.3L16 17.8L18.8 17.8L18.8 15.3Z"
);
cut_out!(
    REVEAL,
    "reload-reveal",
    "M1.18 20L4.58 4L11.58 4L13.42 6.6L22.82 6.6L21.81 11.36Q21.6 11.1 21.35 10.85Q19.3 8.8 16.4 8.8Q13.5 8.8 11.45 10.85Q9.4 12.9 9.4 15.8Q9.4 18.19 10.79 20ZM21.7 15.8C21.7 16.64 21.5 17.44 21.15 18.15L23.9 20.9L21.5 23.3L18.75 20.55C18.04 20.9 17.24 21.1 16.4 21.1C13.47 21.1 11.1 18.73 11.1 15.8C11.1 12.87 13.47 10.5 16.4 10.5C19.33 10.5 21.7 12.87 21.7 15.8ZM19.3 15.8C19.3 14.2 18 12.9 16.4 12.9C14.8 12.9 13.5 14.2 13.5 15.8C13.5 17.4 14.8 18.7 16.4 18.7C18 18.7 19.3 17.4 19.3 15.8Z"
);
cut_out!(
    MOVE_TO,
    "reload-move-to",
    "M1.18 20L2.28 14.8L10 14.8L10 18.3L16.8 13.3L10 8.3L10 11.8L2.92 11.8L4.58 4L11.58 4L13.42 6.6L22.82 6.6L19.98 20Z"
);
cut_out!(
    RENAME,
    "reload-rename",
    "M2.3 21.7L4.46 14.67L4.42 14.63L12.84 6.21L17.79 11.16L9.44 19.51L9.37 19.58L9.33 19.54ZM14.18 4.87L17.22 1.83L22.17 6.78L19.13 9.82Z"
);
cut_out!(
    REMOVE,
    "reload-remove",
    "M4.67 3.2L23.07 3.2L22.35 6.6L3.95 6.6ZM14.72 12.4L17.3 14.98L19.88 12.4L22 14.52L19.42 17.1L22 19.68L19.88 21.8L17.3 19.22L14.72 21.8L12.6 19.68L15.18 17.1L12.6 14.52ZM3.16 10.3L12.96 10.3L12.45 12.69L11.44 13.7L2.44 13.7ZM1.65 17.4L8.65 17.4L7.93 20.8L0.93 20.8Z"
);
cut_out!(
    TRASH,
    "reload-trash",
    "M3.86 9.8L18.66 9.8L14.66 22L2.66 22ZM3.14 4.7L8.94 4.7L9.51 2L16.31 2L15.74 4.7L21.54 4.7L20.86 7.9L2.46 7.9ZM7.05 12.2L5.47 19.6L7.77 19.6L9.35 12.2ZM12.15 12.2L10.57 19.6L12.87 19.6L14.45 12.2Z"
);
cut_out!(
    ADD_FILE,
    "reload-add-file",
    "M7.3 2L16.7 2L20.95 7.4L17.85 22L3.05 22ZM6.8 11.8L6.8 15L10.2 15L10.2 18.4L13.4 18.4L13.4 15L16.8 15L16.8 11.8L13.4 11.8L13.4 8.4L10.2 8.4L10.2 11.8Z"
);
cut_out!(
    UNDO,
    "reload-undo",
    "M21.9 13.5C21.9 17.64 18.54 21 14.4 21L7.6 21L7.6 17.4L14.4 17.4C16.55 17.4 18.3 15.65 18.3 13.5C18.3 11.35 16.55 9.6 14.4 9.6L9.6 9.6L9.6 14L1.2 7.8L9.6 1.6L9.6 6L14.4 6C18.54 6 21.9 9.36 21.9 13.5Z"
);
cut_out!(
    SEARCH,
    "reload-search",
    "M18.4 10C18.4 11.56 17.98 13.02 17.24 14.27L23.48 20.52L20.52 23.48L14.27 17.24C13.02 17.98 11.56 18.4 10 18.4C5.36 18.4 1.6 14.64 1.6 10C1.6 5.36 5.36 1.6 10 1.6C14.64 1.6 18.4 5.36 18.4 10ZM15.2 10C15.2 7.13 12.87 4.8 10 4.8C7.13 4.8 4.8 7.13 4.8 10C4.8 12.87 7.13 15.2 10 15.2C12.87 15.2 15.2 12.87 15.2 10Z"
);
cut_out!(
    ZOOM_IN,
    "reload-zoom-in",
    "M18.8 10C18.8 11.67 18.34 13.23 17.53 14.56L23.48 20.52L20.52 23.48L14.56 17.53C13.23 18.34 11.67 18.8 10 18.8C5.14 18.8 1.2 14.86 1.2 10C1.2 5.14 5.14 1.2 10 1.2C14.86 1.2 18.8 5.14 18.8 10ZM4.9 8.5L4.9 11.5L8.5 11.5L8.5 15.1L11.5 15.1L11.5 11.5L15.1 11.5L15.1 8.5L11.5 8.5L11.5 4.9L8.5 4.9L8.5 8.5Z"
);
cut_out!(
    ZOOM_OUT,
    "reload-zoom-out",
    "M18.8 10C18.8 11.67 18.34 13.23 17.53 14.56L23.48 20.52L20.52 23.48L14.56 17.53C13.23 18.34 11.67 18.8 10 18.8C5.14 18.8 1.2 14.86 1.2 10C1.2 5.14 5.14 1.2 10 1.2C14.86 1.2 18.8 5.14 18.8 10ZM4.9 8.5L4.9 11.5L15.1 11.5L15.1 8.5Z"
);
cut_out!(
    ACTUAL_SIZE,
    "reload-actual-size",
    "M3 3L10 3L10 6.4L6.4 6.4L6.4 10L3 10ZM21 3L21 10L17.6 10L17.6 6.4L14 6.4L14 3ZM3 21L3 14L6.4 14L6.4 17.6L10 17.6L10 21ZM21 21L14 21L14 17.6L17.6 17.6L17.6 14L21 14Z"
);
cut_out!(DONE, "reload-done", "M2.03 13.02L6.12 10.3L8.12 14.04L19.71 4.18L21.97 6.56L6.6 19.82Z");
cut_out!(INFO, "reload-info", "M9.31 9.54L16.28 9.54L12.15 22.25L5.18 22.25ZM11.85 1.75L18.82 1.75L17.08 7.08L10.11 7.08Z");
cut_out!(ERROR, "reload-error", "M9.47 1L19.81 1L12.96 15.08L7.17 15.08ZM5.9 17.72L12.52 17.72L10.8 23L4.19 23Z");
cut_out!(
    CLOSE,
    "reload-close",
    "M6.32 3.7L12 9.38L17.68 3.7L20.3 6.32L14.62 12L20.3 17.68L17.68 20.3L12 14.62L6.32 20.3L3.7 17.68L9.38 12L3.7 6.32Z"
);
cut_out!(MINUS, "reload-minus", "M3.4 10.1L21.4 10.1L20.6 13.9L2.6 13.9Z");
cut_out!(
    PLUS,
    "reload-plus",
    "M3.4 10.1L10.5 10.1L12.01 3L15.81 3L14.3 10.1L21.4 10.1L20.6 13.9L13.5 13.9L11.99 21L8.19 21L9.7 13.9L2.6 13.9Z"
);
cut_out!(PREVIOUS, "reload-previous", "M18.4 3.5L13.4 3.5L6 12L13.4 20.5L18.4 20.5L11 12Z");
cut_out!(NEXT, "reload-next", "M5.6 3.5L10.6 3.5L18 12L10.6 20.5L5.6 20.5L13 12Z");
cut_out!(RESUME_SOLID, "reload-resume-solid", "M6.6 4.4L19.6 12L6.6 19.6Z");
cut_out!(PAUSE_SOLID, "reload-pause-solid", "M7.57 4.6L11.97 4.6L8.83 19.4L4.43 19.4ZM15.17 4.6L19.57 4.6L16.43 19.4L12.03 19.4Z");
cut_out!(
    MENU,
    "reload-menu",
    "M3.76 10.3L20.96 10.3L20.24 13.7L3.04 13.7ZM2.36 16.9L19.56 16.9L18.84 20.3L1.64 20.3ZM5.16 3.7L22.36 3.7L21.64 7.1L4.44 7.1Z"
);
cut_out!(DOWN, "reload-down", "M11.48 2.5L17.71 2.5L15.12 10.48L19.79 10.48L8.42 21.5L4.21 10.48L8.88 10.48Z");
cut_out!(UP, "reload-up", "M6.29 21.5L8.88 13.52L4.21 13.52L15.58 2.5L19.79 13.52L15.12 13.52L12.52 21.5Z");
cut_out!(BECOMES, "reload-becomes", "M4.95 8.7L12.74 8.7L14.35 3.75L21.2 12L8.99 20.25L10.6 15.3L2.8 15.3Z");
cut_out!(INTO, "reload-into", "M7 5.25L11.2 5.25L17 12L11.2 18.75L7 18.75L12.8 12Z");
cut_out!(SORT_ASCENDING, "reload-sort-ascending", "M3.4 17.4L12 6.2L20.6 17.4Z");
cut_out!(SORT_DESCENDING, "reload-sort-descending", "M3.4 6.6L20.6 6.6L12 17.8Z");
cut_out!(SUBMENU, "reload-submenu", "M7.4 6.5L11.1 6.5L16 12L11.1 17.5L7.4 17.5L12.3 12Z");
cut_out!(FOLDED, "reload-folded", "M5.6 3.5L10.6 3.5L18 12L10.6 20.5L5.6 20.5L13 12Z");
cut_out!(UNFOLDED, "reload-unfolded", "M20.5 5.6L20.5 10.6L12 18L3.5 10.6L3.5 5.6L12 13Z");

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
        Icon::SortAscending => &SORT_ASCENDING,
        Icon::SortDescending => &SORT_DESCENDING,
        Icon::Submenu => &SUBMENU,
        Icon::Folded => &FOLDED,
        Icon::Unfolded => &UNFOLDED,
    }
}
