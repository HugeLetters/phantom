//! What the list shows while the service isn't there to ask (connecting, restarting, lost, stuck,
//! outdated): the connection's state in the status bar's words, why under it, and what can be done
//! about it as a button. The app doesn't know what the service holds then, so it says no "No torrents".

use client::display::connection;
use rune::{Align, El};

use super::sentences::muted_sentence;
use crate::service::Connection;
use crate::ui::Ui;

/// The widest what's under the state gets, which the smallest window has room for.
const HINT_WIDTH: f32 = 420.0;

/// Whether the service is connected: the list, the pane and the toolbar are live.
pub fn connected(s: &crate::model::Phantom) -> bool {
    matches!(s.connection, Connection::Connected { .. })
}

/// What's under the state: why, or what to do.
pub fn why(now: &Connection) -> client::display::Sentence {
    match now {
        // Its why repeats the title.
        Connection::Outdated => connection::outdated_hint().into(),
        _ => connection::connection_why(now).unwrap_or_else(|| connection::waiting().into()),
    }
}

/// What fills the list's area while the service isn't connected.
pub fn state(s: &crate::model::Phantom, ui: &Ui) -> El {
    let hint = why(&s.connection);
    let hint = muted_sentence(ui, &hint, HINT_WIDTH).max_w(HINT_WIDTH).align(Align::Center);
    ui.unavailable_state(connection::connection(&s.connection), hint, action(s, ui)).key("unavailable")
}

/// The button the state offers: Show log reveals the service's log; Try again connects anew once
/// the service in the way is ended; Restart restarts the app, which a newer build replaced.
pub fn action(s: &crate::model::Phantom, ui: &Ui) -> Option<El> {
    use crate::model::Phantom;
    let button = match &s.connection {
        Connection::Lost { .. } => ui.button("show-log", connection::show_log()).on_press(|s: &mut Phantom| {
            crate::model::opening::show(s, &proto::files::data_dir().join("service.log"), crate::platform::Show::Reveal);
        }),
        Connection::Stuck { .. } => ui.button("try-again", client::display::app::try_again()).on_press(|s: &mut Phantom| s.service.retry()),
        Connection::Outdated => ui.button("restart", connection::restart_app()).on_press_tx(crate::platform::restart),
        _ => return None,
    };
    Some(button.build())
}
