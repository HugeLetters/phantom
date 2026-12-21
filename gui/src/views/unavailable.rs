//! What the list shows while the service isn't there to ask (connecting, restarting, lost, stuck,
//! outdated): the connection's state in the status bar's words, why under it, and what can be done
//! about it as a button. The app doesn't know what the service holds then, so it says no "No torrents".

use client::display::connection;
use rune::El;

use crate::service::Connection;
use crate::ui::Ui;

/// Whether the service is connected: the list, the pane and the toolbar are live.
pub fn connected(s: &crate::model::Phantom) -> bool {
    matches!(s.connection, Connection::Connected { .. })
}

/// What fills the list's area while the service isn't connected.
pub fn state(s: &crate::model::Phantom, ui: &Ui) -> El {
    let hint = match &s.connection {
        // Its why repeats the title.
        Connection::Outdated => connection::outdated_hint().to_owned(),
        _ => connection::connection_why(&s.connection, &crate::ui::sentence_path).unwrap_or_else(|| connection::waiting().to_owned()),
    };
    ui.unavailable_state(connection::connection(&s.connection), &hint, action(s, ui)).key("unavailable")
}

/// The button the state offers: Show log reveals the service's log; Try again connects anew once
/// the service in the way is ended; Restart restarts the app, which a newer build replaced.
fn action(s: &crate::model::Phantom, ui: &Ui) -> Option<El> {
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
