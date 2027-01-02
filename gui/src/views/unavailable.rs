//! What the list shows while the service isn't there to ask (connecting, restarting, lost, silent, stuck,
//! outdated): the connection's state in the status bar's words, why under it, and what can be done
//! about it as a button. The app doesn't know what the service holds then, so it says no "No torrents".

use client::display::connection;
use rune::{Align, El};

use super::sentences::sentence;
use crate::service::Connection;
use crate::ui::{Role, Ui};

/// The widest what's under the state gets, which the smallest window has room for.
const HINT_WIDTH: f32 = 420.0;

/// Whether the service is connected: the list, the pane and the toolbar are live.
pub fn connected(s: &crate::model::Phantom) -> bool {
    matches!(s.connection, Connection::Connected { .. })
}

/// What fills the list's area while the service isn't connected.
pub fn state(s: &crate::model::Phantom, ui: &Ui) -> El {
    let hint = match &s.connection {
        // Its why repeats the title.
        Connection::Outdated => connection::outdated_hint().into(),
        _ => connection::connection_why(&s.connection).unwrap_or_else(|| connection::waiting().into()),
    };
    // As the empty list's hint is set.
    let set = ui.text(Role::Detail, hint.as_str());
    let hint = sentence(ui, &hint, set.font(), set.ink(), HINT_WIDTH).max_w(HINT_WIDTH).align(Align::Center);
    ui.unavailable_state(connection::connection(&s.connection), hint, action(s, ui)).key("unavailable")
}

/// The button the state offers: Show log reveals the service's log; Restart service ends one that doesn't answer or won't
/// stop, by force, and has a new one started; Try again connects anew, once that couldn't be done; Restart restarts the
/// app, which a newer build replaced.
fn action(s: &crate::model::Phantom, ui: &Ui) -> Option<El> {
    use crate::model::Phantom;
    let button = match &s.connection {
        Connection::Lost { .. } => ui.button("show-log", connection::show_log()).on_press(|s: &mut Phantom| {
            crate::model::opening::show(s, &proto::files::data_dir().join("service.log"), crate::platform::Show::Reveal);
        }),
        Connection::Stuck { cant_end: None, .. } | Connection::Silent { cant_end: None, .. } => {
            ui.button("restart-service", connection::restart_service()).on_press(|s: &mut Phantom| s.service.restart())
        }
        Connection::Stuck { cant_end: Some(_), .. } | Connection::Silent { cant_end: Some(_), .. } => {
            ui.button("try-again", client::display::app::try_again()).on_press(|s: &mut Phantom| s.service.retry())
        }
        Connection::Outdated => ui.button("restart", connection::restart_app()).on_press_tx(crate::platform::restart),
        _ => return None,
    };
    Some(button.build())
}
