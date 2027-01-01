//! What the list shows with no torrents: how to add one, naming Add file… and its key as the
//! command list has them. Where the look draws that, and the service being away, itself ([`Ui::nothing`]), here is its picture too.

use client::display::{Sentence, connection};
use rune::{Align, El};

use super::sentences::muted_sentence;
use super::unavailable;
use crate::commands::InApp;
use crate::model::Phantom;
use crate::service::Connection;
use crate::shortcuts::{Named, chord, hint};
use crate::ui::{Nothing, NothingData, TextSize, Ui};

const TITLE: &str = "No torrents";

fn how() -> String {
    let paste = chord(Named::Letter('v'), true, false).hint();
    format!("Paste a magnet link ({paste}), drop a .torrent file here, or click {} ({})", InApp::AddFile.spec().name, hint(InApp::AddFile))
}

pub fn empty(ui: &Ui) -> El {
    ui.empty_state(TextSize::Large, TITLE, &how()).key("empty")
}

/// What it says, kept for its way out.
#[derive(Clone, Default)]
struct Said {
    what: Nothing,
    title: &'static str,
    hint: Sentence,
}

/// The look's own picture of a list with nothing to show, `room` wide and high, over what the list shows: there unless `listed`, and on its way out.
pub fn picture(s: &Phantom, ui: &Ui, listed: bool, room: [f32; 2]) -> Option<El> {
    if !ui.draws_nothing() {
        return None;
    }
    let what = match &s.connection {
        Connection::Connected { .. } => Nothing::Empty,
        Connection::Lost { .. } | Connection::Stuck { .. } => Nothing::Lost,
        Connection::Outdated => Nothing::Outdated,
        _ => Nothing::Waiting,
    };
    let said = ui.local::<Said>("nothing-said");
    let mut said = said.borrow_mut();
    if !listed {
        *said = match what {
            Nothing::Empty => Said { what, title: TITLE, hint: how().into() },
            _ => Said { what, title: connection::connection(&s.connection), hint: unavailable::why(&s.connection) },
        };
    }
    let hint = |ui: &Ui, room: f32| muted_sentence(ui, &said.hint, room).max_w(room).align(Align::Start);
    let action = if listed { None } else { unavailable::action(s, ui) };
    ui.nothing(NothingData { key: "nothing", what: said.what, title: said.title, hint: &hint, action, room, shown: !listed })
}
