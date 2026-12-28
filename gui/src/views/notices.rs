//! What a notice says, for the notices' popover and Settings' card: its line, and its list of names, reasons and
//! paths. The frame round it is the kit's ([`Ui::notice_panel`]).

use std::path::Path;

use rune::{El, col};

use super::paths;
use super::sentences::{sentence, sentence_width};
use crate::notice::{Line, Listing, Notice};
use crate::ui::{Role, Tone, Ui};

/// A notice's `line` in the list: medium weight, in the text's own color (the mark carries the severity), wrapping in `room`.
pub fn title(ui: &Ui, line: &client::display::Sentence, room: f32) -> El {
    sentence(ui, line, ui.tokens().ty.text_small_medium, ui.tone_color(Tone::Normal), room)
}

/// What a notice's list says under its line: each group (a name with its reason and paths) set
/// apart from the next. A name is normal text, a reason muted; a path or a link has a line of
/// its own. Every other line wraps in `room`, its paths as [`sentence`] draws them.
pub fn listing(ui: &Ui, listing: &Listing, room: f32) -> El {
    let k = ui.tokens();
    let line = |l: &Line| match l {
        Line::Name(t) => sentence(ui, t, k.ty.text_small, k.c.text_base, room),
        Line::Muted(t) => sentence(ui, t, k.ty.text_small, k.c.text_muted, room),
        Line::Path(t) => listing_path(ui, t, room),
    };
    let groups = listing.groups.iter().map(|group| col().w_full().gap(ui.spacing().s1).children(group.iter().map(line)));
    col().key("notice-listing").w_full().gap(if listing.is_apart() { 6.0 } else { 2.0 }).children(groups)
}

/// A path or a link in a list: a line of its own, cut with "…" when it doesn't fit in `room`, the whole
/// of it on the hover. A path is [`paths::path`]'s; a link is no path, whatever "/" it has: cut in its middle.
fn listing_path(ui: &Ui, path: &str, room: f32) -> El {
    match Path::new(path) {
        path if path.is_absolute() => paths::path(ui, "notice-path", path, Some(room), false),
        _ => paths::link(ui, "notice-path", path, room),
    }
}

/// How wide `notice` asks the popover to be ([`Ui::notice_need`]): nothing it says cut or wrapped, a path at its real
/// width, its `buttons` (each label with its hint) beside each other.
pub fn need(ui: &Ui, notice: &Notice, buttons: &[(String, Option<String>)]) -> f32 {
    let ty = ui.tokens().ty;
    let title = sentence_width(&notice.short, ty.text_small_medium, f32::INFINITY);
    let lines = notice.more.iter().flat_map(Listing::lines).map(|l| match l {
        Line::Name(t) | Line::Muted(t) => sentence_width(t, ty.text_small, f32::INFINITY),
        Line::Path(t) => ui.text(Role::Detail, t).width(),
    });
    ui.notice_need(title, lines, buttons)
}
