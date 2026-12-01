//! A sheet's undo session (#87): the rules every sheet over Settings that edits things shares, the
//! Look Preset editor, Customize and the App icon's sheet.
//!
//! - While the sheet is open, its steps are its own. ⌘Z (and Edit ▸ Undo) take only them, newest
//!   first; the sheet stays open, showing what each went back to.
//! - When they've run out, ⌘Z does nothing: nothing older is taken while the sheet is open.
//! - Its steps don't count against the last 20 changes the list keeps, so a long visit pushes no
//!   older change off.
//! - Once it closes, the steps leave the list and, if the visit changed anything, become one step
//!   (the icon sheet's Done, Escape, ⌘W or the window closing; the editor's and Customize's Done
//!   only). The editor's and Customize's every other end (Cancel, Escape, ⌘W, the window closing,
//!   going elsewhere) gives none: it puts everything back as it was when the sheet opened.
//!
//! What a sheet makes of a step, and what it folds into, is its own: it says which settings are
//! its ([`Sheet::owns`]) and what the folded step undoes to ([`super::sheet_closed`], or, the
//! App icon's, [`super::sheet_closing`]).
//!
//! # What the end of an editor or a Customize sheet changes, and when
//!
//! Settings holds what the sheets edit; the list of steps is the main window's, which hears of
//! each thing done in Settings later, in the order it was done, and sends back each step ⌘Z takes.
//! So a ⌘Z pressed just before a sheet ended comes back after it ended. The rule that keeps the
//! two apart:
//!
//! **An editor or a Customize sheet ends in Settings at once, in full, and nothing of it happens
//! later.** A discard (every end but Done) puts back what the sheet opened on; Done keeps what it
//! shows. Either releases what the sheet held from `gui.json` and says the one step the visit
//! folds into, or none, in the same call. A step of a sheet that has ended is never undone: the
//! main window says which sheet each step it sends is of ([`Session::id`]), and Settings drops
//! one whose sheet isn't the one open (`model::settings::undo_app`). The main window drops its
//! steps as it hears of the end.
//!
//! So whatever comes after the end (another sheet, a ◐ chip, a Delete, Done in the sheet that
//! opened in its place) is changed by nothing of the sheet that ended, and no step left for ⌘Z
//! goes back to what a discard dropped. A ⌘Z that loses the race with the end does nothing, Done
//! included: Done keeps what the sheet showed as it was pressed.
//!
//! The other way round: a ⌘Z pressed with no sheet open, just before one opened, takes the newest
//! change outside a sheet (an editor's Done, a ◐ chip) and comes back with the sheet open. Its undo
//! shows at the Look Presets, so it ends that sheet first, as going elsewhere does, and then
//! puts the change back: what the sheet puts back can't land on top of the undo, and the step isn't lost.

use super::machine::{self, AppSetting};

/// The sheets that have a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sheet {
    /// A Look Preset's editor: its theme settings.
    Editor,
    /// The App icon's sheet: its picks.
    Icons,
    /// The App icon's Customize sheet: its color picks.
    Customize,
}

impl Sheet {
    /// Whether a change of `of` made while the sheet is open is a step of it.
    fn owns(self, of: &AppSetting) -> bool {
        matches!((self, of), (Sheet::Editor, AppSetting::Theme) | (Sheet::Icons, AppSetting::Icon) | (Sheet::Customize, AppSetting::Tints))
    }
}

/// An open sheet's steps, oldest first, by the id of each change.
pub struct Session {
    sheet: Sheet,
    /// Which sheet it is, of all Settings opened: its number there.
    id: u64,
    ids: Vec<u64>,
}

impl Session {
    pub fn new(sheet: Sheet, id: u64) -> Self {
        Self { sheet, id, ids: Vec::new() }
    }

    /// The sheet's number in Settings, if the change `step` is one of its steps.
    pub fn id(&self, step: u64) -> Option<u64> {
        self.ids.contains(&step).then_some(self.id)
    }

    /// Whether a change of `of` is a step of this session.
    pub fn owns(&self, of: &AppSetting) -> bool {
        self.sheet.owns(of)
    }

    /// A step was made: its change `id`.
    pub fn push(&mut self, id: u64) {
        self.ids.push(id);
    }

    /// The newest step ⌘Z hasn't taken: with none, ⌘Z does nothing.
    pub fn top(&self, state: &machine::State) -> Option<u64> {
        state.list.iter().rev().find_map(|ch| match ch {
            machine::Change::App { id, press: machine::Press::No, .. } if self.ids.contains(id) => Some(*id),
            _ => None,
        })
    }

    /// The steps, to leave the list when the sheet closes.
    pub fn into_ids(self) -> Vec<u64> {
        self.ids
    }
}
