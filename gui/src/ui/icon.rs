//! The icons screens can ask for. A screen names an [`Icon`]; the style decides how it's drawn
//! (each icon is a block of its own, see `blocks`), so a style can swap any icon without touching
//! a screen. Add a variant when a screen first needs it, with its drawing in the Phantom style.

use machine::every;

use super::Ui;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// Two overlapping sheets: copy something.
    Copy,
    /// A triangle with an exclamation mark: a warning.
    Warning,
    /// A check mark: the current one of several values, in a menu's icon gutter.
    Check,
    /// A sun: the Light Appearance.
    Light,
    /// A moon: the Dark Appearance.
    Dark,
    /// A circle with its left half filled: both Appearances.
    Both,
    // The commands' (`commands`), one each; a file command shares its torrent twin's.
    /// A play triangle: Resume.
    Resume,
    /// Two bars: Pause.
    Pause,
    /// A page with a check: Check (verify the files).
    Verify,
    /// A circle with a cross: Cancel check.
    CancelCheck,
    /// A folder with a cross: Cancel move.
    CancelMove,
    /// A box with an arrow out of it: Open.
    Open,
    /// A folder: a path that's a value to change (`Ui::path`).
    Folder,
    /// A drive: a volume, before its name in a path (`Ui::path`).
    Drive,
    /// A folder with a magnifier: Reveal in Finder.
    Reveal,
    /// A folder with an arrow into it: Move to….
    MoveTo,
    /// A pencil: Rename….
    Rename,
    /// A list with a line taken off it: Remove (keep files).
    Remove,
    /// A bin: Delete, and Move to Trash of files.
    Trash,
    /// A page with a plus: Add file….
    AddFile,
    /// An arrow turning back: Undo.
    Undo,
    /// A magnifier: the command palette's field.
    Search,
    /// A magnifier with a plus: Zoom In.
    ZoomIn,
    /// A magnifier with a minus: Zoom Out.
    ZoomOut,
    /// Four corners: Actual Size.
    ActualSize,
    /// A check in a circle: a notice of something done (a receipt, an action's notice).
    Done,
    /// A circle with an i: a receipt of something that didn't happen.
    Info,
    /// A stop sign with a cross: an error notice.
    Error,
    /// ×: dismiss.
    Close,
    /// −: a step down, as Zoom Out in settings.
    Minus,
    /// +: a step up, as Zoom In there.
    Plus,
    /// ‹: a step back, toward the newer notices.
    Previous,
    /// ›: a step on, toward the older notices.
    Next,
    // A row's toggle (`views::table`): solid, as it's small.
    /// A solid triangle pointing right: Resume.
    ResumeSolid,
    /// Two solid bars: Pause.
    PauseSolid,
    /// Three lines (☰): the band's main menu, off the Mac.
    Menu,
    // In a line of text (`ui::signs`), as `Light`, `Dark` and `Both` are there too.
    /// ↓: what comes in, the download speed.
    Down,
    /// ↑: what goes out, the upload speed.
    Up,
    /// →: from an old value to a new one.
    Becomes,
    /// › and ▸: a place inside another, or that opens.
    Into,
    // Beside the title a table is sorted by (`Ui::table`), in a box of 14 points.
    /// Smallest first.
    SortAscending,
    /// Largest first.
    SortDescending,
    /// A menu item that opens a submenu.
    Submenu,
    /// A section that's folded.
    Folded,
    /// One that's open.
    Unfolded,
}

every!(Icon {
    Icon::Copy => [Icon::Copy],
    Icon::Warning => [Icon::Warning],
    Icon::Check => [Icon::Check],
    Icon::Light => [Icon::Light],
    Icon::Dark => [Icon::Dark],
    Icon::Both => [Icon::Both],
    Icon::Resume => [Icon::Resume],
    Icon::Pause => [Icon::Pause],
    Icon::Verify => [Icon::Verify],
    Icon::CancelCheck => [Icon::CancelCheck],
    Icon::CancelMove => [Icon::CancelMove],
    Icon::Open => [Icon::Open],
    Icon::Folder => [Icon::Folder],
    Icon::Drive => [Icon::Drive],
    Icon::Reveal => [Icon::Reveal],
    Icon::MoveTo => [Icon::MoveTo],
    Icon::Rename => [Icon::Rename],
    Icon::Remove => [Icon::Remove],
    Icon::Trash => [Icon::Trash],
    Icon::AddFile => [Icon::AddFile],
    Icon::Undo => [Icon::Undo],
    Icon::Search => [Icon::Search],
    Icon::ZoomIn => [Icon::ZoomIn],
    Icon::ZoomOut => [Icon::ZoomOut],
    Icon::ActualSize => [Icon::ActualSize],
    Icon::Done => [Icon::Done],
    Icon::Info => [Icon::Info],
    Icon::Error => [Icon::Error],
    Icon::Close => [Icon::Close],
    Icon::Minus => [Icon::Minus],
    Icon::Plus => [Icon::Plus],
    Icon::Previous => [Icon::Previous],
    Icon::Next => [Icon::Next],
    Icon::ResumeSolid => [Icon::ResumeSolid],
    Icon::PauseSolid => [Icon::PauseSolid],
    Icon::Menu => [Icon::Menu],
    Icon::Down => [Icon::Down],
    Icon::Up => [Icon::Up],
    Icon::Becomes => [Icon::Becomes],
    Icon::Into => [Icon::Into],
    Icon::SortAscending => [Icon::SortAscending],
    Icon::SortDescending => [Icon::SortDescending],
    Icon::Submenu => [Icon::Submenu],
    Icon::Folded => [Icon::Folded],
    Icon::Unfolded => [Icon::Unfolded],
});

impl Ui {
    /// How the style draws `icon`; Rune's icon, for anything that draws one.
    pub fn icon(&self, icon: Icon) -> &'static rune::Icon {
        self.blocks.icon(icon)
    }
}
