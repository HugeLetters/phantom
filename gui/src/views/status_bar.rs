//! The status bar: the connection to the service, its notices ([`crate::bar`]), and the totals.
//! The bar shows the newest notice's line in its own color, its Undo while there is one, a pill
//! (from two notices up) with how many there are tinted by the worst of them, and ›; a click always opens a popover above it, attached by a tail,
//! showing one notice at a time, newest first: its mark, its line and ×, the names, why, and its
//! buttons. Only × dismisses (#87). The popover opens over the other overlays ([`crate::overlay`]).
//!
//! While the connection is wrong, its few words get a button: Show log, Try again, Restart. While it's
//! fine but peers on the internet likely can't connect, "Hard to reach" takes their place (#9), a button
//! that opens why above it, as the notices open.

use client::display::reach as display;
use proto::HardToReach;
use rune::{El, Tx, col, el, row};

use super::speed;
use crate::bar::machine::{Entry, Way};
use crate::model::Phantom;
use crate::notice::{Line, Listing, NoticeAction, Severity};
use crate::service::Connection;
use crate::ui::{Icon, Tone, Ui};

/// `room`: how tall the popover may be, above the bar; `width`: how wide the bar is.
pub fn status_bar(s: &Phantom, ui: &Ui, width: f32, room: f32, layer: &mut Vec<El>) -> El {
    let tone = match &s.connection {
        Connection::Connected { .. } if s.hard_to_reach().is_some() => Tone::Warning,
        Connection::Connected { .. } => Tone::Good,
        Connection::Lost { .. } | Connection::Stuck { .. } | Connection::Outdated => Tone::Error,
        Connection::Connecting | Connection::Replacing { .. } | Connection::Terminating { .. } | Connection::Spawning { .. } => Tone::Muted,
    };
    // The words are red while the dot is, as an error notice's line is.
    let said = client::display::connection::connection(&s.connection);
    let (words, words_room) = match s.hard_to_reach() {
        Some(cause) => {
            let line = display::hard_to_reach();
            (hard_to_reach(s, ui, cause, room, layer), ui.caption_width(line) + REACH_ROOM)
        }
        None => {
            let words = match tone {
                Tone::Error => ui.error_caption(said),
                _ => ui.caption(said),
            }
            .key("connection");
            let why = client::display::connection::connection_why(&s.connection);
            (why.into_iter().fold(words, El::help), ui.caption_width(said))
        }
    };
    let down: u64 = s.torrents.iter().map(|t| t.download_bytes_per_sec).sum();
    let up: u64 = s.torrents.iter().map(|t| t.upload_bytes_per_sec).sum();
    let count = match s.torrents.len() {
        0 => String::new(),
        1 => "1 torrent".to_owned(),
        n => format!("{n} torrents"),
    };
    let speeds = format!("{count} · ↓ {} · ↑ {}", speed(down), speed(up));
    // A notice's line is never cut: the totals give way, first their speeds, then the count.
    let left = words_room + CONNECTION_ROOM + s.bar.newest().map_or(0.0, |n| notice_need(s, ui, n));
    let totals = [speeds, count].into_iter().find(|t| t.is_empty() || left + ui.caption_width(t) <= width).unwrap_or_default();

    let mut bar = row()
        .key("status")
        .w_full()
        .gap(ui.spacing().s4)
        .center_y()
        .child(ui.status_dot(tone))
        .child(words)
        .children(connection_button(s, ui));
    if let Some(newest) = s.bar.newest() {
        bar = bar.child(notices(s, newest.short.clone(), tone_of(newest.severity), ui, room, layer));
    }
    bar.child(el().grow(1.0)).child(ui.figures(totals).key("totals"))
}

/// What the bar keeps for the dot, the gaps and a connection's button, and the notice's padding, its
/// pill and ›, besides the words themselves; a little more than they take.
const CONNECTION_ROOM: f32 = 150.0;

/// What "Hard to reach" takes besides its words: its padding and ›.
const REACH_ROOM: f32 = 24.0;

/// What a button of the popover's does.
type Run = fn(&mut Phantom);

/// "Hard to reach", a button as the bar's notice is, its cause on the hover; and the popover with the
/// cause and what to do, while open.
fn hard_to_reach(s: &Phantom, ui: &Ui, cause: HardToReach, room: f32, layer: &mut Vec<El>) -> El {
    let line = ui
        .notice_button("reach", display::hard_to_reach(), Tone::Warning, None, None, client::display::app::notices_open_glyph())
        .help(display::cause(cause))
        .on_press(crate::overlay::press_reach);
    let why = vec![Line::Name(display::meaning().into()), Line::Muted(display::cause(cause).into())];
    // What to do names the port, which the app has with the service's settings.
    let fix = s.service_settings.as_ref().map(|settings| vec![Line::Name(display::fix(cause, settings.listening_on))]);
    let listing = Listing { groups: [why].into_iter().chain(fix).collect() };
    let button: Option<(&str, Run)> = match cause {
        HardToReach::LocalNetwork => Some((display::open_system_settings(), |s| s.desktop.open_privacy_settings())),
        HardToReach::UpnpOff => Some((client::display::app::open_settings(), |s| open_settings(s, "upnp"))),
        HardToReach::Refused => Some((client::display::app::open_settings(), |s| open_settings(s, "listen_port"))),
        HardToReach::NoRouter | HardToReach::NoPublicAddress => None,
    };
    let labels: Vec<_> = button.iter().map(|(label, _)| ((*label).to_owned(), None)).collect();
    let width = ui.popover_width([ui.notice_need(display::hard_to_reach(), Some(&listing), &labels)]);
    let buttons = button.map(|(label, run)| {
        let button = ui.button("reach-action", label).small().primary().on_press(move |s: &mut Phantom| {
            s.reach_open = false;
            run(s);
        });
        row().key("reach-actions").w_full().justify_end().child(button.build())
    });
    let title = ui.notice_title(display::hard_to_reach(), Tone::Warning).key("reach-line");
    let body = col()
        .key("reach-shown")
        .w_full()
        .gap(ui.spacing().s5)
        .child(card(ui, Icon::Warning, Tone::Warning, title, Some(&listing)))
        .children(buttons);
    let open = crate::overlay::up(s) == Some(crate::overlay::Overlay::Reach);
    let close = |s: &mut Phantom| s.reach_open = false;
    // The notice gives way, never this; its words start where the connection's do.
    ui.notice_panel("reach", line, width, None, body, room, open, close, |_: &mut Phantom, _, _| false, layer)
        .shrink_by(0.0)
        .ml(-ui.spacing().s3)
}

/// Opens Settings at `setting` (its key in the settings file).
fn open_settings(s: &mut Phantom, setting: &'static str) {
    s.settings.post(move |w, _| crate::model::settings::open_reset(w, &[setting.to_owned()]));
}

/// What a popover says: its mark, its `title`, and its list under it.
fn card(ui: &Ui, mark: Icon, tone: Tone, title: El, listing: Option<&Listing>) -> El {
    let text = col().gap(ui.spacing().s2).grow(1.0).min_w(0.0).child(title).children(listing.map(|listing| ui.notice_listing(listing)));
    row().gap(ui.spacing().s4).items_start().w_full().child(ui.notice_mark(mark, tone).mt(2.0)).child(text)
}

/// How wide the bar's notice is: its line, and its Undo.
fn notice_need(s: &Phantom, ui: &Ui, newest: &crate::notice::Notice) -> f32 {
    let undo = s.bar.newest_undo().map_or(0.0, |(_, u)| ui.caption_width(&u.title) + 24.0);
    ui.caption_width(&newest.short) + undo
}

/// The button after the connection's words while it's wrong: Show log reveals the service's log;
/// Try again connects anew once the service in the way is ended; Restart restarts the app, which a
/// newer build replaced.
fn connection_button(s: &Phantom, ui: &Ui) -> Option<El> {
    let button = match &s.connection {
        Connection::Lost { .. } => ui.button("show-log", client::display::connection::show_log()).on_press(|s: &mut Phantom| {
            crate::model::opening::show(s, &proto::files::data_dir().join("service.log"), crate::platform::Show::Reveal);
        }),
        Connection::Stuck { .. } => ui.button("try-again", client::display::app::try_again()).on_press(|s: &mut Phantom| s.service.retry()),
        Connection::Outdated => ui.button("restart", client::display::connection::restart_app()).on_press_tx(crate::platform::restart),
        _ => return None,
    };
    Some(row().child(button.small().build()).child(ui.focus_goes_nowhere()))
}

/// The bar's Undo, right after the newest notice's words: the newest action's notice's Undo, in the
/// small button the connection's are, for as long as that notice lasts and its Undo can be pressed;
/// its hover tip ⌘Z.
fn bar_undo(s: &Phantom, ui: &Ui) -> Option<El> {
    let (notice, undo) = s.bar.newest_undo()?;
    if undo.off.as_ref().and_then(|off| off(s)).is_some() {
        return None;
    }
    let run = undo.run.clone();
    let hint = undo.hint.as_ref().and_then(|hint| hint(s));
    let tip = hint.map(|hint| format!("{}  {hint}", undo.title));
    let button =
        ui.button("bar-undo", &undo.title).small().on_press_tx(move |s: &mut Phantom, tx: &mut rune::Tx| run(s, tx, notice)).build();
    Some(match tip {
        Some(tip) => button.help(tip),
        None => button,
    })
}

/// The bar's notice, a button: the newest's line in its color, its Undo, the pill (how many, in the color
/// of the worst; none for one) and ›; and the popover, while open.
fn notices(s: &Phantom, newest: String, tone: Tone, ui: &Ui, room: f32, layer: &mut Vec<El>) -> El {
    let pill = s.bar.pill().map(|(count, worst)| (client::display::app::notices_count(count), tone_of(worst)));
    let line = ui
        .notice_button("notice", newest, tone, bar_undo(s, ui), pill, client::display::app::notices_open_glyph())
        .on_press(crate::overlay::press_notices);
    // As wide as the widest notice in the list needs, so it doesn't change from page to page.
    // Measured only while it's open.
    let open = crate::overlay::up(s) == Some(crate::overlay::Overlay::Notices);
    let width = ui.popover_width(s.bar.entries().iter().filter(|_| open).map(|entry| {
        let n = &entry.notice;
        let buttons: Vec<_> =
            n.actions.iter().filter(|a| offered(s, a)).map(|a| (a.title.clone(), a.hint.as_ref().and_then(|hint| hint(s)))).collect();
        ui.notice_need(&n.short, n.more.as_ref(), &buttons)
    }));
    let (head, body) = match s.bar.shown() {
        Some((entry, at, total)) => popover_of(s, ui, entry, at, total),
        None => (None, el()),
    };
    ui.notice_panel(
        "notices",
        line,
        width,
        head,
        body,
        room,
        open,
        |s: &mut Phantom| {
            s.bar.close();
        },
        step_keys,
        layer,
    )
}

/// The popover's head and body for the notice shown, `at` of `total` (newest first, from 0). The
/// head, only while there are several: ‹ 2 of 3 › and Dismiss all, then a hairline; × is on the
/// notice's own line, with one notice too. The body: the notice's mark, its line, what its list says, and
/// its buttons, right-aligned.
fn popover_of(s: &Phantom, ui: &Ui, entry: &Entry, at: usize, total: usize) -> (Option<El>, El) {
    let id = entry.id;
    let dismiss = || {
        ui.glyph(
            // The same key for every notice: the focus on × stays there as the next one shows.
            "notice-dismiss",
            ui.glyph_button(Icon::Close, client::display::app::dismiss()).on_press(move |s: &mut Phantom| s.bar.dismiss(id)),
        )
    };
    let head = (total > 1).then(|| {
        let step = |key: &'static str, glyph: Icon, label: &str, way: Way, there: bool| {
            ui.glyph(
                key,
                ui.glyph_button(glyph, label).disabled(!there).on_press(move |s: &mut Phantom| {
                    s.bar.step(way);
                }),
            )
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
            .child(ui.figures(client::display::app::notice_place(at, total)).key("notice-place"))
            .child(step("notice-older", Icon::Next, client::display::app::older(), Way::Older, at + 1 < total))
            .child(el().grow(1.0));
        col()
            .key("notices-head")
            .w_full()
            .gap(ui.spacing().s2)
            .child(pager.key("notices-pager").child(all.muted().build()))
            .child(ui.rule("notices-head-rule"))
    });
    let notice = &entry.notice;
    let tone = tone_of(notice.severity);
    // × beside the notice's line, pinned outside the notice's own subtree: the focus on it stays
    // as the next notice shows.
    let title = ui.notice_title(notice.short.clone(), tone).key("notice-line").pr(CROSS_ROOM);
    let (mark, mark_tone) = mark_of(notice);
    let card = card(ui, mark, mark_tone, title, notice.more.as_ref());
    let actions: Vec<NoticeAction> = notice.actions.iter().filter(|a| offered(s, a)).cloned().collect();
    let (buttons, why_off) = buttons(s, ui, &actions, id);
    let shown = col().key(format!("notice/{id}")).w_full().gap(ui.spacing().s5).child(card).children(buttons).children(why_off);
    let body = col().key("notice-shown").w_full().child(shown).child(dismiss().pin(None, Some(-2.0), Some(-2.0), None));
    (head, body)
}

/// How much of the line's row × takes, pinned at its end.
const CROSS_ROOM: f32 = 24.0;

/// A notice's buttons, right-aligned, small, the first the default, each with its shortcut inside
/// it; and, once a disabled one is pressed, why it's off.
fn buttons(s: &Phantom, ui: &Ui, actions: &[NoticeAction], id: crate::bar::machine::NoticeId) -> (Option<El>, Option<El>) {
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
    (Some(row), why_shown.map(|why| ui.caption(why).wrap().key("notice-action-why")))
}

/// The color a notice's severity reads in: a receipt or an action's notice in the text's own,
/// never amber.
pub fn tone_of(severity: Severity) -> Tone {
    match severity {
        Severity::Info => Tone::Normal,
        Severity::Warning => Tone::Warning,
        Severity::Error => Tone::Error,
    }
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
