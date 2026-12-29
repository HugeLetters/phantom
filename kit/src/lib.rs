//! Phantom's building blocks: every screen draws with these, never with rune-kit or raw styling,
//! so a style can override them one at a time ([ADR 0004]). Every color, font, radius and
//! timing a block uses is a token of the look (a rune-kit [`Kit`]); the blocks a style can draw
//! itself are in [`blocks`].
//!
//! [`Ui`] carries one resolved look (`crate::style`). Blocks return Rune elements, which screens
//! lay out (grow, gaps, keys) and give behaviour (handlers, help).
//!
//! [ADR 0004]: ../../docs/adr/0004-themes-override-building-blocks.md

pub mod backdrop;
pub mod blocks;
mod button;
mod chip;
mod color_picker;
mod dialog;
pub mod divider;
pub mod either;
mod empty;
mod exit;
mod float;
mod ground;
pub mod highlight;
mod hover_tip;
mod icon;
pub mod layer;
mod local;
mod menu;
mod notice;
mod page_cut;
mod palette;
pub mod picture;
mod popover;
mod progress;
mod scroll_bar;
mod scroll_fade;
pub mod segments;
mod sheet;
pub mod signs;
pub mod speed;
pub mod status;
pub mod style;
pub mod surface;
mod table;
mod text;
mod text_field;
mod toggle;
pub mod warning;
pub mod wiring;

use std::rc::Rc;

use rune::{El, col, el};
use rune_kit::Kit;

use crate::style::{Built, Colors, Motion, PaneMotion, PowerSaving, RowMotion, Spacing};

pub use backdrop::{Backdrop, BackdropData, Backing, PanelPlace, WindowPlace};
pub use blocks::Blocks;
pub use button::{Button, ButtonData, Emphasis, Size};
pub use chip::CHIP_REACH;
#[cfg(feature = "harness")]
pub use chip::{CHIP, CHIPS_APART};
pub use chip::{HalfChip, HalfPicture, PictureOf};
pub use color_picker::{FIELD_HEIGHT, Pick, Picker, PickerData, PickerField, PopupParts};
pub use dialog::{Asks, DialogButtons};
pub use divider::DividerData;
pub use either::{EitherData, EitherSlot, Which};
pub use float::Float;
#[cfg(feature = "harness")]
pub use ground::inked;
pub use ground::{Ground, Grounds, Tokens, marked};
pub use highlight::HighlightAttach;
pub use highlight::{HighlightBuilder, HighlightData, HighlightFlags, HighlightWiring, Shape};
pub use hover_tip::KeyLine;
pub use icon::Icon;
pub use local::{Glide, Locals, Moves, Moving, Pace, Spring};
#[cfg(feature = "harness")]
pub use menu::off_key;
pub use menu::{At, Entry, WhyOff};
pub use notice::NOTICES_REST;
pub use notice::{DrawnNotice, NoticeData, NoticeParts, NoticeSlot};
pub use page_cut::{PageCut, PageCutData, PageRoom};
pub use palette::{PaletteParts, PaletteRow};
pub use picture::{Art, PictureData, Pictured, Swatch};
pub use popover::Said;
pub use progress::{Bar, Doing, ProgressData, percent};
pub use segments::{Segment, Segments, SegmentsData, SegmentsSlot, SegmentsWiring};
pub use sheet::{Fit, HEADER, Halves, HalvesOn, IMAGES, ListRowParts, titlebar};
#[cfg(feature = "harness")]
pub use sheet::{NAME_LH, ROW_PAD, ROW_PIC};
#[cfg(feature = "harness")]
pub use signs::has_sign;
pub use signs::signed_size;
pub use speed::{SpeedData, Way};
pub use status::{StatusData, StatusDot, Tone};
pub use surface::Level;
pub use surface::{Room, ScrimData, Surface, SurfaceData, SurfaceParts, SurfaceWiring};
pub use table::{Cell, ColumnGrip, GripData, TABLE_ROOM, Table, TableColumn};
pub use text::{Cut, Role, Text, TextSlot, shorten_middle, shorten_path, tip};
pub use text::{Figures, Plain, TextData, TextSize};
#[cfg(feature = "harness")]
pub use text_field::{BUILT as FIELDS_BUILT, FieldFlags, TYPING};
pub use text_field::{Editor, FieldData, PLACEHOLDER_INSET};
pub use toggle::{ToggleData, ToggleKind};
pub use warning::Warns;
pub use wiring::{ButtonWiring, EitherWiring, FieldWiring, ToggleWiring};

#[derive(Clone)]
pub struct Ui {
    /// The look's tokens: palette, type, radii, elevation, motion, glyphs.
    k: Kit,
    /// The colors the look sets that `k` has no field for.
    colors: Colors,
    /// What it draws on ([`Ui::on`]); `k` and `colors` are the look's there.
    ground: Ground,
    /// What it draws in is off ([`Ui::off`]).
    off: bool,
    /// The look's tokens on the window, and on the other grounds.
    grounds: Rc<(Tokens, Grounds)>,
    /// The room between and around things, and the fixed heights, as the look sets them.
    spacing: Spacing,
    blocks: Blocks,
    motion: Motion,
    power_saving: PowerSaving,
    pane_motion: PaneMotion,
    row_motion: Option<RowMotion>,
    /// The local state of the window it draws in ([`Ui::in_window`]); the look's own until then.
    locals: Locals,
}

/// How round the App icon's picture is, as a share of its side: the icon's own squircle, the same
/// whatever Corners says (the shipped picture and any added image are drawn that shape).
const ICON_SQUIRCLE: f32 = 0.22;

/// The corner radius of an App icon's picture `side` wide.
pub fn icon_radius(side: f32) -> f32 {
    side * ICON_SQUIRCLE
}

impl Ui {
    /// The look `built` is, to draw with. [`Built::resolved`] is the settings screen's, and dropped.
    pub fn of(built: Built) -> Self {
        Ui::new(
            Tokens { kit: built.tokens, colors: built.colors },
            built.grounds,
            built.spacing,
            built.blocks,
            (built.motion, built.power_saving, built.pane_motion, built.row_motion),
        )
    }

    /// The look of `main`, its tokens on the window, and `grounds`, those elsewhere, with `blocks`, as a
    /// style resolved them, moving as `motion` says, saving power as `power_saving`
    /// does, its details pane coming and going as `pane_motion` says, a torrent's row as `row_motion`.
    pub fn new(
        main: Tokens,
        grounds: Grounds,
        spacing: Spacing,
        blocks: Blocks,
        (motion, power_saving, pane_motion, row_motion): (Motion, PowerSaving, PaneMotion, Option<RowMotion>),
    ) -> Self {
        let Tokens { kit: k, colors } = main.clone();
        Self {
            k,
            colors,
            ground: Ground::Main,
            off: false,
            grounds: Rc::new((main, grounds)),
            spacing,
            blocks,
            motion,
            power_saving,
            pane_motion,
            row_motion,
            locals: Locals::default(),
        }
    }

    /// How the details pane comes and goes in this look.
    pub fn pane_motion(&self) -> PaneMotion {
        self.pane_motion
    }

    /// How a torrent's row comes to the list and leaves it in this look.
    pub fn row_motion(&self) -> Option<RowMotion> {
        self.row_motion
    }

    /// The look's spacing, which screens lay out with.
    pub fn spacing(&self) -> &Spacing {
        &self.spacing
    }

    /// Tells Rune, once a view, whether this look's window reduces motion
    /// (`ui.motion(cx)`): Follow leaves Rune's reading of the Mac's Reduce Motion alone. Blocks
    /// read it back ([`Ui::reduced_motion`]).
    pub fn motion<S: 'static>(&self, cx: &mut rune::Cx<S>) {
        if self.motion != Motion::Follow {
            cx.reduced_motion(self.motion.reduced(cx.system_reduced_motion()));
        }
        self.locals.set_reduced(cx.is_reduced_motion());
        self.locals.set_focused(cx.window_focused());
        self.locals.set_saving(self.power_saving);
        self.locals.built_as_it_runs();
        self.locals.set_apart::<S>();
    }

    #[cfg(feature = "harness")]
    pub fn blocks(&self) -> &Blocks {
        &self.blocks
    }

    /// A quiet tile's fill in a sheet (what a row of the App icon's list is filled with).
    #[cfg(feature = "harness")]
    pub fn tile_fill(&self) -> rune::Color {
        self.colors.tile_fill
    }

    /// The look's tokens, as a block of another look's reads them (a theme's editor draws
    /// each half's column on its own card color).
    pub fn tokens(&self) -> &Kit {
        &self.k
    }

    /// The look's colors that [`Self::tokens`] has no field for.
    pub fn colors(&self) -> &Colors {
        &self.colors
    }

    /// The main window's page, keyed `key`, holding everything else, edge to edge: the content runs under
    /// a transparent titlebar, whose band the screen fills itself (the toolbar, #33).
    pub fn page(&self, key: &str, content: impl IntoIterator<Item = El>) -> El {
        let page = col().key(key).w_full().h_full().children(content);
        self.backdrop(key, Backing::Window(WindowPlace::Main), false, page)
    }

    /// A panel on the window for its main content, keyed `key`, as wide as its parent: `content` is built
    /// for [`Ground::Panel`]. It clips what's in it, unless that `bleeds`, drawing past the panel's edges.
    pub fn panel(&self, key: &str, place: PanelPlace, bleeds: bool, content: impl FnOnce(&Ui) -> El) -> El {
        let ui = self.on(Ground::Panel);
        let panel = col().key(key).w_full().child(content(&ui));
        ground::marked(ui.backdrop(key, Backing::Panel(place), bleeds, panel), Ground::Panel)
    }

    /// The main window's status bar, `bar` built for [`Ground::Panel`] with its room to the window's sides
    /// and foot in it.
    pub fn status_panel(&self, bar: impl FnOnce(&Ui) -> El) -> El {
        let ui = self.on(Ground::Panel);
        ground::marked(ui.backdrop("status-bar", Backing::StatusBar, false, bar(&ui)), Ground::Panel)
    }

    /// How far past a list's left and right edges a highlight may draw here: the look's
    /// [`crate::style::Spacing::list_bleed`], and on a dialog its [`crate::style::Spacing::dialog_bleed`]. 0 where
    /// the look leaves none.
    pub fn list_reach(&self) -> f32 {
        if self.ground == Ground::Secondary { self.spacing.dialog_bleed } else { self.spacing.list_bleed }
    }

    /// `list`, a column of rows that clips them (a scroll viewport) and is as wide as its parent,
    /// its rows `pad` points in from its sides. Where the look leaves room past a list's edges
    /// ([`Self::list_reach`]), it reaches that far past its parent each side, its
    /// rows padded as far in, so they stay where they were and nothing it clips cuts what a
    /// highlight draws past them ([`HighlightData::room`]). The room is outside the rows: the
    /// pointer over it is on none.
    pub fn list_room(&self, list: El, pad: f32) -> El {
        let bleed = self.list_reach();
        if bleed > 0.0 { list.self_stretch().mx(-bleed).px(pad + bleed) } else { list.w_full() }
    }

    /// The window's root, around the page: where Rune routes window-level pastes and drops,
    /// and where `overlays` (see [`Ui::note`]) and tooltips draw, in the order [`layer`] puts them in.
    pub fn root(&self, page: El, mut overlays: Vec<El>) -> El {
        self.hover_tip(&mut overlays);
        let nowhere = el()
            .key(NOWHERE)
            .absolute(0.0, 0.0)
            .size(1.0, 1.0)
            .focusable(true)
            .tab_index(-1)
            .focus_ring(0.0, 0.0, rune::Color::TRANSPARENT)
            .a11y_hidden()
            .on_focus_change_any(|focused, tx| {
                if focused {
                    tx.blur();
                }
            });
        rune_kit::root(ground::marked(page, Ground::Main), std::iter::once(nowhere).chain(self.floating(overlays)).collect::<Vec<_>>())
    }

    /// A marker for an element whose leaving takes the focus in it nowhere: drawn beside it, going
    /// when it goes. Rune would hand the focus to a neighbour, and the next key (⌘⌫, Return) would
    /// act there: on the files, when a notice was dismissed.
    pub fn focus_goes_nowhere(&self) -> El {
        el().key("focus-goes-nowhere").absolute(0.0, 0.0).w(0.0).h(0.0).focus_return(NOWHERE)
    }
}

/// The element that gives up the focus it's handed ([`Ui::focus_goes_nowhere`]).
const NOWHERE: &str = "nowhere";

/// A control Tab reaches with Full Keyboard Access off, as macOS has it by default, which takes
/// Tab to text fields, lists and controls that own their keys only: it owns its keys, but takes
/// none, so Space still presses it and Return the default button.
fn tab_stop(control: El) -> El {
    control.on_key_any(|_, _| false)
}

/// Gives a kit component a key, for tests, scripts and anchoring menus.
fn keyed(key: impl Into<String>, e: El) -> El {
    el().key(key.into()).child(e)
}
