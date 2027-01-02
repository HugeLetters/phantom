//! The status bar: the connection to the service, its notices ([`crate::bar`]), and the totals.
//! The bar shows the newest notice's line in the text's own color after a mark of its severity (none for a receipt), and a button:
//! from two notices up how many there are, tinted by the worst of them, and ›. A click on any of it opens a popover above it, attached by a tail,
//! showing one notice at a time, newest first: its mark, its line and ×, the names, why, and its
//! buttons. Only × dismisses (#87). The popover opens over the other overlays ([`crate::overlay`]).
//!
//! While the connection is wrong, the bar keeps only its dot and few words; the list says why and
//! offers Show log, Restart service, Try again or Restart ([`super::unavailable`]). While it's
//! fine but peers on the internet likely can't connect, "Peers can't connect" takes the place of
//! "Connected" (#9): a word, not a button, with the cause and what to do on its hover; Settings ▸
//! Network says the whole ([`super::settings`]).

use client::display::reach as display;
use rune::{El, Tx, col, el, row};

use super::sentences::{helped, muted_sentence, sentence_line, sentence_width};
use super::speed;
use crate::bar::machine::{Entry, Way};
use crate::model::Phantom;
use crate::notice::{Listing, NoticeAction, Severity};
use crate::service::Connection;
use crate::ui::{Button, Icon, Mark, MarkData, NoticeParts, Role, Tone, Ui, natural_width};

/// `room`: how tall the popover may be, above the bar; `width`: how wide the bar is.
pub fn status_bar(s: &Phantom, ui: &Ui, width: f32, room: f32, layer: &mut Vec<El>) -> El {
    let tone = match &s.connection {
        Connection::Connected { .. } if s.hard_to_reach().is_some() => Tone::Warning,
        Connection::Connected { .. } => Tone::Good,
        // Nothing failed: the app only has to be restarted.
        Connection::Outdated => Tone::Warning,
        Connection::Lost { .. } | Connection::Stuck { .. } | Connection::Silent { .. } => Tone::Error,
        Connection::Connecting
        | Connection::Replacing { .. }
        | Connection::Terminating { .. }
        | Connection::Ending { .. }
        | Connection::Spawning { .. } => Tone::Muted,
    };
    // The words are red while the dot is, as an error notice's line is.
    let said = client::display::connection::connection(&s.connection);
    let (words, words_room) = match s.hard_to_reach() {
        Some(cause) => {
            let line = display::hard_to_reach();
            // What to do names the port, which the app has with the service's settings.
            let port = s.service_settings.as_ref().map(|settings| settings.listening_on);
            let words = ui.text(Role::State, line);
            let width = words.width();
            let why = display::hover(cause, port);
            ui.tip_signs(&why);
            (words.build().key("reach").help(why), width)
        }
        None => {
            let words = ui.text(Role::State, said).tone(if tone == Tone::Error { Tone::Error } else { Tone::Normal });
            let width = words.width();
            let words = words.build().key("connection");
            let why = client::display::connection::connection_why(&s.connection);
            (why.iter().fold(words, |words, why| helped(ui, words, why)), width)
        }
    };
    let down: u64 = s.torrents.iter().map(|t| t.download_bytes_per_sec).sum();
    let up: u64 = s.torrents.iter().map(|t| t.upload_bytes_per_sec).sum();
    // The speeds, while there are torrents to have any; with none, or with no service to ask, nothing:
    // the list says why. A notice's line is never cut: the totals give way to it.
    let speeds = if matches!(s.connection, Connection::Connected { .. }) && !s.torrents.is_empty() {
        let total = |bytes_per_sec: u64| speed(bytes_per_sec).unwrap_or_else(|| "–".into());
        format!("↓ {} · ↑ {}", total(down), total(up))
    } else {
        String::new()
    };
    let dot = ui.mark(MarkData { key: "status-dot", mark: Mark::Dot, tone, live: true });
    // What the bar's gaps take, and what a notice does besides its line: its padding, its mark (kept for a receipt too) and
    // its button. A little is left over, so rounding cuts nothing.
    let sp = ui.spacing();
    let taken = words_room + natural_width(&dot) + 4.0 * sp.s4;
    let beside = 4.0 * sp.s3 + MARK + notices_button(s, ui, "notice-width").width() + 1.0;
    let line_room = width - taken - beside;
    let line = |n: &crate::notice::Notice| sentence_width(&n.short, ui.tokens().ty.text_small, line_room);
    let left = taken + s.bar.newest().map_or(0.0, |n| beside + line(n));
    let totals = if left + ui.text(Role::Value, &speeds).figures().width() <= width { speeds } else { String::new() };

    let mut bar = row().key("status").w_full().gap(ui.spacing().s4).center_y().child(dot).child(words);
    if let Some(newest) = s.bar.newest() {
        // Its button is taller than the bar's words: past them, it takes no room, so a notice that comes (a
        // rename done) doesn't move what's over the bar.
        let past = (ui.spacing().status_line - ui.text(Role::State, said).height()).max(0.0) / 2.0;
        bar = bar.child(notices(s, newest, ui, width, line_room, room, layer).mt(-past).mb(-past));
    }
    bar.child(el().grow(1.0)).child(ui.text(Role::Value, &totals).figures().build().key("totals"))
}

/// How wide the mark before a notice's words is.
const MARK: f32 = 16.0;

/// What a popover says: its mark, its `title`, and its list under it, whose paths get `room`.
fn card(ui: &Ui, mark: Icon, tone: Tone, title: El, listing: Option<&Listing>, room: f32) -> El {
    let text = col()
        .gap(ui.spacing().s2)
        .grow(1.0)
        .min_w(0.0)
        .child(title)
        .children(listing.map(|listing| super::notices::listing(ui, listing, room)));
    row().gap(ui.spacing().s4).items_start().w_full().child(ui.notice_mark(mark, tone).mt(2.0)).child(text)
}

/// What opens the notices: how many there are, once there are several, of the worst one's kind.
fn notices_button<'a>(s: &Phantom, ui: &'a Ui, key: &str) -> Button<'a> {
    let pill = s.bar.pill();
    let count = pill.map_or_else(String::new, |(count, _)| client::display::app::notices_count(count));
    let button = ui.button(key, &count).tiny().icon_after(Icon::Into);
    match pill {
        Some((_, Severity::Warning)) => button.warning(),
        Some((_, Severity::Error)) => button.error(),
        Some((_, Severity::Info)) | None => button,
    }
}

/// The bar's notice, words with a button: the newest's line after its mark, and how many there are (none for one) in the
/// tone of the worst; and the popover, while open.
fn notices(s: &Phantom, newest: &crate::notice::Notice, ui: &Ui, window: f32, line_room: f32, room: f32, layer: &mut Vec<El>) -> El {
    // The severity is the mark's: ⓘ, ⚠ or ⛔ before the words; a receipt (✓) has none.
    let mark = Some(mark_of(newest)).filter(|(icon, _)| *icon != Icon::Done).map(|(icon, tone)| ui.notice_mark(icon, tone));
    let words = sentence_line(ui, &newest.short, ui.tokens().ty.text_small, ui.tone_color(Tone::Normal), line_room);
    // VoiceOver reads a new one out once it's done speaking, and the focus stays put.
    let words = words.key("notice-text").live_region(rune::LiveRegion::Polite);
    let sp = ui.spacing();
    let line = notices_button(s, ui, "notice").on_press(crate::overlay::press_notices).build_in_label(|button| {
        let row = row().gap(sp.s3).center_y().h(sp.status_line).px(sp.s3).min_w(0.0).shrink();
        // The words change at once: a button gliding after them to its new place would cross them.
        row.children(mark).child(words).child(button.instant_changes())
    });
    let line = line.min_w(0.0).shrink();
    // As wide as the widest notice in the list needs, so it doesn't change from page to page.
    // Measured only while it's open.
    let open = crate::overlay::up(s) == Some(crate::overlay::Overlay::Notices);
    let width = ui.popover_width(
        s.bar.entries().iter().filter(|_| open).map(|entry| {
            let n = &entry.notice;
            let buttons: Vec<_> =
                n.actions.iter().filter(|a| offered(s, a)).map(|a| (a.title.clone(), a.hint.as_ref().and_then(|hint| hint(s)))).collect();
            super::notices::need(ui, n, &buttons)
        }),
        window,
    );
    let parts = |ui: &Ui| {
        let (head, content) = match s.bar.shown() {
            Some((entry, at, total)) => popover_of(s, ui, entry, at, total, ui.notice_room(width)),
            None => (None, el()),
        };
        NoticeParts { width, head, content }
    };
    ui.notice_panel(
        "notices",
        line,
        parts,
        room,
        open,
        |s: &mut Phantom| {
            s.bar.close();
        },
        step_keys,
        layer,
    )
}

/// A notice's ×, ‹ or ›: an icon alone, small and muted. `label` is what VoiceOver reads.
fn glyph<'a>(ui: &'a Ui, key: &str, icon: Icon, label: &str) -> Button<'a> {
    ui.button(key, "").icon(icon).accessible(label).muted().small()
}

/// The popover's head and body for the notice shown, `at` of `total` (newest first, from 0). The
/// head, only while there are several: ‹ 2 of 3 › and Dismiss all, then a hairline; × is on the
/// notice's own line, with one notice too. The body: the notice's mark, its line, what its list says, and
/// its buttons, right-aligned.
fn popover_of(s: &Phantom, ui: &Ui, entry: &Entry, at: usize, total: usize, room: f32) -> (Option<El>, El) {
    let id = entry.id;
    let dismiss = || {
        // The same key for every notice: the focus on × stays there as the next one shows.
        glyph(ui, "notice-dismiss", Icon::Close, client::display::app::dismiss()).on_press(move |s: &mut Phantom| s.bar.dismiss(id)).build()
    };
    let head = (total > 1).then(|| {
        let step = |key: &'static str, icon: Icon, label: &str, way: Way, there: bool| {
            glyph(ui, key, icon, label)
                .disabled(!there)
                .on_press(move |s: &mut Phantom| {
                    s.bar.step(way);
                })
                .build()
        };
        let all = ui
            .button("notice-dismiss-all", client::display::app::dismiss_all())
            .small()
            .borderless()
            .on_press(|s: &mut Phantom| s.bar.dismiss_all());
        let pager = row()
            .key("notices-head")
            .w_full()
            .gap(ui.spacing().s1)
            .center_y()
            .child(step("notice-newer", Icon::Previous, client::display::app::newer(), Way::Newer, at > 0))
            .child(ui.text(Role::Value, &client::display::app::notice_place(at, total)).figures().quiet().build().key("notice-place"))
            .child(step("notice-older", Icon::Next, client::display::app::older(), Way::Older, at + 1 < total))
            .child(el().grow(1.0));
        col()
            .key("notices-head")
            .w_full()
            .gap(ui.spacing().s2)
            .child(pager.key("notices-pager").child(all.muted().build()))
            .children(ui.rule("notices-head-rule"))
    });
    let notice = &entry.notice;
    // × beside the notice's line, pinned outside the notice's own subtree: the focus on it stays
    // as the next notice shows.
    let title = super::notices::title(ui, &notice.short, room - CROSS_ROOM).key("notice-line").pr(CROSS_ROOM);
    let (mark, mark_tone) = mark_of(notice);
    let card = card(ui, mark, mark_tone, title, notice.more.as_ref(), room);
    let actions: Vec<NoticeAction> = notice.actions.iter().filter(|a| offered(s, a)).cloned().collect();
    let (buttons, why_off) = buttons(s, ui, &actions, id, room);
    let shown = col().key(format!("notice/{id}")).w_full().gap(ui.spacing().s5).child(card).children(buttons).children(why_off);
    let body = col().key("notice-shown").w_full().child(shown).child(dismiss().pin(None, Some(-2.0), Some(-2.0), None));
    (head, body)
}

/// How much of the line's row × takes, pinned at its end.
const CROSS_ROOM: f32 = 24.0;

/// A notice's buttons, right-aligned, small, the first the default, each with its shortcut inside
/// it; and, once a disabled one is pressed, why it's off, in lines of `room`.
fn buttons(s: &Phantom, ui: &Ui, actions: &[NoticeAction], id: crate::bar::machine::NoticeId, room: f32) -> (Option<El>, Option<El>) {
    if actions.is_empty() {
        return (None, None);
    }
    let mut why_shown = None;
    let buttons: Vec<El> = actions
        .iter()
        .enumerate()
        .map(|(i, action)| {
            let (run, once, copy) = (action.run.clone(), action.once, action.copy.clone());
            let off = action.off.as_ref().and_then(|off| off(s));
            if off.is_some() && s.why_off_note == off {
                why_shown = off.clone();
            }
            let note = off.clone();
            let hint = action.hint.as_ref().and_then(|hint| hint(s));
            let button = ui.button("notice-action", &action.title).small().hint(hint);
            let button = if i == 0 { button.primary() } else { button };
            let button = button
                .disabled(off.is_some())
                .on_press_tx(move |s: &mut Phantom, tx: &mut Tx| {
                    // A second press before the next frame finds the button still drawn.
                    if once && !s.bar.take(id) {
                        return;
                    }
                    run(s, tx, id);
                    if let Some(text) = &copy {
                        tx.copy(text.clone());
                    }
                    // It left, and the focus with it: to the list itself, not to the next notice's
                    // button, where the same key would press that.
                    if s.bar.is_open() && s.bar.entries().iter().all(|e| e.id != id) {
                        tx.focus(crate::ui::NOTICES_REST, false);
                    }
                })
                .on_press_disabled(move |s: &mut Phantom| s.why_off_note = note.clone())
                .build();
            row().key(format!("notice-action/{i}")).child(button)
        })
        .collect();
    let row = row().key("notice-actions").w_full().gap(ui.spacing().s4).justify_end().children(buttons);
    (Some(row), why_shown.map(|why| muted_sentence(ui, &why, room).key("notice-action-why")))
}

/// A button that's on the notice now: one with a condition (Reveal in Finder, while its path is on
/// disk) only while it holds.
fn offered(s: &Phantom, action: &NoticeAction) -> bool {
    action.shown.as_ref().is_none_or(|shown| shown(s))
}

/// A notice's mark and its color: ✓ done, ⓘ nothing was done, ⚠ a warning, ⛔ an error.
pub(crate) fn mark_of(notice: &crate::notice::Notice) -> (Icon, Tone) {
    match notice.severity {
        Severity::Info if notice.nothing => (Icon::Info, Tone::Muted),
        Severity::Info => (Icon::Done, Tone::Good),
        Severity::Warning => (Icon::Warning, Tone::Warning),
        Severity::Error => (Icon::Error, Tone::Error),
    }
}

/// ← and → with the focus inside the popover, step to a newer or
/// an older notice, and stop at the ends. With the focus elsewhere they're the page's.
fn step_keys(s: &mut Phantom, ev: &rune::KeyEvent, _: &mut rune::Tx) -> bool {
    let way = match ev.key {
        rune::Key::Left => Way::Newer,
        rune::Key::Right => Way::Older,
        _ => return false,
    };
    s.bar.step(way);
    true
}
